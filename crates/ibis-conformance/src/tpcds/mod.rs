// SPDX-License-Identifier: Apache-2.0
// Adapted from Ibis (https://github.com/ibis-project/ibis), Copyright 2015 Ibis developers.
// Modified for ibis-rs; see NOTICE at the repository root.

//! Ibis's TPC-DS queries (ibis/backends/tests/tpc/ds/test_queries.py),
//! ported query by query. Keep them shaped like the Python so a diff
//! against Ibis is easy to read: `col("x")` is Ibis `_.x` (a column of the
//! table the operation is on) and `t.col("x")` is `t.x`.
//!
//! Nine of Ibis's 99 are not written there: they need `ROLLUP`, which Ibis
//! 12 has not (5, 14, 18, 22, 67, 70, 77, 80 and 86; their tests are
//! expected failures). Those are written here from the benchmark's SQL as
//! Ibis ships it (`rollups.rs`), which is what Ibis's tests compare every
//! query with.

use ibis_core::prelude::*;
use ibis_core::{Result, Table};

mod lists;
mod q01;
mod q15;
mod q31;
mod q47;
mod q60;
mod q68;
mod q81;
mod rollups;

/// String literals, as for `isin`.
fn strs(values: &[&str]) -> Vec<Expr> {
    values.iter().map(|v| lit(*v)).collect()
}

/// The number of rows of a table, as a value (Ibis `t.count()`).
fn n(t: &Table) -> Result<Expr> {
    t.aggregate([count().name("n")])?.as_scalar()
}

/// The first `n` characters of a string (Ibis `column[:n]`).
fn first(column: Expr, n: i64) -> Expr {
    column.substr(0, Some(lit(n)))
}

/// The days of a week from Sunday, as `d_day_name` has them.
const DAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];

/// The months of a year as the queries abbreviate them.
const MONTHS: [&str; 12] = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"];

/// How many of a group's rows took how long from `from` to `to` (two date
/// keys, which count days): the five columns of queries 50, 62 and 99.
fn days_between(from: &str, to: &str) -> Vec<Expr> {
    let days = || col(to) - col(from);
    let took = |within: Expr, name: &str| within.ifelse(1, 0).sum().name(name);
    vec![
        took(days().le(30), "30 days"),
        took(days().gt(30) & days().le(60), "31-60 days"),
        took(days().gt(60) & days().le(90), "61-90 days"),
        took(days().gt(90) & days().le(120), "91-120 days"),
        took(days().gt(120), ">120 days"),
    ]
}

/// The columns of a table whose names `keep` (an Ibis selector).
fn names(t: &Table, keep: impl Fn(&str) -> bool) -> Vec<String> {
    t.schema().names().filter(|n| keep(n)).map(str::to_string).collect()
}

/// A table without the columns whose names `drop` (Ibis `t.drop(selector)`).
fn without(t: &Table, drop: impl Fn(&str) -> bool) -> Result<Table> {
    t.select(names(t, |n| !drop(n)).iter().map(|n| col(n)).collect::<Vec<_>>())
}

/// Every column ascending, NULLs first (Ibis
/// `order_by(s.across(s.all(), _.asc(nulls_first=True)))`).
fn nulls_first(t: &Table) -> Result<Table> {
    t.order_by(all(t).into_iter().map(|c| asc(c).nulls_first()).collect::<Vec<_>>())
}

/// The columns of a table, in order (Ibis `s.all()`).
fn all(t: &Table) -> Vec<Expr> {
    t.schema().names().map(col).collect()
}

macro_rules! tables {
    ($($name:ident),* $(,)?) => {
        /// The tables of a TPC-DS database.
        pub struct Tpcds {
            $(pub $name: Table,)*
        }

        pub const TABLES: &[&str] = &[$(stringify!($name)),*];

        impl Tpcds {
            pub fn load(b: &dyn Backend) -> Result<Tpcds> {
                Ok(Tpcds { $($name: b.table(stringify!($name))?,)* })
            }
        }
    };
}

tables!(
    call_center,
    catalog_page,
    catalog_returns,
    catalog_sales,
    customer,
    customer_address,
    customer_demographics,
    date_dim,
    household_demographics,
    income_band,
    inventory,
    item,
    promotion,
    reason,
    ship_mode,
    store,
    store_returns,
    store_sales,
    time_dim,
    warehouse,
    web_page,
    web_returns,
    web_sales,
    web_site,
);

pub type Query = fn(&Tpcds) -> Result<Table>;

/// The queries, by `dsNN`.
pub fn queries() -> Vec<(&'static str, Query)> {
    let mut all: Vec<(&'static str, Query)> = vec![];
    all.extend(q01::QUERIES);
    all.extend(q15::QUERIES);
    all.extend(q31::QUERIES);
    all.extend(q47::QUERIES);
    all.extend(q60::QUERIES);
    all.extend(q68::QUERIES);
    all.extend(q81::QUERIES);
    all.extend(rollups::QUERIES);
    all.sort_by_key(|(name, _)| *name);
    all
}
