// SPDX-License-Identifier: Apache-2.0
// Adapted from Ibis (https://github.com/ibis-project/ibis), Copyright 2015 Ibis developers.
// Modified for ibis-rs; see NOTICE at the repository root.

//! ibis/backends/tests/test_asof_join.py: each row joined with the nearest
//! row of another table. The tables are Ibis's, as tables in memory; the
//! expected rows are what its tests get from `pandas.merge_asof`, written
//! out. Ibis gives the direction as a comparison (`left.time >=
//! right.time`), ibis-rs as `AsOf::Backward` or `AsOf::Forward`.

use ibis_core::convert::parse_timestamp;
use ibis_core::prelude::*;
use ibis_core::{IntervalUnit, Result, Value};

use crate::Target;
use crate::client::{ClientCase, case, check, rows};

const SECOND: i64 = 1_000_000;
const DAY: i64 = 86_400 * SECOND;

fn test(id: &str, run: impl Fn(&dyn Backend, &Target) -> Result<()> + Send + Sync + 'static) -> ClientCase {
    let mut c = case(id, run);
    c.module = "test_asof_join";
    c
}

/// Four seconds of values, and two of them with another value.
fn times() -> Result<(Table, Table)> {
    let at = |second: i64| Value::Timestamp(second * SECOND);
    let left: Vec<Vec<Value>> =
        [(1, 1.1), (2, 2.2), (3, 3.3), (4, 4.4)].iter().map(|(s, x)| vec![at(*s), (*x).into(), "a".into()]).collect();
    let right: Vec<Vec<Value>> =
        [(2, 1.2), (4, 2.0)].iter().map(|(s, x)| vec![at(*s), (*x).into(), "a".into()]).collect();
    Ok((
        Table::from_rows(&["time", "value", "group"], &left)?,
        Table::from_rows(&["time", "other_value", "group"], &right)?,
    ))
}

/// The day `n` days after the first of the keyed tables.
fn day(n: i64) -> Value {
    Value::Timestamp(parse_timestamp("2017-01-02 01:02:03.234").unwrap_or_default() + n * DAY)
}

/// Six days of values for three keys, and one day each with another value.
fn keyed() -> Result<(Table, Table)> {
    let left: Vec<Vec<Value>> = [(0, 1, 1.2), (1, 2, 1.4), (2, 3, 2.0), (3, 1, 4.0), (4, 2, 8.0), (5, 3, 16.0)]
        .iter()
        .map(|(n, key, x)| vec![day(*n), Value::Int(*key), (*x).into()])
        .collect();
    let right: Vec<Vec<Value>> = [(0, 1, 1.1), (3, 2, 1.2), (6, 3, 2.2)]
        .iter()
        .map(|(n, key, x)| vec![day(*n), Value::Int(*key), (*x).into()])
        .collect();
    Ok((
        Table::from_rows(&["time", "key", "value"], &left)?,
        Table::from_rows(&["time", "key", "other_value"], &right)?,
    ))
}

/// The other value each row of the left table got, in the order of `by`.
fn others(b: &dyn Backend, joined: &Table, by: &[&str]) -> Result<Vec<Value>> {
    let t = joined.order_by(by.iter().copied())?.select(["other_value"])?;
    Ok(rows(b, &t)?.into_iter().map(|row| row[0].clone()).collect())
}

fn check_others(got: Vec<Value>, want: &[Option<f64>]) -> Result<()> {
    let want: Vec<Value> = want.iter().map(|x| x.map_or(Value::Null, Value::Float)).collect();
    check(got == want, || format!("want {want:?}, got {got:?}"))
}

pub(crate) fn cases() -> Vec<ClientCase> {
    let mut v = vec![];
    for (id, direction) in [("backward-ge", AsOf::Backward), ("forward-le", AsOf::Forward)] {
        let back = direction == AsOf::Backward;
        // the latest row at or before each second, or the earliest at or after it
        let plain: &[Option<f64>] =
            if back { &[None, Some(1.2), Some(1.2), Some(2.0)] } else { &[Some(1.2), Some(1.2), Some(2.0), Some(2.0)] };
        v.push(test(&format!("test_asof_join[{id}]"), move |b, _| {
            let (left, right) = times()?;
            let joined = left.asof_join(&right, ("time", "time"), direction, &[], None)?;
            check_others(others(b, &joined, &["time"])?, plain)?;
            // the time of the row that matched is its own, not the left row's
            let moved = rows(b, &joined.filter([col("time").ne(col("time_right"))])?)?;
            check(!moved.is_empty(), || "every row matched a row of its own time".into())
        }));
        // a key every row shares changes nothing
        v.push(test(&format!("test_noop_keyed_asof_join[{id}]"), move |b, _| {
            let (left, right) = times()?;
            let joined = left.asof_join(&right, ("time", "time"), direction, &["group"], None)?;
            check_others(others(b, &joined, &["time"])?, plain)
        }));
        // by key, then by day: keys 1, 2 and 3 have two rows each
        let by_key: &[Option<f64>] = if back {
            &[Some(1.1), Some(1.1), None, Some(1.2), None, None]
        } else {
            &[Some(1.1), None, Some(1.2), None, Some(2.2), Some(2.2)]
        };
        v.push(test(&format!("test_keyed_asof_join[{id}]"), move |b, _| {
            let (left, right) = keyed()?;
            let joined = left.asof_join(&right, ("time", "time"), direction, &["key"], None)?;
            check_others(others(b, &joined, &["key", "time"])?, by_key)
        }));
        // a match more than two days off is no match
        let near: &[Option<f64>] = if back {
            &[Some(1.1), None, None, Some(1.2), None, None]
        } else {
            &[Some(1.1), None, Some(1.2), None, None, Some(2.2)]
        };
        v.push(test(&format!("test_keyed_asof_join_with_tolerance[{id}]"), move |b, _| {
            let (left, right) = keyed()?;
            let two_days = Some(interval(2, IntervalUnit::Day));
            let joined = left.asof_join(&right, ("time", "time"), direction, &["key"], two_days)?;
            check_others(others(b, &joined, &["key", "time"])?, near)?;
            // the left table's own times are untouched
            let t = joined.order_by(["key", "time"])?.select(["time"])?;
            let got: Vec<Value> = rows(b, &t)?.into_iter().map(|row| row[0].clone()).collect();
            let want = [day(0), day(3), day(1), day(4), day(2), day(5)];
            check(got == want, || format!("want the times {want:?}, got {got:?}"))
        }));
    }
    // ibis-polars has no left join on an inequality, which the as-of join
    // is built from (Ibis uses Polars's own `join_asof` there)
    v.into_iter().map(|c| c.notimpl(&["polars"])).collect()
}
