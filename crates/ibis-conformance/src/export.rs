// SPDX-License-Identifier: Apache-2.0
// Adapted from Ibis (https://github.com/ibis-project/ibis), Copyright 2015 Ibis developers.
// Modified for ibis-rs; see NOTICE at the repository root.

//! ibis/backends/tests/test_export.py: what a query's result is handed
//! back as. In Ibis that is a choice (`to_pyarrow`, `to_pyarrow_batches`,
//! `to_pandas`, ...); in ibis-rs `Backend::execute` returns Arrow record
//! batches shaped like the expression's schema, and these tests check them.
//!
//! Where Python has a table, a column and a scalar, ibis-rs has a table
//! with all columns, with one column, and with one row and one column.
//!
//! The `to_parquet`, `to_csv`, `to_json` and `to_delta` tests write into a
//! directory of their own under the system's temporary one and read the
//! files back with the Arrow crates, not with a backend; the Delta Lake
//! table is read back with `read_delta`, as in Ibis.

use std::path::Path;
use std::sync::Arc;

use arrow_array::RecordBatch;
use arrow_schema::{DataType as Arrow, TimeUnit};
use ibis_core::convert::{batch_to_rows, rows_to_batch};
use ibis_core::parquet::file::properties::{WriterProperties, WriterVersion};
use ibis_core::prelude::*;
use ibis_core::{Error, Result, Value, write};

use crate::client::{ClientCase, case, check, rows};
use crate::{Target, read_parquet};

fn test(id: &str, run: impl Fn(&dyn Backend, &Target) -> Result<()> + Send + Sync + 'static) -> ClientCase {
    let mut c = case(id, run);
    c.module = "test_export";
    c
}

fn total(batches: &[RecordBatch]) -> usize {
    batches.iter().map(RecordBatch::num_rows).sum()
}

/// The Arrow types of a result's columns.
fn types(batches: &[RecordBatch]) -> Vec<Arrow> {
    batches.first().map(|b| b.schema().fields().iter().map(|f| f.data_type().clone()).collect()).unwrap_or_default()
}

fn count(b: &dyn Backend, t: &Table) -> Result<usize> {
    let rows = batch_to_rows(&b.execute(&t.aggregate([ibis_core::prelude::count().name("n")])?)?[0])?;
    match rows[0][0] {
        Value::Int(n) => Ok(n as usize),
        ref other => Err(ibis_core::Error::Other(format!("a count of {other:?}"))),
    }
}

/// The one value of a result of one row and one column.
fn scalar(batches: &[RecordBatch]) -> Result<Value> {
    let rows: Vec<Vec<Value>> =
        batches.iter().map(batch_to_rows).collect::<Result<Vec<_>>>()?.into_iter().flatten().collect();
    match rows.as_slice() {
        [row] if row.len() == 1 => Ok(row[0].clone()),
        other => Err(ibis_core::Error::Other(format!("check failed: want one value, got {other:?}"))),
    }
}

/// A failure of the test's own reading and writing of files.
pub(crate) fn io<E: std::fmt::Display>(err: E) -> Error {
    Error::Other(err.to_string())
}

/// Run a test with a new directory for its files, which goes when it is done.
pub(crate) fn with_dir(run: impl FnOnce(&Path) -> Result<()>) -> Result<()> {
    let dir = std::env::temp_dir().join(ibis_core::scratch_name("export"));
    std::fs::create_dir_all(&dir).map_err(io)?;
    let out = run(&dir);
    std::fs::remove_dir_all(&dir).map_err(io)?;
    out
}

pub(crate) fn all_rows(batches: &[RecordBatch]) -> Result<Vec<Vec<Value>>> {
    Ok(batches.iter().map(batch_to_rows).collect::<Result<Vec<_>>>()?.into_iter().flatten().collect())
}

/// Rows in an order of their own: a file and a second run of the query
/// that wrote it are compared as sets of rows.
fn sorted(mut rows: Vec<Vec<Value>>) -> Vec<Vec<Value>> {
    rows.sort_by_cached_key(|row| format!("{row:?}"));
    rows
}

fn check_same(file: &str, got: Vec<Vec<Value>>, want: Vec<Vec<Value>>) -> Result<()> {
    let (got, want) = (sorted(got), sorted(want));
    let differs = || got.iter().zip(&want).find(|(g, w)| g != w);
    check(got == want, || {
        format!("{file}: {} rows written, {} in the result; first difference {:?}", got.len(), want.len(), differs())
    })
}

/// The four columns Ibis's CSV tests keep.
fn csv_columns(t: &Table) -> Result<Table> {
    t.select(["playerID", "awardID", "yearID", "lgID"])
}

/// The rows of a CSV file with a header line, read as `schema`.
fn csv_rows(path: &Path, schema: &Schema, delimiter: u8) -> Result<Vec<Vec<Value>>> {
    let reader = arrow_csv::ReaderBuilder::new(Arc::new(schema.to_arrow()))
        .with_header(true)
        .with_delimiter(delimiter)
        .build(std::fs::File::open(path).map_err(io)?)?;
    all_rows(&reader.collect::<std::result::Result<Vec<_>, _>>()?)
}

/// In a CSV file an empty string and a NULL are the same empty field.
fn empty_is_null(rows: Vec<Vec<Value>>) -> Vec<Vec<Value>> {
    let null = |v: Value| if v == Value::String(String::new()) { Value::Null } else { v };
    rows.into_iter().map(|row| row.into_iter().map(null).collect()).collect()
}

/// The tests of `to_parquet`, `to_csv`, `to_json` and `to_delta`.
fn files() -> Vec<ClientCase> {
    let mut v = vec![];
    v.push(test("test_table_to_parquet", |b, target| {
        with_dir(|dir| {
            let (t, out) = (&target.fx.awards_players, dir.join("out.parquet"));
            b.to_parquet(t, &out)?;
            check_same("out.parquet", all_rows(&read_parquet(&out)?)?, rows(b, t)?)
        })
    }));
    // A column cast to a type that is not nullable (Ibis's `"!string"`) is
    // NOT NULL in the expression's schema and in the Arrow data of its result.
    v.push(test("test_cast_non_null", |b, _| {
        let ids = Table::from_rows(&["id"], &[vec![Value::from("my_id")]])?;
        let new_ids = ids.select([col("id").cast(DataType::String).non_nullable().name("id")])?;
        check(!new_ids.schema().fields[0].nullable, || "the expression's column is nullable".to_string())?;
        let batches = b.execute(&new_ids)?;
        let nullable = batches.iter().any(|batch| batch.schema().field(0).is_nullable());
        check(!nullable && !batches.is_empty(), || {
            format!("the result's column is nullable ({} batches)", batches.len())
        })?;
        let got = all_rows(&batches)?;
        check(got == [[Value::from("my_id")]], || format!("want one row of my_id, got {got:?}"))
    }));
    // A directory for each year, named for it, and the same rows read back
    // from them with the year a column again. The engine writes and reads
    // them: DuckDB alone here, as in Ibis.
    v.push(
        test("test_roundtrip_partitioned_parquet", |b, target| {
            with_dir(|dir| {
                let (t, out) = (&target.fx.awards_players, dir.join("outhive.parquet"));
                b.to_parquet_partitioned(t, &out, &["yearID"])?;
                let mut years = vec![];
                for entry in std::fs::read_dir(&out).map_err(io)? {
                    years.push(entry.map_err(io)?.file_name().to_string_lossy().into_owned());
                }
                let stray = years.iter().find(|name| !name.starts_with("yearID"));
                check(stray.is_none() && !years.is_empty(), || format!("want directories by yearID, got {years:?}"))?;
                let files = out.join("*").join("*");
                let reingest = b.read_parquet(&[&files.to_string_lossy()], None)?;
                // the same columns, the year now last
                let columns: Vec<&str> = reingest.schema().names().collect();
                let (mut read, mut written) = (columns.clone(), t.schema().names().collect::<Vec<_>>());
                read.sort();
                written.sort();
                check(read == written, || format!("read back with the columns {columns:?}"))?;
                let ordered = |table: &Table| rows(b, &table.select(columns.clone())?.order_by(columns.clone())?);
                check_same("the partitioned files", ordered(&reingest)?, ordered(t)?)
            })
        })
        .notimpl(&["clickhouse", "impala", "mysql", "polars", "postgres", "spark", "sqlite", "trino"]),
    );
    // A result in batches of at most 2,048 rows: 2,050 rows are two.
    for (id, column) in [("test_table_pyarrow_batch_chunk_size", false), ("test_column_pyarrow_batch_chunk_size", true)]
    {
        v.push(test(id, move |b, target| {
            let whole = &target.fx.awards_players;
            let t = if column { whole.select(["awardID"])? } else { whole.clone() };
            let batches = b.execute_chunked(&t.limit(2050, 0), 2048)?;
            let sizes: Vec<usize> = batches.iter().map(|batch| batch.num_rows()).collect();
            check(sizes.iter().all(|n| *n <= 2048) && sizes.iter().sum::<usize>() == 2050, || {
                format!("want 2050 rows in batches of at most 2048, got batches of {sizes:?}")
            })
        }));
    }
    // 6,078 rows in files of at most 3,000
    v.push(test("test_table_to_parquet_dir", |b, target| {
        with_dir(|dir| {
            let (t, out) = (&target.fx.awards_players, dir.join("out"));
            b.to_parquet_dir(t, &out, 3000)?;
            let mut names: Vec<String> = std::fs::read_dir(&out)
                .map_err(io)?
                .map(|entry| Ok(entry.map_err(io)?.file_name().to_string_lossy().into_owned()))
                .collect::<Result<_>>()?;
            names.sort();
            let want = ["part-0.parquet", "part-1.parquet", "part-2.parquet"];
            check(names == want, || format!("want the files {want:?}, got {names:?}"))?;
            let mut got = vec![];
            for name in &names {
                let part = all_rows(&read_parquet(&out.join(name))?)?;
                check(part.len() <= 3000, || format!("{name} has {} rows", part.len()))?;
                got.extend(part);
            }
            check_same("out", got, rows(b, t)?)
        })
    }));
    // Writer options are the parquet crate's own, here the format version
    // (the crate writes 1.0 or 2.0, where pyarrow also has 2.4 and 2.6).
    for (id, version, number) in [("1.0", WriterVersion::PARQUET_1_0, 1), ("2.6", WriterVersion::PARQUET_2_0, 2)] {
        v.push(test(&format!("test_table_to_parquet_writer_kwargs[{id}]"), move |b, target| {
            with_dir(|dir| {
                let (t, out) = (&target.fx.awards_players, dir.join("out.parquet"));
                let properties = WriterProperties::builder().set_writer_version(version).build();
                write::parquet(&out, t.schema(), &b.execute(t)?, properties)?;
                check_same("out.parquet", all_rows(&read_parquet(&out)?)?, rows(b, t)?)?;
                let file = std::fs::File::open(&out).map_err(io)?;
                let metadata = ibis_core::parquet::file::metadata::ParquetMetaDataReader::new()
                    .parse_and_finish(&file)
                    .map_err(io)?;
                let got = metadata.file_metadata().version();
                check(got == number, || format!("want format version {number}, got {got}"))
            })
        }));
    }
    for ftype in ["csv", "parquet"] {
        v.push(test(&format!("test_memtable_to_file[{ftype}]"), move |b, _| {
            with_dir(|dir| {
                let t = Table::from_rows(&["col"], &[vec![1.into()], vec![2.into()], vec![3.into()], vec![4.into()]])?;
                let out = dir.join(format!("memtable.{ftype}"));
                match ftype {
                    "csv" => b.to_csv(&t, &out)?,
                    _ => b.to_parquet(&t, &out)?,
                }
                check(out.is_file(), || format!("{} was not written", out.display()))
            })
        }));
    }
    v.push(test("test_table_to_csv", |b, target| {
        with_dir(|dir| {
            let (t, out) = (csv_columns(&target.fx.awards_players)?, dir.join("out.csv"));
            b.to_csv(&t, &out)?;
            check_same("out.csv", csv_rows(&out, t.schema(), b',')?, empty_is_null(rows(b, &t)?))
        })
    }));
    // every row as an object of its columns, NULLs included
    v.push(test("test_to_json", |b, target| {
        with_dir(|dir| {
            let (t, out) = (&target.fx.awards_players, dir.join("out.json"));
            b.to_json(t, &out)?;
            let text = std::fs::read_to_string(&out).map_err(io)?;
            let records: Vec<serde_json::Map<String, serde_json::Value>> = serde_json::from_str(&text).map_err(io)?;
            let value = |x: &serde_json::Value| match x {
                serde_json::Value::Null => Ok(Value::Null),
                serde_json::Value::String(s) => Ok(Value::String(s.clone())),
                serde_json::Value::Number(n) if n.is_i64() => Ok(Value::Int(n.as_i64().unwrap_or_default())),
                other => Err(Error::Other(format!("check failed: out.json has the value {other}"))),
            };
            let mut got = vec![];
            for record in &records {
                let row: Result<Vec<Value>> = t
                    .schema()
                    .names()
                    .map(|name| {
                        let x = record.get(name);
                        x.map_or_else(|| Err(Error::Other(format!("check failed: a row without {name}"))), value)
                    })
                    .collect();
                got.push(row?);
            }
            check_same("out.json", got, rows(b, t)?)
        })
    }));
    // writer options are arrow-csv's own, here the delimiter
    for (id, delimiter) in [("semicolon", b';'), ("tab", b'\t')] {
        v.push(test(&format!("test_table_to_csv_writer_kwargs[{id}]"), move |b, target| {
            with_dir(|dir| {
                let (t, out) = (csv_columns(&target.fx.awards_players)?, dir.join("out.csv"));
                let options = ibis_core::arrow_csv::WriterBuilder::new().with_delimiter(delimiter);
                write::csv(&out, t.schema(), &b.execute(&t)?, options)?;
                let text = std::fs::read_to_string(&out).map_err(io)?;
                let header: Vec<&str> = text.lines().next().unwrap_or_default().split(delimiter as char).collect();
                let want: Vec<&str> = t.schema().names().collect();
                check(header == want, || format!("want the header {want:?}, got {header:?}"))?;
                check_same("out.csv", csv_rows(&out, t.schema(), delimiter)?, empty_is_null(rows(b, &t)?))
            })
        }));
    }
    // Ibis takes `alltypes.head()`; here the five rows are the first five
    // by id, so that the query run for the table and the one run for the
    // comparison return the same rows.
    v.push(test("test_roundtrip_delta", |b, target| {
        with_dir(|dir| {
            let (t, out) = (target.fx.alltypes.order_by(["id"])?.limit(5, 0), dir.join("test.delta"));
            b.to_delta(&t, &out)?;
            let read = b.read_delta(&out.to_string_lossy(), None)?;
            check_same("test.delta", rows(b, &read)?, rows(b, &t)?)
        })
    }));
    v
}

pub(crate) fn cases() -> Vec<ClientCase> {
    let mut v = files();
    let deadbeef = |t: &Table| t.filter([col("awardID").eq(lit("DEADBEEF"))]);

    // A table and one of its columns, with a limit of 42 rows and without.
    for (id, limit) in [("limit", Some(42)), ("nolimit", None)] {
        let limited = move |t: Table| limit.map_or(t.clone(), |n| t.limit(n, 0));
        let exactly = move |b: &dyn Backend, t: &Table, whole: &Table| {
            let batches = b.execute(t)?;
            let want = match limit {
                Some(n) => n as usize,
                None => count(b, whole)?,
            };
            let got = total(&batches);
            check(got == want && batches.iter().all(|batch| batch.num_columns() == t.schema().len()), || {
                format!("want {want} rows of {} columns, got {got}", t.schema().len())
            })
        };
        for name in ["test_table_to_pyarrow_batches", "test_table_to_pyarrow_table"] {
            v.push(test(&format!("{name}[{id}]"), move |b, target| {
                let whole = &target.fx.awards_players;
                exactly(b, &limited(whole.clone()), whole)
            }));
        }
        // `test_column_to_memory[pyarrow-*]` is the same question of the same column
        for name in ["test_column_to_pyarrow_batches", "test_column_to_pyarrow_array", "test_column_to_memory"] {
            let id = if name == "test_column_to_memory" { format!("pyarrow-{id}") } else { id.to_string() };
            v.push(test(&format!("{name}[{id}]"), move |b, target| {
                let whole = &target.fx.awards_players;
                exactly(b, &limited(whole.select(["awardID"])?), whole)
            }));
        }
        // a column as a list of values
        v.push(test(&format!("test_column_to_list[{id}]"), move |b, target| {
            let whole = &target.fx.awards_players;
            let batches = b.execute(&limited(whole.select(["awardID"])?))?;
            let mut list = vec![];
            for batch in &batches {
                list.extend(batch_to_rows(batch)?.into_iter().map(|row| row[0].clone()));
            }
            let want = match limit {
                Some(n) => n as usize,
                None => count(b, whole)?,
            };
            check(list.len() == want && list.iter().all(|x| matches!(x, Value::String(_))), || {
                format!("want {want} strings, got {} values", list.len())
            })
        }));
    }
    v.push(test("test_empty_column_to_pyarrow[nolimit]", move |b, target| {
        let batches = b.execute(&deadbeef(&target.fx.awards_players)?.select(["awardID"])?)?;
        check(total(&batches) == 0, || format!("want no rows, got {}", total(&batches)))
    }));
    // a sum of no rows is one value, and it is NULL
    v.push(test("test_empty_scalar_to_pyarrow[nolimit]", move |b, target| {
        let sum = deadbeef(&target.fx.awards_players)?.aggregate([col("yearID").sum().name("total")])?;
        let got = scalar(&b.execute(&sum)?)?;
        check(got == Value::Null, || format!("want NULL, got {got:?}"))
    }));
    v.push(test("test_scalar_to_pyarrow_scalar[nolimit]", |b, target| {
        let sum = target.fx.awards_players.aggregate([col("yearID").sum().name("total")])?;
        let got = scalar(&b.execute(&sum)?)?;
        check(matches!(got, Value::Int(_)), || format!("want an integer, got {got:?}"))
    }));
    // the smallest year, and none where there are no rows
    v.push(test("test_scalar_to_memory[pyarrow-nolimit]", move |b, target| {
        let awards = &target.fx.awards_players;
        let min = |t: &Table| t.aggregate([col("yearID").min().name("first")]);
        let got = scalar(&b.execute(&min(awards)?)?)?;
        check(matches!(got, Value::Int(_)), || format!("want an integer, got {got:?}"))?;
        let got = scalar(&b.execute(&min(&deadbeef(awards)?)?)?)?;
        check(got == Value::Null, || format!("want NULL, got {got:?}"))
    }));
    v.push(test("test_table_to_pyarrow_table_schema", |b, target| {
        let batches = b.execute(&target.fx.awards_players)?;
        let schema = batches[0].schema();
        let got: Vec<(&str, &Arrow)> = schema.fields().iter().map(|f| (f.name().as_str(), f.data_type())).collect();
        let (s, i) = (&Arrow::Utf8, &Arrow::Int64);
        let want = [("playerID", s), ("awardID", s), ("yearID", i), ("lgID", s), ("tie", s), ("notes", s)];
        check(got == want, || format!("want {want:?}, got {got:?}"))
    }));
    v.push(test("test_column_to_pyarrow_table_schema", |b, target| {
        let got = types(&b.execute(&target.fx.awards_players.select(["awardID"])?)?);
        check(got == [Arrow::Utf8], || format!("want a string column, got {got:?}"))
    }));
    // batting's columns come back with the types it was read with (SQLite
    // stores what it is given)
    v.push(test("test_to_pyarrow_batches_borked_types", |b, target| {
        let t = target.fx.batting.limit(42, 0);
        let batches = b.execute(&t)?;
        let want: Vec<Arrow> = t.schema().fields.iter().map(|f| f.dtype.to_arrow()).collect();
        check(total(&batches) == 42 && types(&batches) == want, || {
            format!("want 42 rows of {want:?}, got {} of {:?}", total(&batches), types(&batches))
        })
    }));
    for name in ["test_to_pyarrow_memtable", "test_to_pyarrow_batches_memtable"] {
        v.push(test(name, |b, _| {
            let t = Table::from_rows(&["x"], &[vec![1.into()], vec![2.into()], vec![3.into()]])?;
            let batches = b.execute(&t)?;
            check(total(&batches) == 3 && types(&batches) == [Arrow::Int64], || {
                format!("want three int64s, got {} rows of {:?}", total(&batches), types(&batches))
            })
        }));
    }
    // a memtable of a column and no rows
    v.push(test("test_empty_memtable", |b, _| {
        let schema = Schema::of(&[("a", DataType::Float64)]);
        let batches = b.execute(&Table::in_memory(schema.clone(), vec![rows_to_batch(&schema, &[])?])?)?;
        // no rows may be no batch at all; a batch there is has the column
        let named =
            batches.iter().all(|batch| batch.schema().fields().len() == 1 && batch.schema().field(0).name() == "a");
        check(total(&batches) == 0 && named, || format!("want no rows of a, got {} rows", total(&batches)))
    }));
    // A decimal comes back as an Arrow decimal: of 128 bits up to 38
    // digits, of 256 past that, where the engine holds that many.
    v.push(test("test_to_pyarrow_decimal[decimal128]", |b, target| {
        let dec = col("double_col").cast(DataType::Decimal { precision: 38, scale: 9 }).name("dec");
        let batches = b.execute(&target.fx.alltypes.limit(1, 0).select([dec])?)?;
        check(total(&batches) == 1 && types(&batches) == [Arrow::Decimal128(38, 9)], || {
            format!("want one decimal(38, 9), got {} rows of {:?}", total(&batches), types(&batches))
        })
    }));
    v.push(
        test("test_to_pyarrow_decimal[decimal256]", |b, target| {
            let dec = col("double_col").cast(DataType::Decimal { precision: 76, scale: 38 }).name("dec");
            let batches = b.execute(&target.fx.alltypes.limit(1, 0).select([dec])?)?;
            check(total(&batches) == 1 && types(&batches) == [Arrow::Decimal256(76, 38)], || {
                format!("want one decimal(76, 38), got {} rows of {:?}", total(&batches), types(&batches))
            })
        })
        .notimpl(&["duckdb", "mysql", "trino", "spark", "impala", "polars"]),
    );
    v.push(test("test_arrow_timestamp_with_time_zone", |b, target| {
        let t = &target.fx.alltypes;
        let zoned = col("timestamp_col").cast(DataType::Timestamp { tz: Some("UTC".into()), scale: 6 });
        let batches = b.execute(&t.select([zoned.name("tz"), col("timestamp_col").name("no_tz")])?.limit(1, 0))?;
        let want = [
            Arrow::Timestamp(TimeUnit::Microsecond, Some("UTC".into())),
            Arrow::Timestamp(TimeUnit::Microsecond, None),
        ];
        check(types(&batches) == want, || format!("want {want:?}, got {:?}", types(&batches)))
    }));
    // A column that is NULL throughout and has no other type. As in Ibis,
    // most engines have no such column to create. (Spark has, `VOID`, but
    // its loader casts the values it inserts, and nothing casts to `VOID`.)
    let no_null_type: &[&str] = &["clickhouse", "impala", "mysql", "postgres", "spark", "trino"];
    for (name, column) in [("test_all_null_table", false), ("test_all_null_column", true)] {
        let run = move |b: &dyn Backend, _: &Target| {
            let t = Table::from_rows(&["a"], &[vec![Value::Null]])?;
            let t = if column { t.select(["a"])? } else { t };
            let batches = b.execute(&t)?;
            check(types(&batches) == [Arrow::Null], || format!("want a null column, got {:?}", types(&batches)))
        };
        v.push(test(name, run).notimpl(no_null_type));
    }
    // `con.to_pyarrow(ibis.literal(None))`: a value needs a table to be
    // selected from in ibis-rs, and one row of one is taken
    v.push(test("test_all_null_scalar", |b, target| {
        let t = target.fx.alltypes.select([null(DataType::Null).name("x")])?.limit(1, 0);
        let batches = b.execute(&t)?;
        check(total(&batches) == 1 && types(&batches) == [Arrow::Null], || {
            format!("want one null, got {} rows of {:?}", total(&batches), types(&batches))
        })
    }));

    v
}
