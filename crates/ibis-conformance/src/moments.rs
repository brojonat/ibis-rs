// SPDX-License-Identifier: Apache-2.0
// Adapted from Ibis (https://github.com/ibis-project/ibis), Copyright 2015 Ibis developers.
// Modified for ibis-rs; see NOTICE at the repository root.

//! The tests of ibis/backends/tests/test_temporal.py that Python Ibis on
//! DuckDB cannot make a golden result for (it has no microsecond or
//! nanosecond `as_timestamp`, and its `epoch_seconds` overflows the type
//! Ibis declares, and it cannot hand an interval back at all). What they
//! expect is plain arithmetic, done here. So are the tests that also ask an
//! engine what it calls a type. The other temporal tests are cases with a
//! golden (`cases/temporal.rs`).

use arrow_schema::{DataType as ArrowType, TimeUnit};
use ibis_core::convert::{batch_to_rows, parse_date, parse_time, parse_timestamp};
use ibis_core::prelude::*;
use ibis_core::{Error, Result, Value};

use crate::Target;
use crate::client::{ClientCase, case, check, rows};

fn test(id: &str, run: impl Fn(&dyn Backend, &Target) -> Result<()> + Send + Sync + 'static) -> ClientCase {
    let mut c = case(id, run);
    c.module = "test_temporal";
    c
}

/// The rows of a query whose last column is an interval, after checking
/// that the column is the Arrow duration in seconds an interval of `unit`
/// (`s`, or a longer unit of fixed length) is handed back as.
fn lengths(b: &dyn Backend, t: &Table, unit: &str) -> Result<Vec<Vec<Value>>> {
    let dtype = t.schema().fields.last().map(|f| f.dtype.to_string()).unwrap_or_default();
    check(dtype == format!("interval('{unit}')"), || format!("the type is {dtype}"))?;
    let mut rows = vec![];
    for batch in b.execute(t)? {
        let column = batch.column(batch.num_columns() - 1).data_type().clone();
        check(column == ArrowType::Duration(TimeUnit::Second), || format!("the column is {column:?}"))?;
        rows.extend(batch_to_rows(&batch)?);
    }
    Ok(rows)
}

/// What the engine calls the type of `expr`; `None` where it has no name
/// to give.
fn type_name(b: &dyn Backend, target: &Target, expr: Expr) -> Result<Option<String>> {
    match rows(b, &target.fx.alltypes.select([expr.typeof_().name("tmp")])?.limit(1, 0)) {
        Err(Error::Unsupported { .. }) => Ok(None),
        Err(e) => Err(e),
        Ok(got) => match got.first().and_then(|row| row.first()) {
            Some(Value::String(name)) => Ok(Some(name.clone())),
            other => Err(Error::Other(format!("check failed: want the name of a type, got {other:?}"))),
        },
    }
}

pub(crate) fn cases() -> Vec<ClientCase> {
    use IntervalUnit::*;
    let mut v = vec![];

    // A moment as a count of each unit since 1970, and back: the moment
    // with the unit's precision, to the microsecond a timestamp keeps.
    let units = [
        ("s", Second, 1_000_000, 1),
        ("ms", Millisecond, 1_000, 1),
        ("us", Microsecond, 1, 1),
        ("ns", Nanosecond, 1, 1_000),
    ];
    for (id, unit, micros_per_unit, units_per_micro) in units {
        let run = move |b: &dyn Backend, target: &Target| {
            let moment = parse_timestamp("2018-04-13 09:54:11.872832").expect("a timestamp");
            let count = moment / micros_per_unit * units_per_micro;
            let expr = lit(count).as_timestamp(unit);
            let got = rows(b, &target.fx.alltypes.select([expr.name("tmp")])?.limit(1, 0))?;
            let want = Value::Timestamp(moment / micros_per_unit * micros_per_unit);
            check(got == [[want.clone()]], || format!("want {want:?}, got {got:?}"))
        };
        v.push(test(&format!("test_integer_to_timestamp[{id}]"), run));
    }

    // The time between two moments. Between timestamps it is whole
    // seconds, rounded down as NumPy does for the pandas column Ibis's
    // test compares with; between dates it is days.
    v.push(test("test_temporal_binop[timestamp-subtract-timestamp]", |b, target| {
        let ts = || col("timestamp_col");
        let then = parse_timestamp("2018-01-01 18:18:18").expect("a timestamp");
        let t = target.fx.alltypes.select([ts(), (ts() - timestamp("2018-01-01 18:18:18")).name("tmp")])?;
        let got = lengths(b, &t, "s")?;
        let wrong = got.iter().find(|row| match (&row[0], &row[1]) {
            (Value::Timestamp(micros), Value::Int(seconds)) => (micros - then).div_euclid(1_000_000) != *seconds,
            _ => true,
        });
        check(wrong.is_none() && !got.is_empty(), || format!("{} rows, one of them {wrong:?}", got.len()))
    }));
    v.push(test("test_temporal_binop[date-subtract-date]", |b, target| {
        let ts = || col("timestamp_col");
        let then = i64::from(parse_date("2017-12-31").expect("a date"));
        let t = target.fx.alltypes.select([ts(), (ts().date() - date("2017-12-31")).name("tmp")])?;
        let got = lengths(b, &t, "D")?;
        let wrong = got.iter().find(|row| match (&row[0], &row[1]) {
            (Value::Timestamp(micros), Value::Int(seconds)) => {
                (micros.div_euclid(86_400_000_000) - then) * 86_400 != *seconds
            }
            _ => true,
        });
        check(wrong.is_none() && !got.is_empty(), || format!("{} rows, one of them {wrong:?}", got.len()))
    }));

    // An interval by itself is the count of its unit, so that is what an
    // engine calls its type: an integer, where Ibis's test names the
    // interval type of the four engines it knows one for. SQLite has
    // none, and counts there too.
    v.push(
        test("test_interval_literal", |b, target| {
            let t = target.fx.alltypes.select([interval(1, Second).name("tmp")])?.limit(1, 0);
            let got = lengths(b, &t, "s")?;
            check(got == [[Value::Int(1)]], || format!("want one second, got {got:?}"))?;
            let want = match b.name() {
                "clickhouse" => "IntervalSecond",
                "sqlite" => "integer",
                "trino" => "interval day to second",
                "duckdb" => "INTERVAL",
                "postgres" => "interval",
                _ => return Ok(()),
            };
            let name = type_name(b, target, interval(1, Second))?;
            check(name.as_deref() == Some(want), || format!("want the type {want:?}, got {name:?}"))
        })
        .notimpl(&["clickhouse", "trino", "duckdb", "postgres"]),
    );

    // A time of day from its fields, and what the engine calls its type
    // (Ibis's `TIME_BACKEND_TYPES`, for the engines that are in it).
    v.push(
        test("test_time_literal", |b, target| {
            let expr = || time_from_hms(16, 20, 0);
            let got = rows(b, &target.fx.alltypes.select([expr().name("tmp")])?.limit(1, 0))?;
            let want = Value::Time(parse_time("16:20:00").expect("a time"));
            check(got == [[want.clone()]], || format!("want {want:?}, got {got:?}"))?;
            let want = match b.name() {
                "sqlite" => "text",
                "trino" => "time(3)",
                "duckdb" => "TIME",
                "postgres" => "time without time zone",
                _ => return Ok(()),
            };
            let name = type_name(b, target, expr())?;
            check(name.as_deref() == Some(want), || format!("want the type {want:?}, got {name:?}"))
        })
        .notimpl(&["clickhouse", "spark", "impala"]),
    );

    // A timestamp to the nanosecond keeps its nanoseconds. The result is
    // read as the Arrow column it is: a `Value` holds microseconds, which
    // is why this fails on ClickHouse and Polars (where Ibis passes) as it
    // does on the engines whose timestamps or drivers end at the microsecond.
    v.push(
        test("test_timestamp_precision_output[ns]", |b, _| {
            use arrow_array::cast::AsArray;
            use arrow_array::types::TimestampNanosecondType;
            let moment = lit("2023-01-07 13:20:05.561000231").cast(DataType::Timestamp { tz: None, scale: 9 });
            let batches = b.execute(&Table::of([moment.name("tmp")])?)?;
            let Some(column) = batches.first().map(|batch| batch.column(0)) else {
                return Err(Error::Other("check failed: no batch".into()));
            };
            let unit = column.data_type().clone();
            check(unit == ArrowType::Timestamp(TimeUnit::Nanosecond, None), || format!("the column is {unit:?}"))?;
            let got = column.as_primitive::<TimestampNanosecondType>().value(0);
            let want = 1_673_097_605_561_000_231_i64;
            check(got == want, || format!("want {want} nanoseconds since 1970, got {got}"))
        })
        .notimpl(&["clickhouse", "impala", "mysql", "polars", "postgres", "spark", "sqlite", "trino"]),
    );

    v.push(test("test_timestamp_extract_epoch_seconds", |b, target| {
        let ts = || col("timestamp_col");
        let got = rows(b, &target.fx.alltypes.select([ts(), ts().epoch_seconds().name("tmp")])?)?;
        let wrong = got.iter().find(|row| match (&row[0], &row[1]) {
            (Value::Timestamp(micros), Value::Int(seconds)) => micros.div_euclid(1_000_000) != *seconds,
            _ => true,
        });
        check(wrong.is_none() && !got.is_empty(), || format!("{} rows, one of them {wrong:?}", got.len()))
    }));

    // The clock is the engine's: what can be checked is that it is within
    // ten minutes of this machine's (so UTC's, not a zone's wall clock),
    // and one moment for the whole query.
    let near = |got: &[Vec<Value>]| {
        let since_1970 = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
        let here = since_1970.map_or(0, |d| d.as_micros() as i64);
        let day = 86_400_000_000;
        match got {
            [row, ..] => match row[..] {
                [Value::Timestamp(there)] => (there - here).abs() < 600_000_000,
                [Value::Date(there)] => (i64::from(there) - here.div_euclid(day)).abs() <= 1,
                _ => false,
            },
            _ => false,
        }
    };
    v.push(test("test_now", move |b, target| {
        let t = target.fx.alltypes.select([now().name("tmp")])?;
        let dtype = t.schema().fields[0].dtype.to_string();
        check(dtype == "timestamp('UTC')", || format!("the type is {dtype}"))?;
        let got = rows(b, &t.limit(1, 0))?;
        check(got.len() == 1 && near(&got), || format!("want a moment near now, got {got:?}"))
    }));
    v.push(test("test_now_from_projection", move |b, target| {
        let got = rows(b, &target.fx.alltypes.select([now().name("now")])?.limit(2, 0))?;
        check(got.len() == 2 && got[0] == got[1] && near(&got), || format!("want one moment twice, got {got:?}"))
    }));
    v.push(test("test_today", move |b, target| {
        let got = rows(b, &target.fx.alltypes.select([today().name("tmp")])?.limit(1, 0))?;
        check(got.len() == 1 && near(&got), || format!("want today's date, got {got:?}"))
    }));
    v.push(test("test_today_from_projection", move |b, target| {
        let t = target.fx.alltypes.select([today().name("today")])?.limit(2, 0);
        let got = rows(b, &t)?;
        check(got.len() == 2 && got[0] == got[1] && near(&got), || format!("want one date twice, got {got:?}"))?;
        let years = rows(b, &t.select([col("today").year().name("year")])?)?;
        check(years.len() == 2 && years[0] == years[1], || format!("want one year twice, got {years:?}"))
    }));

    v
}
