// SPDX-License-Identifier: Apache-2.0
// The functions marked `queries/polars/qN.py` are adapted from the Polars
// TPC-H benchmark (https://github.com/pola-rs/polars-benchmark), licensed
// under the Apache License, Version 2.0. Modified for ibis-rs: ported from
// Python to Rust. See NOTICE at the repository root.

//! polars-bench [--sf 1] [--repeat 3] [--plan] [QUERY_SUBSTRING]
//!
//! Ibis's TPC-H queries on ibis-polars against Polars used directly, on the
//! same frames in the same process. One JSON line per query on stdout:
//!   {"query": "h07", "sf": "1", "rows": 4, "ibis_s": ...,
//!    "polars_published_s": ..., "polars_published_same": true,
//!    "polars_as_ibis_s": ..., "polars_as_ibis_same": true}
//! `ibis_s` is `execute` of the Ibis expression (the plan built, run, and
//! returned as Arrow). `polars_published_s` is the query as Polars publishes
//! it in its own benchmark, for the queries ported here. `polars_as_ibis_s`
//! is the query Ibis wrote, by hand in Polars: Ibis's join order and its
//! decimal arithmetic, where the published query differs in them. Polars
//! runs joins in the order they are written, so that is the one ibis-polars
//! can be held to; the published one shows what the order costs. The `_same`
//! fields say whether the rows equal ibis-polars's (false for h01: Ibis types
//! the means as decimals).
//! Timings are the minimum over --repeat runs. Reads ci/tpch/sf<SF>/*.parquet
//! (`bench/tpch_data.py SF --parquet`); build with --release. --plan prints
//! the optimized plans on stderr.

use std::io::Write;
use std::process::ExitCode;
use std::time::Instant;

use ibis_conformance::tpch::{self, Tpch};
use ibis_conformance::{Paths, read_parquet};
use ibis_core::convert::batch_to_rows;
use ibis_core::{Backend, Error, Result, Value};
use ibis_polars::Polars;
use ibis_polars::polars::prelude as pl;
use serde_json::json;

const USAGE: &str = "usage: polars-bench [--sf SF] [--repeat N] [--plan] [QUERY_SUBSTRING]";

struct Frames {
    customer: pl::LazyFrame,
    lineitem: pl::LazyFrame,
    nation: pl::LazyFrame,
    orders: pl::LazyFrame,
    part: pl::LazyFrame,
    partsupp: pl::LazyFrame,
    supplier: pl::LazyFrame,
}

/// A date, from its days since 1970-01-01.
fn date(days: i32) -> pl::Expr {
    pl::lit(days).cast(pl::DataType::Date)
}

fn inner(l: pl::LazyFrame, r: pl::LazyFrame, left: &[&str], right: &[&str], how: pl::JoinType) -> pl::LazyFrame {
    let cols = |names: &[&str]| names.iter().map(|n| pl::col(*n)).collect::<Vec<_>>();
    l.join(r, cols(left), cols(right), pl::JoinArgs::new(how))
}

/// queries/polars/q6.py
fn q6(f: &Frames) -> pl::LazyFrame {
    f.lineitem
        .clone()
        .filter(pl::col("l_shipdate").gt_eq(date(8766)).and(pl::col("l_shipdate").lt(date(9131))))
        .filter(pl::col("l_discount").gt_eq(pl::lit(0.05)).and(pl::col("l_discount").lt_eq(pl::lit(0.07))))
        .filter(pl::col("l_quantity").lt(pl::lit(24)))
        .with_columns([(pl::col("l_extendedprice") * pl::col("l_discount")).alias("revenue")])
        .select([pl::col("revenue").sum()])
}

/// queries/polars/q7.py (`is_in` of two names written as two comparisons)
fn q7(f: &Frames) -> pl::LazyFrame {
    use pl::JoinType::Inner;
    let (fr, de) = (pl::lit("FRANCE"), pl::lit("GERMANY"));
    let nations = f.nation.clone().filter(pl::col("n_name").eq(fr.clone()).or(pl::col("n_name").eq(de.clone())));
    let q = inner(f.customer.clone(), nations.clone(), &["c_nationkey"], &["n_nationkey"], Inner).rename(
        ["n_name"],
        ["cust_nation"],
        true,
    );
    let q = inner(q, f.orders.clone(), &["c_custkey"], &["o_custkey"], Inner);
    let q = inner(q, f.lineitem.clone(), &["o_orderkey"], &["l_orderkey"], Inner);
    let q = inner(q, f.supplier.clone(), &["l_suppkey"], &["s_suppkey"], Inner);
    inner(q, nations, &["s_nationkey"], &["n_nationkey"], Inner)
        .rename(["n_name"], ["supp_nation"], true)
        .filter(
            (pl::col("cust_nation").eq(fr.clone()).and(pl::col("supp_nation").eq(de.clone()))).or(pl::col(
                "cust_nation",
            )
            .eq(de)
            .and(pl::col("supp_nation").eq(fr))),
        )
        .filter(pl::col("l_shipdate").gt_eq(date(9131)).and(pl::col("l_shipdate").lt_eq(date(9861))))
        .with_columns([
            (pl::col("l_extendedprice") * (pl::lit(1) - pl::col("l_discount"))).alias("volume"),
            pl::col("l_shipdate").dt().year().alias("l_year"),
        ])
        .group_by([pl::col("supp_nation"), pl::col("cust_nation"), pl::col("l_year")])
        .agg([pl::col("volume").sum().alias("revenue")])
        .sort(["supp_nation", "cust_nation", "l_year"], pl::SortMultipleOptions::default())
}

/// queries/polars/q9.py
fn q9(f: &Frames) -> pl::LazyFrame {
    use pl::JoinType::Inner;
    let q = inner(f.part.clone(), f.partsupp.clone(), &["p_partkey"], &["ps_partkey"], Inner);
    let q = inner(q, f.supplier.clone(), &["ps_suppkey"], &["s_suppkey"], Inner);
    let q = inner(q, f.lineitem.clone(), &["p_partkey", "ps_suppkey"], &["l_partkey", "l_suppkey"], Inner);
    let q = inner(q, f.orders.clone(), &["l_orderkey"], &["o_orderkey"], Inner);
    inner(q, f.nation.clone(), &["s_nationkey"], &["n_nationkey"], Inner)
        .filter(pl::col("p_name").str().contains(pl::lit("green"), false))
        .select([
            pl::col("n_name").alias("nation"),
            pl::col("o_orderdate").dt().year().alias("o_year"),
            (pl::col("l_extendedprice") * (pl::lit(1) - pl::col("l_discount"))
                - pl::col("ps_supplycost") * pl::col("l_quantity"))
            .alias("amount"),
        ])
        .group_by([pl::col("nation"), pl::col("o_year")])
        .agg([pl::col("amount").sum().round(2, Default::default()).alias("sum_profit")])
        .sort(["nation", "o_year"], pl::SortMultipleOptions::default().with_order_descending_multi([false, true]))
}

/// Ibis's h07 as a Polars user would write that same query: its joins in
/// its order, its filters after them.
fn q7_as_ibis(f: &Frames) -> pl::LazyFrame {
    use pl::JoinType::Inner;
    let (fr, de) = (pl::lit("FRANCE"), pl::lit("GERMANY"));
    let q = inner(f.supplier.clone(), f.lineitem.clone(), &["s_suppkey"], &["l_suppkey"], Inner);
    let q = inner(q, f.orders.clone(), &["l_orderkey"], &["o_orderkey"], Inner);
    let q = inner(q, f.customer.clone(), &["o_custkey"], &["c_custkey"], Inner);
    let n1 = f.nation.clone().select([pl::col("n_nationkey"), pl::col("n_name").alias("supp_nation")]);
    let n2 = f.nation.clone().select([pl::col("n_nationkey"), pl::col("n_name").alias("cust_nation")]);
    let q = inner(q, n1, &["s_nationkey"], &["n_nationkey"], Inner);
    inner(q, n2, &["c_nationkey"], &["n_nationkey"], Inner)
        .select([
            pl::col("supp_nation"),
            pl::col("cust_nation"),
            pl::col("l_shipdate"),
            pl::col("l_shipdate").dt().year().alias("l_year"),
            (pl::col("l_extendedprice") * (pl::lit(1) - pl::col("l_discount"))).alias("volume"),
        ])
        .filter(
            (pl::col("cust_nation").eq(fr.clone()).and(pl::col("supp_nation").eq(de.clone()))).or(pl::col(
                "cust_nation",
            )
            .eq(de)
            .and(pl::col("supp_nation").eq(fr))),
        )
        .filter(pl::col("l_shipdate").gt_eq(date(9131)).and(pl::col("l_shipdate").lt_eq(date(9861))))
        .group_by([pl::col("supp_nation"), pl::col("cust_nation"), pl::col("l_year")])
        .agg([pl::col("volume").sum().alias("revenue")])
        .sort(["supp_nation", "cust_nation", "l_year"], pl::SortMultipleOptions::default())
}

/// Ibis's h09 as a Polars user would write that same query.
fn q9_as_ibis(f: &Frames) -> pl::LazyFrame {
    use pl::JoinType::Inner;
    let q = inner(f.lineitem.clone(), f.supplier.clone(), &["l_suppkey"], &["s_suppkey"], Inner);
    let q = inner(q, f.partsupp.clone(), &["l_suppkey", "l_partkey"], &["ps_suppkey", "ps_partkey"], Inner);
    let q = inner(q, f.part.clone(), &["l_partkey"], &["p_partkey"], Inner);
    let q = inner(q, f.orders.clone(), &["l_orderkey"], &["o_orderkey"], Inner);
    inner(q, f.nation.clone(), &["s_nationkey"], &["n_nationkey"], Inner)
        .select([
            (pl::col("l_extendedprice") * (pl::lit(1) - pl::col("l_discount"))
                - pl::col("ps_supplycost") * pl::col("l_quantity"))
            .alias("amount"),
            pl::col("o_orderdate").dt().year().alias("o_year"),
            pl::col("n_name").alias("nation"),
            pl::col("p_name"),
        ])
        .filter(pl::col("p_name").str().contains(pl::lit("green"), false))
        .group_by([pl::col("nation"), pl::col("o_year")])
        .agg([pl::col("amount").sum().alias("sum_profit")])
        .sort(["nation", "o_year"], pl::SortMultipleOptions::default().with_order_descending_multi([false, true]))
}

/// queries/polars/q13.py
fn q13(f: &Frames) -> pl::LazyFrame {
    let orders =
        f.orders.clone().filter(pl::col("o_comment").str().contains(pl::lit("special.*requests"), false).not());
    inner(f.customer.clone(), orders, &["c_custkey"], &["o_custkey"], pl::JoinType::Left)
        .group_by([pl::col("c_custkey")])
        .agg([pl::col("o_orderkey").count().alias("c_count")])
        .group_by([pl::col("c_count")])
        .agg([pl::len().alias("custdist")])
        .sort(["custdist", "c_count"], pl::SortMultipleOptions::default().with_order_descending_multi([true, true]))
}

/// queries/polars/q18.py
fn q18(f: &Frames) -> pl::LazyFrame {
    use pl::JoinType::{Inner, Semi};
    let big = f
        .lineitem
        .clone()
        .group_by([pl::col("l_orderkey")])
        .agg([pl::col("l_quantity").sum().alias("sum_quantity")])
        .filter(pl::col("sum_quantity").gt(pl::lit(300)));
    let q = inner(f.orders.clone(), big, &["o_orderkey"], &["l_orderkey"], Semi);
    let q = inner(q, f.lineitem.clone(), &["o_orderkey"], &["l_orderkey"], Inner);
    inner(q, f.customer.clone(), &["o_custkey"], &["c_custkey"], Inner)
        .group_by(["c_name", "o_custkey", "o_orderkey", "o_orderdate", "o_totalprice"].map(pl::col))
        .agg([pl::col("l_quantity").sum().alias("col6")])
        .select([
            pl::col("c_name"),
            pl::col("o_custkey").alias("c_custkey"),
            pl::col("o_orderkey"),
            pl::col("o_orderdate").alias("o_orderdat"),
            pl::col("o_totalprice"),
            pl::col("col6"),
        ])
        .sort(
            ["o_totalprice", "o_orderdat"],
            pl::SortMultipleOptions::default().with_order_descending_multi([true, false]),
        )
        .limit(100)
}

/// queries/polars/q1.py. `one` is the literal the money columns are
/// combined with: 1.0 as published, or 1 for the arithmetic to stay decimal.
fn q1(f: &Frames, one: pl::Expr) -> pl::LazyFrame {
    let disc_price = || pl::col("l_extendedprice") * (one.clone() - pl::col("l_discount"));
    f.lineitem
        .clone()
        .filter(pl::col("l_shipdate").lt_eq(date(10471))) // 1998-09-02
        .group_by([pl::col("l_returnflag"), pl::col("l_linestatus")])
        .agg([
            pl::col("l_quantity").sum().alias("sum_qty"),
            pl::col("l_extendedprice").sum().alias("sum_base_price"),
            disc_price().sum().alias("sum_disc_price"),
            (disc_price() * (one.clone() + pl::col("l_tax"))).sum().alias("sum_charge"),
            pl::col("l_quantity").mean().alias("avg_qty"),
            pl::col("l_extendedprice").mean().alias("avg_price"),
            pl::col("l_discount").mean().alias("avg_disc"),
            pl::len().alias("count_order"),
        ])
        .sort(["l_returnflag", "l_linestatus"], pl::SortMultipleOptions::default())
}

/// queries/polars/q21.py
fn q21(f: &Frames) -> pl::LazyFrame {
    let is_late = || pl::col("l_receiptdate").gt(pl::col("l_commitdate"));
    let on = |how| pl::JoinArgs::new(how);
    let l1 = f
        .lineitem
        .clone()
        .filter(is_late())
        .join(f.supplier.clone(), [pl::col("l_suppkey")], [pl::col("s_suppkey")], on(pl::JoinType::Inner))
        .join(
            f.nation.clone().filter(pl::col("n_name").eq(pl::lit("SAUDI ARABIA"))),
            [pl::col("s_nationkey")],
            [pl::col("n_nationkey")],
            on(pl::JoinType::Inner),
        )
        .join(
            f.orders.clone().filter(pl::col("o_orderstatus").eq(pl::lit("F"))),
            [pl::col("l_orderkey")],
            [pl::col("o_orderkey")],
            on(pl::JoinType::Semi),
        );
    let per_order = f
        .lineitem
        .clone()
        .join(l1.clone(), [pl::col("l_orderkey")], [pl::col("l_orderkey")], on(pl::JoinType::Semi))
        .group_by([pl::col("l_orderkey")])
        .agg([
            pl::col("l_suppkey").n_unique().alias("n_supp"),
            pl::col("l_suppkey").filter(is_late()).n_unique().alias("n_late_supp"),
        ]);
    l1.join(per_order, [pl::col("l_orderkey")], [pl::col("l_orderkey")], on(pl::JoinType::Inner))
        .filter(pl::col("n_supp").gt(pl::lit(1)).and(pl::col("n_late_supp").eq(pl::lit(1))))
        .group_by([pl::col("s_name")])
        .agg([pl::len().alias("numwait")])
        .sort(["numwait", "s_name"], pl::SortMultipleOptions::default().with_order_descending_multi([true, false]))
        .limit(100)
}

/// Ibis's h21 as a Polars user would write that same query: its joins in
/// its order, its filters, and each EXISTS as a join. `EXISTS (l2.orderkey =
/// q.orderkey AND l2.suppkey != q.suppkey)` holds when the order's least or
/// greatest supplier is another one.
fn q21_as_ibis(f: &Frames) -> pl::LazyFrame {
    let on = |how| pl::JoinArgs::new(how);
    let late = || pl::col("l_receiptdate").gt(pl::col("l_commitdate"));
    let q = f
        .supplier
        .clone()
        .join(f.lineitem.clone(), [pl::col("s_suppkey")], [pl::col("l_suppkey")], on(pl::JoinType::Inner))
        .join(f.orders.clone(), [pl::col("l_orderkey")], [pl::col("o_orderkey")], on(pl::JoinType::Inner))
        .join(f.nation.clone(), [pl::col("s_nationkey")], [pl::col("n_nationkey")], on(pl::JoinType::Inner))
        .select([
            pl::col("l_orderkey").alias("l1_orderkey"),
            pl::col("o_orderstatus"),
            pl::col("l_receiptdate"),
            pl::col("l_commitdate"),
            pl::col("s_suppkey").alias("l1_suppkey"),
            pl::col("s_name"),
            pl::col("n_name"),
        ])
        .filter(
            pl::col("o_orderstatus").eq(pl::lit("F")).and(late()).and(pl::col("n_name").eq(pl::lit("SAUDI ARABIA"))),
        );
    let suppliers = |lf: pl::LazyFrame, lo: &str, hi: &str| {
        lf.group_by([pl::col("l_orderkey")])
            .agg([pl::col("l_suppkey").min().alias(lo), pl::col("l_suppkey").max().alias(hi)])
    };
    let another =
        |lo: &str, hi: &str| pl::col(lo).neq(pl::col("l1_suppkey")).or(pl::col(hi).neq(pl::col("l1_suppkey")));
    q.join(
        suppliers(f.lineitem.clone(), "lo", "hi"),
        [pl::col("l1_orderkey")],
        [pl::col("l_orderkey")],
        on(pl::JoinType::Inner),
    )
    .filter(another("lo", "hi"))
    .join(
        suppliers(f.lineitem.clone().filter(late()), "late_lo", "late_hi"),
        [pl::col("l1_orderkey")],
        [pl::col("l_orderkey")],
        on(pl::JoinType::Left),
    )
    .filter(another("late_lo", "late_hi").fill_null(pl::lit(false)).not())
    .group_by([pl::col("s_name")])
    .agg([pl::len().alias("numwait")])
    .sort(["numwait", "s_name"], pl::SortMultipleOptions::default().with_order_descending_multi([true, false]))
    .limit(100)
}

fn timed<T>(repeat: usize, mut f: impl FnMut() -> Result<T>) -> Result<(f64, T)> {
    let mut best = f64::INFINITY;
    let mut out = None;
    for _ in 0..repeat.max(1) {
        let t0 = Instant::now();
        let v = f()?;
        best = best.min(t0.elapsed().as_secs_f64());
        out = Some(v);
    }
    Ok((best, out.expect("ran at least once")))
}

/// Whether two results hold the same rows, numbers to nine digits.
fn same(a: &[Vec<Value>], b: &[Vec<Value>]) -> bool {
    let number = |v: &Value| match v {
        Value::Int(i) => Some(*i as f64),
        Value::Float(f) => Some(*f),
        _ => None,
    };
    let close = |x: &Value, y: &Value| match (number(x), number(y)) {
        (Some(x), Some(y)) => (x - y).abs() <= 1e-9 * x.abs().max(y.abs()).max(1.0),
        _ => x == y,
    };
    a.len() == b.len() && a.iter().zip(b).all(|(r, s)| r.len() == s.len() && r.iter().zip(s).all(|(x, y)| close(x, y)))
}

fn rows_of(df: pl::DataFrame) -> Result<Vec<Vec<Value>>> {
    let mut rows = vec![];
    for batch in ibis_polars::to_arrow(df)? {
        rows.extend(batch_to_rows(&batch)?);
    }
    Ok(rows)
}

/// The queries written in Polars for an Ibis query: (which, the query).
fn polars_queries(name: &str, f: &Frames) -> Vec<(&'static str, pl::LazyFrame)> {
    match name {
        "h01" => vec![("published", q1(f, pl::lit(1.0))), ("as_ibis", q1(f, pl::lit(1)))],
        "h06" => vec![("published", q6(f))],
        "h07" => vec![("published", q7(f)), ("as_ibis", q7_as_ibis(f))],
        "h09" => vec![("published", q9(f)), ("as_ibis", q9_as_ibis(f))],
        "h13" => vec![("published", q13(f))],
        "h18" => vec![("published", q18(f))],
        "h21" => vec![("published", q21(f)), ("as_ibis", q21_as_ibis(f))],
        _ => vec![],
    }
}

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    let (mut sf, mut repeat, mut plan, mut filter) = (String::from("1"), 3usize, false, String::new());
    while let Some(a) = args.next() {
        match a.as_str() {
            "-h" | "--help" => {
                eprintln!("{USAGE}");
                return ExitCode::SUCCESS;
            }
            "--sf" => match args.next() {
                Some(v) => sf = v,
                None => return usage(),
            },
            "--repeat" => match args.next().and_then(|v| v.parse().ok()) {
                Some(n) => repeat = n,
                None => return usage(),
            },
            "--plan" => plan = true,
            _ => filter = a,
        }
    }
    let con = Polars::new();
    let loaded = (|| -> Result<(Tpch, Frames)> {
        let dir = Paths::default_root().join("ci/tpch").join(format!("sf{}", sf.replace('.', "_")));
        for t in tpch::TABLES {
            con.create_table(t, &read_parquet(&dir.join(format!("{t}.parquet")))?)?;
        }
        let db = Tpch::load(&con)?;
        let frames = Frames {
            customer: con.lazy(&db.customer)?,
            lineitem: con.lazy(&db.lineitem)?,
            nation: con.lazy(&db.nation)?,
            orders: con.lazy(&db.orders)?,
            part: con.lazy(&db.part)?,
            partsupp: con.lazy(&db.partsupp)?,
            supplier: con.lazy(&db.supplier)?,
        };
        Ok((db, frames))
    })();
    let (db, frames) = match loaded {
        Ok(v) => v,
        Err(e) => {
            eprintln!("polars-bench: {e} (the data: uv run bench/tpch_data.py {sf} --parquet)");
            return ExitCode::from(2);
        }
    };
    let polars = |e: pl::PolarsError| Error::Other(e.to_string());
    let mut failed = false;
    let mut stdout = std::io::stdout().lock();
    for (name, ibis) in tpch::QUERIES.iter().filter(|(name, _)| name.contains(filter.as_str())) {
        let mut rec = json!({"query": name, "sf": sf});
        let r = (|| -> Result<()> {
            let expr = ibis(&db)?;
            if plan {
                let text = con.lazy(&expr)?.describe_optimized_plan().map_err(polars)?;
                eprintln!("== {name} ibis-polars\n{text}");
            }
            let (ibis_s, batches) = timed(repeat, || con.execute(&expr))?;
            let mut got = vec![];
            for batch in &batches {
                got.extend(batch_to_rows(batch)?);
            }
            rec["rows"] = json!(got.len());
            rec["ibis_s"] = json!(ibis_s);
            for (which, lf) in polars_queries(name, &frames) {
                if plan {
                    eprintln!("== {name} polars {which}\n{}", lf.describe_optimized_plan().map_err(polars)?);
                }
                let (s, df) = timed(repeat, || lf.clone().collect().map_err(polars))?;
                rec[format!("polars_{which}_s")] = json!(s);
                rec[format!("polars_{which}_same")] = json!(same(&got, &rows_of(df)?));
            }
            Ok(())
        })();
        if let Err(e) = r {
            failed = true;
            eprintln!("{name}: {e}");
            rec["error"] = json!(e.to_string());
        }
        if writeln!(stdout, "{rec}").is_err() {
            return ExitCode::FAILURE;
        }
    }
    if failed { ExitCode::FAILURE } else { ExitCode::SUCCESS }
}

fn usage() -> ExitCode {
    eprintln!("{USAGE}");
    ExitCode::from(2)
}
