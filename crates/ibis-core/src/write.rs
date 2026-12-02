//! Results written to files. Each format is a cargo feature of this crate
//! (`parquet`, `csv`, `json`, `delta`) and none is on by default, so a
//! build without them compiles no file format.
//!
//! The functions take the Arrow batches a query returned and the schema
//! they were returned with (`table.schema()`), which says what the columns
//! are when there are no rows. `Backend::to_parquet` and its siblings run
//! the query and call these with the default options.

use std::path::Path;

use arrow_array::RecordBatch;

use crate::error::{Error, Result};

/// A failure with the file it happened on.
fn at<E: std::fmt::Display>(path: &Path) -> impl Fn(E) -> Error + '_ {
    move |err| Error::Other(format!("writing {}: {err}", path.display()))
}

#[cfg(any(feature = "parquet", feature = "csv", feature = "delta"))]
use crate::datatypes::Schema;

/// The Arrow schema of a result: the one its batches carry, or the
/// expression's when there are none.
#[cfg(any(feature = "parquet", feature = "csv", feature = "delta"))]
fn arrow_schema(schema: &Schema, batches: &[RecordBatch]) -> arrow_schema::SchemaRef {
    batches.first().map_or_else(|| std::sync::Arc::new(schema.to_arrow()), RecordBatch::schema)
}

/// One Parquet file (Ibis `to_parquet`). `properties` is the parquet
/// crate's own: compression, format version, row group size.
#[cfg(feature = "parquet")]
pub fn parquet(
    path: &Path,
    schema: &Schema,
    batches: &[RecordBatch],
    properties: ::parquet::file::properties::WriterProperties,
) -> Result<()> {
    let file = std::fs::File::create(path).map_err(at(path))?;
    let mut writer = ::parquet::arrow::ArrowWriter::try_new(file, arrow_schema(schema, batches), Some(properties))
        .map_err(at(path))?;
    batches.iter().try_for_each(|batch| writer.write(batch)).map_err(at(path))?;
    writer.close().map(drop).map_err(at(path))
}

/// A directory of Parquet files of at most `max_rows_per_file` rows each,
/// named `part-0.parquet`, `part-1.parquet`, ... (Ibis `to_parquet_dir`).
/// A result of no rows is one file of no rows.
#[cfg(feature = "parquet")]
pub fn parquet_dir(
    dir: &Path,
    schema: &Schema,
    batches: &[RecordBatch],
    max_rows_per_file: usize,
    properties: ::parquet::file::properties::WriterProperties,
) -> Result<()> {
    if max_rows_per_file == 0 {
        return Err(Error::Invalid("to_parquet_dir: max_rows_per_file must be at least 1".into()));
    }
    std::fs::create_dir_all(dir).map_err(at(dir))?;
    // the batches cut where a file fills up
    let mut files: Vec<Vec<RecordBatch>> = vec![vec![]];
    let mut room = max_rows_per_file;
    for batch in batches {
        let mut offset = 0;
        while offset < batch.num_rows() {
            if room == 0 {
                files.push(vec![]);
                room = max_rows_per_file;
            }
            let rows = room.min(batch.num_rows() - offset);
            files.last_mut().expect("starts with one file").push(batch.slice(offset, rows));
            offset += rows;
            room -= rows;
        }
    }
    files
        .iter()
        .enumerate()
        .try_for_each(|(i, part)| parquet(&dir.join(format!("part-{i}.parquet")), schema, part, properties.clone()))
}

/// One CSV file (Ibis `to_csv`). `options` is arrow-csv's writer builder:
/// delimiter, header, how dates and NULLs are written. By default there is
/// a header line and a NULL is an empty field.
#[cfg(feature = "csv")]
pub fn csv(path: &Path, schema: &Schema, batches: &[RecordBatch], options: arrow_csv::WriterBuilder) -> Result<()> {
    let mut writer = options.build(std::fs::File::create(path).map_err(at(path))?);
    match batches {
        // a header line needs a batch to be written from
        [] => writer.write(&RecordBatch::new_empty(arrow_schema(schema, batches))),
        _ => batches.iter().try_for_each(|batch| writer.write(batch)),
    }
    .map_err(at(path))
}

/// One JSON file: an array of one object per row, with a NULL written as
/// `null` (Ibis `to_json`).
#[cfg(feature = "json")]
pub fn json(path: &Path, batches: &[RecordBatch]) -> Result<()> {
    let file = std::fs::File::create(path).map_err(at(path))?;
    let mut writer =
        arrow_json::WriterBuilder::new().with_explicit_nulls(true).build::<_, arrow_json::writer::JsonArray>(file);
    writer.write_batches(&batches.iter().collect::<Vec<_>>()).map_err(at(path))?;
    writer.finish().map_err(at(path))
}

/// A new Delta Lake table in the directory `path` (Ibis `to_delta`). A
/// table that is already there is an error.
#[cfg(feature = "delta")]
pub fn delta(path: &Path, schema: &Schema, batches: &[RecordBatch]) -> Result<()> {
    use deltalake_core::kernel::StructType;
    use deltalake_core::kernel::engine::arrow_conversion::TryIntoKernel;
    use deltalake_core::writer::{DeltaWriter, RecordBatchWriter};

    // Delta Lake links its own arrow, a version behind this workspace's:
    // the batches cross as an Arrow IPC stream, which both read and write.
    let mut stream = vec![];
    let mut ipc =
        arrow_ipc::writer::StreamWriter::try_new(&mut stream, &arrow_schema(schema, batches)).map_err(at(path))?;
    batches.iter().try_for_each(|batch| ipc.write(batch)).map_err(at(path))?;
    ipc.finish().map_err(at(path))?;
    drop(ipc);
    let reader = deltalake_core::arrow::ipc::reader::StreamReader::try_new(std::io::Cursor::new(stream), None)
        .map_err(at(path))?;
    let columns: StructType = reader.schema().as_ref().try_into_kernel().map_err(at(path))?;

    std::fs::create_dir_all(path).map_err(at(path))?;
    let location = deltalake_core::ensure_table_uri(path.to_string_lossy()).map_err(at(path))?;
    let write = async {
        let mut table = deltalake_core::operations::create::CreateBuilder::new()
            .with_location(location.as_str())
            .with_columns(columns.fields().cloned())
            .await?;
        let mut writer = RecordBatchWriter::for_table(&table)?;
        for batch in reader {
            writer.write(batch?).await?;
        }
        writer.flush_and_commit(&mut table).await.map(drop)
    };
    // Delta Lake's API is async; nothing else here is
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(at(path))?;
    runtime.block_on(write).map_err(at(path))
}
