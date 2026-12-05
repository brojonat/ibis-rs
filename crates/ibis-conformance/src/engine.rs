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

    // NaN filled like a NULL: where NaN is NULL, which is SQLite (as in
    // Ibis, whose test expects what pandas's `fillna` does).
    v.push(
        test("test_column_fill_null[nan_col]", |b, target| {
            let missing = || col("missing");
            let t = target.fx.alltypes.mutate([lit(f64::NAN).cast(DataType::Float64).name("missing")])?;
            let got = rows(b, &t.select([missing().fill_null(0.0).name("missing")])?)?;
            let other = got.iter().find(|row| row[..] != [Value::Float(0.0)]);
            check(other.is_none() && !got.is_empty(), || format!("{} rows, one of them {other:?}", got.len()))
        })
        .notimpl(&["duckdb", "polars", "postgres", "mysql", "clickhouse", "trino", "spark", "impala"]),
    );

    // A timestamp cast to an integer where that can fail: the seconds
    // since 1970 on ClickHouse and Impala, NULL or an error elsewhere (as
    // in Ibis, which has `test_try_cast_null` for the engines that say
    // NULL; its Spark timestamp is the kind with a zone, which does cast,
    // and its Impala says NULL where this one counts).
    v.push(
        test("test_try_cast[2023-01-01 00:00:00-int-1672531200]", |b, target| {
            let seconds = timestamp("2023-01-01 00:00:00").try_cast(DataType::Int64);
            let got = rows(b, &target.fx.alltypes.select([seconds.name("tmp")])?.limit(1, 0))?;
            check(got == [[Value::Int(1_672_531_200)]], || format!("want 1672531200, got {got:?}"))
        })
        .notimpl(&["duckdb", "sqlite", "polars", "postgres", "mysql", "trino", "spark"]),
    );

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

    // The SHA-256 of a string as bytes: of the digits `0` to `9`, which
    // are the first ten values of the column. (Ibis has it on ClickHouse
    // alone of these engines; the digests are Python's `hashlib`'s.)
    // Impala computes them, and its client reads bytes as text, which
    // these are not.
    v.push(
        test("test_hashbytes", |b, target| {
            let digests = [
                "5feceb66ffc86f38d952786c6d696c79c2dbc239dd4e91b46729d73a27fb57e9",
                "6b86b273ff34fce19d6b804eff5a3f5747ada4eaa22f1d49c01e52ddb7875b4b",
                "d4735e3a265e16eee03f59718b9b5d03019c07d8b6c51f90da3a666eec13ab35",
                "4e07408562bedb8b60ce05c1decfe3ad16b72230967de01f640b7e4729b49fce",
                "4b227777d4dd1fc61c6f884f48641d02b4d121d3fd328cb08b5531fcacdabf8a",
                "ef2d127de37b942baad06145e54b0c619a1f22327b2ebbcfbec78f5564afe39d",
                "e7f6c011776e8db7cd330b54174fd76f7d0216b612387a5ffcfb81e6f0919683",
                "7902699be42c8a8e46fbbb4501726517e86b22c56a189f7625a6da49081b2451",
                "2c624232cdd221771294dfbb310aca000a0df6ac8b66b696d90ef06fdefb64a3",
                "19581e27de7ced00ff1ce50b2047e7a567c76b1cbaebabe5ef03f7c3017bb5b7",
            ];
            let t = &target.fx.alltypes;
            let hashed =
                t.filter([col("id").lt(10)])?.order_by(["id"])?.select([col("string_col").hashbytes().name("h")])?;
            let got: Vec<String> = rows(b, &hashed)?
                .iter()
                .map(|row| match &row[0] {
                    Value::Binary(bytes) => bytes.iter().map(|byte| format!("{byte:02x}")).collect(),
                    other => format!("{other:?}"),
                })
                .collect();
            check(got == digests, || format!("want the ten digests, got {got:?}"))
        })
        .notimpl(&["sqlite", "polars", "impala"]),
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
    // A sample has the table's columns and no more than its rows, by row
    // or by block of storage (where an engine samples blocks; by row
    // elsewhere, as in Ibis).
    let methods = [("subquery-row", true, false), ("table-row", false, false)];
    let blocks = [("subquery-block", true, true), ("table-block", false, true)];
    for (id, filtered, block) in methods.into_iter().chain(blocks) {
        let run = move |b: &dyn Backend, target: &Target| {
            let t = target.fx.alltypes.clone();
            let t = if filtered { t.filter([col("int_col").ge(2)])? } else { t };
            let total = rows(b, &t.aggregate([count().name("n")])?)?;
            let sample = t.sample_with(0.1, Sampling { block, seed: None })?;
            check(sample.schema() == t.schema(), || format!("the sample's columns are {}", sample.schema()))?;
            let drawn = rows(b, &sample)?.len() as i64;
            check(matches!(total[..], [ref row] if matches!(row[..], [Value::Int(n)] if drawn <= n)), || {
                format!("{drawn} rows drawn from {total:?}")
            })
        };
        v.push(test(&format!("test_sample[{id}]"), run).notimpl(no_random));
    }
    // With a seed the same rows come back each time: on DuckDB, and on
    // Postgres for a stored table (as in Ibis). No other engine takes one.
    v.push(
        test("test_sample_with_seed", |b, target| {
            let sample = target.fx.alltypes.sample_with(0.1, Sampling { block: false, seed: Some(1234) })?;
            let (first, second) = (rows(b, &sample)?, rows(b, &sample)?);
            check(!first.is_empty() && first == second, || {
                format!("want the same rows twice, got {} and {}", first.len(), second.len())
            })
        })
        .notimpl(&["sqlite", "polars", "mysql", "clickhouse", "trino", "spark", "impala"]),
    );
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

    // Pivots. `pivot_longer` stacks x, y and z of the diamonds: three rows
    // for each. (Ibis unnests an array of structs, which SQLite, MySQL and
    // Impala have not got; ibis-rs unions, so it runs on all nine.)
    v.push(test("test_pivot_longer", |b, target| {
        let diamonds = &target.fx.diamonds;
        let long = diamonds.pivot_longer(&["x", "y", "z"], "pos", "xyz")?;
        let names: Vec<&str> = long.schema().names().collect();
        let want = ["carat", "cut", "color", "clarity", "depth", "table", "price", "pos", "xyz"];
        check(names == want, || format!("want the columns {want:?}, got {names:?}"))?;
        let counted = |t: &Table| rows(b, &t.aggregate([count().name("n")])?);
        let (stacked, before) = (counted(&long)?, counted(diamonds)?);
        let tripled = matches!((&stacked[0][0], &before[0][0]), (Value::Int(n), Value::Int(m)) if *n == 3 * m);
        check(tripled, || format!("want three rows for each of {before:?}, got {stacked:?}"))
    }));
    // `pivot_wider` takes the names of the new columns: Ibis runs a query
    // for them while it builds the expression, and here the test does.
    v.push(test("test_pivot_wider", |b, target| {
        let diamonds = &target.fx.diamonds;
        let strings = |t: Table| -> Result<Vec<String>> {
            Ok(rows(b, &t)?
                .into_iter()
                .filter_map(|r| if let Value::String(s) = &r[0] { Some(s.clone()) } else { None })
                .collect())
        };
        let cuts = strings(diamonds.select(["cut"])?.distinct().order_by(["cut"])?)?;
        let mean = diamonds.group_by(["cut", "color"]).agg([col("carat").mean().name("carat")])?;
        let wide = mean.pivot_wider(&["color"], "cut", cuts.clone(), col("carat").mean())?;
        let names: Vec<String> = wide.schema().names().map(String::from).collect();
        let want = [vec!["color".to_string()], cuts].concat();
        check(names == want, || format!("want the columns {want:?}, got {names:?}"))?;
        let (got, colors) = (rows(b, &wide)?.len(), strings(diamonds.select(["color"])?.distinct())?.len());
        check(got == colors, || format!("want a row for each of {colors} colors, got {got}"))
    }));
    // With no id columns the result is one row. (The pytest ids are three
    // spellings of "no columns" in Python: `s.none()`, `[]`, `s.cols()`.)
    for id in ["none", "empty", "cols"] {
        v.push(test(&format!("test_pivot_wider_empty_id_columns[{id}]"), |b, _| {
            let actual = [0, 1, 1, 0, 0, 1, 0, 0, 0, 1];
            let prediction = [1, 0, 0, 1, 0, 0, 0, 0, 0, 1];
            let data: Vec<Vec<Value>> =
                (0..10).map(|i| vec![Value::Int(i as i64), Value::Int(actual[i]), Value::Int(prediction[i])]).collect();
            let t = Table::from_rows(&["id", "actual", "prediction"], &data)?;
            let is = |a: i64, p: i64| col("actual").eq(lit(a)).and(col("prediction").eq(lit(p)));
            let outcome = ibis_core::prelude::cases(
                [(is(0, 0), lit("TN")), (is(0, 1), lit("FP")), (is(1, 0), lit("FN")), (is(1, 1), lit("TP"))],
                None,
            );
            let wide = t.mutate([outcome.name("outcome")])?.pivot_wider(
                &[],
                "outcome",
                ["FN", "FP", "TN", "TP"],
                col("outcome").count(),
            )?;
            let names: Vec<&str> = wide.schema().names().collect();
            check(names == ["FN", "FP", "TN", "TP"], || format!("the columns are {names:?}"))?;
            let got = rows(b, &wide)?;
            let want = [[3, 2, 4, 1].map(Value::Int)];
            check(got == want, || format!("want {want:?}, got {got:?}"))
        }));
    }
    // no aggregate that takes any one value (as in Ibis)
    v.push(
        test("test_simple_pivot_wider", |b, _| {
            let t = Table::from_rows(
                &["outcome", "counted"],
                &[vec!["yes".into(), 3.into()], vec!["no".into(), 4.into()]],
            )?;
            let wide = t.pivot_wider(&[], "outcome", ["no", "yes"], col("counted").arbitrary())?;
            let got = rows(b, &wide)?;
            check(got == [[Value::Int(4), Value::Int(3)]], || format!("want no: 4 and yes: 3, got {got:?}"))
        })
        .notimpl(&["mysql", "impala"]),
    );

    // A table about a table: a row for each column.
    let strings_of = |got: &[Vec<Value>], i: usize| -> Vec<String> {
        got.iter().filter_map(|r| if let Value::String(s) = &r[i] { Some(s.clone()) } else { None }).collect()
    };
    let wide = || -> Result<(Vec<String>, Table)> {
        let names: Vec<String> = (0..129).map(|i| format!("col_{i}")).collect();
        let refs: Vec<&str> = names.iter().map(String::as_str).collect();
        let t = Table::from_rows(&refs, &[vec![Value::Int(0); 129], vec![Value::Int(1); 129]])?;
        Ok((names, t))
    };
    // Spark plans a union of 129 queries in more memory than the test
    // server's heap of 1.5 GB (so does a plain `UNION ALL` of that many
    // written by hand), and the server dies of it: Spark is not asked.
    let too_wide_for = |b: &dyn Backend| match b.name() {
        "spark" => Err(Error::Unsupported { backend: "spark".into(), op: "a union of 129 queries".into() }),
        _ => Ok(()),
    };
    v.push(test("test_table_info", move |b, target| {
        let t = &target.fx.alltypes;
        let info = t.info()?;
        let columns: Vec<&str> = info.schema().names().collect();
        let want = ["name", "type", "nullable", "nulls", "non_nulls", "null_frac", "pos"];
        check(columns == want, || format!("want the columns {want:?}, got {columns:?}"))?;
        let names = strings_of(&rows(b, &info)?, 0);
        check(t.schema().names().eq(names.iter().map(String::as_str)), || format!("the rows are of {names:?}"))
    }));
    // more columns than an int8 position counts
    v.push(
        test("test_table_info_large", move |b, _| {
            too_wide_for(b)?;
            let (names, t) = wide()?;
            let info = t.info()?;
            let pos = info.schema().field("pos").map(|f| f.dtype.clone());
            check(pos == Some(DataType::Int16), || format!("pos is {pos:?}"))?;
            let got = strings_of(&rows(b, &info)?, 0);
            check(got == names, || format!("want col_0 to col_128 in order, got {got:?}"))
        })
        .notimpl(&["spark"]),
    );
    let stats = ["mean", "std", "min", "p25", "p50", "p75", "max"];
    let head = ["name", "pos", "type", "count", "nulls", "unique"];
    for (id, numeric, string) in [("all_cols", true, true), ("numeric_col", true, false), ("string_col", false, true)] {
        // no quantile on SQLite, MySQL, Trino and Impala; no mode on MySQL,
        // ClickHouse, Trino, Spark and Impala (as in Ibis)
        let missing: &[&str] = match (numeric, string) {
            (true, true) => &["sqlite", "mysql", "clickhouse", "trino", "spark", "impala"],
            (true, false) => &["sqlite", "mysql", "trino", "impala"],
            _ => &["mysql", "clickhouse", "trino", "spark", "impala"],
        };
        let run = move |b: &dyn Backend, target: &Target| {
            let t = &target.fx.alltypes;
            let of_type: Vec<&str> = t
                .schema()
                .fields
                .iter()
                .filter(|f| {
                    (numeric && string) || (numeric && f.dtype.is_numeric()) || (string && f.dtype == DataType::String)
                })
                .map(|f| f.name.as_str())
                .collect();
            let some = t.select(of_type.clone())?;
            let described = some.describe()?;
            let mut want: Vec<&str> = head.to_vec();
            want.extend(string.then_some("mode"));
            want.extend(stats.iter().filter(|_| numeric));
            want.sort();
            let mut columns: Vec<&str> = described.schema().names().collect();
            columns.sort();
            check(columns == want, || format!("want the columns {want:?}, got {columns:?}"))?;
            // a row for each column that has statistics: not the timestamp
            let mut want: Vec<&str> = some
                .schema()
                .fields
                .iter()
                .filter(|f| f.dtype.is_numeric() || matches!(f.dtype, DataType::String | DataType::Boolean))
                .map(|f| f.name.as_str())
                .collect();
            want.sort();
            let mut names = strings_of(&rows(b, &described)?, 0);
            names.sort();
            check(names == want, || format!("want rows of {want:?}, got {names:?}"))
        };
        v.push(test(&format!("test_table_describe[{id}]"), run).notimpl(missing));
    }
    // no quantile (as in Ibis); Spark as above
    v.push(
        test("test_table_describe_large", move |b, _| {
            too_wide_for(b)?;
            let (mut names, t) = wide()?;
            let described = t.describe()?;
            let pos = described.schema().field("pos").map(|f| f.dtype.clone());
            check(pos == Some(DataType::Int16), || format!("pos is {pos:?}"))?;
            let mut got = strings_of(&rows(b, &described)?, 0);
            got.sort();
            names.sort();
            check(got == names, || format!("want col_0 to col_128, got {got:?}"))
        })
        .notimpl(&["sqlite", "mysql", "trino", "impala", "spark"]),
    );
    v.push(
        test("test_table_describe_with_multiple_decimal_columns", |b, _| {
            let t = Table::from_rows(
                &["a", "b"],
                &[vec![1.into(), 4.into()], vec![2.into(), 5.into()], vec![3.into(), 6.into()]],
            )?;
            let decimal = |precision| DataType::Decimal { precision, scale: 2 };
            let t = t.select([col("a").cast(decimal(21)).name("a"), col("b").cast(decimal(20)).name("b")])?;
            let got = rows(b, &t.describe()?)?.len();
            check(got == 2, || format!("want a row for each of two columns, got {got}"))
        })
        // no quantile; ClickHouse has none of a decimal (as in Ibis)
        .notimpl(&["sqlite", "mysql", "clickhouse", "trino", "impala"]),
    );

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
    for (id, lazy) in [("False", false), ("True", true)] {
        v.push(test(&format!("test_memtable_construct_from_polars[{id}]"), move |b, _| {
            use ibis_polars::polars::prelude::{IntoLazy, df};
            let frame = df!(
                "a" => ["a", "b", "c"],
                "b" => [1i64, 2, 3],
                "c" => [1.0, 2.0, 3.0],
                "d" => [None, Some("b"), None],
            )
            .map_err(|e| Error::Other(e.to_string()))?;
            let t = if lazy { ibis_polars::memtable(frame.lazy())? } else { ibis_polars::memtable(frame)? };
            let types = t.schema().to_string();
            check(types == "a: string, b: int64, c: float64, d: string", || format!("the columns are {types}"))?;
            let row = |a: &str, b: i64, d: Option<&str>| {
                vec![a.into(), Value::Int(b), Value::Float(b as f64), d.map_or(Value::Null, Value::from)]
            };
            let want = [row("a", 1, None), row("b", 2, Some("b")), row("c", 3, None)];
            let got = rows(b, &t.order_by(["a"])?)?;
            check(got == want, || format!("want {want:?}, got {got:?}"))
        }));
    }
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
