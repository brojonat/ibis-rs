// SPDX-License-Identifier: Apache-2.0
// Adapted from Ibis (https://github.com/ibis-project/ibis), Copyright 2015 Ibis developers.
// Modified for ibis-rs; see NOTICE at the repository root.

//! The tests of ibis/backends/tests/test_generic.py whose answer is the
//! engine's own (a hash, the name of a type), so there is no golden result
//! to compare with: what is checked is what the Ibis test checks. The other
//! generic tests are cases with a golden (`cases/generic.rs`).

use ibis_core::convert::rows_to_batch;
use ibis_core::prelude::*;
use ibis_core::{Error, Result, Value};

use crate::Target;
use crate::client::{ClientCase, case, check, rows};

fn test(id: &str, run: impl Fn(&dyn Backend, &Target) -> Result<()> + Send + Sync + 'static) -> ClientCase {
    let mut c = case(id, run);
    c.module = "test_generic";
    c
}

pub(crate) fn cases() -> Vec<ClientCase> {
    let mut v = vec![];

    // The name each engine gives a boolean. Where there is no `typeof`
    // the Ibis test passes without asking, and so does this one.
    v.push(test("test_null_literal_typed_typeof", |b, target| {
        let want = match b.name() {
            "duckdb" | "impala" => "BOOLEAN",
            "postgres" | "trino" | "spark" => "boolean",
            // the type of a value, and the value is NULL
            "sqlite" => "null",
            "clickhouse" => "Nullable(Bool)",
            _ => "",
        };
        let t = target.fx.alltypes.select([null(DataType::Boolean).typeof_().name("tmp")])?.limit(1, 0);
        match rows(b, &t) {
            Err(Error::Unsupported { .. }) => Ok(()),
            Err(e) => Err(e),
            Ok(got) => check(got == [[Value::String(want.into())]], || format!("want {want:?}, got {got:?}")),
        }
    }));
    // MySQL and Polars have no name to give (as in Ibis)
    v.push(
        test("test_typeof", |b, target| {
            let got = rows(b, &target.fx.alltypes.select([lit(1).typeof_().name("tmp")])?.limit(1, 0))?;
            let named = matches!(got[..], [ref row] if matches!(row[..], [Value::String(ref s)] if !s.is_empty()));
            check(named, || format!("want the name of a type, got {got:?}"))
        })
        .notimpl(&["mysql", "polars"]),
    );

    // A hash is an int64, never NULL, and the same every time it is asked for.
    for dtype in ["smallint", "int", "bigint", "float", "double", "string"] {
        v.push(test(&format!("test_hash[{dtype}]"), move |b, target| {
            let t = &target.fx.alltypes;
            let hashed =
                t.select([col("id"), col(&format!("{dtype}_col")).hash().name("tmp")])?.order_by(["id"])?.limit(20, 0);
            let (first, second) = (rows(b, &hashed)?, rows(b, &hashed)?);
            let ints = first.len() == 20 && first.iter().all(|row| matches!(row[1], Value::Int(_)));
            check(ints && first == second, || format!("want 20 int64s, twice the same; got {first:?} and {second:?}"))
        }));
    }

    // Polars has no random number to give a row (as in Ibis)
    let no_random: &[&str] = &["polars"];
    v.push(
        test("test_order_by_random", |b, target| {
            let shuffled = target.fx.alltypes.filter([col("id").lt(100)])?.order_by([random()])?.limit(5, 0);
            let (first, second) = (rows(b, &shuffled)?, rows(b, &shuffled)?);
            check(first.len() == 5 && second.len() == 5 && first != second, || {
                format!("want five rows, and five others the second time; got {} and {}", first.len(), second.len())
            })
        })
        .notimpl(no_random),
    );
    // A sample has the table's columns and no more than its rows. (Ibis's
    // `method="block"` and `seed=` are not ported: `sample` draws by row.)
    for (id, filtered) in [("subquery-row", true), ("table-row", false)] {
        let run = move |b: &dyn Backend, target: &Target| {
            let t = target.fx.alltypes.clone();
            let t = if filtered { t.filter([col("int_col").ge(2)])? } else { t };
            let total = rows(b, &t.aggregate([count().name("n")])?)?;
            let sample = t.sample(0.1)?;
            check(sample.schema() == t.schema(), || format!("the sample's columns are {}", sample.schema()))?;
            let drawn = rows(b, &sample)?.len() as i64;
            check(matches!(total[..], [ref row] if matches!(row[..], [Value::Int(n)] if drawn <= n)), || {
                format!("{drawn} rows drawn from {total:?}")
            })
        };
        v.push(test(&format!("test_sample[{id}]"), run).notimpl(no_random));
    }
    v.push(
        test("test_sample_memtable", |b, _| {
            let t = Table::from_rows(&["x"], &(1..=4).map(|x| vec![Value::Int(x)]).collect::<Vec<_>>())?;
            let sample = t.sample(0.5)?;
            check(sample.schema() == t.schema(), || format!("the sample's columns are {}", sample.schema()))?;
            let drawn = rows(b, &sample)?.len();
            check(drawn <= 4, || format!("{drawn} rows drawn from 4"))
        })
        .notimpl(no_random),
    );

    // Mistakes that are reported when the expression is built: a column
    // that is not there, a fill of another type than the column's. (Ibis's
    // `how="invalid"` is not a value of `How`.)
    v.push(test("test_table_fill_null_invalid", |_, target| {
        let t = &target.fx.alltypes;
        let refused = |what: &str, made: Result<Table>| match made {
            Err(Error::Invalid(_)) => Ok(()),
            other => Err(Error::Other(format!("check failed: {what} is refused; got {other:?}"))),
        };
        refused("a fill of a column that is not there", t.fill_null([("invalid_col", Value::Float(0.0))]))?;
        refused("a number for a string column", t.select(["int_col", "string_col"])?.fill_null_with(0))?;
        refused("a string for an integer column", t.fill_null([("int_col", Value::from("oops"))]))
    }));
    v.push(test("test_drop_null_invalid", |_, target| {
        match target.fx.alltypes.drop_null(Some(&["invalid_col"]), How::Any) {
            Err(Error::Invalid(_)) => Ok(()),
            other => Err(Error::Other(format!("check failed: a column that is not there is refused; got {other:?}"))),
        }
    }));

    // One row for each value of the `on` columns of Ibis's diamonds table,
    // which has 5 cuts and 40 pairs of a clarity and a cut, each on many
    // rows: so none is left when only rows that agree with no other stay.
    // As in the Ibis test, the number of rows is what is checked.
    for (id, on) in [("one", &["cut"][..]), ("many", &["clarity", "cut"][..])] {
        for (keep_id, keep) in [("first", Keep::First), ("last", Keep::Last), ("none", Keep::None)] {
            let name = match keep {
                Keep::None => format!("test_distinct_on_keep_is_none[{id}]"),
                _ => format!("test_distinct_on_keep[{keep_id}-{id}]"),
            };
            let want = match (keep, on.len()) {
                (Keep::None, _) => 0,
                (_, 1) => 5,
                _ => 40,
            };
            let run = move |b: &dyn Backend, target: &Target| {
                let numbered = WindowSpec::new().order_by(["one"]).rows(None, Some(0));
                let t = target.fx.diamonds.mutate([lit(1).name("one")])?;
                let t = t.mutate([row_number().over(numbered).name("idx")])?;
                let got = rows(b, &t.distinct_on(on, keep)?.order_by(["idx"])?)?.len();
                check(got == want, || format!("want {want} rows, got {got}"))
            };
            // no aggregate that takes the first or the last value (as in Ibis)
            v.push(test(&name, run).notimpl(&["mysql", "impala"]));
        }
    }
    v.push(test("test_distinct_delete_duplicates_entirely", |b, _| {
        let c1 = [1, 2, 3, 6, 6].map(|x| vec![Value::Int(x)]);
        let mut got = rows(b, &Table::from_rows(&["c1"], &c1)?.distinct_on(&[], Keep::None)?)?;
        got.sort_by_key(|row| if let Value::Int(x) = row[0] { x } else { i64::MAX });
        check(got == c1[..3], || format!("want 1, 2 and 3, got {got:?}"))
    }));

    // Tables that hold their rows (Ibis `ibis.memtable`), from rows of
    // values and from Arrow data.
    v.push(test("test_memtable_bool_column", |b, _| {
        let t = Table::from_rows(&["a"], &[vec![true.into()], vec![false.into()], vec![true.into()]])?;
        let mut got = rows(b, &t.select(["a"])?)?;
        got.sort_by_key(|row| row[0] == Value::Bool(true));
        let want = [[Value::Bool(false)], [Value::Bool(true)], [Value::Bool(true)]];
        check(got == want, || format!("want one false and two trues, got {got:?}"))
    }));
    v.push(test("test_memtable_construct_from_pyarrow", |b, _| {
        let schema = Schema::of(&[
            ("a", DataType::String),
            ("b", DataType::Int64),
            ("c", DataType::Float64),
            ("d", DataType::String),
        ]);
        let row = |a: &str, b: i64, d: Option<&str>| {
            vec![a.into(), Value::Int(b), Value::Float(b as f64), d.map_or(Value::Null, Value::from)]
        };
        let want = [row("a", 1, None), row("b", 2, Some("b")), row("c", 3, None)];
        let t = memtable(vec![rows_to_batch(&schema, &want)?])?;
        check(t.schema() == &schema, || format!("want {schema}, got {}", t.schema()))?;
        let got = rows(b, &t.order_by(["a"])?)?;
        check(got == want, || format!("want {want:?}, got {got:?}"))
    }));
    v.push(test("test_simple_memtable_construct", |b, _| {
        let t = Table::from_rows(&["a"], &[vec![1.into()], vec![2.into()]])?;
        let mut got = rows(b, &t.select(["a"])?)?;
        got.sort_by_key(|row| row[0] == Value::Int(2));
        check(got == [[Value::Int(1)], [Value::Int(2)]], || format!("want 1 and 2, got {got:?}"))
    }));
    // no rows: a schema alone, and a batch of none
    for (id, with_batch) in [("list", false), ("pyarrow-table", true)] {
        v.push(test(&format!("test_empty_memtable[{id}]"), move |b, _| {
            let schema = Schema::of(&[("x", DataType::Int64)]);
            let data = if with_batch { vec![rows_to_batch(&schema, &[])?] } else { vec![] };
            let got = rows(b, &Table::in_memory(schema, data)?)?;
            check(got.is_empty(), || format!("want no rows, got {got:?}"))
        }));
    }
    // The names of a memtable's columns: the data's own, the ones given in
    // their place (Ibis `columns=`), or col0, col1, ... for rows that have
    // none. The pytest ids number the cases (df0-columns0-expected0, ...).
    let named = |names: &[&str]| -> Result<Vec<arrow_array::RecordBatch>> {
        let schema = Schema::of(&[(names[0], DataType::String), (names[1], DataType::Float64)]);
        Ok(vec![rows_to_batch(&schema, &[vec!["a".into(), 1.0.into()]])?])
    };
    let strings = || [vec![Value::from("a"), Value::from("1.0")]];
    type Named = Box<dyn Fn() -> Result<Table> + Send + Sync>;
    let naming: [(&str, Named, [&str; 2]); 5] = [
        (
            "df0-columns0-expected0",
            Box::new(move || {
                Table::in_memory(Schema::of(&[("a", DataType::String), ("b", DataType::Float64)]), named(&["d", "f"])?)
            }),
            ["a", "b"],
        ),
        // a pandas frame with no column names: rows, in Rust
        (
            "df1-columns1-expected1",
            Box::new(|| Table::from_rows(&["A", "B"], &[vec!["a".into(), 1.0.into()]])),
            ["A", "B"],
        ),
        ("df2-None-expected2", Box::new(move || memtable(named(&["c", "d"])?)), ["c", "d"]),
        ("df3-None-expected3", Box::new(move || Table::from_rows(&[], &strings())), ["col0", "col1"]),
        ("df4-columns4-expected4", Box::new(move || Table::from_rows(&["d", "e"], &strings())), ["d", "e"]),
    ];
    for (id, make, want) in naming {
        v.push(test(&format!("test_memtable_column_naming[{id}]"), move |b, _| {
            let t = make()?;
            let batches = b.execute(&t)?;
            let got: Vec<String> = batches[0].schema().fields().iter().map(|f| f.name().clone()).collect();
            check(got == want, || format!("want the columns {want:?}, got {got:?}"))
        }));
    }
    // more names than columns, or fewer, is refused when the table is made
    let mismatch: [(&str, Named); 4] = [
        (
            "df0-columns0",
            Box::new(move || Table::in_memory(Schema::of(&[("a", DataType::String)]), named(&["d", "f"])?)),
        ),
        ("df1-columns1", Box::new(|| Table::from_rows(&["A", "B", "C"], &[vec!["a".into(), 1.0.into()]]))),
        ("df2-columns2", Box::new(move || Table::from_rows(&["col0", "col1", "col2"], &strings()))),
        ("df3-columns3", Box::new(move || Table::from_rows(&["d"], &strings()))),
    ];
    for (id, make) in mismatch {
        v.push(test(&format!("test_memtable_column_naming_mismatch[{id}]"), move |_, _| match make() {
            Err(Error::Invalid(_)) => Ok(()),
            other => Err(Error::Other(format!("check failed: want the names refused, got {other:?}"))),
        }));
    }

    v
}
