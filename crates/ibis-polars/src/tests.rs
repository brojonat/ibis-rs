use arrow_array::types::ArrowPrimitiveType;
use ibis_core::convert::{batch_to_rows, rows_to_batch};
use ibis_core::prelude::*;
use ibis_core::{Bound, Error, Field, Frame, Result, Schema, Value};
use polars::prelude as pl;
use polars::prelude::NamedFrom;

use crate::Polars;

fn orders() -> Result<(Polars, Table)> {
    let df = pl::DataFrame::new(
        4,
        vec![
            pl::Series::new("region".into(), ["eu", "eu", "us", "us"]).into(),
            pl::Series::new("amount".into(), [50i32, 150, 200, 300]).into(),
        ],
    )
    .unwrap();
    let con = Polars::new();
    con.register("orders", df)?;
    let t = con.table("orders")?;
    Ok((con, t))
}

#[test]
fn registered_dataframe_has_the_ibis_schema() -> Result<()> {
    let (con, t) = orders()?;
    assert_eq!(t.schema().to_string(), "region: string, amount: int32");
    assert_eq!(con.list_tables()?, ["orders"]);
    Ok(())
}

#[test]
fn results_come_back_in_ibis_types() -> Result<()> {
    let (con, t) = orders()?;
    // Ibis: sum(int32) is int64 and int / int is float64, whatever Polars would infer
    let expr = t
        .group_by(["region"])
        .agg([col("amount").sum().name("total"), (col("amount").max() / 2).name("half")])?
        .order_by([desc("total")])?;
    assert_eq!(expr.schema().to_string(), "region: string, total: int64, half: float64");
    let batch = &con.execute(&expr)?[0];
    assert_eq!(batch.schema().field(1).data_type(), &arrow_array::types::Int64Type::DATA_TYPE);
    let total = batch.column(1).as_any().downcast_ref::<arrow_array::Int64Array>().unwrap();
    assert_eq!(total.values(), &[500, 200]);
    let half = batch.column(2).as_any().downcast_ref::<arrow_array::Float64Array>().unwrap();
    assert_eq!(half.values(), &[150.0, 75.0]);
    Ok(())
}

#[test]
fn lazy_hands_back_a_polars_query() -> Result<()> {
    let (con, t) = orders()?;
    let lf = con.lazy(&t.filter([col("amount").gt(lit(100))])?)?;
    assert_eq!(lf.collect().unwrap().height(), 3);
    Ok(())
}

#[test]
fn an_op_polars_cannot_run_is_reported_as_unsupported() -> Result<()> {
    let (con, t) = orders()?;
    // a RANGE frame, which the backend does not translate
    let mut w = WindowSpec::new().order_by([asc("amount")]);
    w.frame = Some(Frame { rows: false, start: Bound::Preceding(1), end: Bound::CurrentRow, unit: None });
    let expr = t.select([col("amount").sum().over(w).name("s")])?;
    match con.execute(&expr) {
        Err(Error::Unsupported { backend, .. }) => assert_eq!(backend, "polars"),
        other => panic!("expected Unsupported, got {other:?}"),
    }
    Ok(())
}

/// `id`, an array `xs`, a second array `ys`, a struct `s` and a map `m`,
/// with a NULL in each nested column.
fn nested() -> Result<(Polars, Table)> {
    let t = |s: &str| s.parse::<DataType>();
    let schema = Schema::new(vec![
        Field::new("id", DataType::Int64),
        Field::new("xs", t("array<int64>")?),
        Field::new("ys", t("array<string>")?),
        Field::new("s", t("struct<a: int64, b: string>")?),
        Field::new("m", t("map<string, int64>")?),
        Field::new("k", DataType::String),
    ]);
    let ints = |v: &[i64]| Value::Array(v.iter().map(|i| Value::Int(*i)).collect());
    let strs = |v: &[&str]| Value::Array(v.iter().map(|s| Value::from(*s)).collect());
    let pair = |a: i64, b: &str| Value::Struct(vec![("a".into(), a.into()), ("b".into(), b.into())]);
    let map = |v: &[(&str, i64)]| Value::Map(v.iter().map(|(k, v)| (Value::from(*k), Value::Int(*v))).collect());
    let rows = vec![
        vec![1.into(), ints(&[3, 1, 2]), strs(&["a", "b"]), pair(1, "x"), map(&[("a", 1), ("b", 2)]), "b".into()],
        vec![2.into(), ints(&[]), strs(&["c"]), Value::Null, map(&[]), "a".into()],
        vec![3.into(), Value::Null, Value::Null, pair(3, "z"), Value::Null, "a".into()],
        vec![4.into(), ints(&[7]), strs(&["d", "e", "f"]), pair(4, "w"), map(&[("a", 9)]), Value::Null],
    ];
    let con = Polars::new();
    con.create_table("nested", &[rows_to_batch(&schema, &rows)?])?;
    let t = con.table("nested")?;
    Ok((con, t))
}

fn rows(con: &Polars, t: &Table) -> Result<Vec<Vec<Value>>> {
    let mut out = vec![];
    for batch in con.execute(t)? {
        out.extend(batch_to_rows(&batch)?);
    }
    Ok(out)
}

/// One column of a query, each value printed as Rust prints it.
fn column(con: &Polars, t: &Table) -> Result<Vec<String>> {
    Ok(rows(con, t)?.into_iter().map(|mut r| format!("{:?}", r.remove(0))).collect())
}

#[test]
fn nested_columns_are_stored_and_read_back() -> Result<()> {
    let (con, t) = nested()?;
    assert_eq!(
        t.schema().to_string(),
        "id: int64, xs: array<int64>, ys: array<string>, s: struct<a: int64, b: string>, m: map<string, int64>, k: string"
    );
    let got = rows(&con, &t)?;
    assert_eq!(got[0][1], Value::Array(vec![3.into(), 1.into(), 2.into()]));
    assert_eq!(got[0][3], Value::Struct(vec![("a".into(), 1.into()), ("b".into(), "x".into())]));
    assert_eq!(got[0][4], Value::Map(vec![("a".into(), 1.into()), ("b".into(), 2.into())]));
    assert_eq!(got[1][1], Value::Array(vec![]));
    assert_eq!(got[1][3], Value::Null);
    assert_eq!(got[1][4], Value::Map(vec![]));
    assert_eq!((&got[2][1], &got[2][2], &got[2][4]), (&Value::Null, &Value::Null, &Value::Null));
    Ok(())
}

#[test]
fn array_ops_polars_has_expressions_for() -> Result<()> {
    let (con, t) = nested()?;
    let q = t.select([
        col("xs").length().name("n"),
        col("xs").at(-1).name("last"),
        col("xs").sort().name("sorted"),
        col("xs").sums().name("total"),
        col("xs").contains(7).name("has7"),
        col("s").field("b").name("b"),
    ])?;
    let got = rows(&con, &q)?;
    assert_eq!(
        got[0],
        vec![3.into(), 2.into(), Value::Array(vec![1.into(), 2.into(), 3.into()]), 6.into(), false.into(), "x".into()]
    );
    // an empty array: no last element, nothing to sum
    assert_eq!(got[1], vec![0.into(), Value::Null, Value::Array(vec![]), Value::Null, false.into(), Value::Null]);
    assert!(got[2].iter().take(5).all(Value::is_null));
    Ok(())
}

#[test]
fn ops_without_a_polars_expression_run_row_by_row_on_columns() -> Result<()> {
    let (con, t) = nested()?;
    // every argument is a column, none a literal
    let zipped = column(&con, &t.select([col("xs").zip([col("ys")]).name("z")])?)?;
    assert_eq!(
        zipped[3],
        r#"Array([Struct([("f1", Int(7)), ("f2", String("d"))]), Struct([("f1", Null), ("f2", String("e"))]), Struct([("f1", Null), ("f2", String("f"))])])"#
    );
    assert_eq!(zipped[2], "Null");
    let looked_up = column(&con, &t.select([col("m").get(col("k")).name("v")])?)?;
    assert_eq!(looked_up, ["Int(2)", "Null", "Null", "Null"]);
    let has = column(&con, &t.select([col("m").contains(col("k")).name("v")])?)?;
    assert_eq!(has, ["Bool(true)", "Bool(false)", "Null", "Null"]);
    let position = column(&con, &t.select([col("xs").index(col("id") + 1).name("p")])?)?;
    assert_eq!(position, ["Int(2)", "Int(-1)", "Null", "Int(-1)"]);
    // no rows: nothing to compute, and no error
    let none = t.filter([col("id").gt(lit(100))])?.select([col("xs").zip([col("ys")]).name("z")])?;
    assert!(rows(&con, &none)?.is_empty());
    Ok(())
}

#[test]
fn lambdas_see_the_element_and_its_position() -> Result<()> {
    let (con, t) = nested()?;
    let q = t.select([
        col("xs").map(|x| x * 10).name("tens"),
        col("xs").filter(|x| x.gt(lit(1))).name("big"),
        col("xs").map_with_index(|x, i| x + i).name("shifted"),
    ])?;
    let got = rows(&con, &q)?;
    let ints = |v: &[i64]| Value::Array(v.iter().map(|i| Value::Int(*i)).collect());
    assert_eq!(got[0], vec![ints(&[30, 10, 20]), ints(&[3, 2]), ints(&[3, 2, 4])]);
    assert_eq!(got[1], vec![ints(&[]), ints(&[]), ints(&[])]);
    assert_eq!(got[2], vec![Value::Null, Value::Null, Value::Null]);
    // Polars evaluates the function inside the list, where no column is visible
    let captured = t.select([col("xs").map(|x| x + col("id")).name("y")])?;
    assert!(matches!(con.execute(&captured), Err(Error::Unsupported { .. })));
    Ok(())
}

#[test]
fn unnest_explodes_rows() -> Result<()> {
    let (con, t) = nested()?;
    let elements = column(&con, &t.select([col("xs").unnest().name("x")])?)?;
    assert_eq!(elements, ["Int(3)", "Int(1)", "Int(2)", "Int(7)"]);
    // inside an expression, and next to another column
    let q = t.select([col("id"), (col("xs").unnest() * 2).name("x")])?;
    assert_eq!(rows(&con, &q)?.last(), Some(&vec![4.into(), 14.into()]));
    let kept = t.select([col("id"), col("xs")])?.unnest("xs", Some("pos"), true)?;
    let got = rows(&con, &kept)?;
    assert_eq!(got.len(), 6);
    assert_eq!(got[1], vec![1.into(), 1.into(), 1.into()]);
    assert_eq!(got[3], vec![2.into(), Value::Null, Value::Null]);
    assert_eq!(got[4], vec![3.into(), Value::Null, Value::Null]);
    Ok(())
}

#[test]
fn collect_gathers_a_group_into_an_array() -> Result<()> {
    let (con, t) = nested()?;
    let grouped = t.group_by(["k"]).agg([col("id").collect().name("ids")])?.order_by([asc("k")])?;
    let ints = |v: &[i64]| Value::Array(v.iter().map(|i| Value::Int(*i)).collect());
    let got = rows(&con, &grouped)?;
    assert!(got.contains(&vec!["a".into(), ints(&[2, 3])]));
    assert!(got.contains(&vec!["b".into(), ints(&[1])]));
    let whole = rows(&con, &t.aggregate([col("id").collect().name("ids")])?)?;
    assert_eq!(whole, [vec![ints(&[1, 2, 3, 4])]]);
    // SQL: an aggregate of no rows is NULL
    let none = rows(&con, &t.filter([col("id").gt(lit(100))])?.aggregate([col("id").collect().name("ids")])?)?;
    assert_eq!(none, [vec![Value::Null]]);
    // in an order, each value once: a sort Polars must not optimize away
    let ordered = col("k").collect().distinct().order_by([col("k").desc()]);
    let strings = |v: &[&str]| Value::Array(v.iter().map(|s| Value::from(*s)).collect());
    assert_eq!(rows(&con, &t.aggregate([ordered.name("ks")])?)?, [vec![strings(&["b", "a"])]]);
    let ordered = col("id").collect().order_by([col("id").desc()]).include_null();
    assert_eq!(rows(&con, &t.aggregate([ordered.name("ids")])?)?, [vec![ints(&[4, 3, 2, 1])]]);
    let last = col("id").last().order_by([col("id").desc()]);
    assert_eq!(rows(&con, &t.aggregate([last.name("id"), nunique().name("n")])?)?, [vec![1.into(), 4.into()]]);
    Ok(())
}

#[test]
fn a_view_is_a_named_query() -> Result<()> {
    let (con, t) = orders()?;
    con.create_view("big", &t.filter([col("amount").gt(lit(100))])?, false)?;
    assert_eq!(con.list_tables()?, ["big", "orders"]);
    assert_eq!(rows(&con, &con.table("big")?)?.len(), 3);
    // a view reads its table when it is queried
    con.insert("orders", &con.execute(&t)?, false)?;
    assert_eq!(rows(&con, &con.table("big")?)?.len(), 6);
    assert!(con.create_view("big", &t, false).is_err());
    assert!(con.create_view("orders", &t, true).is_err());
    con.create_view("big", &t, true)?;
    assert_eq!(rows(&con, &con.table("big")?)?.len(), 8);
    con.drop_view("big", false)?;
    assert!(con.drop_view("big", false).is_err());
    con.drop_view("big", true)?;
    assert_eq!(con.list_tables()?, ["orders"]);
    Ok(())
}

#[test]
fn create_table_without_overwrite_keeps_a_table_that_is_there() -> Result<()> {
    let (con, t) = orders()?;
    let data = con.execute(&t)?;
    assert!(con.create_table_with("orders", t.schema(), &data, CreateOptions::default()).is_err());
    con.create_table_with("orders", t.schema(), &[], CreateOptions::REPLACE)?;
    assert!(rows(&con, &con.table("orders")?)?.is_empty());
    // a query that reads the table it replaces
    con.insert("orders", &data, false)?;
    con.create_table_from("orders", &t.filter([col("amount").gt(lit(100))])?, CreateOptions::REPLACE)?;
    assert_eq!(rows(&con, &con.table("orders")?)?.len(), 3);
    Ok(())
}

#[test]
fn sql_is_a_table_other_operations_run_on() -> Result<()> {
    let (con, t) = orders()?;
    con.create_view("big", &t.filter([col("amount").gt(lit(100))])?, false)?;
    let totals = con.sql("SELECT region, SUM(amount) AS total FROM orders GROUP BY region;")?;
    assert_eq!(totals.schema().to_string(), "region: string, total: int32");
    let top = totals.filter([col("total").gt(lit(200))])?.select([col("region")])?;
    assert_eq!(rows(&con, &top)?, [vec![Value::from("us")]]);
    // a view is a table to the query, and a query that does not parse is an error
    assert_eq!(rows(&con, &con.sql("SELECT amount FROM big")?)?.len(), 3);
    assert!(con.sql("SELECT nope FROM orders").is_err());
    assert!(con.sql("not sql").is_err());
    // an aliased expression is a table to the query run over it
    let eu = t.filter([col("region").eq(lit("eu"))])?.alias("eu");
    let n = con.sql_over(&eu, "SELECT COUNT(*) AS n FROM eu")?;
    assert_eq!(rows(&con, &n)?, rows(&con, &eu.aggregate([count().name("n")])?)?);
    assert!(con.sql("SELECT * FROM eu").is_err());
    Ok(())
}

#[test]
fn a_mean_of_decimals_is_their_exact_sum_over_how_many() -> Result<()> {
    let price = DataType::Decimal { precision: 7, scale: 2 };
    let schema = Schema::of(&[("item", DataType::String), ("price", price.clone())]);
    // two means that fall on a half (259.775, 37.285), and one that is a third
    let sales: Vec<Vec<Value>> =
        [("a", 259.20), ("a", 260.35), ("b", 37.28), ("b", 37.29), ("c", 0.10), ("c", 0.10), ("c", 0.11)]
            .iter()
            .map(|(item, price)| vec![Value::from(*item), Value::Float(*price)])
            .collect();
    let con = Polars::new();
    con.create_table("sales", &[rows_to_batch(&schema, &sales)?])?;
    let t = con.table("sales")?;
    let means = t.group_by(["item"]).agg([col("price").mean().name("mean"), col("price").sum().name("total")])?;
    assert_eq!(means.schema().field("mean").map(|f| f.dtype.clone()), Some(price));
    let got = rows(&con, &means.order_by(["item"])?)?;
    // a half goes to the even digit, as it does in a result of Python Ibis's
    let want = [("a", 259.78, 519.55), ("b", 37.28, 74.57), ("c", 0.10, 0.31)];
    let want: Vec<Vec<Value>> = want.iter().map(|(i, m, s)| vec![Value::from(*i), (*m).into(), (*s).into()]).collect();
    assert_eq!(got, want);
    Ok(())
}

#[test]
fn a_result_is_cut_into_batches_of_a_size() -> Result<()> {
    let (con, t) = orders()?;
    let sizes = |max: usize| -> Result<Vec<usize>> {
        Ok(con.execute_chunked(&t, max)?.iter().map(|batch| batch.num_rows()).collect())
    };
    assert_eq!(sizes(3)?, [3, 1]);
    assert_eq!(sizes(4)?, [4]);
    assert_eq!(sizes(100)?, [4]);
    assert!(con.execute_chunked(&t, 0).is_err());
    Ok(())
}

/// 22 significant digits, where a float holds 15 to 17.
const WIDE: i128 = 1_234_567_890_123_456_789_012;

#[test]
fn a_decimal_wider_than_a_float_comes_out_exact() -> Result<()> {
    let text = pl::Series::new("d".into(), ["12345678901234567890.12"]);
    let d = text.cast(&pl::DataType::Decimal(38, 2)).unwrap();
    let con = Polars::new();
    con.register("wide", pl::DataFrame::new(1, vec![d.into()]).unwrap())?;
    let batch = &con.execute(&con.table("wide")?)?[0];
    let got = batch.column(0).as_any().downcast_ref::<arrow_array::Decimal128Array>().unwrap();
    assert_eq!((got.value(0), got.precision(), got.scale()), (WIDE, 38, 2));
    Ok(())
}

#[test]
fn a_decimal_wider_than_a_float_goes_in_exact() -> Result<()> {
    let d = arrow_array::Decimal128Array::from(vec![Some(WIDE), None]).with_precision_and_scale(38, 2)?;
    let batch = arrow_array::RecordBatch::try_from_iter([("d", std::sync::Arc::new(d) as arrow_array::ArrayRef)])?;
    let con = Polars::new();
    con.create_table("wide", &[batch])?;
    let df = con.lazy(&con.table("wide")?)?.collect().unwrap();
    let text = df.column("d").unwrap().cast(&pl::DataType::String).unwrap();
    let text = text.str().unwrap();
    assert_eq!((text.get(0), text.get(1)), (Some("12345678901234567890.12"), None));
    Ok(())
}

#[test]
fn a_table_of_several_batches_and_chunks_reads_back_in_order() -> Result<()> {
    let schema = Schema::new(vec![Field::new("id", DataType::Int64), Field::new("s", DataType::String)]);
    let batch = |from: i64| {
        let row = |i: i64| vec![Value::Int(i), if i % 3 == 0 { Value::Null } else { Value::from(format!("s{i}")) }];
        rows_to_batch(&schema, &(from..from + 4).map(row).collect::<Vec<_>>())
    };
    let con = Polars::new();
    con.create_table("t", &[batch(0)?, batch(4)?])?;
    // a second chunk in the frame, and so in the result
    con.insert("t", &[batch(8)?], false)?;
    let got = rows(&con, &con.table("t")?)?;
    assert_eq!(got.len(), 12);
    assert_eq!(got[3], [Value::Int(3), Value::Null]);
    assert_eq!(got[10], [Value::Int(10), Value::from("s10")]);
    Ok(())
}

#[test]
fn a_column_of_every_type_reads_back_as_it_went_in() -> Result<()> {
    let utc = DataType::Timestamp { tz: Some("UTC".into()), scale: 6 };
    let naive = DataType::Timestamp { tz: None, scale: 6 };
    let money = DataType::Decimal { precision: 10, scale: 2 };
    let pair = DataType::Struct(vec![("d".into(), money.clone()), ("xs".into(), DataType::array(DataType::Int32))]);
    let of = |d: f64, xs: &[i64]| {
        Value::Struct(vec![
            ("d".into(), d.into()),
            ("xs".into(), Value::Array(xs.iter().map(|x| (*x).into()).collect())),
        ])
    };
    let texts = |v: &[&str]| Value::Array(v.iter().map(|s| Value::from(*s)).collect());
    // a type, then a value of it in each row; the last row is all NULLs
    let columns: Vec<(DataType, Value, Value)> = vec![
        (DataType::Boolean, Value::Bool(true), Value::Bool(false)),
        (DataType::Int8, Value::Int(-8), Value::Int(8)),
        (DataType::Int16, Value::Int(-16), Value::Int(16)),
        (DataType::Int32, Value::Int(-32), Value::Int(32)),
        (DataType::Int64, Value::Int(i64::MIN), Value::Int(i64::MAX)),
        (DataType::UInt8, Value::Int(0), Value::Int(255)),
        (DataType::UInt16, Value::Int(0), Value::Int(65_535)),
        (DataType::UInt32, Value::Int(0), Value::Int(4_294_967_295)),
        (DataType::UInt64, Value::Int(0), Value::Int(i64::MAX)),
        (DataType::Float32, Value::Float(0.5), Value::Float(-1.25)),
        (DataType::Float64, Value::Float(0.1), Value::Float(f64::MAX)),
        (money.clone(), Value::Float(12.34), Value::Float(-0.01)),
        (DataType::String, "".into(), "naïve".into()),
        (DataType::Uuid, "0f0e0d0c-0b0a-0908-0706-050403020100".into(), "00000000-0000-0000-0000-000000000000".into()),
        (DataType::Binary, Value::Binary(vec![0, 255]), Value::Binary(vec![])),
        (DataType::Date, Value::Date(-1), Value::Date(20_000)),
        (DataType::Time, Value::Time(1), Value::Time(86_399_999_999)),
        (naive.clone(), Value::Timestamp(-1), Value::Timestamp(1_700_000_000_123_456)),
        (utc.clone(), Value::Timestamp(-1), Value::Timestamp(1_700_000_000_123_456)),
        (DataType::array(utc), Value::Array(vec![Value::Timestamp(1), Value::Null]), Value::Array(vec![])),
        (
            DataType::array(DataType::array(DataType::String)),
            Value::Array(vec![texts(&["a", "b"]), texts(&[])]),
            Value::Array(vec![]),
        ),
        (pair.clone(), of(1.5, &[1, 2]), of(-2.25, &[])),
        (
            DataType::Map(Box::new(DataType::String), Box::new(pair)),
            Value::Map(vec![("k".into(), of(0.25, &[3]))]),
            Value::Map(vec![]),
        ),
        // the two that do not cross as Arrow
        (DataType::Interval(ibis_core::IntervalUnit::Hour), Value::Int(3), Value::Int(-3)),
        (DataType::Null, Value::Null, Value::Null),
    ];
    let fields = columns.iter().enumerate().map(|(i, (t, ..))| Field::new(format!("c{i}"), t.clone()));
    let schema = Schema::new(fields.collect());
    let rows = vec![
        columns.iter().map(|(_, a, _)| a.clone()).collect(),
        columns.iter().map(|(_, _, b)| b.clone()).collect(),
        vec![Value::Null; columns.len()],
    ];
    let went_in = rows_to_batch(&schema, &rows)?;
    let con = Polars::new();
    con.create_table("every", std::slice::from_ref(&went_in))?;
    let came_out = con.execute(&con.table("every")?)?;
    assert_eq!(came_out, [went_in]);
    Ok(())
}

#[test]
fn columns_cut_into_chunks_at_different_rows_come_out_whole() -> Result<()> {
    let two_chunks = |name: &str| {
        let mut s = pl::Series::new(name.into(), [1i64, 2]);
        s.append(&pl::Series::new(name.into(), [3i64])).unwrap();
        s
    };
    let text = pl::Series::new("b".into(), ["x", "y", "z"]);
    // a column of no type does not cross as Arrow: it is built whole, and cut where the others are
    let nulls = pl::Series::new_null("n".into(), 3);
    let con = Polars::new();
    con.register(
        "uneven",
        pl::DataFrame::new(3, vec![two_chunks("a").into(), text.into(), nulls.clone().into()]).unwrap(),
    )?;
    con.register(
        "even",
        pl::DataFrame::new(3, vec![two_chunks("a").into(), nulls.into(), two_chunks("c").into()]).unwrap(),
    )?;

    let uneven = con.execute(&con.table("uneven")?)?;
    assert_eq!(uneven.iter().map(|batch| batch.num_rows()).collect::<Vec<_>>(), [3]);
    let got = batch_to_rows(&uneven[0])?;
    assert_eq!(got[2], [Value::Int(3), Value::from("z"), Value::Null]);

    let even = con.execute(&con.table("even")?)?;
    assert_eq!(even.iter().map(|batch| batch.num_rows()).collect::<Vec<_>>(), [2, 1]);
    assert_eq!(batch_to_rows(&even[1])?, [[Value::Int(3), Value::Null, Value::Int(3)]]);
    Ok(())
}

#[test]
fn a_filter_on_the_row_itself_goes_before_a_subquery_is_matched() -> Result<()> {
    let frame = |columns: Vec<pl::Series>| {
        pl::DataFrame::new(columns[0].len(), columns.into_iter().map(Into::into).collect()).unwrap()
    };
    let con = Polars::new();
    con.register(
        "orders",
        frame(vec![
            pl::Series::new("k".into(), [1i64, 1, 2, 3]),
            pl::Series::new("s".into(), [10i64, 11, 20, 30]),
            pl::Series::new("flag".into(), ["F", "O", "F", "F"]),
        ]),
    )?;
    con.register(
        "lines",
        frame(vec![
            pl::Series::new("k".into(), [1i64, 1, 2, 3, 3]),
            pl::Series::new("s".into(), [10i64, 11, 20, 30, 31]),
        ]),
    )?;
    let (orders, lines) = (con.table("orders")?, con.table("lines")?);
    // an order that is flagged, and has a line of another supplier
    let other = (lines.col("k").eq(orders.col("k")) & lines.col("s").ne(orders.col("s"))).any();
    let expr = orders.filter([orders.col("flag").eq(lit("F")), other])?.select(["k", "s"])?.order_by(["k"])?;
    assert_eq!(rows(&con, &expr)?, [[Value::Int(1), Value::Int(10)], [Value::Int(3), Value::Int(30)]]);
    // The subquery is matched against numbered rows. With the filter under
    // the numbering it is matched against the rows the filter leaves, and
    // Polars can push the filter on down to the table.
    let plan = con.compile(&expr)?;
    let (numbering, filter) = (plan.find("ROW INDEX").unwrap(), plan.find("FILTER").unwrap());
    assert!(numbering < filter, "the filter is above the numbering:\n{plan}");
    Ok(())
}

#[test]
fn what_an_aggregate_is_taken_of_is_computed_once() -> Result<()> {
    let con = Polars::new();
    let k = pl::Series::new("k".into(), ["a", "a", "b"]);
    let x = pl::Series::new("x".into(), [Some(2i64), Some(3), None]);
    let y = pl::Series::new("y".into(), [10i64, 10, 10]);
    con.register("t", pl::DataFrame::new(3, vec![k.into(), x.into(), y.into()]).unwrap())?;
    let t = con.table("t")?;
    let product = t.col("x") * t.col("y");
    let expr = t.group_by(["k"]).agg([product.clone().sum().name("total"), product.mean().name("mean")])?;
    let expr = expr.order_by(["k"])?;
    // a sum of no values is NULL, which takes a count beside the sum
    let want =
        [vec![Value::from("a"), Value::Int(50), Value::Float(25.0)], vec![Value::from("b"), Value::Null, Value::Null]];
    assert_eq!(rows(&con, &expr)?, want);
    // ... and the product is a column by then, not worked out for each of them
    let plan = con.compile(&expr)?;
    assert_eq!(plan.matches("col(\"y\")").count(), 1, "{plan}");
    Ok(())
}

#[test]
fn a_filter_on_a_column_a_projection_passes_on_reaches_the_table() -> Result<()> {
    let (con, t) = orders()?;
    // one column computed, one passed on as it is; then a filter on the second
    let q = t.select([(t.col("amount") * lit(2)).name("double"), t.col("region")])?;
    let q = q.filter([q.col("region").eq(lit("us"))])?;
    assert_eq!(rows(&con, &q)?, [[Value::Int(400), Value::from("us")], [Value::Int(600), Value::from("us")]]);
    // Polars moves a filter below a projection when the column it reads is
    // one the projection leaves alone: not one it made, even by a cast.
    let plan = con.lazy(&q)?.describe_optimized_plan().unwrap();
    let (computed, filter) = (plan.find("WITH_COLUMNS").unwrap(), plan.find("FILTER").unwrap());
    assert!(computed < filter, "the filter is above the projection:\n{plan}");
    Ok(())
}

#[test]
fn a_like_pattern_is_anchored_only_where_it_does_not_start_or_end_with_a_percent() -> Result<()> {
    let con = Polars::new();
    let words =
        ["special requests", "a special\nlist of requests here", "requests, special", "special", "xspecial requests"];
    con.register("t", pl::DataFrame::new(5, vec![pl::Series::new("s".into(), words).into()]).unwrap())?;
    let t = con.table("t")?;
    let matching = |pattern: &str| -> Result<Vec<Value>> {
        let q = t.filter([t.col("s").like(pattern)])?;
        Ok(rows(&con, &q)?.into_iter().map(|mut r| r.remove(0)).collect())
    };
    let strs = |v: &[&str]| v.iter().map(|s| Value::from(*s)).collect::<Vec<_>>();
    assert_eq!(matching("%special%requests%")?, strs(&[words[0], words[1], words[4]]));
    assert_eq!(matching("special%requests")?, strs(&[words[0]]));
    assert_eq!(matching("special%")?, strs(&[words[0], words[3]]));
    assert_eq!(matching("%special")?, strs(&[words[2], words[3]]));
    assert_eq!(matching("%")?, strs(&words));
    // A percent at an end means anything may stand there, which a search
    // for the rest says by itself; `^.*` before it makes the search slower.
    let plan = con.compile(&t.filter([t.col("s").like("%special%requests%")])?)?;
    assert!(plan.contains("\"(?s)special.*requests\""), "{plan}");
    Ok(())
}
