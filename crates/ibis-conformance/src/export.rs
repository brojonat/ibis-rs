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

use arrow_array::RecordBatch;
use arrow_schema::{DataType as Arrow, TimeUnit};
use ibis_core::convert::{batch_to_rows, rows_to_batch};
use ibis_core::prelude::*;
use ibis_core::{Result, Value};

use crate::Target;
use crate::client::{ClientCase, case, check};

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

pub(crate) fn cases() -> Vec<ClientCase> {
    let mut v = vec![];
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
    // A decimal comes back as an Arrow decimal. (`[decimal256]`, 76 digits,
    // is not ported: ibis-rs has Arrow's 128-bit decimal only.)
    v.push(test("test_to_pyarrow_decimal[decimal128]", |b, target| {
        let dec = col("double_col").cast(DataType::Decimal { precision: 38, scale: 9 }).name("dec");
        let batches = b.execute(&target.fx.alltypes.limit(1, 0).select([dec])?)?;
        check(total(&batches) == 1 && types(&batches) == [Arrow::Decimal128(38, 9)], || {
            format!("want one decimal(38, 9), got {} rows of {:?}", total(&batches), types(&batches))
        })
    }));
    v.push(test("test_arrow_timestamp_with_time_zone", |b, target| {
        let t = &target.fx.alltypes;
        let zoned = col("timestamp_col").cast(DataType::Timestamp { tz: Some("UTC".into()) });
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
