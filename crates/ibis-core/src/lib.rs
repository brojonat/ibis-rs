//! ibis-core: the backend-agnostic half of ibis-rs.
//!
//! Build a query with [`Table`] and [`Expr`]; it becomes an IR tree
//! ([`Rel`]/[`Expr`]) that a [`Backend`] plugin compiles and executes.

pub mod backend;
pub mod convert;
pub mod datatypes;
pub mod error;
pub mod expr;
pub mod read;
pub mod table;
pub mod value;
#[cfg(any(feature = "parquet", feature = "csv", feature = "json", feature = "delta"))]
pub mod write;

// the crates whose option types the writers take
#[cfg(feature = "csv")]
pub use arrow_csv;
#[cfg(feature = "parquet")]
pub use parquet;

pub use backend::{Backend, Cached, CreateOptions, scratch_name};
pub use datatypes::{DataType, Field, IntervalUnit, Schema};
pub use error::{Error, Result};
pub use expr::{
    AggFunc, AggOptions, Analytic, AsTimestamp, BinaryOp, Bound, Expr, Frame, Func, IntoOperand, Lambda, Shift,
    SortKey, UnaryOp, WindowSpec,
};
pub use table::{
    AsOf, DerefMap, GroupedTable, How, JoinKind, JoinPred, Namespace, Rel, RelOp, Sampling, SetKind, Side, Staged,
    Table, memtable,
};
pub use value::Value;

/// Everything needed to write queries.
pub mod prelude {
    pub use crate::backend::{Backend, Cached, CreateOptions};
    pub use crate::datatypes::{DataType, IntervalUnit, Schema};
    pub use crate::expr::{
        Expr, WindowSpec, array, asc, cases, coalesce, col, count, date, date_from_ymd, dense_rank, desc, e, greatest,
        grouping, interval, least, lit, lit_as, map, now, null, nunique, param, pi, random, range, rank, row_number,
        rowid, struct_, time, time_from_hms, timestamp, timestamp_from_ymdhms, today, uuid,
    };
    pub use crate::table::{AsOf, How, JoinKind, Keep, Sampling, Table, memtable};
    pub use crate::value::Value;
}

#[cfg(test)]
mod tests {
    use super::prelude::*;

    fn alltypes() -> Table {
        Table::named(
            "functional_alltypes",
            Schema::of(&[
                ("id", DataType::Int32),
                ("int_col", DataType::Int32),
                ("double_col", DataType::Float64),
                ("string_col", DataType::String),
                ("timestamp_col", DataType::Timestamp { tz: None, scale: 6 }),
            ]),
        )
    }

    #[test]
    fn schema_flows_through_ops() {
        let t = alltypes()
            .filter([col("int_col").gt(2)])
            .unwrap()
            .mutate([(col("int_col") / 2).name("half")])
            .unwrap()
            .group_by(["string_col"])
            .agg([col("half").mean().name("avg"), count().name("n")])
            .unwrap();
        assert_eq!(t.schema().to_string(), "string_col: string, avg: float64, n: int64");
    }

    #[test]
    fn unknown_column_is_an_error_at_build_time() {
        let err = alltypes().filter([col("nope").gt(1)]).unwrap_err();
        assert!(err.to_string().contains("no column \"nope\""), "{err}");
    }

    #[test]
    fn ibis_semantics_in_types() {
        let s = alltypes().schema().clone();
        assert_eq!((col("int_col") / 2).dtype(&s).unwrap(), DataType::Float64);
        assert_eq!(col("double_col").ceil().dtype(&s).unwrap(), DataType::Int64);
        assert_eq!((col("string_col") + lit("a")).dtype(&s).unwrap(), DataType::String);
        assert_eq!(col("string_col").length().dtype(&s).unwrap(), DataType::Int32);
    }

    #[test]
    fn nested_types_round_trip_through_their_ibis_spelling() {
        for text in [
            "array<int64>",
            "array<array<string>>",
            "map<string, int64>",
            "struct<a: float64, b: string, c: array<int8>>",
            "struct<left join: int64, select: string>",
            "decimal(10, 2)",
            "timestamp('UTC')",
        ] {
            assert_eq!(text.parse::<DataType>().unwrap().to_string(), text);
        }
        assert_eq!("!array<!int8>".parse::<DataType>().unwrap(), DataType::array(DataType::Int8));
        assert_eq!("timestamp(6)".parse::<DataType>().unwrap(), DataType::Timestamp { tz: None, scale: 6 });
        assert!("array<int64".parse::<DataType>().is_err());
        assert!("list<int64>".parse::<DataType>().is_err());
    }

    #[test]
    fn nested_ops_are_typed_like_ibis() {
        let s = Schema::of(&[
            ("xs", DataType::array(DataType::Int64)),
            ("m", DataType::map(DataType::String, DataType::Int64)),
            ("st", DataType::structure(&[("a", DataType::Float64), ("b", DataType::String)])),
            ("name", DataType::String),
        ]);
        let t = |e: Expr| e.dtype(&s).unwrap().to_string();
        assert_eq!(t(lit(vec![1, 2, 3])), "array<int8>");
        assert_eq!(t(array([lit(1.5), col("xs").at(0)])), "array<float64>");
        // one name, three types
        assert_eq!(t(col("xs").length()), "int64");
        assert_eq!(t(col("m").length()), "int64");
        assert_eq!(t(col("name").length()), "int32");
        assert_eq!(t(col("xs").contains(1)), "boolean");
        assert_eq!(t(col("m").contains("k")), "boolean");
        assert_eq!(t(col("xs").at(-1)), "int64");
        assert_eq!(t(col("xs") + lit(vec![1])), "array<int64>");
        assert_eq!(t(col("xs") * 2), "array<int64>");
        assert_eq!(t(col("xs").means()), "float64");
        assert_eq!(t(col("xs").zip([array([col("name")])])), "array<struct<f1: int64, f2: string>>");
        assert_eq!(t(col("st").field("b")), "string");
        assert_eq!(t(struct_([("x", col("xs")), ("n", lit(1))])), "struct<x: array<int64>, n: int8>");
        assert_eq!(t(col("m").get("k")), "int64");
        assert_eq!(t(col("m").get_or("k", 1.5)), "float64");
        assert_eq!(t(col("m").keys()), "array<string>");
        assert_eq!(t(map(col("m").keys(), col("xs"))), "map<string, int64>");
        assert_eq!(t(range(0, 300, 1)), "array<int16>");

        let err = col("st").field("nope").dtype(&s).unwrap_err().to_string();
        assert!(err.contains("no field \"nope\""), "{err}");
        // a string has characters at positions; a struct has not
        assert_eq!(t(col("name").at(0)), "string");
        assert!(col("st").at(0).dtype(&s).is_err());
    }

    #[test]
    fn nested_values_round_trip_through_arrow() {
        use crate::convert::{batch_to_rows, rows_to_batch};
        let schema = Schema::of(&[
            ("xs", DataType::array(DataType::array(DataType::Int64))),
            ("m", DataType::map(DataType::String, DataType::Float64)),
            ("st", DataType::structure(&[("a", DataType::Int64), ("b", DataType::array(DataType::String))])),
        ]);
        let rows = vec![
            vec![
                Value::Array(vec![vec![1, 2].into(), Value::Null, Value::Array(vec![])]),
                Value::Map(vec![("a".into(), 1.5.into()), ("b".into(), Value::Null)]),
                Value::Struct(vec![("a".into(), 1.into()), ("b".into(), vec![Value::from("x"), Value::Null].into())]),
            ],
            vec![Value::Null, Value::Null, Value::Null],
            vec![
                Value::Array(vec![]),
                Value::Map(vec![]),
                Value::Struct(vec![("a".into(), Value::Null), ("b".into(), Value::Null)]),
            ],
        ];
        let batch = rows_to_batch(&schema, &rows).unwrap();
        assert_eq!(Schema::from_arrow(&batch.schema()).unwrap(), schema);
        assert_eq!(batch_to_rows(&batch).unwrap(), rows);
    }

    #[test]
    fn a_column_said_never_to_be_null_is_not_null_in_the_schema() {
        let t = alltypes();
        let picked = t.select([col("id").non_nullable().name("key"), col("string_col")]).unwrap();
        let nullable: Vec<bool> = picked.schema().fields.iter().map(|f| f.nullable).collect();
        assert_eq!(nullable, [false, true]);
        assert!(!picked.schema().to_arrow().field(0).is_nullable());
        // a later operation makes no promise
        assert!(picked.filter([col("key").gt(1)]).unwrap().schema().fields[0].nullable);
    }

    #[test]
    fn a_float_becomes_a_decimal_as_python_rounds_it() {
        use arrow_array::cast::AsArray;
        use arrow_array::types::Decimal128Type;
        let schema = Schema::of(&[("d", DataType::Decimal { precision: 9, scale: 2 })]);
        let floats = [62.785, 5.095, 0.125, 9.995, -1.005, 2.5, 40.0, -0.004];
        let rows: Vec<Vec<Value>> = floats.iter().map(|f| vec![Value::Float(*f)]).collect();
        let batch = crate::convert::rows_to_batch(&schema, &rows).unwrap();
        let got = batch.column(0).as_primitive::<Decimal128Type>().values().to_vec();
        // the shortest digits that read back as the float, a half going to the even digit
        assert_eq!(got, [6278, 510, 12, 1000, -100, 250, 4000, 0]);
    }

    #[test]
    fn times_of_day_and_lengths_of_time_are_arrow_columns() {
        use arrow_schema::{DataType as Arrow, TimeUnit};

        use crate::convert::{batch_to_rows, format_time, parse_time, rows_to_batch};
        // a time of day is microseconds since midnight
        assert_eq!(parse_time("16:20:00"), Some(58_800_000_000));
        assert_eq!(parse_time("2023-01-07 13:20:05.561021"), parse_time("13:20:05.561021"));
        assert_eq!(parse_time("1:58").map(format_time).as_deref(), Some("01:58:00"));
        assert_eq!(format_time(48_005_561_021), "13:20:05.561021");
        assert_eq!(parse_time("25:00:00"), None);
        assert_eq!("time".parse::<DataType>().unwrap(), DataType::Time);

        // An interval is a count of its unit. Arrow holds a length of time
        // in seconds or finer, so a day is 86,400 of those; months are
        // counted.
        let schema = Schema::of(&[
            ("at", DataType::Time),
            ("days", DataType::Interval(IntervalUnit::Day)),
            ("millis", DataType::Interval(IntervalUnit::Millisecond)),
            ("quarters", DataType::Interval(IntervalUnit::Quarter)),
        ]);
        let rows = vec![
            vec![Value::String("13:20:05.5".into()), Value::Int(2), Value::Int(7), Value::Int(1)],
            vec![Value::Null, Value::Null, Value::Null, Value::Null],
        ];
        let batch = rows_to_batch(&schema, &rows).unwrap();
        let types: Vec<Arrow> = batch.schema().fields().iter().map(|f| f.data_type().clone()).collect();
        assert_eq!(
            types,
            [
                Arrow::Time64(TimeUnit::Microsecond),
                Arrow::Duration(TimeUnit::Second),
                Arrow::Duration(TimeUnit::Millisecond),
                Arrow::Interval(arrow_schema::IntervalUnit::YearMonth),
            ]
        );
        let back = batch_to_rows(&batch).unwrap();
        assert_eq!(back[0], [Value::Time(48_005_500_000), Value::Int(172_800), Value::Int(7), Value::Int(3)]);
        assert_eq!(back[1], rows[1]);
        // a duration read from Arrow is an interval of its unit
        assert_eq!(DataType::from_arrow(&types[2]).unwrap(), DataType::Interval(IntervalUnit::Millisecond));
        assert_eq!(DataType::from_arrow(&Arrow::Time32(TimeUnit::Second)).unwrap(), DataType::Time);
    }

    #[test]
    fn not_null_is_a_fact_about_a_stored_column_only() {
        let mut schema = Schema::of(&[("a", DataType::Int64), ("b", DataType::Int64)]);
        schema.fields[0].nullable = false;
        let t = Table::named("t", schema);
        assert!(!t.schema().fields[0].nullable);
        // what a query returns may be NULL: an outer join pads the column
        for derived in [t.filter([col("a").gt(1)]).unwrap(), t.select([col("a")]).unwrap(), t.limit(1, 0)] {
            assert!(derived.schema().fields.iter().all(|f| f.nullable), "{:?}", derived.schema());
        }
    }

    #[test]
    fn aliases_are_found_through_the_expression() {
        let t = Table::named("t", Schema::of(&[("a", DataType::Int64)]));
        let inner = t.alias("inner");
        let outer = inner.filter([col("a").gt(1)]).unwrap().alias("outer");
        let names = |t: &Table| t.aliases().unwrap().into_iter().map(|(name, _)| name).collect::<Vec<_>>();
        assert_eq!(names(&outer), ["inner", "outer"]);
        // the same table on both sides of a join is one alias; two tables under one name are an error
        assert_eq!(names(&inner.join(&inner.view(), [("a", "a")], JoinKind::Inner).unwrap()), ["inner"]);
        assert!(inner.join(&t.limit(1, 0).alias("inner"), [("a", "a")], JoinKind::Inner).unwrap().aliases().is_err());
        // a column of the table is still a column of its alias
        assert!(inner.select([t.col("a")]).is_ok());
        assert!(t.as_scalar().is_ok());
        assert!(t.mutate([col("a").name("b")]).unwrap().as_scalar().is_err());
    }

    #[test]
    fn reductions_have_ibis_types() {
        let t = alltypes();
        let dtype = |e: Expr| t.aggregate([e.name("x")]).unwrap().schema().fields[0].dtype.to_string();
        assert_eq!(dtype(col("int_col").median()), "float64");
        assert_eq!(dtype(col("string_col").median()), "string");
        assert_eq!(dtype(col("int_col").mode()), "int32");
        assert_eq!(dtype(col("int_col").bit_xor()), "int32");
        assert_eq!(dtype(col("string_col").approx_nunique()), "int64");
        assert_eq!(dtype(col("int_col").kurtosis()), "float64");
        assert!(t.aggregate([col("double_col").bit_and().name("x")]).is_err());
        assert_eq!(dtype(col("string_col").argmin("id")), "string");
        assert_eq!(dtype(col("int_col").gt(1).corr(col("double_col"))), "float64");
        assert!(t.aggregate([col("string_col").cov("id").name("x")]).is_err());
        assert_eq!(dtype(col("int_col").quantile(0.5)), "float64");
        assert_eq!(dtype(col("string_col").quantile(0.5)), "string");
        assert_eq!(dtype(col("int_col").approx_quantiles([0.25, 0.75])), "array<float64>");
        // the key of `argmin` is bound like any column, and is in the default name
        let by_key = t.aggregate([col("int_col").argmin(t.col("id"))]).unwrap();
        assert_eq!(by_key.schema().to_string(), "ArgMin(int_col, id): int32");
        // the condition of `notany` is the condition of the `any` it negates
        let filtered = col("int_col").gt(0).notany().filter_where(col("id").lt(5));
        assert!(format!("{filtered:?}").contains("filter: Some"), "{filtered:?}");
        // over a window, `first` is the first value of the frame
        let w = WindowSpec::new().order_by([asc(col("id"))]);
        assert!(format!("{:?}", col("int_col").first().over(w)).contains("FirstValue"));
        // ... read in the reduction's own order, after the window's
        let w = WindowSpec::new().order_by([asc(col("id"))]);
        let ordered = format!("{:?}", col("int_col").last().order_by([col("year").desc()]).over(w));
        assert!(ordered.contains("LastValue") && ordered.contains("year"), "{ordered}");
        assert_eq!(dtype(nunique()), "int64");
        assert_eq!(dtype(col("string_col").collect().distinct().include_null()), "array<string>");
        let kept = format!("{:?}", col("string_col").collect().distinct().include_null());
        assert!(kept.contains("distinct: true, include_null: true"), "{kept}");
    }

    #[test]
    fn intervals_move_timestamps_and_dates() {
        use IntervalUnit::*;
        let t = alltypes();
        let dtype = |e: Expr| t.select([e.name("x")]).map(|t| t.schema().fields[0].dtype.to_string());
        let (ts, date) = (|| col("timestamp_col"), || col("timestamp_col").date());
        assert_eq!(dtype(ts() + interval(4, Day)).unwrap(), "timestamp");
        assert_eq!(dtype(interval(1, Hour) + ts()).unwrap(), "timestamp");
        assert_eq!(dtype(date() - col("int_col").as_interval(Month)).unwrap(), "date");
        // a date takes days and longer
        assert!(dtype(date() + interval(2, Hour)).is_err());
        // differences are intervals; a sum of intervals counts the finer unit
        assert_eq!(dtype(ts() - ts()).unwrap(), "interval('s')");
        assert_eq!(dtype(date() - date()).unwrap(), "interval('D')");
        assert_eq!(dtype(interval(4, Day) + interval(2, Hour)).unwrap(), "interval('h')");
        assert_eq!("interval('ms')".parse::<DataType>().unwrap(), DataType::Interval(Millisecond));

        // weeks are days and quarters months; a difference turns its right side back
        let steps = (interval(2, Week) - col("int_col").as_interval(Quarter) * 2).shifts().unwrap();
        assert_eq!(steps.len(), 2);
        assert_eq!((steps[0].literal(), steps[0].unit, steps[0].back), (Some(14), Day, false));
        assert_eq!((steps[1].literal(), steps[1].unit, steps[1].back), (None, Month, true));
        assert!(col("int_col").shifts().is_err());

        // a time of day: from text, from a timestamp, from its fields
        assert_eq!(dtype(ts().time()).unwrap(), "time");
        assert_eq!(dtype(col("string_col").as_time("%H:%M:%S")).unwrap(), "time");
        assert_eq!(dtype(time_from_hms(col("int_col"), 20, 0)).unwrap(), "time");
        assert_eq!(dtype(time("23:59:59").delta(ts().time(), Hour)).unwrap(), "int64");
        assert_eq!(dtype(ts().time().hour()).unwrap(), "int32");
        // a pattern is text, not the name of a column
        assert_eq!(dtype(ts().strftime("%Y%m%d")).unwrap(), "string");
        assert_eq!(dtype(ts().strftime(lit("%Y") + col("string_col"))).unwrap(), "string");
        // ... which has no date in it
        assert!(dtype(ts().time().year()).is_err());
        assert!(dtype(ts().time().delta(ts(), Hour)).is_err());
    }

    #[test]
    fn bits_have_ibis_types() {
        let t = alltypes();
        let dtype = |e: Expr| t.select([e.name("x")]).map(|t| t.schema().fields[0].dtype.to_string());
        // the wider of the two integers; a shift is an int64 whatever is shifted
        assert_eq!(dtype(col("int_col").bitwise_and(3)).unwrap(), "int32");
        assert_eq!(dtype(lit(4).bitwise_xor(2)).unwrap(), "int8");
        assert_eq!(dtype(lit(4).lshift(2)).unwrap(), "int64");
        assert_eq!(dtype(col("int_col").bitwise_not()).unwrap(), "int32");
        assert!(dtype(col("double_col").bitwise_or(1)).is_err());
        assert_eq!(dtype(random()).unwrap(), "float64");
        // a histogram is arithmetic on the column and its range
        assert_eq!(dtype(col("int_col").histogram(10)).unwrap(), "int64");
    }

    #[test]
    fn strings_take_the_forms_of_arrays() {
        let t = alltypes();
        let dtype = |e: Expr| t.select([e.name("x")]).map(|t| t.schema().fields[0].dtype.to_string());
        let s = || col("string_col");
        assert_eq!(dtype(s().split("/")).unwrap(), "array<string>");
        assert_eq!(dtype(s().re_split(r"\d+")).unwrap(), "array<string>");
        assert_eq!(dtype(s().levenshtein("kitten")).unwrap(), "int64");
        assert_eq!(dtype(s().find_in_set(["a", "b"])).unwrap(), "int64");
        assert_eq!(dtype(s().translate("01", "ab")).unwrap(), "string");
        assert_eq!(dtype(s().substitute([("a", "b")], None)).unwrap(), "string");
        assert!(dtype(col("int_col").split("/")).is_err());
        // Python's s[2], s[1:3] and s.concat(..) are the array functions, read as substrings
        assert_eq!(dtype(s().at(2)).unwrap(), "string");
        assert_eq!(dtype(s().slice(Some(1), Some(3))).unwrap(), "string");
        assert_eq!(dtype(s().concat([lit("a"), null(DataType::Null)])).unwrap(), "string");
        let form = |e: Expr| match e {
            Expr::Func(f, args) => {
                let types: Vec<DataType> = args.iter().map(|a| a.dtype(t.schema()).unwrap()).collect();
                crate::expr::string_form(f, &args, &types).map(|e| e.to_string())
            }
            _ => None,
        };
        assert_eq!(form(s().at(-2)).unwrap(), "Substring(string_col, -2, 1)");
        assert_eq!(form(s().slice(Some(1), Some(3))).unwrap(), "Substring(string_col, 1, Sub(3, 1))");
        assert_eq!(form(s().slice(None, None)).unwrap(), "string_col");
        // sep.join(strings) is a join of strings; with one array either way round, of the array
        assert_eq!(form(lit("-").join([s(), s()])), None);
        assert_eq!(dtype(lit("-").join([s(), s()])).unwrap(), "string");
        let arr = || array([lit("a"), lit("b")]);
        assert_eq!(form(lit(",").join([arr()])), form(arr().join([lit(",")])));
        assert_eq!(dtype(arr().join([lit(",")])).unwrap(), "string");
        // an array is still an array
        assert_eq!(form(arr().at(0)), None);
    }

    #[test]
    fn a_window_in_a_filter_is_computed_first() {
        let t = alltypes();
        let dtype = |e: Expr| t.select([e.name("x")]).map(|t| t.schema().fields[0].dtype.to_string());
        assert_eq!(dtype(col("int_col").identical_to(col("double_col"))).unwrap(), "boolean");
        assert_eq!(dtype(col("string_col").try_cast(DataType::Int64)).unwrap(), "int64");
        assert_eq!(dtype(col("int_col").typeof_()).unwrap(), "string");
        assert_eq!(dtype(col("double_col").hash()).unwrap(), "int64");
        assert_eq!(dtype(col("string_col").hexdigest()).unwrap(), "string");
        assert!(dtype(col("int_col").hexdigest()).is_err());
        // the filtered table has the columns it had, and the window is under the filter
        let mean = col("int_col").mean().over(WindowSpec::new().partition_by(["id"]));
        let kept = t.filter([mean.gt(3), col("id").gt(0)]).unwrap();
        assert_eq!(kept.schema(), t.schema());
        assert!(t.filter([col("int_col").mean().over(WindowSpec::new())]).is_err(), "a predicate is boolean");
    }

    #[test]
    fn a_slice_from_the_end_numbers_the_rows() {
        let t = alltypes();
        let op = |t: &Table| format!("{:?}", t.rel().op).split_whitespace().next().unwrap_or("").to_string();
        // from the front: a limit and an offset
        assert_eq!(op(&t.slice(Some(3), Some(5)).unwrap()), "Limit");
        assert_eq!(op(&t.slice(Some(3), None).unwrap()), "Limit");
        // empty whatever the table holds
        assert_eq!(op(&t.slice(Some(-3), Some(-5)).unwrap()), "Limit");
        // from the back: numbered, filtered, and the columns it had
        let last = t.order_by(["id"]).unwrap().slice(Some(-3), None).unwrap();
        assert_eq!(op(&last), "Project");
        assert_eq!(last.schema(), t.schema());
        assert_eq!(t.slice(None, Some(-2)).unwrap().schema(), t.schema());
        assert!(t.sample(1.5).is_err());
        assert_eq!(t.sample(0.5).unwrap().schema(), t.schema());
    }

    #[test]
    fn a_parameter_takes_its_value_when_bound() {
        let t = alltypes();
        let p = param(DataType::Date);
        assert_eq!(p.dtype(t.schema()).unwrap(), DataType::Date);
        let open = t.filter([col("int_col").gt(0)]).unwrap().select([col("id"), p.clone().name("day")]).unwrap();
        let has_param = |t: &Table| format!("{:?}", t.rel().op).contains("_param_");
        assert!(has_param(&open));
        // the value is cast to the parameter's type, and the table is the same table otherwise
        let bound = open.bind([(p.clone(), lit("2009-03-01"))]).unwrap();
        assert!(!has_param(&bound));
        assert!(format!("{:?}", bound.rel().op).contains("Cast("), "{:?}", bound.rel().op);
        assert_eq!((bound.rel().id, bound.schema()), (open.rel().id, open.schema()));
        // a value for something that is not a parameter is a mistake
        assert!(open.bind([(col("id"), lit(1))]).is_err());
        // two parameters are two parameters
        assert_ne!(param(DataType::Int64), param(DataType::Int64));
    }

    #[test]
    fn a_memtable_is_staged_under_a_new_name_each_time() {
        let rows = [vec![Value::Int(1), "a".into()], vec![Value::Int(2), Value::Null]];
        let t = Table::from_rows(&["x", "y"], &rows).unwrap();
        assert_eq!(t.schema().to_string(), "x: int64, y: string");
        // names are made up when there are none, and must be as many as the columns
        assert_eq!(Table::from_rows(&[], &rows).unwrap().schema().to_string(), "col0: int64, col1: string");
        assert!(Table::from_rows(&["x"], &rows).is_err());
        assert!(Table::from_rows(&[], &[vec![Value::Int(1)], vec![]]).is_err());
        // a schema renames the data's columns by position and casts them
        let narrow = Schema::of(&[("a", DataType::Int8), ("b", DataType::String)]);
        let crate::RelOp::InMemory { data, .. } = &t.rel().op else { panic!("not in memory") };
        let renamed = Table::in_memory(narrow.clone(), data.to_vec()).unwrap();
        assert_eq!(renamed.schema().to_string(), "a: int8, b: string");
        assert!(Table::in_memory(Schema::of(&[("a", DataType::Int8)]), data.to_vec()).is_err());
        assert!(Table::in_memory(narrow, vec![]).is_ok());
        assert!(memtable(vec![]).is_err());

        // read twice (a self-join) and in a subquery: one table to load
        let v = t.view();
        let joined = t.join(&v, [t.col("x").eq(v.col("x"))], JoinKind::Inner).unwrap();
        let q = alltypes().filter([col("id").isin_col(joined.col("x"))]).unwrap();
        let (loaded, staged) = q.staged().unwrap();
        assert_eq!(staged.len(), 1);
        assert_eq!((staged[0].id, staged[0].data.len(), staged[0].reads), (t.rel().id, 1, 2));
        // (a bound column in the join's condition still names the memtable: by its id)
        let tree = format!("{:?}", loaded.rel().op);
        assert_eq!(tree.matches(&format!("Table {{ name: {:?}, ", staged[0].name)).count(), 2, "{tree}");
        assert_eq!(loaded.rel().id, q.rel().id);
        // another name the next time, so two queries at once do not share a table
        assert_ne!(q.staged().unwrap().1[0].name, staged[0].name);
        // nothing to load, nothing rebuilt
        let plain = alltypes().filter([col("id").gt(1)]).unwrap();
        let (same, none) = plain.staged().unwrap();
        assert!(none.is_empty() && std::ptr::eq(same.rel(), plain.rel()));
    }

    #[test]
    fn pivots_are_built_from_unions_and_filtered_reductions() {
        let t = alltypes();
        let long = t.pivot_longer(&["id", "double_col"], "which", "value").unwrap();
        assert_eq!(
            long.schema().to_string(),
            "int_col: int32, string_col: string, timestamp_col: timestamp, which: string, value: float64"
        );
        assert!(t.pivot_longer(&["id", "string_col"], "which", "value").is_err());
        assert!(t.pivot_longer(&["nope"], "which", "value").is_err());
        assert!(t.pivot_longer(&[], "which", "value").is_err());

        let wide = t.pivot_wider(&["int_col"], "string_col", ["a", "b"], col("double_col").sum()).unwrap();
        assert_eq!(wide.schema().to_string(), "int_col: int32, a: float64, b: float64");
        let one_row = t.pivot_wider(&[], "id", [1, 2], col("id").count()).unwrap();
        assert_eq!(one_row.schema().to_string(), "1: int64, 2: int64");
        // the values are a reduction, and there is at least one name
        assert!(t.pivot_wider(&[], "string_col", ["a"], col("double_col")).is_err());
        assert!(t.pivot_wider(&[], "string_col", Vec::<&str>::new(), col("double_col").sum()).is_err());
    }

    #[test]
    fn epochs_and_deltas_have_ibis_types() {
        use IntervalUnit::*;
        let t = alltypes();
        let dtype = |e: Expr| t.select([e.name("x")]).map(|t| t.schema().fields[0].dtype.to_string());
        let ts = || col("timestamp_col");
        assert_eq!(dtype(ts().iso_year()).unwrap(), "int32");
        assert_eq!(dtype(ts().epoch_seconds()).unwrap(), "int32");
        assert_eq!(dtype(ts().date().epoch_days()).unwrap(), "int64");
        assert_eq!(dtype(ts().delta(timestamp("2020-01-01 00:00:00"), Hour)).unwrap(), "int64");
        // a date and a timestamp have no delta
        assert!(dtype(ts().delta(date("2020-01-01"), Day)).is_err());
        assert_eq!(dtype(col("int_col").as_timestamp(Millisecond)).unwrap(), "timestamp");
        assert!(dtype(col("string_col").as_timestamp(Second)).is_err());

        // a count of any unit becomes a count of microseconds; a float keeps its fraction
        let micros = |unit, t: DataType| ibis_core_micros(&col("x"), &t, unit);
        assert_eq!(micros(Second, DataType::Int32), "Mul(Cast(x, int64), 1000000)");
        assert_eq!(micros(Nanosecond, DataType::Int64), "FloorDiv(Cast(x, int64), 1000)");
        assert_eq!(micros(Second, DataType::Float64), "Floor(Mul(Cast(x, float64), 1000000))");
        assert!(crate::expr::epoch_micros(&col("x"), &DataType::Int64, Day).is_err());
        // the ends of a delta are cut back to the start of the unit
        let (unit, start, end) = crate::expr::delta_ends(&[col("b"), col("a"), lit("h")]).unwrap();
        assert_eq!(
            (unit, start.to_string(), end.to_string()),
            (Hour, r#"Truncate(a, "h")"#.into(), r#"Truncate(b, "h")"#.into())
        );
    }

    #[test]
    fn buckets_and_formats() {
        use IntervalUnit::*;
        let t = alltypes();
        let dtype = |e: Expr| t.select([e.name("x")]).map(|t| t.schema().fields[0].dtype.to_string());
        let ts = || col("timestamp_col");
        assert_eq!(dtype(ts().bucket(interval(5, Minute))).unwrap(), "timestamp");
        assert!(dtype(col("int_col").bucket(interval(5, Minute))).is_err());
        // one method, as in Ibis: a unit for a number, a pattern for a string
        assert_eq!(dtype(col("string_col").as_timestamp("%m/%d/%y")).unwrap(), "timestamp('UTC')");
        assert_eq!(dtype(col("string_col").as_date("%m/%d/%y")).unwrap(), "date");
        assert!(dtype(col("int_col").as_date("%m/%d/%y")).is_err());

        // a bucket is the microseconds since 1970 rounded down to the width, the offset aside
        let bucket = |width: Expr, offset: Option<Expr>| {
            let args: Vec<Expr> = [ts(), width].into_iter().chain(offset).collect();
            crate::expr::bucket_expr(&args).map(|e| e.to_string())
        };
        let plain = bucket(interval(1, Week), None).unwrap();
        assert!(plain.contains("604800000000") && !plain.contains("Sub("), "{plain}");
        let offset = bucket(interval(5, Minute), Some(interval(-2, Minute))).unwrap();
        assert!(offset.contains("300000000") && offset.contains("-120000000"), "{offset}");
        // a month has no fixed length, and the width is a literal
        assert!(bucket(interval(1, Month), None).is_err());
        assert!(bucket(col("int_col").as_interval(Day), None).is_err());
        assert!(bucket(interval(0, Day), None).is_err());

        let parsed = |s, f| crate::convert::strptime(s, f).map(crate::convert::format_timestamp);
        assert_eq!(parsed("11/01/10", "%m/%d/%y").unwrap(), "2010-11-01 00:00:00");
        assert_eq!(parsed("2010-11-01 13:05:09", "%Y-%m-%d %H:%M:%S").unwrap(), "2010-11-01 13:05:09");
        assert_eq!(parsed("November", "%m/%d/%y"), None);
    }

    fn ibis_core_micros(x: &Expr, t: &DataType, unit: IntervalUnit) -> String {
        crate::expr::epoch_micros(x, t, unit).unwrap().to_string()
    }

    #[test]
    fn value_counts_and_order_by_follow_ibis() {
        let t = alltypes();
        let counts = t.value_counts(col("int_col") + 1).unwrap();
        assert_eq!(counts.schema().to_string(), "Add(int_col, 1): int64, Add(int_col, 1)_count: int64");
        assert_eq!(
            t.topk(col("string_col"), 3).unwrap().schema().to_string(),
            "string_col: string, string_col_count: int64"
        );
        // an aggregate has no `id` to sort by, though the table it reads does
        let n = t.aggregate([count().name("n")]).unwrap();
        assert!(n.order_by([t.col("id")]).is_err());
        assert!(t.filter([col("id").gt(1)]).unwrap().order_by([t.col("id")]).is_ok());
    }

    #[test]
    fn join_renames_collisions() {
        let t = alltypes();
        let j = t.join(&t, [("id", "id")], JoinKind::Inner).unwrap();
        let names: Vec<_> = j.schema().names().collect();
        assert_eq!(names[..5], ["id", "int_col", "double_col", "string_col", "timestamp_col"]);
        assert_eq!(names[5..], ["int_col_right", "double_col_right", "string_col_right", "timestamp_col_right"]);
    }

    #[test]
    fn mutate_replaces_in_place() {
        let t = alltypes().mutate([(col("int_col") + 1).name("int_col")]).unwrap();
        assert_eq!(
            t.schema().names().collect::<Vec<_>>(),
            ["id", "int_col", "double_col", "string_col", "timestamp_col"]
        );
    }
}
