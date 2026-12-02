// SPDX-License-Identifier: Apache-2.0
// Adapted from Ibis (https://github.com/ibis-project/ibis), Copyright 2015 Ibis developers.
// Modified for ibis-rs; see NOTICE at the repository root.

//! ibis/backends/tests/test_io.py: files read as tables.
//!
//! Ibis's tests read `diamonds.csv` from its testing data; only the
//! Parquet files of that are downloaded here, so the CSV files are written
//! from them with `ibis_core::write::csv`. Each test's files are in a
//! directory of its own, and paths are absolute where Ibis changes the
//! working directory.

use std::path::{Path, PathBuf};

use arrow_array::RecordBatch;
use ibis_core::convert::{batch_to_rows, format_timestamp};
use ibis_core::prelude::*;
use ibis_core::{Error, Result, Value, write};

use crate::client::{ClientCase, case, check};
use crate::export::{all_rows, io, with_dir};
use crate::{Paths, Target, read_parquet};

fn test(id: &str, run: impl Fn(&dyn Backend, &Target) -> Result<()> + Send + Sync + 'static) -> ClientCase {
    let mut c = case(id, run);
    c.module = "test_io";
    c
}

/// One of the Parquet files of Ibis's testing data.
fn testing_parquet(table: &str) -> PathBuf {
    Paths::from_repo_root(&Paths::default_root()).testing_data.join(format!("parquet/{table}.parquet"))
}

fn text(path: &Path) -> Result<&str> {
    path.to_str().ok_or_else(|| Error::Other(format!("{} is not UTF-8", path.display())))
}

fn schema_of(batches: &[RecordBatch]) -> Result<Schema> {
    Schema::from_arrow(&batches[0].schema())
}

/// `diamonds.csv`, written to `path` from the Parquet file; its rows are counted.
fn diamonds_csv(path: &Path) -> Result<usize> {
    let batches = read_parquet(&testing_parquet("diamonds"))?;
    write::csv(path, &schema_of(&batches)?, &batches, Default::default())?;
    Ok(batches.iter().map(RecordBatch::num_rows).sum())
}

/// Ibis's `ft_data`: the first five rows of `functional_alltypes.parquet`.
fn ft_data() -> Result<Vec<RecordBatch>> {
    let batches = read_parquet(&testing_parquet("functional_alltypes"))?;
    Ok(vec![batches[0].slice(0, 5)])
}

fn count(b: &dyn Backend, t: &Table) -> Result<i64> {
    let batches = b.execute(&t.aggregate([ibis_core::prelude::count().name("n")])?)?;
    match all_rows(&batches)?.as_slice() {
        [row] => match row[0] {
            Value::Int(n) => Ok(n),
            ref other => Err(Error::Other(format!("a count of {other:?}"))),
        },
        other => Err(Error::Other(format!("a count of {} rows", other.len()))),
    }
}

/// Drop what a read with a table name left behind: a view where the
/// engine reads the files itself, a table elsewhere.
fn forget(b: &dyn Backend, name: &str) {
    let _ = b.drop_view(name, true);
    let _ = b.drop_table(name, true);
}

/// A read under a name is a table of that name in the backend.
fn check_named(b: &dyn Backend, name: &str) -> Result<()> {
    let listed = b.list_tables()?;
    check(listed.iter().any(|t| t == name), || format!("{name} is not among the tables: {listed:?}"))
}

pub(crate) fn cases() -> Vec<ClientCase> {
    let mut v = vec![];

    for (id, name) in [("default", None), ("file_name", Some("fancy_stones"))] {
        v.push(test(&format!("test_read_csv[{id}]"), move |b, _| {
            with_dir(|dir| {
                let file = dir.join("diamonds.csv");
                let rows = diamonds_csv(&file)?;
                let checked = b.read_csv(&[text(&file)?], name).and_then(|t| {
                    if let Some(name) = name {
                        check_named(b, name)?;
                    }
                    let (f, s) = (DataType::Float64, DataType::String);
                    let want = [
                        ("carat", f.clone()),
                        ("cut", s.clone()),
                        ("color", s.clone()),
                        ("clarity", s),
                        ("depth", f.clone()),
                        ("table", f.clone()),
                        ("price", DataType::Int64),
                        ("x", f.clone()),
                        ("y", f.clone()),
                        ("z", f),
                    ];
                    let got: Vec<(&str, DataType)> =
                        t.schema().fields.iter().map(|f| (f.name.as_str(), f.dtype.clone())).collect();
                    check(got == want, || format!("want the columns {want:?}, got {got:?}"))?;
                    let n = count(b, &t)?;
                    check(n == rows as i64, || format!("want {rows} rows, got {n}"))
                });
                name.inspect(|name| forget(b, name));
                checked
            })
        }));
    }
    // DuckDB reads a compressed file itself. The readers the other
    // backends share (arrow-csv) do not: that would take a compression
    // library ibis-core does not depend on.
    let no_gzip = &["clickhouse", "impala", "mysql", "polars", "postgres", "spark", "sqlite", "trino"];
    let gz = test("test_read_csv_gz", |b, _| {
        with_dir(|dir| {
            let file = dir.join("diamonds.csv");
            diamonds_csv(&file)?;
            let zipped = std::process::Command::new("gzip").arg(&file).status().map_err(io)?;
            check(zipped.success(), || format!("gzip {}: {zipped}", file.display()))?;
            let n = count(b, &b.read_csv(&[text(&dir.join("diamonds.csv.gz"))?], None)?)?;
            check(n > 0, || "no rows in diamonds.csv.gz".into())
        })
    });
    v.push(gz.notimpl(no_gzip));
    v.push(test("test_read_csv_with_dotted_name", |b, _| {
        with_dir(|dir| {
            let sub = dir.join("foo.bar.baz");
            std::fs::create_dir(&sub).map_err(io)?;
            let rows = diamonds_csv(&sub.join("diamonds.csv"))?;
            let n = count(b, &b.read_csv(&[text(&sub.join("diamonds.csv"))?], None)?)?;
            check(n == rows as i64, || format!("want {rows} rows, got {n}"))
        })
    }));
    // the type of a column is the one all of its values have, the last row's included
    v.push(test("test_read_csv_schema", |b, _| {
        with_dir(|dir| {
            let file = dir.join("foo.csv");
            std::fs::write(&file, "cola,colb,colc\n0,1,2\n1,5,6\n2,3.0,bar\n").map_err(io)?;
            let read = b.read_csv(&[text(&file)?], Some("same"));
            forget(b, "same");
            let schema = read?.schema().clone();
            let names: Vec<&str> = schema.names().collect();
            let types: Vec<&DataType> = schema.fields.iter().map(|f| &f.dtype).collect();
            let typed = types[0].is_integer() && types[1].is_numeric() && *types[2] == DataType::String;
            check(names == ["cola", "colb", "colc"] && typed, || {
                format!("want an integer, a number and a string, got {names:?} of {types:?}")
            })
        })
    }));
    v.push(test("test_read_csv_glob", |b, _| {
        with_dir(|dir| {
            let data = ft_data()?;
            for i in 0..2 {
                write::csv(&dir.join(format!("data{i}.csv")), &schema_of(&data)?, &data, Default::default())?;
            }
            let n = count(b, &b.read_csv(&[text(&dir.join("*.csv"))?], None)?)?;
            check(n == 10, || format!("want 10 rows, got {n}"))
        })
    }));
    for (id, name) in [("None", None), ("funk_all", Some("funk_all"))] {
        v.push(test(&format!("test_read_parquet[functional_alltypes.parquet-{id}]"), move |b, _| {
            let file = testing_parquet("functional_alltypes");
            let checked = b.read_parquet(&[text(&file)?], name).and_then(|t| {
                if let Some(name) = name {
                    check_named(b, name)?;
                }
                let n = count(b, &t)?;
                check(n == 7300, || format!("want 7300 rows, got {n}"))
            });
            name.inspect(|name| forget(b, name));
            checked
        }));
    }
    // A list of paths, one of them with a scheme. (Ibis also looks for a
    // table named `ibis_read_parquet_*`, which is how it reads files and
    // not how every backend here does.)
    v.push(test("test_read_parquet_iterator", |b, _| {
        let file = testing_parquet("functional_alltypes");
        let file = text(&file)?;
        let n = count(b, &b.read_parquet(&[&format!("parquet://{file}"), file], None)?)?;
        check(n == 14600, || format!("want 14600 rows, got {n}"))
    }));
    v.push(test("test_read_parquet_glob", |b, _| {
        with_dir(|dir| {
            let data = ft_data()?;
            for i in 0..2 {
                write::parquet(&dir.join(format!("data{i}.parquet")), &schema_of(&data)?, &data, Default::default())?;
            }
            let n = count(b, &b.read_parquet(&[text(&dir.join("*.parquet"))?], None)?)?;
            check(n == 10, || format!("want 10 rows, got {n}"))
        })
    }));
    // one JSON object per line, timestamps as text (pandas `to_json(orient="records", lines=True)`)
    v.push(test("test_read_json_glob", |b, _| {
        with_dir(|dir| {
            let data = ft_data()?;
            let names: Vec<String> = schema_of(&data)?.names().map(str::to_string).collect();
            let json = |value: &Value| match value {
                Value::Null => Ok(serde_json::Value::Null),
                Value::Bool(x) => Ok((*x).into()),
                Value::Int(x) => Ok((*x).into()),
                Value::Float(x) => Ok((*x).into()),
                Value::String(x) => Ok(x.as_str().into()),
                Value::Timestamp(x) => Ok(format_timestamp(*x).replace(' ', "T").into()),
                other => Err(Error::Other(format!("no JSON for {other:?}"))),
            };
            let mut lines = String::new();
            for row in batch_to_rows(&data[0])? {
                let object: serde_json::Map<String, serde_json::Value> = names
                    .iter()
                    .zip(&row)
                    .map(|(name, value)| Ok((name.clone(), json(value)?)))
                    .collect::<Result<_>>()?;
                lines.push_str(&serde_json::Value::Object(object).to_string());
                lines.push('\n');
            }
            for i in 0..2 {
                std::fs::write(dir.join(format!("data{i}.json")), &lines).map_err(io)?;
            }
            let n = count(b, &b.read_json(&[text(&dir.join("*.json"))?], None)?)?;
            check(n == 10, || format!("want 10 rows, got {n}"))
        })
    }));
    // a path that names no file is an error
    v.push(test("test_read_garbage", |b, _| {
        let csv = b.read_csv(&["garbage_notafile"], None).and_then(|t| b.execute(&t));
        let parquet = b.read_parquet(&["garbage_notafile"], None).and_then(|t| b.execute(&t));
        check(csv.is_err() && parquet.is_err(), || "a file that is not there was read".into())
    }));

    v
}
