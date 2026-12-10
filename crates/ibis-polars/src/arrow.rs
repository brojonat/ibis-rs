//! Arrow in and out of Polars.
//!
//! Polars holds its columns in Arrow's memory format, in arrays of its own
//! (`polars-arrow`); a `RecordBatch` is arrow-rs's. A column crosses between
//! the two as an Arrow IPC stream, written by the one library and read by the
//! other: its buffers are copied once, and no value is built for a cell. (The
//! C Data Interface would hand the buffers over without the copy; importing
//! from it is `unsafe` in both libraries, and this crate has none.)
//!
//! Polars does the conversion on its side (strings to its views, a map to a
//! list of entries, a time to nanoseconds) and arrow-rs on the other
//! (`arrow-cast`). The few types Polars has no match for go a value at a
//! time, as every column once did: see [`crosses`].

use std::io::Cursor;
use std::sync::Arc;

use arrow_array::cast::AsArray;
use arrow_array::types::{Decimal128Type, TimestampMicrosecondType};
use arrow_array::{Array, ArrayRef, ListArray, MapArray, RecordBatch, RecordBatchOptions, StructArray};
use arrow_buffer::{Buffer, OffsetBuffer, ScalarBuffer};
use arrow_cast::{CastOptions, cast_with_options};
use arrow_schema::{DataType as ArrowType, Field as ArrowField, Schema as ArrowSchema};
use ibis_core::convert::{array_value, build_array};
use ibis_core::{DataType, Error, Result, Schema, Value};
use polars::prelude as pl;
use polars_arrow::io::ipc::{read, write};
use polars_arrow::record_batch::RecordBatchT;

use crate::{column_values, pl_err, series, to_pl};

/// Whether a column of `t` crosses as Arrow: whether Polars reads the Arrow
/// type of `t` as the type this backend stores `t` in ([`to_pl`]), and
/// writes it back.
fn crosses(t: &DataType) -> bool {
    match t {
        // an interval is a count of its unit here, and a duration in Arrow
        DataType::Null | DataType::Interval(_) => false,
        // Polars has 128 bits of decimal, and no negative scale
        DataType::Decimal { precision, scale } => *precision <= 38 && *scale >= 0,
        // microseconds here; a zone Polars does not know is dropped (`to_pl`)
        DataType::Timestamp { tz, scale } => {
            let known = |z: &str| matches!(pl::TimeZone::opt_try_new(Some(z)), Ok(Some(_)));
            *scale <= DataType::TIMESTAMP_SCALE && tz.as_deref().is_none_or(known)
        }
        DataType::Array(item) => crosses(item),
        DataType::Struct(fields) => !fields.is_empty() && fields.iter().all(|(_, t)| crosses(t)),
        DataType::Map(key, value) => crosses(key) && crosses(value),
        _ => true,
    }
}

fn has_decimal(t: &DataType) -> bool {
    match t {
        DataType::Decimal { .. } => true,
        DataType::Array(item) => has_decimal(item),
        DataType::Struct(fields) => fields.iter().any(|(_, t)| has_decimal(t)),
        DataType::Map(key, value) => has_decimal(key) || has_decimal(value),
        _ => false,
    }
}

/// Whether the decimals of a Polars column are the ones `t` holds, digit for
/// digit. A column of another scale, or of floats, is rounded to `t`'s scale
/// as Ibis rounds (`ibis_core::convert`), which is not how a cast rounds.
fn decimals_fit(have: &pl::DataType, t: &DataType) -> bool {
    match (have, t) {
        (pl::DataType::Decimal(_, have), DataType::Decimal { scale, .. }) => *have as i64 == *scale as i64,
        (_, DataType::Decimal { .. }) => false,
        _ => !has_decimal(t) || have == &to_pl(t),
    }
}

/// Arrow data shaped like `schema`, as a frame of the types Polars stores
/// them in.
pub(crate) fn frame(schema: &Schema, data: &[RecordBatch]) -> Result<pl::DataFrame> {
    let height: usize = data.iter().map(RecordBatch::num_rows).sum();
    // A column at a time: what is held besides the data and the frame is one
    // column's stream, and not the table's.
    let cols = schema
        .fields
        .iter()
        .enumerate()
        .map(|(i, f)| {
            let arrow = f.dtype.to_arrow();
            let chunks: Vec<&ArrayRef> = data.iter().map(|batch| batch.column(i)).collect();
            let direct = !chunks.is_empty() && crosses(&f.dtype) && chunks.iter().all(|c| c.data_type() == &arrow);
            if direct {
                let read = read_column(&f.name, &arrow, &chunks)?;
                // one chunk, whatever the batches were: a query reads it many times
                return Ok(read.cast(&to_pl(&f.dtype)).map_err(pl_err)?.rechunk().into());
            }
            let mut vals: Vec<Value> = Vec::with_capacity(height);
            for chunk in chunks {
                for row in 0..chunk.len() {
                    vals.push(array_value(chunk.as_ref(), row)?);
                }
            }
            Ok(series(&f.name, &f.dtype, &vals)?.into())
        })
        .collect::<Result<Vec<pl::Column>>>()?;
    pl::DataFrame::new(height, cols).map_err(pl_err)
}

/// Arrays of one Arrow type as a Polars column: arrow-rs writes the stream,
/// Polars reads it.
fn read_column(name: &str, dtype: &ArrowType, chunks: &[&ArrayRef]) -> Result<pl::Series> {
    let schema = Arc::new(ArrowSchema::new(vec![ArrowField::new(name, dtype.clone(), true)]));
    let mut bytes = vec![];
    let mut writer = arrow_ipc::writer::StreamWriter::try_new(&mut bytes, &schema)?;
    for chunk in chunks {
        writer.write(&RecordBatch::try_new(schema.clone(), vec![(*chunk).clone()])?)?;
    }
    writer.finish()?;
    drop(writer);

    let mut bytes = Cursor::new(bytes);
    let metadata = read::read_stream_metadata(&mut bytes).map_err(pl_err)?;
    let Some(field) = metadata.schema.iter_values().next().cloned() else {
        return Err(Error::Other(format!("polars: no column in the Arrow stream of {name:?}")));
    };
    let mut arrays = vec![];
    for state in read::StreamReader::new(bytes, metadata, None) {
        if let read::StreamState::Some(batch) = state.map_err(pl_err)? {
            arrays.extend(batch.into_arrays());
        }
    }
    pl::Series::try_from((&field, arrays)).map_err(pl_err)
}

/// A column of a result, on its way out.
enum Out {
    /// Cast to the type Polars stores the Ibis type in, to cross as Arrow.
    Arrow(pl::Series),
    /// Built from values: the whole column.
    Values(ArrayRef),
}

/// A frame as Arrow of exactly `schema`'s types: a batch to each chunk of
/// the frame, and one batch of no rows for a frame of none.
pub(crate) fn batches(df: &pl::DataFrame, schema: &Schema) -> Result<Vec<RecordBatch>> {
    if df.width() != schema.len() {
        return Err(Error::Other(format!(
            "polars: result has {} columns, expected {} ({schema})",
            df.width(),
            schema.len()
        )));
    }
    let mut cols = Vec::with_capacity(schema.len());
    for (c, f) in df.columns().iter().zip(&schema.fields) {
        let s = c.as_materialized_series();
        cols.push(if crosses(&f.dtype) && decimals_fit(s.dtype(), &f.dtype) {
            // a decimal crosses as it is; its precision is set on the other side
            let as_is = matches!(f.dtype, DataType::Decimal { .. });
            Out::Arrow(if as_is { s.clone() } else { s.cast(&to_pl(&f.dtype)).map_err(pl_err)? })
        } else {
            Out::Values(build_array(&f.dtype, &column_values(c, &f.dtype)?)?)
        });
    }

    // The chunks of the columns that cross are the batches. Columns cut at
    // different rows are each made one chunk first.
    let crossing = || cols.iter().filter_map(|c| if let Out::Arrow(s) = c { Some(s) } else { None });
    let mut lengths: Vec<usize> = crossing().next().map_or(vec![df.height()], |s| s.chunk_lengths().collect());
    if crossing().any(|s| !s.chunk_lengths().eq(lengths.iter().copied())) {
        lengths = vec![df.height()];
        for c in &mut cols {
            if let Out::Arrow(s) = c {
                *s = s.rechunk();
            }
        }
    }
    let crossed = write_columns(&cols, &lengths)?;

    let target = Arc::new(schema.to_arrow());
    let mut out = Vec::with_capacity(lengths.len());
    let mut at = 0;
    for (chunk, rows) in lengths.iter().copied().enumerate() {
        let mut next = crossed.get(chunk).map(|batch| batch.columns().iter());
        let arrays = cols
            .iter()
            .zip(&schema.fields)
            .map(|(c, f)| match c {
                Out::Values(whole) => Ok(whole.slice(at, rows)),
                Out::Arrow(_) => match next.as_mut().and_then(Iterator::next) {
                    Some(array) => fit(array.clone(), &f.dtype),
                    None => Err(Error::Other(format!("polars: the column {:?} did not cross as Arrow", f.name))),
                },
            })
            .collect::<Result<Vec<_>>>()?;
        let opts = RecordBatchOptions::new().with_row_count(Some(rows));
        out.push(RecordBatch::try_new_with_options(target.clone(), arrays, &opts)?);
        at += rows;
    }
    // Polars keeps chunks of no rows: a result has none, but for the one batch of an empty result
    match df.height() {
        0 => out.truncate(1),
        _ => out.retain(|batch| batch.num_rows() > 0),
    }
    Ok(out)
}

/// The columns that cross, as arrow-rs reads them: Polars writes the stream,
/// a batch to each chunk, and arrow-rs reads it without another copy.
fn write_columns(cols: &[Out], lengths: &[usize]) -> Result<Vec<RecordBatch>> {
    // the oldest of Arrow's layouts: strings with offsets, for `arrow-cast` to narrow
    let compat = pl::CompatLevel::oldest();
    let crossing: Vec<&pl::Series> =
        cols.iter().filter_map(|c| if let Out::Arrow(s) = c { Some(s) } else { None }).collect();
    if crossing.is_empty() {
        return Ok(vec![]);
    }
    let schema: polars_arrow::datatypes::ArrowSchema =
        crossing.iter().map(|s| s.dtype().to_arrow_field(s.name().clone(), compat)).collect();
    let schema = Arc::new(schema);
    let mut bytes = vec![];
    let mut writer = write::StreamWriter::new(&mut bytes, write::WriteOptions { compression: None });
    writer.start(&schema, None).map_err(pl_err)?;
    for (chunk, rows) in lengths.iter().copied().enumerate() {
        let arrays = crossing.iter().map(|s| s.to_arrow(chunk, compat)).collect();
        writer.write(&RecordBatchT::try_new(rows, schema.clone(), arrays).map_err(pl_err)?, None).map_err(pl_err)?;
    }
    writer.finish().map_err(pl_err)?;
    drop(writer);

    let mut bytes = Buffer::from_vec(bytes);
    let mut decoder = arrow_ipc::reader::StreamDecoder::new();
    let mut out = Vec::with_capacity(lengths.len());
    while !bytes.is_empty() {
        out.extend(decoder.decode(&mut bytes)?);
    }
    decoder.finish()?;
    Ok(out)
}

fn odd(a: &dyn Array, t: &DataType) -> Error {
    Error::Other(format!("polars: a column of {} where {t} was expected", a.data_type()))
}

/// Offsets of 64 bits, which Polars's lists have, as the 32 an Arrow list has.
fn narrow(offsets: &OffsetBuffer<i64>) -> Result<OffsetBuffer<i32>> {
    let narrow: std::result::Result<Vec<i32>, _> = offsets.iter().map(|at| i32::try_from(*at)).collect();
    match narrow {
        Ok(narrow) => Ok(OffsetBuffer::new(ScalarBuffer::from(narrow))),
        Err(_) => Err(Error::Other("polars: more list items in a chunk than an Arrow list counts".into())),
    }
}

/// An array as Polars wrote it, as exactly the Arrow type of `t`. What Polars
/// has no layout for is put together from the parts it wrote (a map from its
/// list of entries); a zone and a decimal's precision are set, with the
/// values as they are; the rest is `arrow-cast`'s.
fn fit(a: ArrayRef, t: &DataType) -> Result<ArrayRef> {
    let target = t.to_arrow();
    if a.data_type() == &target {
        return Ok(a);
    }
    Ok(match (t, &target) {
        (DataType::Timestamp { tz, .. }, _) => {
            let micros = a.as_primitive_opt::<TimestampMicrosecondType>().ok_or_else(|| odd(&a, t))?;
            Arc::new(micros.clone().with_timezone_opt(tz.clone()))
        }
        (DataType::Decimal { precision, scale }, _) => {
            let digits = a.as_primitive_opt::<Decimal128Type>().filter(|d| d.scale() == *scale);
            Arc::new(digits.ok_or_else(|| odd(&a, t))?.clone().with_precision_and_scale(*precision, *scale)?)
        }
        (DataType::Array(item), ArrowType::List(field)) => {
            let list = a.as_list_opt::<i64>().ok_or_else(|| odd(&a, t))?;
            let items = fit(list.values().clone(), item)?;
            Arc::new(ListArray::try_new(field.clone(), narrow(list.offsets())?, items, list.nulls().cloned())?)
        }
        (DataType::Map(key, value), ArrowType::Map(entries, sorted)) => {
            let list = a.as_list_opt::<i64>().ok_or_else(|| odd(&a, t))?;
            let pairs = list.values().as_struct_opt().filter(|s| s.num_columns() == 2 && s.null_count() == 0);
            let (pairs, ArrowType::Struct(kv)) = (pairs.ok_or_else(|| odd(&a, t))?, entries.data_type()) else {
                return Err(odd(&a, t));
            };
            let cols = vec![fit(pairs.column(0).clone(), key)?, fit(pairs.column(1).clone(), value)?];
            let pairs = StructArray::try_new(kv.clone(), cols, None)?;
            Arc::new(MapArray::try_new(
                entries.clone(),
                narrow(list.offsets())?,
                pairs,
                list.nulls().cloned(),
                *sorted,
            )?)
        }
        (DataType::Struct(fields), ArrowType::Struct(arrow_fields)) => {
            let whole = a.as_struct_opt().filter(|s| s.num_columns() == fields.len()).ok_or_else(|| odd(&a, t))?;
            let cols = whole.columns().iter().zip(fields).map(|(c, (_, t))| fit(c.clone(), t));
            Arc::new(StructArray::try_new(arrow_fields.clone(), cols.collect::<Result<_>>()?, whole.nulls().cloned())?)
        }
        // an error, and not a NULL, where a value does not fit
        _ => cast_with_options(&a, &target, &CastOptions { safe: false, ..Default::default() })?,
    })
}
