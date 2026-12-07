//! ibis-sql: compile the ibis-rs IR to SQL.
//!
//! SQL backends implement [`Dialect`], overriding only the ops their engine
//! spells differently, and call [`compile`].

pub mod compiler;
pub mod ddl;
pub mod dialect;
pub mod json;
mod nested;

pub use compiler::{ExprCompiler, compile, create_table_sql, interval_unit_name, quote_str, sql_query};
pub use ddl::{SqlClient, Target, qualified};
pub use dialect::{
    Dialect, GenericDialect, TableSample, Unnest, default_type_name, strftime_to_date_format, strftime_to_java_format,
};

#[cfg(test)]
mod tests {
    use ibis_core::prelude::*;

    use super::*;

    fn t() -> Table {
        Table::named("t", Schema::of(&[("a", DataType::Int64), ("s", DataType::String)]))
    }

    fn sql(t: &Table) -> String {
        compile(&GenericDialect, t).unwrap()
    }

    #[test]
    fn filter_project_merge_into_one_select() {
        let q = t().filter([col("a").gt(1)]).unwrap().select([col("s").upper().name("u")]).unwrap();
        assert_eq!(sql(&q), r#"SELECT UPPER(t0."s") AS "u" FROM "t" AS t0 WHERE (t0."a" > 1)"#);
    }

    #[test]
    fn filter_after_aggregate_wraps() {
        let q = t().group_by(["s"]).agg([count().name("n")]).unwrap().filter([col("n").gt(1)]).unwrap();
        assert_eq!(
            sql(&q),
            r#"SELECT * FROM (SELECT t0."s" AS "s", COUNT(*) AS "n" FROM "t" AS t0 GROUP BY t0."s") AS t1 WHERE (t1."n" > 1)"#
        );
    }

    #[test]
    fn order_then_limit_stay_together() {
        let q = t().order_by([desc("a")]).unwrap().limit(5, 2);
        assert_eq!(sql(&q), r#"SELECT * FROM "t" AS t0 ORDER BY t0."a" DESC NULLS LAST LIMIT 5 OFFSET 2"#);
    }

    #[test]
    fn ibis_semantics_compiled() {
        let q = t()
            .select([
                (col("a") / 2).name("div"),
                row_number().over(WindowSpec::new().order_by(["a"])).name("rn"),
                col("a").mean().name("broadcast"),
            ])
            .unwrap();
        assert_eq!(
            sql(&q),
            r#"SELECT (CAST(t0."a" AS DOUBLE) / 2) AS "div", (ROW_NUMBER() OVER (ORDER BY t0."a" ASC NULLS LAST) - 1) AS "rn", AVG(t0."a") OVER () AS "broadcast" FROM "t" AS t0"#
        );
    }

    fn u() -> Table {
        Table::named("u", Schema::of(&[("a", DataType::Int64), ("b", DataType::Float64)]))
    }

    #[test]
    fn correlated_exists_from_any_over_another_table() {
        let (t, u) = (t(), u());
        let q = t.filter([u.col("a").eq(t.col("a")).any()]).unwrap();
        assert_eq!(
            sql(&q),
            r#"SELECT * FROM "t" AS t0 WHERE (EXISTS (SELECT * FROM "u" AS t1 WHERE (t1."a" = t0."a")))"#
        );
    }

    #[test]
    fn reduction_in_filter_is_a_scalar_subquery() {
        let (t, u) = (t(), u());
        let q = t.filter([t.col("a").gt(u.filter([u.col("a").eq(t.col("a"))]).unwrap().col("b").mean())]).unwrap();
        assert_eq!(
            sql(&q),
            r#"SELECT * FROM "t" AS t0 WHERE (t0."a" > (SELECT AVG(t1."b") AS "_" FROM "u" AS t1 WHERE (t1."a" = t0."a")))"#
        );
    }

    #[test]
    fn self_join_through_view_keeps_sides_apart() {
        let t = t();
        let v = t.view();
        let j = t.join(&v, [t.col("a").eq(v.col("a"))], JoinKind::Inner).unwrap();
        let q = j.select([t.col("s"), v.col("s").name("s2")]).unwrap();
        assert_eq!(
            sql(&q),
            r#"SELECT t2."s" AS "s", t2."s_right" AS "s2" FROM (SELECT t0."a" AS "a", t0."s" AS "s", t1."s" AS "s_right" FROM "t" AS t0 INNER JOIN "t" AS t1 ON (t0."a" = t1."a")) AS t2"#
        );
    }

    #[test]
    fn ordering_survives_later_operations() {
        // sort, then filter + select + distinct: DISTINCT goes inside, the
        // ordering is rewritten over the output and stays outermost
        let q = t().order_by([desc("a")]).unwrap().filter([col("a").gt(1)]).unwrap().select(["a"]).unwrap().distinct();
        assert_eq!(
            sql(&q),
            r#"SELECT * FROM (SELECT DISTINCT t0."a" AS "a" FROM "t" AS t0 WHERE (t0."a" > 1)) AS t1 ORDER BY t1."a" DESC NULLS LAST"#
        );
    }

    #[test]
    fn later_sort_keys_take_precedence() {
        let q = t().order_by(["a"]).unwrap().order_by([desc("s")]).unwrap();
        assert_eq!(sql(&q), r#"SELECT * FROM "t" AS t0 ORDER BY t0."s" DESC NULLS LAST, t0."a" ASC NULLS LAST"#);
    }

    #[test]
    fn sort_keys_cant_be_captured_by_output_aliases() {
        // ORDER BY must mean the input column "a", not the output alias "a"
        let q = t().order_by(["a"]).unwrap().mutate([(-col("a")).name("a")]).unwrap();
        assert_eq!(sql(&q), r#"SELECT (-t0."a") AS "a", t0."s" AS "s" FROM "t" AS t0 ORDER BY t0."a" ASC NULLS LAST"#);
    }

    /// An engine without `FILTER (WHERE ...)`, `FULL OUTER JOIN`, `NULLS LAST`,
    /// `INTERSECT ALL` or an `OFFSET` it takes without an `ORDER BY`.
    struct Bare;

    impl Dialect for Bare {
        fn name(&self) -> &str {
            "bare"
        }
        fn sort_key(&self, expr: &str, ascending: bool, _nulls_first: bool) -> String {
            format!("{expr} {}", if ascending { "ASC" } else { "DESC" })
        }
        fn supports_agg_filter(&self, _windowed: bool) -> bool {
            false
        }
        fn supports_full_outer_join(&self) -> bool {
            false
        }
        fn supports_intersect_except_all(&self) -> bool {
            false
        }
        fn offset_needs_order_by(&self) -> bool {
            true
        }
    }

    #[test]
    fn an_unordered_offset_is_ordered_by_the_first_column() {
        let q = t().limit(5, 3);
        assert_eq!(sql(&q), r#"SELECT * FROM "t" AS t0 LIMIT 5 OFFSET 3"#);
        assert_eq!(compile(&Bare, &q).unwrap(), r#"SELECT * FROM "t" AS t0 ORDER BY 1 LIMIT 5 OFFSET 3"#);
        // no offset, nothing to order; an order of its own, nothing to add
        assert_eq!(compile(&Bare, &t().limit(5, 0)).unwrap(), r#"SELECT * FROM "t" AS t0 LIMIT 5"#);
        let ordered = t().order_by(["a"]).unwrap().limit(5, 3);
        assert_eq!(
            compile(&Bare, &ordered).unwrap(),
            r#"SELECT * FROM "t" AS t0 ORDER BY t0."a" ASC LIMIT 5 OFFSET 3"#
        );
    }

    #[test]
    fn a_union_of_unions_is_one_union() {
        let (a, b) = (t().union(&t(), false).unwrap(), t().union(&t(), false).unwrap());
        assert_eq!(
            sql(&a.union(&b, false).unwrap()),
            r#"SELECT * FROM (SELECT * FROM "t" AS t0 UNION ALL SELECT * FROM "t" AS t1 UNION ALL SELECT * FROM "t" AS t2 UNION ALL SELECT * FROM "t" AS t3) AS t4"#
        );
        // a union that drops duplicates inside one that keeps them stays whole
        let mixed = sql(&a.union(&t().union(&t(), true).unwrap(), false).unwrap());
        assert!(mixed.contains(r#"(SELECT * FROM "t" AS t3 UNION SELECT * FROM "t" AS t4)"#), "{mixed}");
    }

    #[test]
    fn a_uuid_is_text_cast_to_the_type() {
        let id = "08f48812-7948-4718-96c7-27fa6a398db6";
        let q = t().select([lit_as(id, DataType::Uuid).name("given"), uuid().name("drawn")]).unwrap();
        assert_eq!(sql(&q), format!(r#"SELECT CAST('{id}' AS UUID) AS "given", UUID() AS "drawn" FROM "t" AS t0"#));
        // in a result it is a string column
        assert_eq!(q.schema().to_arrow().field(0).data_type().to_string(), "Utf8");
    }

    #[test]
    fn intersect_all_numbers_the_duplicates_on_each_side() {
        let q = t().intersect(&t(), false).unwrap();
        assert_eq!(sql(&q), r#"SELECT * FROM (SELECT * FROM "t" AS t0 INTERSECT ALL SELECT * FROM "t" AS t1) AS t2"#);
        let numbered = |alias: &str| {
            format!(
                r#"SELECT "a", "s", ROW_NUMBER() OVER (PARTITION BY "a", "s" ORDER BY "a") AS "_n" FROM "t" AS {alias}"#
            )
        };
        assert_eq!(
            compile(&Bare, &q).unwrap(),
            format!(
                r#"SELECT * FROM (SELECT "a", "s" FROM ({} INTERSECT {}) AS t2) AS t3"#,
                numbered("t0"),
                numbered("t1")
            )
        );
    }

    #[test]
    fn aggregate_filter_moves_into_the_argument() {
        let cond = || col("s").eq(lit("x"));
        let q = t()
            .aggregate([col("a").sum().filter_where(cond()).name("total"), count().filter_where(cond()).name("n")])
            .unwrap();
        assert_eq!(
            sql(&q),
            r#"SELECT SUM(t0."a") FILTER (WHERE (t0."s" = 'x')) AS "total", COUNT(*) FILTER (WHERE (t0."s" = 'x')) AS "n" FROM "t" AS t0"#
        );
        assert_eq!(
            compile(&Bare, &q).unwrap(),
            r#"SELECT SUM(CASE WHEN (t0."s" = 'x') THEN t0."a" END) AS "total", COUNT(CASE WHEN (t0."s" = 'x') THEN 1 END) AS "n" FROM "t" AS t0"#
        );
    }

    #[test]
    fn full_outer_join_is_a_left_join_plus_unmatched_right_rows() {
        let q = t().join(&u(), [("a", "b")], JoinKind::Outer).unwrap().order_by(["a"]).unwrap();
        assert_eq!(
            compile(&Bare, &q).unwrap(),
            concat!(
                r#"SELECT * FROM (SELECT t0."a" AS "a", t0."s" AS "s", t1."a" AS "a_right", t1."b" AS "b" FROM "t" AS t0 LEFT OUTER JOIN "u" AS t1 ON (t0."a" = t1."b") "#,
                r#"UNION ALL SELECT NULL AS "a", NULL AS "s", t1."a" AS "a_right", t1."b" AS "b" FROM "u" AS t1 WHERE NOT EXISTS (SELECT 1 FROM "t" AS t0 WHERE (t0."a" = t1."b"))) AS t2 "#,
                r#"ORDER BY t2."a" ASC"#
            )
        );
    }

    fn nested() -> Table {
        Table::named(
            "t",
            Schema::of(&[
                ("xs", DataType::array(DataType::Int64)),
                ("m", DataType::map(DataType::String, DataType::Int64)),
                ("s", DataType::structure(&[("a", DataType::Int64)])),
            ]),
        )
    }

    #[test]
    fn one_method_name_compiles_by_argument_type() {
        let q = sql(&nested().select([col("xs").length().name("n"), col("m").contains("k").name("has")]).unwrap());
        assert!(q.contains("LEN(t0.\"xs\")"), "{q}");
        assert!(q.contains("ELEMENT_AT(t0.\"m\", 'k')"), "{q}");
        // `+` on arrays is a concatenation
        let q = sql(&nested().select([(col("xs") + lit(vec![1])).name("more")]).unwrap());
        assert!(q.contains("LIST_CONCAT(t0.\"xs\", CAST([1] AS TINYINT[]))"), "{q}");
    }

    #[test]
    fn lambdas_name_their_parameters_by_depth() {
        let inner = |x: Expr| array([x]).map(|y| y + 1);
        let q = sql(&nested().select([col("xs").map(inner).name("out")]).unwrap());
        // the inner lambda is ibis_x1, the outer one ibis_x2
        assert!(q.contains("LAMBDA ibis_x2: LIST_APPLY("), "{q}");
        assert!(q.contains("LAMBDA ibis_x1: (ibis_x1 + 1)"), "{q}");
        // the position counts from 0, DuckDB's from 1
        let q = sql(&nested().select([col("xs").map_with_index(|x, i| x + i).name("out")]).unwrap());
        assert!(q.contains("LAMBDA ibis_x1, ibis_i1: (ibis_x1 + (ibis_i1 - 1))"), "{q}");
    }

    struct NoUnnestInSelect;
    impl Dialect for NoUnnestInSelect {
        fn name(&self) -> &str {
            "lateral"
        }
        fn unnest_in_select(&self) -> bool {
            false
        }
    }

    #[test]
    fn unnest_is_a_join_where_select_takes_no_set_returning_function() {
        let t = nested().select([(col("xs").unnest() * 2).name("x")]).unwrap();
        assert_eq!(sql(&t), "SELECT (UNNEST(t0.\"xs\") * 2) AS \"x\" FROM \"t\" AS t0");
        assert_eq!(
            compile(&NoUnnestInSelect, &t).unwrap(),
            "SELECT (t1.v * 2) AS \"x\" FROM \"t\" AS t0 CROSS JOIN UNNEST(t0.\"xs\") AS t1(v)"
        );
        let u = nested().unnest("xs", Some("i"), true).unwrap().select(["xs", "i"]).unwrap();
        let q = sql(&u);
        assert!(q.contains("LEFT JOIN UNNEST(t1.\"xs\") WITH ORDINALITY AS t2(v, i) ON TRUE"), "{q}");
        assert!(q.contains("CAST(t2.i - 1 AS BIGINT) AS \"i\""), "{q}");
    }

    #[test]
    fn a_sql_query_is_a_table_other_operations_compile_around() {
        let schema = Schema::of(&[("a", DataType::Int64)]);
        let q = Table::sql("SELECT a FROM t WHERE a > 0", schema).filter([col("a").lt(9)]).unwrap();
        assert_eq!(sql(&q), r#"SELECT * FROM (SELECT a FROM t WHERE a > 0) AS t0 WHERE (t0."a" < 9)"#);
        let joined = q.join(&t(), [("a", "a")], JoinKind::Inner).unwrap();
        assert!(sql(&joined).contains("(SELECT a FROM t WHERE a > 0) AS"), "{}", sql(&joined));
    }

    #[test]
    fn sql_reads_aliased_tables_as_common_table_expressions() {
        let t = Table::named("t", Schema::of(&[("a", DataType::Int64)]));
        let small = t.filter([col("a").lt(9)]).unwrap().alias("small");
        let q = small.sql_over("SELECT a FROM small", Schema::of(&[("a", DataType::Int64)])).unwrap();
        // on its own, the query is run as written, after the tables it reads
        let with = r#"WITH "small" AS (SELECT * FROM "t" AS t0 WHERE (t0."a" < 9)) SELECT * FROM (SELECT a FROM small) AS ibis_sql"#;
        assert_eq!(compile(&GenericDialect, &q).unwrap(), with);
        // with an operation on it, it is a derived table
        let sql = compile(&GenericDialect, &q.limit(1, 0)).unwrap();
        let inner = with.replace("t0", "t1");
        assert_eq!(sql, format!("SELECT * FROM ({inner}) AS t0 LIMIT 1"));
        // an alias with no SQL over it changes nothing
        assert_eq!(compile(&GenericDialect, &small).unwrap(), r#"SELECT * FROM "t" AS t0 WHERE (t0."a" < 9)"#);
    }

    #[test]
    fn a_reduction_of_two_columns_is_the_dialects_to_write() {
        let q = t().aggregate([col("a").cov(col("a")).name("c")]).unwrap();
        let err = compile(&GenericDialect, &q).unwrap_err().to_string();
        assert!(err.contains("cov_samp"), "{err}");
    }

    #[test]
    fn distinct_rows_are_counted_as_tuples() {
        let q = t().aggregate([nunique().filter_where(col("a").gt(1)).name("n")]).unwrap();
        assert_eq!(
            sql(&q),
            r#"SELECT COUNT(DISTINCT (t0."a", t0."s")) FILTER (WHERE (t0."a" > 1)) AS "n" FROM "t" AS t0"#
        );
        // without FILTER the condition is the dialect's to place: a tuple
        // of NULLs is a value, so the default has no way to leave a row out
        let err = compile(&Bare, &q).unwrap_err().to_string();
        assert!(err.contains("count_distinct_star"), "{err}");
    }

    #[test]
    fn an_ordered_first_in_a_projection_is_the_first_value_of_a_window() {
        let q = t().mutate([col("s").first().order_by([col("a").desc()]).name("f")]).unwrap();
        let sql = sql(&q);
        let window = r#"FIRST_VALUE(t0."s") OVER (ORDER BY t0."a" DESC NULLS LAST ROWS BETWEEN UNBOUNDED PRECEDING AND UNBOUNDED FOLLOWING)"#;
        assert!(sql.contains(window), "{sql}");
        // as a reduction it is the dialect's to write, NULLs kept or not
        let kept = t().aggregate([col("s").first().include_null().name("f")]).unwrap();
        let err = compile(&GenericDialect, &kept).unwrap_err().to_string();
        assert!(err.contains("first"), "{err}");
        // ... and a condition cannot stand in for FILTER when NULLs count
        let filtered = t().aggregate([col("s").first().include_null().filter_where(col("a").gt(1)).name("f")]).unwrap();
        let err = compile(&Bare, &filtered).unwrap_err().to_string();
        assert!(err.contains("first of NULLs with a condition"), "{err}");
    }

    #[test]
    fn a_timestamp_is_moved_by_an_interval_one_step_at_a_time() {
        use ibis_core::IntervalUnit::*;
        let schema = Schema::of(&[
            ("ts", DataType::Timestamp { tz: None, scale: 6 }),
            ("d", DataType::Date),
            ("n", DataType::Int32),
        ]);
        let t = Table::named("e", schema);
        let one = |e: Expr| compile(&GenericDialect, &t.select([e.name("x")]).unwrap());
        // four days forward, then `n` weeks (7 days each) back
        let moved = one(col("ts") + (interval(4, Day) - col("n").as_interval(Week))).unwrap();
        assert!(moved.contains(r#"((t0."ts" + INTERVAL '4' DAY) - (t0."n" * 7) * INTERVAL '1' DAY)"#), "{moved}");
        // a date stays a date
        let date = one(col("d") - interval(1, Quarter)).unwrap();
        assert!(date.contains(r#"CAST(t0."d" - INTERVAL '3' MONTH AS DATE)"#), "{date}");
    }

    #[test]
    fn an_interval_by_itself_is_the_count_of_its_unit() {
        use ibis_core::IntervalUnit::*;
        let schema = Schema::of(&[("ts", DataType::Timestamp { tz: None, scale: 6 }), ("d", DataType::Date)]);
        let t = Table::named("e", schema);
        let q = |e: Expr| t.select([e.name("x")]).unwrap();
        let one = |e: Expr| compile(&GenericDialect, &q(e)).unwrap();
        let doubled = one(interval(4, Day) * 2);
        assert!(doubled.contains("(CAST(4 AS BIGINT) * 2)"), "{doubled}");
        // two units add up in the finer one, which is the unit of the sum
        let sum = interval(1, Day) + interval(2, Hour);
        assert_eq!(q(sum.clone()).schema().fields[0].dtype, DataType::Interval(Hour));
        assert!(one(sum).contains("((CAST(1 AS BIGINT) * 24) + CAST(2 AS BIGINT))"));
        // between two dates it is days; between two timestamps, whole seconds
        let days = q(col("d") - date("2020-01-01"));
        assert_eq!(days.schema().fields[0].dtype, DataType::Interval(Day));
        let days = compile(&GenericDialect, &days).unwrap();
        assert!(days.contains(r#"DATE_DIFF('DAY', "#), "{days}");
        let seconds = one(col("ts") - timestamp("2020-01-01 00:00:00"));
        assert!(seconds.contains("FLOOR(") && seconds.contains("1000000"), "{seconds}");
        // a year and a day have no length in common
        let err = compile(&GenericDialect, &q(interval(1, Year) + interval(1, Day))).unwrap_err().to_string();
        assert!(err.contains("no length in common"), "{err}");
    }

    #[test]
    fn a_constant_column_is_read_as_the_constant() {
        let named = t().mutate([lit("%d").name("day")]).unwrap();
        let q = named.select([(lit("%Y%m") + col("day")).name("pattern"), col("day")]).unwrap();
        let s = sql(&q);
        // in an expression the column is its literal, and two literals are one
        assert!(s.contains(r#"'%Y%m%d' AS "pattern""#), "{s}");
        // selected as it is, it stays a column
        assert!(s.contains(r#"t1."day""#), "{s}");
    }

    #[test]
    fn a_number_cast_to_a_timestamp_counts_seconds_since_1970() {
        use ibis_core::IntervalUnit::*;
        let schema = Schema::of(&[("ts", DataType::Timestamp { tz: None, scale: 6 }), ("n", DataType::Int32)]);
        let t = Table::named("e", schema);
        let one = |e: Expr| compile(&GenericDialect, &t.select([e.name("x")]).unwrap()).unwrap();
        let cast = one(col("n").cast(DataType::Timestamp { tz: None, scale: 6 }));
        assert!(cast.contains(r#"MAKE_TIMESTAMP((CAST(t0."n" AS BIGINT) * 1000000))"#), "{cast}");
        assert_eq!(cast, one(col("n").as_timestamp(Second)));
        // a delta counts whole units between the two ends cut back to the unit's start
        let delta = one(col("ts").delta(timestamp("2020-01-01 00:00:00"), Hour));
        assert!(delta.contains(r#"DATE_DIFF('HOUR', DATE_TRUNC('hour', "#), "{delta}");
        assert!(delta.contains(r#", DATE_TRUNC('hour', t0."ts"))"#), "{delta}");
    }

    #[test]
    fn a_decimal_literal_says_its_precision_and_scale() {
        use ibis_core::prelude::lit_as;
        let one = |e: Expr| sql(&t().select([e.name("x")]).unwrap());
        let decimal = one(lit_as(1.1, DataType::Decimal { precision: 38, scale: 9 }));
        assert!(decimal.contains("CAST(1.1 AS DECIMAL(38, 9))"), "{decimal}");
        // a shift is an int64 whatever is shifted
        let shift = one(col("a").lshift(2));
        assert!(shift.contains(r#"(CAST(t0."a" AS BIGINT) << 2)"#), "{shift}");
    }

    #[test]
    fn a_substring_counts_from_zero_and_from_the_end() {
        let one = |e: Expr| sql(&t().select([e.name("x")]).unwrap());
        let s = || col("s");
        assert!(one(s().substr(2, None)).contains(r#"SUBSTRING(t0."s", 3)"#));
        // Python's s[-2]: one character, two from the end
        let from_end = one(s().at(-2));
        assert!(from_end.contains(r#"SUBSTRING(t0."s", (CAST(LENGTH(t0."s") AS INTEGER) + -1), 1)"#), "{from_end}");
        // a start that is an expression is either
        let computed = one(s().substr(col("a"), None));
        assert!(
            computed.contains(r#"CASE WHEN t0."a" >= 0 THEN t0."a" + 1 ELSE t0."a" + 1 + CAST(LENGTH("#),
            "{computed}"
        );
        // a pad never cuts a string that is already longer
        let padded = one(s().lpad(4, "-"));
        assert!(padded.contains(r#"LPAD(t0."s", GREATEST(CAST(LENGTH(t0."s") AS INTEGER), 4), '-')"#), "{padded}");
        // strip takes off every kind of ASCII whitespace
        assert!(one(s().strip()).contains("TRIM(t0.\"s\", ' \t\n\r\u{b}\u{c}')"));
        // s.concat(..) of strings is `||`; sep.join(parts) is CONCAT_WS
        let concat = one(s().concat([lit("a")]));
        assert!(concat.contains(r#"(t0."s" || 'a')"#), "{concat}");
        let joined = one(lit("-").join([s(), lit("c")]));
        assert!(joined.contains(r#"CONCAT_WS('-', t0."s", 'c')"#), "{joined}");
    }

    #[test]
    fn a_zone_is_part_of_a_timestamps_type_not_of_its_value() {
        let t = Table::named("e", Schema::of(&[("ts", DataType::Timestamp { tz: None, scale: 6 })]));
        let zoned = |zone: &str| DataType::Timestamp { tz: Some(zone.into()), scale: 6 };
        let one = |e: Expr| compile(&GenericDialect, &t.select([e.name("x")]).unwrap());
        // given a zone, the column is the same column: its wall clock is UTC's
        assert_eq!(one(col("ts").cast(zoned("UTC"))).unwrap(), r#"SELECT t0."ts" AS "x" FROM "e" AS t0"#);
        assert_eq!(one(col("ts").cast(zoned("PST8PDT"))).unwrap(), r#"SELECT t0."ts" AS "x" FROM "e" AS t0"#);
        // UTC's wall clock can be read; another zone's would need converting
        assert!(one(col("ts").cast(zoned("UTC")).hour()).is_ok());
        for wall_clock in [
            col("ts").cast(zoned("PST8PDT")).hour(),
            col("ts").cast(zoned("PST8PDT")).cast(DataType::Timestamp { tz: None, scale: 6 }),
            col("ts").cast(zoned("PST8PDT")).date(),
        ] {
            let err = one(wall_clock).unwrap_err().to_string();
            assert!(err.contains("PST8PDT"), "{err}");
        }
        // the moment a query runs is in UTC
        let now = t.select([now().name("x"), today().name("d")]).unwrap();
        assert_eq!(now.schema().to_string(), "x: timestamp('UTC'), d: date");
    }

    #[test]
    fn a_constant_group_key_is_named_by_its_place() {
        let q = t().group_by([lit("a").name("key"), col("a")]).agg([count().name("n")]).unwrap();
        let sql = sql(&q);
        assert!(sql.ends_with(r#"GROUP BY 1, t0."a""#), "{sql}");
    }

    #[test]
    fn create_table_says_what_is_temporary_and_what_is_not_null() {
        let mut schema = Schema::of(&[("a", DataType::Int64), ("s", DataType::String)]);
        schema.fields[0].nullable = false;
        let here = Target::new(ibis_core::Namespace::CURRENT, "t");
        let ddl = |temp| ddl::create_table_statement(&GenericDialect, &here, &schema, temp).unwrap();
        assert_eq!(ddl(false), r#"CREATE TABLE "t" ("a" BIGINT NOT NULL, "s" VARCHAR)"#);
        assert_eq!(ddl(true), r#"CREATE TEMPORARY TABLE "t" ("a" BIGINT NOT NULL, "s" VARCHAR)"#);
        assert_eq!(create_table_sql(&GenericDialect, "t", &schema).unwrap(), ddl(false));
    }

    #[test]
    fn a_table_of_another_database_is_named_with_it() {
        use ibis_core::Namespace;
        let schema = Schema::of(&[("a", DataType::Int64)]);
        let other = Namespace { catalog: None, database: Some("other".into()) };
        let far = Namespace { catalog: Some("cat".into()), database: Some("other".into()) };
        let here = Table::named("t", schema.clone());
        let there = Table::named_in(&other, "u", schema.clone());
        let joined = here.join(&there, ["a"], JoinKind::Inner).unwrap();
        let sql = sql(&joined);
        assert!(sql.contains(r#"FROM "t" AS t0 INNER JOIN "other"."u" AS t1"#), "{sql}");
        assert_eq!(qualified(&GenericDialect, &far, "u").unwrap(), r#""cat"."other"."u""#);
        // a catalog by itself has databases, not tables
        let nowhere = Namespace { catalog: Some("cat".into()), database: None };
        assert!(qualified(&GenericDialect, &nowhere, "u").is_err());
        // a temporary table is the connection's
        let to = Target::new(&other, "u");
        assert_eq!(
            ddl::create_table_statement(&GenericDialect, &to, &schema, false).unwrap(),
            r#"CREATE TABLE "other"."u" ("a" BIGINT)"#
        );
        assert!(ddl::create_table_statement(&GenericDialect, &to, &schema, true).is_err());
    }

    #[test]
    fn groups_are_kept_by_a_condition_on_them() {
        let q = t().group_by(["s"]).having([count().gt(1)]).agg([col("a").sum().name("total")]).unwrap();
        assert_eq!(q.schema().to_string(), "s: string, total: int64");
        let sql = sql(&q);
        assert!(sql.contains(r#"(COUNT(*) > 1) AS "ibis_having_0""#), "{sql}");
        assert!(sql.contains(r#"WHERE t1."ibis_having_0""#), "{sql}");
    }

    #[test]
    fn a_chain_of_joins_holds_colliding_names_until_columns_are_chosen() {
        let (a, b, c) = (t(), t().view(), t().view());
        let joined = a.join(&b, ["a"], JoinKind::Inner).unwrap().join(&c, [a.col("a").eq(c.col("a"))], JoinKind::Inner);
        // `s`, `s_right`, and a third `s` that has no name left
        let joined = joined.unwrap();
        assert_eq!(joined.collisions(), ["s_right"]);
        let err = compile(&GenericDialect, &joined).unwrap_err().to_string();
        assert!(err.contains("name collisions"), "{err}");
        // by table, each is in reach; `b.a` is the key the inner join gives once
        let chosen = joined.select([a.col("s"), b.col("a").name("key"), c.col("s").name("third")]).unwrap();
        assert!(chosen.collisions().is_empty());
        let sql = sql(&chosen);
        assert!(sql.starts_with(r#"SELECT t4."s" AS "s", t4."a" AS "key", t4."s_right__ibis_collision_2" AS "third""#));
        assert!(sql.contains(r#"t1."s" AS "s_right__ibis_collision_2""#), "{sql}");
    }

    #[test]
    fn a_table_joined_again_is_the_right_side_of_the_comparison() {
        // `u` grouped holds a column of `u`: joined to `u` once more, the
        // column on the right of the comparison is the new `u`'s
        let u = u();
        let grouped = u.group_by([col("a").name("first")]).agg([col("b").sum().name("total")]).unwrap();
        let again = grouped.join(&u, [col("first").ne(u.col("a"))], JoinKind::Inner).unwrap();
        let sql = sql(&again);
        assert!(sql.ends_with(r#"AS t0 INNER JOIN "u" AS t1 ON (t0."first" <> t1."a")"#), "{sql}");
        // every row with every row
        let cross = sql_of_cross();
        assert!(cross.contains(r#"FROM "t" AS t0 INNER JOIN "u" AS t1 ON TRUE"#), "{cross}");
    }

    fn sql_of_cross() -> String {
        sql(&t().cross_join(&u()).unwrap())
    }

    struct Totals;
    impl Dialect for Totals {
        fn name(&self) -> &str {
            "totals"
        }
        fn supports_rollup(&self) -> bool {
            true
        }
    }

    #[test]
    fn a_rollup_totals_each_leading_part_of_its_keys() {
        let q = t().rollup(["s", "a"]).agg([count().name("n"), grouping("a").name("total")]).unwrap();
        assert_eq!(q.schema().to_string(), "s: string, a: int64, n: int64, total: int64");
        assert_eq!(
            compile(&Totals, &q).unwrap(),
            r#"SELECT t0."s" AS "s", t0."a" AS "a", COUNT(*) AS "n", CAST(GROUPING(t0."a") AS BIGINT) AS "total" FROM "t" AS t0 GROUP BY ROLLUP (t0."s", t0."a")"#
        );
        // an engine that has none says so
        let err = compile(&GenericDialect, &q).unwrap_err().to_string();
        assert!(err.contains("rollup"), "{err}");
        // and `grouping` is of a rollup's key
        let err = t().group_by(["s"]).agg([grouping("s").name("g")]).unwrap_err().to_string();
        assert!(err.contains("grouping()"), "{err}");
    }

    #[test]
    fn an_item_with_a_comma_is_never_found_in_a_set() {
        let q = t().select([col("s").find_in_set(["a", "b, c", "d"]).name("at")]).unwrap();
        let sql = sql(&q);
        // the places of the others are their own: 0 and 2
        assert!(sql.contains("= 'a') THEN 0") && sql.contains("= 'd') THEN 2"), "{sql}");
        assert!(!sql.contains("b, c"), "{sql}");
    }

    #[test]
    fn rank_is_a_function_of_the_window() {
        let q = t().mutate([(rank().over(WindowSpec::new().order_by([desc("a")])) + 1).name("place")]).unwrap();
        let sql = sql(&q);
        assert!(sql.contains(r#"RANK() OVER (ORDER BY t0."a" DESC NULLS LAST)"#), "{sql}");
    }

    #[test]
    fn strftime_patterns_translate() {
        assert_eq!(strftime_to_date_format("mysql", "%Y-%m-%d %H:%M:%S").unwrap(), "%Y-%m-%d %H:%i:%S");
        assert_eq!(strftime_to_java_format("spark", "%Y-%m-%d %H:%M:%S.%f").unwrap(), "yyyy-MM-dd HH:mm:ss.SSSSSS");
        // letters that are not directives are quoted: bare, Java reads them as fields
        assert_eq!(strftime_to_java_format("spark", "%Y%m%dT%H h").unwrap(), "yyyyMMdd'T'HH 'h'");
        assert_eq!(strftime_to_java_format("spark", "%A o'clock").unwrap(), "EEEE 'o''clock'");
        assert!(strftime_to_java_format("spark", "%Q").is_err());
    }
}
