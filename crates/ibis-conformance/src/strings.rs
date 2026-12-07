// SPDX-License-Identifier: Apache-2.0
// Adapted from Ibis (https://github.com/ibis-project/ibis), Copyright 2015 Ibis developers.
// Modified for ibis-rs; see NOTICE at the repository root.

//! The tests of ibis/backends/tests/test_string.py that Python Ibis on
//! DuckDB does not give the answer the test asks for, so there is no golden
//! result to compare with: what is checked is what the Ibis test checks.
//! The other string tests are cases with a golden (`cases/string.rs`).

use ibis_core::prelude::*;
use ibis_core::{Result, Value};

use crate::Target;
use crate::cases::NO_NESTED;
use crate::client::{ClientCase, case, check, rows};

fn test(id: &str, run: impl Fn(&dyn Backend, &Target) -> Result<()> + Send + Sync + 'static) -> ClientCase {
    let mut c = case(id, run);
    c.module = "test_string";
    c
}

pub(crate) fn cases() -> Vec<ClientCase> {
    let mut v = vec![];

    // An empty array joins to NULL: every Ibis backend is compiled to say
    // so, and DuckDB 2 answers '' where DuckDB 1 answered NULL.
    v.push(
        test("test_empty_array_string_join", |b, target| {
            let t = target.fx.mem("arr_empty_abc")?.select([col("arr").join([lit(",")]).name("tmp")])?;
            let mut got = rows(b, &t)?;
            got.sort_by_key(|row| !row[0].is_null());
            let want = [[Value::Null], [Value::String("a,b,c".into())]];
            check(got == want, || format!("want NULL and 'a,b,c', got {got:?}"))
        })
        .notimpl(&NO_NESTED),
    );

    // An item with a comma in it is never found, as Ibis documents. Python
    // Ibis on DuckDB finds it (its test of this is an expected failure
    // there), so there is no golden result: the test's own expectation.
    v.push(test("test_string_methods_accents_and_emoji[find_in_set_w_comma]", |b, target| {
        let found = col("string_col").find_in_set(["abc, 123"]).name("tmp");
        let got = rows(b, &target.fx.mem("strings_accents")?.select([found])?)?;
        check(got.len() == 7 && got.iter().all(|row| row == &[Value::Int(-1)]), || {
            format!("want -1 for each of 7 strings, got {got:?}")
        })
    }));

    // The parts of a URL. Ibis has them on few engines and not on DuckDB,
    // so there is no golden result: the test's own expected values are
    // checked. Where the tests fail, as in Ibis: no URL functions on
    // DuckDB, MySQL, Polars or Postgres; none for the user on ClickHouse
    // or Trino, nor for the authority on Trino; and ClickHouse's host is
    // thrown by the password. (Ibis has none on Spark, which has Hive's
    // `parse_url`, nor `file` on SQLite.)
    const URL: &str = "http://user:pass@example.com:80/docs/books/tutorial/index.html?name=networking#DOWNLOADING";
    type Part = fn(Expr) -> Expr;
    let parts: [(&str, Part, &str, &[&str]); 10] = [
        ("protocol", Expr::protocol, "http", &[]),
        ("authority", Expr::authority, "user:pass@example.com:80", &["trino"]),
        ("userinfo", Expr::userinfo, "user:pass", &["clickhouse", "trino"]),
        ("host", Expr::host, "example.com", &["clickhouse"]),
        ("file", Expr::file, "/docs/books/tutorial/index.html?name=networking", &[]),
        ("path", Expr::path, "/docs/books/tutorial/index.html", &[]),
        ("query", Expr::query, "name=networking", &[]),
        ("query-key", |url| url.query_key("name"), "networking", &[]),
        ("query-dynamic-key", |url| url.query_key(lit("na") + lit("me")), "networking", &[]),
        ("ref", Expr::fragment, "DOWNLOADING", &[]),
    ];
    for (id, part, want, without) in parts {
        let c = test(&format!("test_parse_url[{id}]"), move |b, target| {
            let got = rows(b, &target.fx.alltypes.select([part(lit(URL)).name("tmp")])?.limit(1, 0))?;
            check(got == [[Value::String(want.into())]], || format!("want {want:?}, got {got:?}"))
        });
        v.push(c.notimpl(&["duckdb", "mysql", "polars", "postgres"]).notimpl(without));
    }

    v
}
