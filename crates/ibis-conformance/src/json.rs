// SPDX-License-Identifier: Apache-2.0
// Adapted from Ibis (https://github.com/ibis-project/ibis), Copyright 2015 Ibis developers.
// Modified for ibis-rs; see NOTICE at the repository root.

//! ibis/backends/tests/test_json.py: JSON documents.
//!
//! A document comes back as its text, and engines write the same document
//! differently (`[1,2,3,4]`, `[1, 2, 3, 4]`), so results are parsed before
//! they are compared, as Ibis's are on their way into pandas. The table is
//! Ibis's `json_t`: a `rowid` and fourteen documents as text (the
//! `json_t` of conformance/memtables.json), cast to JSON as Ibis's fixture
//! casts them.

use ibis_core::prelude::*;
use ibis_core::{Result, Value};
use serde_json::{Value as Json, json};

use crate::Target;
use crate::client::{ClientCase, case, check, rows};

fn test(id: &str, run: impl Fn(&dyn Backend, &Target) -> Result<()> + Send + Sync + 'static) -> ClientCase {
    let mut c = case(id, run);
    c.module = "test_json";
    c
}

fn json_t(target: &Target) -> Result<Table> {
    target.fx.mem("json_t")?.mutate([col("js").cast(DataType::Json).name("js")])
}

/// A result as a JSON document. NULL is `null`; text that is not JSON is
/// a string (Spark hands back a string member without its quotes).
fn document(v: &Value) -> Json {
    match v {
        Value::Null => Json::Null,
        Value::String(text) => serde_json::from_str(text).unwrap_or_else(|_| Json::String(text.clone())),
        Value::Array(items) => Json::Array(items.iter().map(document).collect()),
        Value::Map(entries) => Json::Object(
            entries
                .iter()
                .map(|(k, v)| (if let Value::String(k) = k { k.clone() } else { format!("{k:?}") }, document(v)))
                .collect(),
        ),
        other => json!(format!("{other:?}")),
    }
}

/// The values of the one column `res`, in no order: sorted by their text.
fn bag(b: &dyn Backend, t: &Table) -> Result<Vec<String>> {
    let mut got: Vec<String> = rows(b, &t.select(["res"])?)?.iter().map(|row| document(&row[0]).to_string()).collect();
    got.sort();
    Ok(got)
}

fn check_bag(got: Vec<String>, want: Vec<Json>) -> Result<()> {
    let mut want: Vec<String> = want.iter().map(Json::to_string).collect();
    want.sort();
    check(got == want, || format!("want {want:?}, got {got:?}"))
}

/// The column `res` of a table with a `rowid`, in that order.
fn by_rowid(b: &dyn Backend, t: &Table) -> Result<Vec<Json>> {
    Ok(rows(b, &t.order_by(["rowid"])?.select(["res"])?)?.iter().map(|row| document(&row[0])).collect())
}

pub(crate) fn cases() -> Vec<ClientCase> {
    let mut v = vec![];
    let nulls = |n: usize| vec![Json::Null; n];
    // No JSON: on ClickHouse (Ibis: "upstream is broken") and Impala
    // (Ibis: never), and not yet in ibis-polars (Ibis has it there). A
    // JSON literal is text on those three, and comes back as written.
    let no_json: &[&str] = &["clickhouse", "impala", "polars"];
    // no document as a map or an array, as in Ibis: MySQL, SQLite and Spark
    let no_containers: &[&str] = &["mysql", "spark", "sqlite"];
    let mut marked = vec![];

    // `js["a"]`: the member, as JSON. Ibis compares sets of values; here
    // each value is counted, and a JSON `null` and a NULL are both `null`.
    marked.push(test("test_json_getitem_object", move |b, target| {
        let got = bag(b, &json_t(target)?.select([col("js").get("a").name("res")])?)?;
        check_bag(got, [vec![json!([1, 2, 3, 4]), json!("foo")], nulls(12)].concat())
    }));
    // `js[1]`: the second element of an array
    marked.push(test("test_json_getitem_array", move |b, target| {
        let got = bag(b, &json_t(target)?.select([col("js").at(1).name("res")])?)?;
        check_bag(got, [vec![json!(47)], nulls(13)].concat())
    }));
    v.push(test("test_json_literal", |b, target| {
        let literal = lit_as(r#"{"scale": 100}"#, DataType::Json).name("some_literal");
        let got = rows(b, &target.fx.alltypes.select([literal])?.limit(1, 0))?;
        let got: Vec<Json> = got.iter().map(|row| document(&row[0])).collect();
        check(got == [json!({"scale": 100})], || format!("want the document, got {got:?}"))
    }));
    // an object as a map from its keys to its members
    let map = test("test_json_map", move |b, target| {
        let got = by_rowid(b, &json_t(target)?.mutate([col("js").json_map().name("res")])?)?;
        let want = [
            vec![json!({"a": [1, 2, 3, 4], "b": 1}), json!({"a": null, "b": 2}), json!({"a": "foo", "c": null})],
            nulls(11),
        ]
        .concat();
        check(got == want, || format!("want {want:?}, got {got:?}"))
    });
    marked.push(map.notimpl(no_containers));
    // an array as an array of its elements
    let array = test("test_json_array", move |b, target| {
        let got = by_rowid(b, &json_t(target)?.mutate([col("js").json_array().name("res")])?)?;
        let want = [nulls(4), vec![json!([42, 47, 55]), json!([])], nulls(8)].concat();
        check(got == want, || format!("want {want:?}, got {got:?}"))
    });
    marked.push(array.notimpl(no_containers));
    // A string, a number or a boolean as a value; NULL for any other
    // document. Ibis has two spellings (`js.str` and `js.unwrap_as(str)`);
    // ibis-rs has `unwrap_as`.
    for spelling in ["getattr", "unwrap_as"] {
        let kinds: [(&str, DataType, Vec<Value>); 4] = [
            ("str", DataType::String, vec!["a".into(), "".into(), "b".into()]),
            ("int", DataType::Int64, vec![Value::Int(42)]),
            ("float", DataType::Float64, vec![Value::Float(42.0), Value::Float(37.37)]),
            ("bool", DataType::Boolean, vec![Value::Bool(true), Value::Bool(false)]),
        ];
        for (id, kind, values) in kinds {
            marked.push(test(&format!("test_json_unwrap[{spelling}-{id}]"), move |b, target| {
                let t = json_t(target)?.select([col("js").unwrap_as(kind.clone()).name("res")])?;
                let text = |values: &[Value]| {
                    let mut text: Vec<String> = values.iter().map(|v| format!("{v:?}")).collect();
                    text.sort();
                    text
                };
                let got: Vec<Value> = rows(b, &t)?.into_iter().map(|row| row[0].clone()).collect();
                let want = [values.clone(), vec![Value::Null; 14 - values.len()]].concat();
                check(text(&got) == text(&want), || format!("want {:?}, got {:?}", text(&want), text(&got)))
            }));
        }
    }

    v.extend(marked.into_iter().map(|c| c.notimpl(no_json)));

    // test_client.py: a column of documents in a result is their text.
    // (Each document is parsed and written again before it is compared,
    // as in the Ibis test; a row that is NULL is no document.)
    let mut to_arrow = case("test_json_to_pyarrow", |b, target| {
        let mut got: Vec<String> = rows(b, &json_t(target)?.select(["js"])?)?
            .iter()
            .filter(|row| !row[0].is_null())
            .map(|row| document(&row[0]).to_string())
            .collect();
        let mut want: Vec<String> = [
            json!({"a": [1, 2, 3, 4], "b": 1}),
            json!({"a": null, "b": 2}),
            json!({"a": "foo", "c": null}),
            json!(null),
            json!([42, 47, 55]),
            json!([]),
            json!("a"),
            json!(""),
            json!("b"),
            json!(true),
            json!(false),
            json!(42),
            json!(37.37),
        ]
        .iter()
        .map(Json::to_string)
        .collect();
        got.sort();
        want.sort();
        check(got == want, || format!("want {want:?}, got {got:?}"))
    });
    to_arrow.module = "test_client";
    v.push(to_arrow.notimpl(&["clickhouse", "impala"]));
    v
}
