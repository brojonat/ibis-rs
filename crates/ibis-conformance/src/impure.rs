// SPDX-License-Identifier: Apache-2.0
// Adapted from Ibis (https://github.com/ibis-project/ibis), Copyright 2015 Ibis developers.
// Modified for ibis-rs; see NOTICE at the repository root.

//! ibis/backends/tests/test_uuid.py and test_impure.py: UUIDs, and
//! expressions whose value is drawn anew each time they are evaluated
//! (`random()`, `uuid()`). No two runs agree, so there is no golden result:
//! the tests check what must hold of any run.
//!
//! Also test_network.py and test_binary.py: literals of addresses and of
//! bytes, checked against the engine's own name for their type.
//!
//! A value on its own (`con.execute(ibis.uuid())`) is one row of a table
//! here: ibis-rs selects from a table.

use ibis_core::prelude::*;
use ibis_core::{Result, Value};

use crate::Target;
use crate::client::{ClientCase, case, check, rows};

const TEST_UUID: &str = "08f48812-7948-4718-96c7-27fa6a398db6";

fn test(
    module: &'static str,
    id: &str,
    run: impl Fn(&dyn Backend, &Target) -> Result<()> + Send + Sync + 'static,
) -> ClientCase {
    let mut c = case(id, run);
    c.module = module;
    c
}

/// The one value of `expr`, evaluated on one row of a table.
fn value(b: &dyn Backend, target: &Target, expr: Expr) -> Result<Value> {
    let got = rows(b, &target.fx.alltypes.select([expr.name("value")])?.limit(1, 0))?;
    match got.as_slice() {
        [row] => Ok(row[0].clone()),
        other => Err(ibis_core::Error::Other(format!("check failed: want one row, got {}", other.len()))),
    }
}

/// What each engine calls the type of a UUID, where it says (Ibis's
/// `UUID_BACKEND_TYPE`). Three have a UUID type; the others hold the text.
fn uuid_type(backend: &str) -> Option<&'static str> {
    Some(match backend {
        "clickhouse" => "Nullable(UUID)",
        "duckdb" => "UUID",
        "impala" => "STRING",
        "postgres" | "trino" => "uuid",
        "sqlite" => "text",
        _ => return None,
    })
}

/// Ibis's `uuid().cast(str).contains("a").ifelse(1, 0)`: 1 for about 87 in
/// 100 UUIDs, 0 for the rest.
fn has_an_a() -> Expr {
    uuid().cast(DataType::String).contains("a").ifelse(1, 0)
}

/// MySQL's UUIDs are version 1: the clock, and a node that is the same
/// until the server restarts. Whether two of them differ in having an `a`
/// depends on that node, so the `[uuid]` tests have no one outcome there
/// (Ibis marks them as failing, "but sometimes this passes"). They are not
/// asked of MySQL.
fn drawn_at_random(b: &dyn Backend, kind: &str) -> Result<()> {
    match (b.name(), kind) {
        ("mysql", "uuid") => Err(ibis_core::Error::Unsupported {
            backend: "mysql".into(),
            op: "a random UUID (its UUIDs are version 1)".into(),
        }),
        _ => Ok(()),
    }
}

/// The rows of `t`, which has the columns `x` and `y`, as pairs.
fn pairs(b: &dyn Backend, t: &Table) -> Result<Vec<(Value, Value)>> {
    Ok(rows(b, &t.select(["x", "y"])?)?.into_iter().map(|row| (row[0].clone(), row[1].clone())).collect())
}

pub(crate) fn cases() -> Vec<ClientCase> {
    let mut v = vec![];

    // A given UUID: as a literal of the type, and as text cast to it
    // (Ibis `ibis.uuid(text)`). The three ids that start from a Python
    // `uuid.UUID` object are not applicable.
    for (id, typed) in [("literal_str", true), ("uuid_str", false)] {
        v.push(test("test_uuid", &format!("test_uuid_literal[{id}]"), move |b, target| {
            let expr = || if typed { lit_as(TEST_UUID, DataType::Uuid) } else { lit(TEST_UUID).cast(DataType::Uuid) };
            let got = value(b, target, expr())?;
            check(got == Value::String(TEST_UUID.into()), || format!("want {TEST_UUID}, got {got:?}"))?;
            let Some(want) = uuid_type(b.name()) else {
                return Ok(());
            };
            let got = value(b, target, expr().typeof_())?;
            check(got == Value::String(want.into()), || format!("want the type {want}, got {got:?}"))
        }));
    }
    // a new UUID is a random one: version 4, variant 8, 9, a or b
    let function = test("test_uuid", "test_uuid_function", |b, target| {
        let got = value(b, target, uuid())?;
        let random = match &got {
            Value::String(s) => {
                let s = s.as_bytes();
                s.len() == 36
                    && s.iter().enumerate().all(|(i, c)| match i {
                        8 | 13 | 18 | 23 => *c == b'-',
                        14 => *c == b'4',
                        19 => b"89ab".contains(c),
                        _ => c.is_ascii_digit() || (b'a'..=b'f').contains(c),
                    })
            }
            _ => false,
        };
        check(random, || format!("want a version 4 UUID, got {got:?}"))
    });
    // MySQL's are version 1 (Ibis: never); Polars has no UUIDs
    v.push(function.notimpl(&["mysql", "polars"]));
    let unique = test("test_uuid", "test_uuid_unique_each_row", |b, target| {
        let two = target.fx.alltypes.mutate([uuid().name("uuid")])?.limit(2, 0);
        let got = rows(b, &two.aggregate([col("uuid").nunique().name("n")])?)?;
        check(got == [[Value::Int(2)]], || format!("want 2 different UUIDs, got {got:?}"))
    });
    v.push(unique.notimpl(&["polars"]));

    // test_network.py and test_binary.py: a literal of an address or of
    // bytes comes back as it was written, and the engine calls its type
    // what Ibis's tables say (where they say).
    let literal = |module: &'static str, id: &str, expr: fn() -> Expr, want: Value, types: &'static [(&str, &str)]| {
        test(module, id, move |b, target| {
            let got = value(b, target, expr())?;
            check(got == want, || format!("want {want:?}, got {got:?}"))?;
            let Some((_, name)) = types.iter().find(|(backend, _)| *backend == b.name()) else {
                return Ok(());
            };
            let got = value(b, target, expr().typeof_())?;
            check(got == Value::String(name.to_string()), || format!("want the type {name}, got {got:?}"))
        })
    };
    v.push(literal(
        "test_network",
        "test_macaddr_literal",
        || lit_as("00:00:0A:BB:28:FC", DataType::MacAddr),
        Value::String("00:00:0A:BB:28:FC".into()),
        &[
            ("clickhouse", "String"),
            ("duckdb", "VARCHAR"),
            ("sqlite", "text"),
            ("trino", "varchar(17)"),
            ("impala", "STRING"),
            ("postgres", "text"),
        ],
    ));
    v.push(literal(
        "test_network",
        "test_inet_literal[ipv4]",
        || lit_as("127.0.0.1", DataType::Inet),
        Value::String("127.0.0.1".into()),
        &[
            ("clickhouse", "IPv4"),
            ("duckdb", "VARCHAR"),
            ("sqlite", "text"),
            ("trino", "varchar(9)"),
            ("impala", "STRING"),
            ("postgres", "text"),
        ],
    ));
    v.push(literal(
        "test_network",
        "test_inet_literal[ipv6]",
        || lit_as("2001:db8::1", DataType::Inet),
        Value::String("2001:db8::1".into()),
        &[
            ("clickhouse", "IPv6"),
            ("duckdb", "VARCHAR"),
            ("sqlite", "text"),
            ("trino", "varchar(11)"),
            ("impala", "STRING"),
            ("postgres", "text"),
        ],
    ));
    v.push(literal(
        "test_binary",
        "test_binary_literal",
        || lit(Value::Binary(b"A".to_vec())),
        Value::Binary(b"A".to_vec()),
        &[
            ("clickhouse", "String"),
            ("duckdb", "BLOB"),
            ("sqlite", "blob"),
            ("trino", "varbinary"),
            ("postgres", "bytea"),
        ],
    ));

    // test_impure.py. The `[udf]` ids, a Python function, are not applicable.
    type Impure = fn() -> Expr;
    let kinds: [(&str, Impure); 2] = [("random", random), ("uuid", has_an_a)];
    for (kind, impure) in kinds {
        // Where the tests fail, as in Ibis but for MySQL's `random`: it
        // and SQLite fold a relation into the one that reads it, and draw
        // again for each mention; Impala draws a new UUID for each mention
        // too, and one `rand()` for the whole of a query's mentions;
        // ClickHouse computes two calls that read alike once.
        let (once, twice): (&[&str], &[&str]) = match kind {
            "random" => (&["mysql", "polars", "sqlite"], &["clickhouse", "impala", "polars"]),
            _ => (&["impala", "mysql", "polars", "sqlite"], &["clickhouse", "mysql", "polars"]),
        };
        // Selected into a relation, a value is drawn once: a later
        // relation that reads it twice reads the same value twice.
        let correlated = test("test_impure", &format!("test_impure_correlated[{kind}]"), move |b, target| {
            drawn_at_random(b, kind)?;
            let t = target.fx.alltypes.select([impure().name("common")])?;
            let got = pairs(b, &t.select([col("common").name("x"), col("common").name("y")])?)?;
            let differ = got.iter().filter(|(x, y)| x != y).count();
            check(!got.is_empty() && differ == 0, || format!("x and y differ in {differ} of {} rows", got.len()))
        });
        v.push(correlated.notimpl(once));
        let chained = test("test_impure", &format!("test_chained_selections[{kind}]"), move |b, target| {
            drawn_at_random(b, kind)?;
            let t = target.fx.alltypes.select([impure().name("num")])?;
            let t = t.mutate([col("num").gt(0.5).name("isbig")])?;
            let got = rows(b, &t.select([col("num").cast(DataType::Float64).name("num"), col("isbig")])?)?;
            let wrong = got
                .iter()
                .filter(|row| match (&row[0], &row[1]) {
                    (Value::Float(num), Value::Bool(isbig)) => (*num > 0.5) != *isbig,
                    _ => true,
                })
                .count();
            check(!got.is_empty() && wrong == 0, || format!("isbig is not num > 0.5 in {wrong} of {} rows", got.len()))
        });
        v.push(chained.notimpl(once));
        // Written twice in one relation, a value is drawn twice. (In Ibis
        // the second test uses one expression object twice; an expression
        // in ibis-rs is a value, and the two tests are the same.)
        for name in ["test_impure_uncorrelated_different_id", "test_impure_uncorrelated_same_id"] {
            let uncorrelated = test("test_impure", &format!("{name}[{kind}]"), move |b, target| {
                drawn_at_random(b, kind)?;
                let got = pairs(b, &target.fx.alltypes.select([impure().name("x"), impure().name("y")])?)?;
                check(got.iter().any(|(x, y)| x != y), || format!("x and y are the same in all {} rows", got.len()))
            });
            v.push(uncorrelated.notimpl(twice));
        }
    }
    // Five rows with a new UUID each, joined on it with the first three of
    // themselves: three rows, where the UUIDs are drawn once. Ibis writes
    // a relation that is read twice once, as a common table expression,
    // which DuckDB and Postgres then compute once. ibis-rs writes it out
    // at each place it is read, so the keys are drawn twice and no rows
    // match, on any engine.
    let self_join = test("test_impure", "test_self_join_with_generated_keys", |b, _| {
        let idx: Vec<Vec<Value>> = (0..5).map(|i| vec![Value::Int(i)]).collect();
        let left = Table::from_rows(&["idx"], &idx)?.mutate([uuid().name("key")])?;
        let right = left.filter([col("idx").lt(3)])?;
        let n = left.inner_join(&right, ["key"])?.aggregate([count().name("n")])?;
        let got = rows(b, &n)?;
        check(got == [[Value::Int(3)]], || format!("want 3 rows, got {got:?}"))
    });
    v.push(self_join.notimpl(&crate::ALL_BACKENDS));

    v
}
