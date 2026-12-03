// SPDX-License-Identifier: Apache-2.0
// Adapted from Ibis (https://github.com/ibis-project/ibis), Copyright 2015 Ibis developers.
// Modified for ibis-rs; see NOTICE at the repository root.

//! The tests of ibis/backends/tests/test_window.py whose answer depends on
//! the order an engine reads its rows in, so there is no golden result to
//! compare with. The other window tests are cases with a golden
//! (`cases/window.rs`).

use std::collections::BTreeMap;

use ibis_core::prelude::*;
use ibis_core::{Result, Value};

use crate::Target;
use crate::client::{ClientCase, case, check, rows};

fn test(id: &str, run: impl Fn(&dyn Backend, &Target) -> Result<()> + Send + Sync + 'static) -> ClientCase {
    let mut c = case(id, run);
    c.module = "test_window";
    c
}

/// How many times each value occurs, NULL included.
fn tally(values: impl Iterator<Item = Value>) -> BTreeMap<String, usize> {
    let mut counts = BTreeMap::new();
    for v in values {
        *counts.entry(format!("{v:?}")).or_insert(0) += 1;
    }
    counts
}

pub(crate) fn cases() -> Vec<ClientCase> {
    let mut v = vec![];

    // `lag` and `lead` over a window with no order. Ibis compares with
    // pandas in the order of the file, and marks the engines that read
    // their rows in another: "this isn't actually broken: the backend
    // result is equal up to ordering". Up to ordering is what is checked
    // here: every value of the column but one comes back, and one NULL.
    for (id, lead) in [("unordered-lag", false), ("unordered-lead", true)] {
        v.push(test(&format!("test_ungrouped_unbounded_window[{id}]"), move |b, target| {
            let shifted = if lead { col("float_col").lead(None) } else { col("float_col").lag(None) };
            let t = target.fx.alltypes.select([col("float_col"), shifted.over(WindowSpec::new()).name("val")])?;
            let got = rows(b, &t)?;
            let (mut had, shifted) = (tally(got.iter().map(|r| r[0].clone())), tally(got.iter().map(|r| r[1].clone())));
            let nulls = shifted.get("Null").copied().unwrap_or(0);
            check(nulls == 1, || format!("want one NULL (the row with no neighbour), got {nulls}"))?;
            // the value that fell off the end is any one of the column's
            let dropped: Vec<&String> = had
                .iter()
                .filter(|(value, n)| shifted.get(*value).copied().unwrap_or(0) + 1 == **n)
                .map(|(value, _)| value)
                .collect();
            let Some(dropped) = dropped.first().map(|value| value.to_string()) else {
                return check(false, || format!("want the column less one value; had {had:?}, got {shifted:?}"));
            };
            *had.get_mut(&dropped).expect("one of the keys") -= 1;
            had.insert("Null".into(), 1);
            had.retain(|_, n| *n > 0);
            check(had == shifted, || {
                format!("want the column less one value and a NULL; want {had:?}, got {shifted:?}")
            })
        }));
    }
    // Seven buckets of 7,300 rows in no order: six of 1,043 and one of 1,042.
    v.push(test("test_ungrouped_unbounded_window[unordered-ntile]", |b, target| {
        let t = target.fx.alltypes.select([col("float_col").ntile(7).over(WindowSpec::new()).name("val")])?;
        let got = tally(rows(b, &t)?.into_iter().map(|r| r[0].clone()));
        let want: BTreeMap<String, usize> =
            (0..7).map(|bucket| (format!("{:?}", Value::Int(bucket)), if bucket < 6 { 1043 } else { 1042 })).collect();
        check(got == want, || format!("want {want:?}, got {got:?}"))
    }));
    // A window ordered by a constant: as in the Ibis test, it runs.
    v.push(test("test_simple_ungrouped_window_with_scalar_order_by", |b, target| {
        let t = target.fx.alltypes.filter([col("double_col").lt(50)])?.order_by(["id"])?;
        let w = WindowSpec::new().order_by([null(DataType::Null).asc()]).rows(Some(0), None);
        let got = rows(b, &t.select([col("double_col").sum().over(w).name("double_col")])?)?.len();
        let all = rows(b, &t.aggregate([count().name("n")])?)?;
        check(all == [[Value::Int(got as i64)]], || format!("want a sum for each of {all:?} rows, got {got}"))
    }));
    // A running sum ordered by a column with a tie. The first two sums are
    // certain; the tied rows' are 60 and 70 either way round, or 70 twice
    // where the frame takes the tied rows together.
    v.push(test("test_duplicate_ordered_sum", |b, _| {
        let data: Vec<Vec<Value>> = [(0, 1, 10), (1, 2, 20), (2, 3, 30), (3, 3, 40)]
            .iter()
            .map(|(id, ranking, rewards)| vec![Value::Int(*id), Value::Int(*ranking), Value::Int(*rewards)])
            .collect();
        let t = Table::from_rows(&["id", "ranking", "rewards"], &data)?;
        let t = t.mutate([col("rewards").cumsum(["ranking"]).name("csum")])?.order_by(["id"])?;
        let got: Vec<Value> = rows(b, &t.select(["csum"])?)?.into_iter().map(|r| r[0].clone()).collect();
        check(got.len() == 4 && got[..2] == [Value::Int(10), Value::Int(30)], || {
            format!("want four sums starting 10, 30; got {got:?}")
        })
    }));

    // A frame of the rows within ten seconds before this one's: where the
    // bound of a frame may be an interval. Ibis's test asks only that every
    // row comes back; the sums are checked here too (every row is within
    // the same tenth of a second, so each sum is a running total). MySQL
    // wants one sort key for such a frame, and NULLs are put last there
    // with a second.
    v.push(
        test("test_range_expression_bounds", |b, _| {
            let quotes = [(23, "GOOG", 720.50), (23, "MSFT", 51.95), (30, "MSFT", 51.97), (41, "MSFT", 51.99)];
            let more = [(48, "GOOG", 720.50), (49, "AAPL", 97.99), (72, "GOOG", 720.50), (75, "MSFT", 52.01)];
            let data: Vec<Vec<Value>> = quotes
                .iter()
                .chain(&more)
                .map(|(millis, ticker, bid)| {
                    let at = ibis_core::convert::parse_timestamp(&format!("2016-05-25 13:30:00.{millis:03}"));
                    vec![Value::Timestamp(at.expect("a timestamp")), Value::from(*ticker), Value::Float(*bid)]
                })
                .collect();
            let t = Table::from_rows(&["time", "ticker", "bid"], &data)?;
            let window = WindowSpec::new().order_by([asc("time")]).range_by(IntervalUnit::Second, Some(10), Some(0));
            let total = col("bid").sum().over(window).name("total_bid_amount");
            let got = rows(b, &t.select([col("ticker"), col("time"), total])?.order_by(["time", "ticker"])?)?;
            let last = got.last().map(|row| row[2].clone());
            let all: f64 = quotes.iter().chain(&more).map(|q| q.2).sum();
            let whole = matches!(last, Some(Value::Float(sum)) if (sum - all).abs() < 1e-6);
            check(got.len() == 8 && whole, || {
                format!("want 8 rows ending in {all}, got {} ending in {last:?}", got.len())
            })
        })
        .notimpl(&["sqlite", "polars", "mysql", "clickhouse", "impala"]),
    );

    v
}
