# Changelog

All notable changes to this project are documented here. Format: [Keep a Changelog](https://keepachangelog.com/).

## [Unreleased]

### Added
- Arrays, structs and maps. `DataType::{Array, Struct, Map}` with Arrow conversion and `FromStr` for Ibis's type spellings (`"map<string, array<int64>>".parse()`); `Value::{Array, Struct, Map}`, and `lit(vec![1, 2, 3])` is an array literal.
- Expressions over them, named as in Ibis: `array`, `struct_`, `map`, `range`; on arrays `at`, `slice`, `concat` (and `+`), `repeat` (and `*`), `contains`, `index`, `remove`, `unique`, `sort`, `union`, `intersect`, `flatten`, `zip`, `mins`/`maxs`/`sums`/`means`/`anys`/`alls`/`modes`, `map`/`filter` and their `_with_index` forms taking Rust closures, `unnest`; on structs `field`; on maps `get`, `get_or`, `contains`, `keys`, `values`, `length`, `+`. `collect` aggregates a column into an array.
- `Table::unnest(column, offset, keep_empty)`, `Table::unpack(columns)` and `Table::lift(column)`.
- Support in ibis-duckdb, ibis-postgres (arrays; structs and maps as JSONB), ibis-clickhouse (`Array`, named `Tuple`, `Map`), ibis-trino (`ARRAY`, `ROW`, `MAP`) and ibis-spark (`ARRAY`, `STRUCT`, `MAP`): expressions, results, `create_table` and `table`. SQLite, MySQL and Impala refuse the types; Polars does not support them yet.
- `ibis_sql::json`: nested values to and from JSON, the form several engines exchange them in.
- `Dialect` hooks: `nested_literal`, `array_lambda`, `unnest`, `unnest_in_select`, `in_subquery_needle`. The default `type_name` spells nested types as DuckDB does.
- `Backend` methods for tables and views, as on an Ibis connection: `create_empty_table`, `drop_table`, `insert` (append or overwrite, from Arrow data), `insert_from` (from a query), `rename_table`, `create_view`, `drop_view`. They have default bodies (`Unsupported`, or built on the others), so a backend outside this repository still compiles. All nine backends implement them; Polars has no views yet.
- `ibis_sql::ddl`: the statements behind those methods, shared by the SQL backends through the `SqlClient` trait and the `sql_client_methods!` macro. `Dialect::rename_table` and `Dialect::truncate_table` for the engines that spell those differently.
- `ibis_core::convert::conform_to`: Arrow data matched to a table's columns by name and cast to its types.
- Conformance: 25 of Ibis's tests of the connection API (`test_client`, and the two of that kind in `test_struct` and `test_map`) run as procedures against each backend (`crates/ibis-conformance/src/client.rs`).
- Conformance: `test_array`, `test_struct` and `test_map` ported, 311 cases. `conformance/memtables.json` takes any Ibis type for a column and gained Ibis's `array_types`, `struct` and `map` tables.

- ibis-polars: arrays, structs and maps. An array is a Polars list, a struct a struct, a map a list of `{key, value}` structs; tables, literals and results carry all three. Operations Polars has an expression for become that expression; the others (`zip`, map lookups and merges, `index`, `remove`, `unique`, `union`, `intersect`, `flatten`, `modes`, repeat) are computed row by row in Rust, so they work on columns as well as literals. `map` and `filter` run inside `list.eval`; a function that reads a column there is `Unsupported`. `unnest` (in a select, inside an expression, or `Table::unnest`) explodes the frame; `collect` gathers a group into a list. This supersedes "Polars does not support them yet" above.
- ibis-polars: views (`create_view`, `drop_view`): a named query, planned again each time it is read.
- `Backend::create_table_with(name, schema, data, CreateOptions { overwrite, temp })`: a table from a schema and data, failing on an existing table unless `overwrite`, temporary with `temp` (not on Trino, Spark, Impala or ClickHouse). `Backend::create_table_from(name, query, options)` creates one from a query, which may read the table it replaces.
- A `Field` with `nullable: false` is created `NOT NULL`, and `Backend::table` reports it on DuckDB, SQLite, Postgres, MySQL, ClickHouse and Trino.
- `Backend::upsert(name, data, on)` and `upsert_from(name, query, on)`: `MERGE INTO` on DuckDB and Postgres, `Unsupported` elsewhere (as in Ibis).
- `Backend::sql(query)`: a query in the engine's own SQL as a table expression (`RelOp::Sql`, `Table::sql`), on every backend.
- ibis-polars: `Backend::sql`, through Polars's own SQL (`polars-sql`, the `sql` feature of the `polars` crate; a new dependency, with `sqlparser` behind it). The query sees the connection's tables and views.
- `ibis_sql::ddl`: `create_table`, `create_table_statement`, `upsert_from`, `sql`; `SqlClient::after_create`. `Dialect` hooks `column_type`, `temporary`, `create_table_suffix`, `merge`.
- `ibis_core::scratch_name`: a name for a table or view the library creates and drops again.
- Conformance: 18 more of Ibis's client tests (create options, temporary tables, nullability, `sql`, upsert, inserts by column name, a table replaced by a query on itself): 43 in all.
- `Table::alias(name)` and `Backend::sql_over(table, query)` (Ibis `t.alias(name)` and `t.sql(query)`): SQL in the engine's dialect that reads the aliased expressions of `table` as tables of those names. `RelOp::Alias`; `RelOp::Sql` carries the views it reads, compiled as common table expressions; `Table::sql_over` and `Table::aliases` for backends. On every backend, Polars included.
- `Table::as_scalar()` (Ibis `t.as_scalar()`): a one-column table as a value.
- `SqlClient::query_schema`: how a backend reads the columns of a query's result. The default is the short-lived view `sql` already used; ibis-trino runs the query for no rows instead, so a query with an unnamed column works there.
- `ibis_sql::sql_query`: the text of a SQL query after the common table expressions it reads.
- Reductions: `mode`, `median`, `approx_median`, `approx_nunique`, `kurtosis` and `kurtosis_pop`, `bit_and`, `bit_or`, `bit_xor`, `arbitrary`, and `first`/`last` as reductions (the first and last value that is not NULL). Each backend has the ones its engine has, as in Ibis; the rest are `Unsupported`. `approx_nunique` counts exactly on Postgres, SQLite and MySQL, which have no approximate count, and on Polars. ibis-sqlite registers aggregates for `mode`, the bitwise three, `first` and `last`. ibis-polars enables the `mode`, `moment` and `bitwise` features of `polars`.
- Reductions of more than one argument: `argmin(key)` and `argmax(key)`, `cov(other)` and `cov_pop(other)`, `corr(other)` and `corr_pop(other)`. `AggOptions` (further arguments, an order, `distinct`, `include_null`) is what a reduction carries besides its argument and condition; `Dialect::reduction` is where a dialect writes one. `argmin`/`argmax` everywhere but MySQL and Impala; covariance and correlation on DuckDB, Postgres, Trino, Spark, ClickHouse and Polars (each engine names the sample's correlation, the population's, or both: the other is `Unsupported`, as in Ibis). ibis-polars enables the `cov` feature of `polars`.
- Quantiles: `quantile(q)`, `quantiles([q, ...])` (an array of them), `approx_quantile(q)`, `approx_quantiles([...])` (`AggFunc::Quantile`, `AggFunc::ApproxQuantile`). Of numbers a quantile is interpolated and a float; of text and dates it is one of the values. Exact on DuckDB, Postgres, ClickHouse, Spark and Polars (one fraction at a time there); approximate on those and Trino (Postgres and Polars answer exactly). Not on SQLite, MySQL or Impala.
- Conformance: 10 more ids of `test_aggregation` (`test_quantile`, `test_string_quantile[quantile]`, `test_date_quantile` with goldens; `test_approx_quantile` as procedures). Memtable `approx_quantile_x`.
- `group_concat(sep)` (`AggFunc::GroupConcat`): the strings of a group joined into one, NULL for none. `Expr::order_by(keys)` gives a reduction the order it reads its rows in (Ibis `order_by=`): used by `group_concat` here, and by `first`, `last` and `collect` once they take one. `STRING_AGG` on DuckDB and Postgres, `GROUP_CONCAT` on SQLite, MySQL and Impala, joined arrays on Trino, Spark and ClickHouse, `str.join` on Polars. Ordered on DuckDB, Postgres, MySQL, Trino and Polars. Over a window everywhere but Polars, Impala and MySQL (ClickHouse, Trino and Spark included, which Ibis marks).
- Conformance: 9 more ids of `test_aggregation` (`test_group_concat`, `test_group_concat_ordered`, `test_group_concat_over_window`). Memtable `group_concat_window`.
- `ExprCompiler::standard_reduction`, `by_key`, `percentile`, `fractions`, `agg_order`, `string_agg` and `unordered`, for a dialect's `reduction`.
- Conformance: 26 more ids of `test_aggregation` (`argmin`/`argmax` 16, `test_corr_cov` 10).
- `ExprCompiler::call_agg`, for a dialect's `agg`.
- `Table::value_counts(expr)` and `Table::topk(expr, k)` (Ibis `col.value_counts()`, `col.topk(k)`), with Ibis's column names (`<name>_count`).
- Conformance: 13 more ids of `test_aggregation` (a filter before a grouping, a `CASE` inside a reduction, grouping by an expression and by a constant, `value_counts`, `topk`, the sum of no rows, default names of unnamed reductions), passing on all nine backends. Memtables `grouped_case` and `project_names`.
- Conformance: 27 more ids of `test_aggregation`: 20 cases with goldens (`mode`, `notany`, `notall`, kurtosis, `approx_nunique`, the bitwise reductions, the medians) and 7 procedures for the reductions whose answer the engine chooses (`first`, `last`, `arbitrary`, `approx_median`; `crates/ibis-conformance/src/reductions.rs`). The Python-UDF ids are marked not applicable; `conformance/not_applicable.json` now also takes the id of one parameter (`module::test[param]`).
- Conformance: `test_dot_sql` ported, 15 tests as procedures (`crates/ibis-conformance/src/dot_sql.rs`), passing on all nine backends (one expected failure on Polars, as in Ibis). Its 44 `transpile` ids and the repr test are marked not applicable: ibis-rs passes SQL on as written and has no translator between dialects.
- `Expr::include_null()` and `Expr::distinct()` on a reduction (Ibis `include_null=True`, `distinct=True`), and `Expr::order_by` is now read by `first`, `last` and `collect`: `col("x").collect().distinct().order_by([col("x").desc()])`. DuckDB, Postgres, Trino and Polars take all three; SQLite takes an order and NULLs for `first`/`last` (new registered aggregates `ibis_first_null`, `ibis_last_null`); Spark takes NULLs for `first`/`last` and `distinct` for `collect`; ClickHouse takes `distinct` for `collect`. The rest is `Unsupported`, as in Ibis.
- `nunique()` (Ibis `t.nunique()`, `AggFunc::CountDistinctStar`): the number of distinct rows, with `filter_where` for a condition. `Dialect::count_distinct_rows` is the hook; not on SQLite.
- An ordered `first` or `last` in a projection, or under `.over(w)`, is `FIRST_VALUE`/`LAST_VALUE` over a window in that order (after the window's own), as Ibis compiles it.
- `ExprCompiler::ordered`: `[DISTINCT ]arg[ ORDER BY ...]`, for a dialect's `reduction`.
- Conformance: the last 36 ids of `test_aggregation`, all procedures (`test_first_last` with NULLs kept, `test_first_last_ordered`, `test_first_last_ordered_in_mutate`, `test_collect`, `test_count_distinct_star`, `test_corr_cov[*-corr_samp]`). Beyond Ibis's marks: Postgres keeps NULLs in `first`/`last`, SQLite reads them in an order, Spark keeps NULLs under a condition, MySQL counts distinct rows under a condition, Polars does an ordered `first` in a projection.
- Intervals: `DataType::Interval(IntervalUnit)` (Ibis `interval('D')`, parsed and printed that way), `interval(n, unit)` (Ibis `ibis.interval(days=n)`), `Expr::as_interval(unit)` and a cast of an integer to an interval type. `+` and `-` move a timestamp or a date by one; intervals add, subtract and multiply by an integer; the difference of two timestamps or two dates is typed as an interval. On all nine backends, down to the microsecond (the millisecond on SQLite and Trino).
- `Expr::shifts()` and `Shift`: the steps an interval expression stands for (a count, a unit, forward or back), weeks as days and quarters as months. `Dialect::date_shift` compiles one step; `ExprCompiler::default_date_shift` and `ibis_sql::interval_unit_name` are the standard spelling. ibis-polars uses `offset_by` (a new feature of the `polars` dependency).
- Conformance: 35 more ids of `test_temporal` (`test_integer_to_interval_timestamp`, `test_integer_to_interval_date`, six of `test_temporal_binop`, `test_temporal_binop_pandas_timedelta`, `test_interval_add_cast_scalar`, `test_interval_add_cast_column`). Beyond Ibis's marks: years and months on Polars, weeks on Trino, sub-second units on ClickHouse, sums of intervals on SQLite, MySQL and Impala, and quarters everywhere (Ibis expects its own quarter test to fail).
- `Expr::delta(other, unit)` (Ibis `delta`): how many times a unit turns over between two dates or two timestamps, in every unit on every backend that has it. `Expr::epoch_days()`, `Expr::epoch_seconds()`, `Expr::iso_year()` (`Func::Delta`, `Func::EpochSeconds`, `Func::IsoYear`).
- A number cast to a timestamp is that many seconds since 1970, and `Expr::as_timestamp(unit)` takes seconds, milliseconds, microseconds or nanoseconds (`Func::TimestampFromEpoch`). The result is the same wall-clock time on every engine, whatever the session's time zone.
- `Dialect::date_diff` and `Dialect::timestamp_from_micros`; `ibis_core::expr::{delta_ends, epoch_micros, unit_arg}` are what both the SQL compiler and ibis-polars compile from.
- Conformance: 32 more ids of `test_temporal`: 27 with goldens and 5 procedures (`crates/ibis-conformance/src/moments.rs`: `test_integer_to_timestamp`, `test_timestamp_extract_epoch_seconds`, which Python Ibis on DuckDB cannot make a golden for). All pass on all nine backends. Beyond Ibis's marks: ISO years on MySQL, SQLite, Spark and Impala; a delta of timestamps on Polars, SQLite, MySQL, Spark and Impala; `as_timestamp` in every unit on every backend; a float as a timestamp on ClickHouse and Impala; far-off timestamps on ClickHouse, Spark and Polars. The two tests of SQL text are marked not applicable.
- `Expr::bucket(width)` and `Expr::bucket_offset(width, offset)` (Ibis `bucket`): the start of the fixed-width bucket a timestamp falls in, counted from 1970-01-01 00:00:00. It compiles to arithmetic on `delta`, `microsecond` and `as_timestamp` (`ibis_core::expr::bucket_expr`), so every backend has it with no code of its own; Ibis has it on four of these nine.
- `Expr::as_timestamp` also takes a C `strptime` pattern (`col("s").as_timestamp("%m/%d/%y")`; `AsTimestamp` is what it converts its argument to), and `Expr::as_date(format)`: a string read by a pattern, NULL where it does not match (`Func::StringToTimestamp`, `Func::StringToDate`). Each dialect translates the pattern as it does for `strftime`; ibis-sqlite registers `ibis_strptime` (SQLite has no parser), built on the new `ibis_core::convert::strptime`.
- Conformance: 9 more ids of `test_temporal` (`test_timestamp_bucket`, `test_timestamp_bucket_offset`, the `[mysql_format]` ids of `test_string_as_timestamp` and `test_string_as_date`), passing on all nine backends. The `[pyspark_format]` ids, which pass Java's pattern through to the engine, are marked not applicable.
- Time zones: a cast between a timestamp without a zone and one with any zone compiles, as a change of type (the SQL backends keep the value as UTC's wall clock; results come back as Arrow timestamps with the zone). Comparisons between the two work. What reads the wall clock of a zone other than UTC (fields, `truncate`, `strftime`, `delta`, a cast to a date or back to no zone) is `Unsupported` on the SQL backends. `DataType::foreign_zone`.
- `now()` and `today()` (Ibis `ibis.now()`, `ibis.today()`; `Func::Now`, `Func::Today`): the moment the query runs, a `timestamp('UTC')`, and its date in UTC, on every backend whatever the session's zone.
- Conformance: 18 more ids of `test_temporal`: `test_timestamp_comparison_filter` and its numpy twin (12), `test_timestamp_with_timezone_literal` (2) with goldens; `test_now`, `test_today` and their `_from_projection` twins as procedures. All pass on all nine backends (Ibis marks MySQL, Spark, Impala and SQLite for the zone literal).
- Bitwise operators on integers: `Expr::bitwise_and`, `bitwise_or`, `bitwise_xor`, `bitwise_not`, `lshift`, `rshift` (Ibis `&`, `|`, `^`, `~`, `<<`, `>>`; `Func::BitwiseAnd` and five more). The result is the wider of the two integers, and an int64 for a shift, as in Ibis. On every backend: operators where the engine has them, functions on ClickHouse, Trino and Impala, `(a | b) - (a & b)` for SQLite's missing XOR, signed results on MySQL (its operators answer in `BIGINT UNSIGNED`), powers of two on Polars.
- `random()` (Ibis `ibis.random()`, `Func::Random`): a float in `[0, 1)`, drawn again for each row. On the eight SQL backends; not on Polars (as in Ibis).
- `Expr::histogram(nbins)` (Ibis `histogram(nbins=n)`): the number of the equal-width bin a value falls in. Arithmetic on the column and its minimum and maximum, which a projection reads as window functions; no backend code.
- A literal with a decimal type (`lit_as(1.1, DataType::Decimal { precision: 38, scale: 9 })`) compiles to a cast to that type; the digits alone were read as whatever the engine makes of them.
- ibis-sqlite: a column declared `DECIMAL(p, s)` or `NUMERIC(p, s)` is read as that decimal (it was a string).
- Conformance: 48 more ids of `test_numeric`: 46 with goldens (`test_numeric_literal`, two of `test_decimal_literal`, `test_bitwise_columns`, `test_bitwise_shift`, `test_bitwise_scalars`, `test_bitwise_not_*`, `test_histogram`, the two logarithms with a base, `test_*_round_is_integer`, `test_memtable_decimal`) and 2 procedures (`crates/ibis-conformance/src/random.rs`: `test_random`, `test_random_different_per_row`). Memtables `x_floats`, `range100`, `decimal_ints`, `decimal_decimals`; `gen_goldens.py` loads decimal columns. All pass on all nine backends except `random()` on Polars. The schema check has its first expected failure: `test_decimal_literal[default]`, where Ibis's type is a `decimal` with no precision.
- String operations: `Expr::translate(from, to)`, `find_in_set(items)`, `split(delimiter)` and `re_split(pattern)` (arrays of strings), `join(parts)` (Python's `sep.join(parts)`; the parts may be one array, and `arr.join([sep])` joins an array), `levenshtein(other)`, `substitute(pairs, default)`. `Func::{Translate, StringSplit, RegexSplit, StringJoin, ArrayStringJoin, Levenshtein}`; `find_in_set` and `substitute` are a `CASE`, so they run everywhere. `split`, `re_split` and array joins on the six backends with arrays; `translate` everywhere but MySQL and Polars; `levenshtein` everywhere but MySQL and Polars (ClickHouse `editDistanceUTF8`, Postgres through its `fuzzystrmatch` extension, SQLite through a function this crate registers).
- `Expr::at`, `Expr::slice` and `Expr::concat` work on strings as Python's `s[2]`, `s[1:3]` and `s.concat(...)` do (`ibis_core::expr::string_form` is the rewrite, shared by the SQL compiler and ibis-polars).
- `ExprCompiler::whitespace` (the characters `strip` takes off, as a literal) and `ExprCompiler::length` (a string's length as the dialect counts it), for a dialect's `func`.
- ibis-sqlite registers `ibis_translate`, `ibis_levenshtein`, `ibis_upper` and `ibis_lower` on the connection.
- Conformance: 69 more ids of `test_string` (literals, `translate`, `find_in_set`, `split`, `join`, the slices of `test_substring`, `test_capitalize`, `test_levenshtein`, `test_re_split*`, `test_concat*`, `test_subs*`, and the two tests on strings with whitespace, accents and an emoji), 68 with goldens and one procedure (`crates/ibis-conformance/src/strings.rs`: `test_empty_array_string_join`, where DuckDB 2 no longer gives the NULL the test asks for). Memtables `strings_accents`, `strings_plain`, `arr_empty_abc`.
- `Expr::identical_to(other)` (Ibis `identical_to`, `Func::IdenticalTo`): equal, with NULL equal to NULL. `IS NOT DISTINCT FROM`, `IS` on SQLite, `<=>` on MySQL and Spark, `eq_missing` on Polars.
- `Expr::try_cast(type)` (Ibis `try_cast`, `Func::TryCast`): a cast that gives NULL where the value does not fit. `TRY_CAST` on DuckDB, Trino and Spark, `accurateCastOrNull` on ClickHouse, a plain `CAST` on Impala (which answers NULL), a cast that is not strict on Polars; `Unsupported` on Postgres, MySQL and SQLite, which have none (as in Ibis).
- `Expr::typeof_()` (Ibis `typeof`, a reserved word in Rust; `Func::TypeOf`): the engine's own name for a value's type. Not on MySQL or Polars.
- `Expr::hash()` (Ibis `hash`, `Func::Hash`): an int64 the engine computes from a value. On every backend, each with its own function (Trino and MySQL, where Ibis has none, through `xxhash64` and the first 64 bits of an MD5; SQLite through a function this crate registers).
- `Expr::hexdigest()` (Ibis `hexdigest`, `Func::HexDigest`): the SHA-256 of a string in hexadecimal. Not on SQLite or Polars (as in Ibis).
- `Table::filter` takes a predicate with a window function in it (`t.filter([col("x").mean().over(w).gt(3)])`), as Ibis does: the predicate is computed as a column over the rows before the filter, filtered on, and dropped. It was an error asking for a `mutate` first.
- Conformance: 34 more ids of `test_generic`: 26 with goldens (`test_null_literal*`, `test_boolean_literal`, `test_identical_to`, `test_filter_with_window_op`, `test_mutate_rename`, `test_int_column`, `test_int_scalar`, four `test_select_*`, `test_union_generates_predictable_aliases`, `test_comparison_with_decimal_literal`, `test_cast[array]` and `[struct]`, nine of the `test_try_cast*` ids, `test_hexdigest`) and 8 procedures (`crates/ibis-conformance/src/engine.rs`: `test_hash`, `test_typeof`, `test_null_literal_typed_typeof`). Memtables `xy_dups`, `penguin`, `try_cast_ab`.
- `Table::slice(start, stop)` (Python's `t[start:stop]`): bounds may be negative, counted from the last row (`t.slice(Some(-3), None)` is the last three rows). Bounds from the front are a limit and an offset; one from the back numbers and counts the rows with window functions and filters on that, in the table's order if it ends in an `order_by`. On every backend, including the ones where Ibis has no limit that is an expression.
- `Table::sample(fraction)` (Ibis `t.sample(fraction)`): each row kept or not at random. On the eight SQL backends (not Polars, which has no `random()`).
- `Dialect::ranking_order`: what a ranking window is ordered by when the expression gives it no order. Spark and Impala refuse `ROW_NUMBER() OVER ()`, and get a constant.
- Conformance: 17 more ids of `test_generic`: the four negative ids of `test_static_table_slice`, `test_dynamic_table_slice` (8) and `test_dynamic_table_slice_with_computed_offset` with goldens, passing on all nine backends; `test_order_by_random`, `test_sample[subquery-row]`, `[table-row]` and `test_sample_memtable` as procedures.
- Conformance: `test_column` is a ported module (`test_distinct_column`, 4 ids), and `test_conditionals` is complete (`test_ibis_case_still_works`, 3 ids: Python's deprecated `case()` builder builds what `Expr::cases` does). `test_set_ops::test_table_set_operations_api` (3 ids) is marked not applicable: it tests the arity of Python's variadic functions.
- Query parameters: `param(dtype)` (Ibis `ibis.param(dtype)`) is a value given when the query runs, and `Table::bind([(param, value), ...])` (Ibis `expr.execute(params={...})`) puts a value in its place, cast to the parameter's type (a date parameter takes a string). `Expr::bind` and `Rel::bind` are the rewrite: it reaches into subqueries and keeps relation ids, so bound columns still resolve. No backend code: a bound parameter is a literal. A parameter of an array, struct or map type works where those types do.
- Conformance: `test_param` is a ported module, all 21 ids (`conformance/cases/test_param.py`, `crates/ibis-conformance/src/cases/param.rs`): the Python side is the expression with the value written in, the Rust side binds a parameter.
- Tables that hold their rows (Ibis `ibis.memtable`): `memtable(batches)` from Arrow data, `Table::in_memory(schema, batches)` with a schema (it renames the data's columns by position and casts them; the data may be empty) and `Table::from_rows(names, rows)` from rows of values (integers read as int64; `col0`, `col1`, ... when no names are given). `RelOp::InMemory`. A memtable belongs to no backend and can be joined with a backend's tables, read in a subquery, or be the data of `insert_from`, `upsert_from` and `create_table_from`.
- SQL backends load a memtable as a table of a new name for the length of one query and drop it again whether the query fails or not: a temporary table where the engine has them, a plain one on Trino, Spark, Impala and ClickHouse, and on MySQL when the query reads it twice. `Table::staged` (the expression reading catalog tables in place of its memtables, and the list of what to load: `Staged`), `ibis_sql::ddl::with_memtables`, `Dialect::temporary_read_twice`. ibis-polars reads the Arrow data in place. `create_view` over a memtable is refused, with the reason.
- `Table::distinct_on(on, Keep::{First, Last, None})` (Ibis `t.distinct(on=..., keep=...)`): one row for each value of the `on` columns, or with `Keep::None` only where there is just one; with no `on` columns `Keep::None` leaves the rows that occur once. Not on MySQL or Impala (no `first`/`last` aggregate), as in Ibis.
- `Table::pivot_longer(cols, names_to, values_to)` and `Table::pivot_wider(id_cols, names_from, names, values)` (Ibis `pivot_longer`, `pivot_wider`). `pivot_longer` is a union of one query per column, so it runs on all nine backends (Ibis's unnests an array and has no SQLite, MySQL or Impala); `pivot_wider` takes the names of the new columns, which Ibis reads with a query.
- `Table::info()` and `Table::describe()` / `describe_quantiles(qs)` (Ibis `t.info()`, `t.describe(quantile=...)`): a row of facts or statistics per column.
- `DataType::widest_ints`.
- Conformance: 51 more ids as procedures. `test_generic` is at 220 of 230 applicable ids (memtables 14, `distinct(on, keep)` 7, pivots 6, `info`/`describe` 7, the two error tests of `fill_null` and `drop_null`), `test_client` at 53 of 78 (memtables 13), `test_join` gains the two joins with data held in memory. Ibis's `diamonds` table is a fourth fixture. Eight ids are marked not applicable: tables made from pandas frames, PyArrow datasets and readers, geopandas, Python's Arrow C stream protocol, the interactive repr, and `test_memtable_cleanup` (it asserts a memtable stays registered on the connection; ibis-rs's is gone when the query is).
- `WindowSpec::range(preceding, following)`: a frame over a range of the order key's values (Ibis `ibis.range_window`). SQL backends had the frame in the IR already; Impala and MySQL have no such frame with an offset, and ibis-polars reports it `Unsupported`.
- `Backend::version()` (Ibis `con.version`): what the engine says its version is (`Dialect::version_query`, `ibis_sql::ddl::version`); on Polars the version of the crate.
- Conformance: `test_window` gains 7 ids and has one left: the range frame and `percent_rank` partitioned by an expression with goldens, and as procedures (`crates/ibis-conformance/src/frames.rs`) `lag`, `lead` and `ntile` over a window with no order (checked up to ordering, which is what Ibis's own marks say of the engines it fails on), a window ordered by a constant, and a running sum over a tie. `test_api` is ported: 6 ids. Thirteen ids are marked not applicable (windows over Python UDFs; Python attribute access, repr, `unbind`, `get_backend` and `==` on a connection).
- Conformance: `test_export` is a ported module, 27 of 43 applicable ids as procedures (`crates/ibis-conformance/src/export.rs`): what `Backend::execute` hands back is Arrow record batches, and the tests check their rows, column types (strings, int64, `Decimal128`, timestamps with and without a zone, the null type) and emptiness, for a table, a column, a single value and a memtable. Fifteen ids are marked not applicable (pandas batches, Python Polars, torch, the Arrow C stream protocol).
- ibis-duckdb: a column of the null type (a memtable column that is NULL throughout) can be created and loaded.
- File writers, each behind a cargo feature of ibis-core that ibis-rs forwards (`parquet`, `csv`, `json`, `delta`; none on by default). `Backend::to_parquet(table, path)`, `to_parquet_dir(table, dir, max_rows_per_file)`, `to_csv`, `to_json` and `to_delta` run the query and write its result; `ibis_core::write::{parquet, parquet_dir, csv, json, delta}` write Arrow batches and take the writer's own options (`parquet`'s `WriterProperties`, `arrow_csv`'s `WriterBuilder`; both crates are re-exported from ibis-core). New optional dependencies: `parquet`, `arrow-csv`, `arrow-json`, and for `delta` `deltalake-core`, `arrow-ipc` and `tokio`.
- File readers: `Backend::read_parquet(paths, table_name)`, `read_csv`, `read_json` and `read_delta(path, table_name)`. A path may be a pattern (`data/*.parquet`) and may carry Ibis's scheme (`parquet://`). ibis-duckdb reads files itself, as a temporary view over `read_parquet`, `read_csv` or `read_json`, and needs no feature. The other backends read with the Arrow crates, under the same features as the writers: with a table name the rows are loaded into a table of that name, without one they are a table in memory. `ibis_core::read::{parquet, csv, json, delta}` return that table in memory; `read::files` and `read::strip_scheme` are the path handling.
- `DataType::Uuid` and `uuid()` (Ibis `dt.uuid`, `ibis.uuid()`): a UUID type on DuckDB, Postgres, Trino and ClickHouse, text on the others; a given UUID is `lit_as(text, DataType::Uuid)` or a cast. Its values are text in a result (an Arrow string column). `uuid()` is each engine's function for a random one (written out of `RANDOMBLOB` on SQLite); MySQL's are version 1. Not on Polars. ibis-postgres decodes `uuid` columns, which were an error in a result.
- Conformance: `test_export` is at 38 of 43 applicable ids with the 11 file tests; `test_io` (12 ids, `crates/ibis-conformance/src/io.rs`), `test_uuid` (4 of 4 applicable) and `test_impure` (9 of 9 applicable; both in `crates/ibis-conformance/src/impure.rs`) are ported modules; `test_join` gains `test_semi_join_topk` (3 ids). 8 ids are marked not applicable: Python `uuid.UUID` objects, Python UDFs, one SQL snapshot.
- The parts of a URL, named as in Ibis: `protocol`, `authority`, `userinfo`, `host`, `file`, `path`, `query`, `query_key(name)`, `fragment` (`Func::Url*`); NULL where the URL has no such part. On Trino (`url_extract_*`; no `authority` or `userinfo`), ClickHouse (no `userinfo`), Impala and Spark (`parse_url`), and SQLite (a Rust function, `ibis_url_part`). The other engines have no URL functions (`Unsupported`, as in Ibis).
- `range(start, stop, interval)` over timestamps: the timestamps from `start` up to, not including, `stop`, a literal step apart; a step back counts down, a step of no time gives none. It is a rewrite in ibis-core (`ibis_core::expr::timestamp_range_expr`: the integer range mapped through date arithmetic and filtered), so it runs on every backend with arrays, Polars included.
- `Cached::new(&con, &query)` (Ibis `table.cache()`): a query's result kept as a table, temporary where the engine has temporary tables, for as long as the value or a clone of it lives, or until `release()`. It derefs to the `Table`.
- `DataType::MacAddr` and `DataType::Inet` (Ibis `macaddr`, `inet`): text on every engine, in results too; an `inet` literal is `toIPv4`/`toIPv6` on ClickHouse.
- A literal of bytes (`lit(Value::Binary(..))`) compiles on every SQL backend (`X'41'`, `'\x41'::BLOB` on DuckDB, `'\x41'::BYTEA` on Postgres, `unhex` on ClickHouse); it was `Unsupported` outside Spark and Impala.
- Conformance: `test_parse_url` (10 ids, procedures), `test_timestamp_range` and `test_timestamp_range_zero_step` (10, with goldens), `test_expr_caching` (5), `test_network` (3) and `test_binary` (1) are ported: `test_string` is at 126 of 127 applicable ids, `test_array` complete.
- `DataType::Json` (Ibis `json`): a JSON document, text in a result. On a document, `get("key")` and `at(i)` are a member of an object and an element of an array, as JSON (`Func::JsonGetItem`; Ibis `js["key"]`, `js[i]`); `unwrap_as(type)` is a string, number or boolean as a value, NULL for any other document (Ibis `js.str`, `js.int`, `js.float`, `js.bool`); `json_map()` and `json_array()` are an object as `map<string, json>` and an array as `array<json>` (Ibis `js.map`, `js.array`). A document is `lit_as(text, DataType::Json)` or a cast of a string. On DuckDB (`JSON`), Postgres (`JSONB`), Trino (`JSON`), MySQL (`JSON`), SQLite and Spark (text, with their JSON functions); MySQL, SQLite and Spark have no map or array form, as in Ibis. Not on ClickHouse, Impala or Polars.
- Conformance: `test_json` (13 ids, `crates/ibis-conformance/src/json.rs`) and `test_json_to_pyarrow` of `test_client`, as procedures on Ibis's `json_t` table (a memtable of conformance/memtables.json).
- `Table::asof_join(right, (on, right_on), AsOf::Backward | AsOf::Forward, by, tolerance)` (Ibis `asof_join`): each row with the nearest row of another table, at or before it or at or after it, among the rows that agree in the `by` columns, optionally no further off than a tolerance. It is a rewrite in ibis-core (a left join on the inequality, then a window that keeps the nearest pair), so it runs on every SQL backend; not on Polars, which has no left join on an inequality.
- Conformance: `test_asof_join` (8 ids, `crates/ibis-conformance/src/asof.rs`), as procedures with the rows `pandas.merge_asof` gives Ibis's tests.
- `DataType::Time` (Ibis `time`): a time of day, microseconds since midnight (`Value::Time`, Arrow `time64[us]`). `time("16:20:00")`, `time_from_hms(h, m, s)`, `Expr::time()` (a timestamp's or a string's), `Expr::as_time(format)`, `delta` of two times, and `hour`, `minute`, `second`, `millisecond`, `microsecond` of one. On DuckDB, Postgres, MySQL, Trino, SQLite (as text) and Polars, in expressions, results, `create_table` and `table`; `Unsupported` on ClickHouse, Impala and Spark. `Func::TimeFromHms`, `Func::StringToTime`; `convert::parse_time` and `format_time`.
- Intervals as values. An interval by itself (a literal, an integer cast to one, a sum of them, the difference of two timestamps or of two dates) compiles to the count of its unit on every backend, and a result holds the column as an Arrow duration: in seconds for seconds and longer units, in the unit itself for finer ones, and as a year-month interval for months, quarters and years. `expr::interval_count`, `IntervalUnit::{nanos, months, arrow_units}`; `DataType::from_arrow` reads a duration as an interval.
- `Expr::strftime` takes an expression as well as a `&str`. Every engine but SQLite wants a constant, so `Table::select` and `mutate` read a column that is a literal in the selection underneath as that literal, and two string literals around `+` as one (Ibis gets the same from merging the selections).
- `truncate("ns")`: the same as `"us"`, since a timestamp counts microseconds.
- `Table::sample_with(fraction, Sampling { block, seed })` (Ibis `sample(method=, seed=)`): `RelOp::Sample`, `TABLESAMPLE` on DuckDB, Postgres (stored tables) and Trino through the new `Dialect::table_sample` hook (`ibis_sql::TableSample`), the filter by a random number elsewhere; a seed on DuckDB and Postgres.
- `rowid()` (Ibis `t.rowid()`): the `rowid` of a stored table on DuckDB and SQLite (`Func::RowId`, `Dialect::has_rowid`).
- `Table::of(values)` (Ibis `expr.as_table()`): a table of one row of values that read no table.
- Decimals of more than 38 digits: `DataType::Decimal` with a precision past 38 is Arrow's `Decimal256`, on Postgres, ClickHouse and SQLite. The value still travels as a float.
- `"float16"` parses as `float32`: no engine has a half-precision float.
- Conformance: 11 more ids of `test_temporal` (times of day, interval values, a pattern from a column, truncation to nanoseconds), 9 of `test_generic` (a NULL time, a named literal, samples by block and with a seed, NaN filled like a NULL, a timestamp `try_cast` to an integer), 2 of `test_numeric` (a half-precision literal, a decimal of 76 digits), `test_to_pyarrow_decimal[decimal256]` and `test_rowid`. The three decimal literals that are infinite or NaN are not applicable (an Arrow decimal is neither).
- `WindowSpec::range_by(unit, preceding, following)` (Ibis `range=(-ibis.interval(seconds=10), 0)`): a RANGE frame over a timestamp or date key, bounded by lengths of time. `Frame::unit`. On DuckDB, Postgres, Trino and Spark.
- `JoinKind::Positional` and `Table::positional_join(right)` (Ibis `how="positional"`): the first row with the first, the second with the second. DuckDB (`POSITIONAL JOIN`, `Dialect::supports_positional_join`) and Polars (a horizontal concatenation), as in Ibis.
- `Expr::hashbytes()` (Ibis `hashbytes`): the SHA-256 of a string as its 32 bytes (`Func::HashBytes`), on every SQL backend but SQLite; Ibis has it on ClickHouse alone of these.
- Conformance: `test_range_expression_bounds`, `test_positional_join`, `test_hashbytes`, `test_connect_url[postgresql]` (as another connection to the backend under test) and `test_schema_with_caching`. `test_close_connection` and the two `test_connect_url` ids that start a local Spark session are not applicable.

### Changed
- **Breaking for backend implementations:** `Backend::create_table_with` is the required method; `create_table` and `create_empty_table` are provided on top of it (and still replace an existing table). The eight SQL backends get it from `sql_client_methods!`.
- `create_table` now creates a `NOT NULL` column for an Arrow field that is not nullable. `ibis_sql::create_table_sql` writes `NOT NULL` and the dialect's storage clause.
- The schema of every relation derived from a table is nullable in all its fields: `NOT NULL` describes a stored column, not what a query returns.
- MySQL and Postgres `table` find a temporary table (MySQL through `SHOW COLUMNS`, Postgres in the connection's temporary schema).
- `Expr::contains` takes an expression or a plain value (`contains("a")`, `contains(1)`, `contains(col("k"))`) instead of a `&str`, and means substring, element or key by the type it is called on. `length` and `repeat` likewise serve strings, arrays and maps. Existing calls compile unchanged.
- `Dialect::default_type_name` returns `Unsupported` for nested types; `Dialect::type_name` is where an engine names them.
- Conformance: backends run side by side, one thread each, for loading fixtures, the Ibis cases and TPC-H. Outcomes are reported in the same order as before. The runner does the Ibis cases and TPC-H at the same time.
- A `Table` that is only a SQL query (`con.sql(q)` with nothing built on it) compiles to the query itself, not `SELECT * FROM (q)`: its `ORDER BY` holds on engines that drop the order of a subquery.
- **Breaking:** `Expr::Agg` has an `options: AggOptions` field; `AggFunc` has nine more variants (`ArgMin`, `ArgMax`, `CovSamp`, `CovPop`, `CorrSamp`, `CorrPop`, `Quantile`, `ApproxQuantile`, `GroupConcat`).
- ibis-mysql sets `group_concat_max_len` to its maximum on the connection: at the default, `GROUP_CONCAT` cuts its result at 1,024 bytes with a warning and no error.
- **Breaking:** `Expr::first()` and `Expr::last()` are reductions (`AggFunc::First`, `AggFunc::Last`), as in Ibis. `first().over(w)` is still `FIRST_VALUE` over the window, so windowed uses are unchanged. `AggFunc` has twelve new variants, which a `match` on it outside this repository must cover.
- `Table::order_by` refuses a column bound to another table (`agg.order_by([t.col("year")])`), as Ibis does, instead of leaving the error to the backend.
- ibis-sql: a group key that reads no column (`group_by([lit("a").name("key")])`) is written as its position in the select list. Postgres refused `GROUP BY 'a'`.
- `filter_where` on `notany()` and `notall()` restricts the reduction they negate (it did nothing before).
- **Breaking:** `RelOp::Sql` has a `views` field. `ibis_sql::ddl::sql` takes the table the query is run over (`None` for `Backend::sql`).
- ibis-sqlite: a view column that is an expression has no declared type; `table` (and so `sql`) now gives it the type of its value in the first row, as Ibis does, instead of string.
- CI runs the suite once instead of twice: `mise run unit` (new: unit tests and doctests, no containers) and then `mise run site`, whose conformance run fails the job on any failing case. Images are pulled while the code compiles.
- **Breaking:** `AggFunc::CountDistinctStar` is a new variant.
- ibis-sqlite, ibis-mysql and ibis-impala report `collect` as `Unsupported` instead of sending `ARRAY_AGG` to an engine that has no arrays.
- ibis-postgres: `first`, `last` and `arbitrary` of a boolean column no longer cast it to an integer (the cast is for the sums and bitwise reductions).
- **Breaking:** `DataType::Interval` is a new variant.
- ibis-sqlite: a string cast to a timestamp keeps its fraction of a second (`DATETIME` dropped it), and a timestamp cast to a timestamp is left alone.
- ibis-polars: a string cast to a timestamp is parsed with `str.to_datetime`; the plain cast gave NULL for a string with a fraction of a second.
- ibis-polars: a timestamp in a zone compared with one that has none (Polars refuses the comparison; the zoneless one is read as UTC).
- `as_timestamp(format)` is typed `timestamp('UTC')`, as in Ibis. It was `timestamp` when it was added (commit d44dced), which the schema check caught in CI: the run for 1a0471c, the push that carried it, failed on `test_string_as_timestamp[mysql_format]`.
- **Breaking:** `Func` has seven more variants (`BitwiseAnd`, `BitwiseOr`, `BitwiseXor`, `BitwiseLeftShift`, `BitwiseRightShift`, `BitwiseNot`, `Random`).
- **Breaking:** `Func` has six more variants (`Translate`, `StringSplit`, `RegexSplit`, `StringJoin`, `ArrayStringJoin`, `Levenshtein`).
- **Behavior change:** `strip`, `lstrip` and `rstrip` take off spaces, tabs, newlines, carriage returns, vertical tabs and form feeds, as Ibis and Python do; they took off spaces only (on Polars they already took all of them). MySQL's `TRIM` takes off one string, so it is a regular expression there.
- **Behavior change:** `lpad` and `rpad` leave a string that is already longer as it is, as Ibis does; they cut it to the length.
- `substr` (and `at`, `slice` on a string) takes a negative start as counted from the end, on every backend; it was `Unsupported`.
- ibis-clickhouse: a result of one column lost every row that was an empty string (an empty line of the response was taken for no row).
- ibis-clickhouse: `upper`, `lower`, `lpad` and `rpad` use the functions that count characters (`upperUTF8`, `leftPadUTF8`, ...).
- ibis-sqlite: `upper` and `lower` change letters beyond ASCII.
- ibis-impala sets `UTF8_MODE=true` on the connection, so `length`, `substr`, `upper`, `lower` and the rest count characters as the other backends do (Impala 4.1 and later; an older one keeps counting bytes). `lpad` and `rpad` are written without `LPAD`/`RPAD`, which count bytes either way.
- The test Postgres is initialised with `--lc-collate=C --lc-ctype=C.UTF-8` instead of `--no-locale` (its `UPPER` and `LOWER` now know accented letters; strings still order bytewise) and has the `fuzzystrmatch` extension. A database made before this needs `docker compose rm -sf postgres`, its volume removed, and `mise run setup`.
- **Breaking:** `Func` has five more variants (`IdenticalTo`, `TryCast`, `TypeOf`, `Hash`, `HexDigest`).
- The `polars` dependency gains the `row_hash` feature (for `hash`).
- **Breaking:** `RelOp` has a new variant, `InMemory`; code that matches on it needs an arm. A backend outside this repository that should run memtables calls `ibis_sql::ddl::with_memtables` around its query (or reads `RelOp::InMemory` itself, as ibis-polars does).
- ibis-sql: a union of unions of the same kind compiles to one flat `a UNION ALL b UNION ALL c` instead of nested subqueries. A hundred stacked queries were a hundred levels deep, which ClickHouse refused ("Too many optimizations applied to query plan").
- `test_sample_memtable` samples a real memtable of four rows, as the Ibis test does (it sampled a five-row fixture table).
- ibis-trino: a `lag`, `lead` or ranking function over a window with no order gets a constant one (`ORDER BY 1`); Trino refused `lag` and `lead` without (`MISSING_ORDER_BY`).
- ibis-polars: a window ordered by a constant (Ibis `order_by=ibis.null()`) is a window with no order; it failed with a length mismatch.
- **Breaking:** `DataType` has a new variant, `Uuid`; code that matches on it needs an arm.
- ibis-postgres and ibis-trino: `Backend::table` reports a `uuid` column as `DataType::Uuid` (Postgres said `string`).
- ibis-clickhouse: a text literal of a type that is not text is cast to it (a UUID literal was a `String`).
- `Cargo.lock` gains about 90 packages, all behind ibis-core's `delta` feature (Delta Lake's crate, with its own arrow 59, object_store, tokio and rustls). The conformance harness turns all four file features on, so CI builds them.
- **Breaking:** `DataType` also gains `MacAddr` and `Inet`, and `Func` the eight `Url*` variants.
- ibis-trino: a `varbinary` column in a result is its bytes. Trino sends them as base64, which came back as the bytes of that text.
- **Breaking:** `DataType` also gains `Json`, and `Func` the four `Json*` variants.
- ibis-postgres and ibis-mysql: `Backend::table` reports a `json` (or `jsonb`) column as `DataType::Json`; it was `string`. (A Postgres `jsonb` column that `create_table` made for a struct or a map is still that struct or map.)
- **Breaking:** `DataType` and `Value` gain `Time`, `Func` gains `StringToTime`, `TimeFromHms` and `RowId`, and `RelOp` gains `Sample`: a `match` over any of them needs the new arms.
- **Breaking:** `DataType::Interval(unit).to_arrow()` is a duration (a year-month interval for months and longer); it was Arrow's month-day-nanosecond interval, which nothing produced. `ibis_sql::default_type_name` names an interval `BIGINT`; it was `Unsupported`. An interval that is not moving a date compiles to its count; it was `Unsupported` ("an interval outside date arithmetic").
- `Backend::table` reports a `time` column as `DataType::Time` on Postgres, MySQL, Trino and SQLite.
- A selection over a selection writes a constant of the lower one in place of the column where it is used in an expression, so the SQL of such queries changes (`'%Y%m%d'` where it said `'%Y%m' || t0."suffix"`).
- **Breaking:** `JoinKind` gains `Positional`, `Func` gains `HashBytes`, and `Frame` gains the field `unit`.
- ibis-clickhouse: a column of bytes in a result is its bytes whatever they are. The client reads results as text, so bytes that are not UTF-8 failed the whole query ("stream did not contain valid UTF-8"); such a column is now asked for as hexadecimal digits and decoded.

## [ibis-sql 0.1.3, ibis-hiveserver2 0.1.0, ibis-spark 0.1.0, ibis-impala 0.1.0, ibis-rs 0.1.4] - 2026-11-16

### Added
- `ibis-hiveserver2`: a HiveServer2 client with no dependencies. The Thrift binary protocol and the part of `TCLIService` a query needs are written by hand; it speaks to a plain socket with or without the SASL `PLAIN` handshake (no TLS, Kerberos or HTTP transport). `examples/hs2.rs` runs statements from the command line.
- `ibis-spark`: Spark SQL backend, over the Spark Thrift server. Floats are written with an exponent (a bare `1.5` is a decimal), division by zero follows IEEE 754 whatever the ANSI setting, zone-less timestamps are `TIMESTAMP_NTZ`, and POSIX classes in a literal regular expression (`[[:digit:]]`) are rewritten for Java's regex engine. Passes all 551 Ibis cases and the 22 TPC-H queries.
- `ibis-impala`: Impala backend. Impala has no `FILTER (WHERE ...)`, `INTERSECT ALL`, `EXCEPT ALL` or `NTH_VALUE`, refuses `OFFSET` without `ORDER BY`, and its `NTILE` sizes buckets its own way; all but `NTH_VALUE` are rewritten. `create_table` sends the rows as one string per statement, split and cast on the server. Passes 548 of the 551 Ibis cases (the other 3 are marked for Impala in Ibis itself) and the 22 TPC-H queries.
- `ibis-rs`: `spark` and `impala` features; `spark://` and `impala://` URLs in `connect`.
- `ibis-sql`: `Dialect::offset_needs_order_by` (a query that skips rows without ordering them is ordered by its first column) and `strftime_to_java_format`.
- `compose.yaml`: Spark 4.3.0 (Thrift server) and Impala 4.5.3 (metastore, statestore, catalog, daemon) services.

### Fixed
- CI: the step that puts the prebuilt `libduckdb.so` on the loader path looked where the library is only after a fresh download. With a restored build cache it found nothing and the site build could not start (the run after the one that introduced it).

### Changed
- `ibis-sql`: the `INTERSECT ALL` / `EXCEPT ALL` emulation numbers rows with an `ORDER BY` (Impala will not number them without one) and quotes its helper column the dialect's way.

## [ibis-sql 0.1.2, ibis-duckdb 0.1.1, ibis-mysql 0.1.0, ibis-trino 0.1.0, ibis-rs 0.1.3] - 2026-11-16

### Added
- `ibis-mysql`: MySQL backend (`mysql` crate, text protocol). MySQL has no boolean type, NaN or infinity, `FILTER (WHERE ...)`, `NULLS FIRST`/`LAST` or `FULL OUTER JOIN`, and its `CAST` has its own type names; each is rewritten. Passes 531 of the 551 Ibis cases (the other 20 need NaN or infinity) and the 22 TPC-H queries.
- `ibis-trino`: Trino backend over the HTTP protocol. Floats are written with an exponent (a bare `1.5` is a decimal there), and `create_table` sends rows as one JSON array per column. Passes all 551 Ibis cases and the 22 TPC-H queries.
- `ibis-rs`: `mysql` and `trino` features; `mysql://`, `trino://` and `trinos://` URLs in `connect`.
- `ibis-sql`: `Dialect::cast_type_name` (type names inside `CAST`), `Dialect::sort_key` (how an `ORDER BY` key and its NULL placement are spelled), `Dialect::supports_agg_filter` (without it the condition moves into the argument as a `CASE`), `Dialect::supports_full_outer_join` (without it the join becomes a left join plus the unmatched right rows) and `strftime_to_date_format`.
- `compose.yaml`: MySQL 8.4 and Trino 484 services.
- `ibis-duckdb`: `bundled` is now a feature, on by default. Without it the crate links a prebuilt DuckDB (downloaded by the `duckdb` crate, or `DUCKDB_LIB_DIR`) instead of compiling it. `ibis-rs`: `duckdb-linked` feature for the same; `duckdb` still compiles from source.

### Changed
- `ibis-sql`: a literal `nth` index compiles to a literal (`NTH_VALUE(x, 4)`, not `NTH_VALUE(x, 3 + 1)`).
- CI links the prebuilt DuckDB and caches rustc outputs with sccache; the mise cargo tasks take their flags from `IBIS_CARGO_FLAGS` (default `--workspace --all-features`).
- Dev builds keep line tables only (`[profile.dev] debug = "line-tables-only"`, none for dependencies): `target/` had grown past 180 GB.

## [ibis-sql 0.1.1, ibis-clickhouse 0.1.0, ibis-rs 0.1.2] - 2026-11-15

### Added
- `ibis-clickhouse`: ClickHouse backend over the HTTP interface. Every type is `Nullable`, each request carries the settings that give standard SQL semantics (NULLs from outer joins, NULL for aggregates of no rows, `UNION` meaning `UNION DISTINCT`), and floats round half away from zero. Passes 550 of the 551 Ibis cases (the other is marked `notyet` for ClickHouse in Ibis itself) and the 22 TPC-H queries.
- `ibis-rs`: `clickhouse` feature and `clickhouse://` / `clickhouses://` URLs in `connect`.
- `ibis-sql`: `Dialect::analytic`, a hook for how a dialect spells ranking and offset window functions.
- `compose.yaml`: one container per server backend (Postgres, ClickHouse). `mise run up [service...]` and `mise run down`.
- Parity site: `conformance/site.py` and `mise run site` build a static site showing every Ibis backend test id, whether it is ported (with links to the Ibis source and both sides of our port), and the result and query on each backend. `conformance/not_applicable.json` lists the Ibis tests that cannot apply to a Rust port.
- CI (`.github/workflows/ci.yml`): lint, test on every backend, build the parity site and publish it to GitHub Pages from `main`.
- Conformance: a backend whose server is down is skipped with a note (`IBIS_TESTING_STRICT`, or naming it with `--backend`, makes that an error). An `EXPERIMENTAL` tier for backends still being ported: reported, not gating.

### Changed
- Postgres for tests runs from `compose.yaml` (TCP, localhost:54330) instead of host binaries. `mise run pg-start` / `pg-stop` are replaced by `mise run up` / `down`.
- `mise run test` runs the test binaries under a 12 GB address-space cap.
- `bench/tpch_data.py` is idempotent (each database is left alone if already loaded) and no longer needs `psql`.
- `mise run conformance` builds with the same flags as `mise run test`.

### Removed
- `scripts/pg.sh`.

## [ibis-rs 0.1.1, ibis-polars 0.1.0] - 2026-11-15

### Added
- `ibis-polars`: Polars backend. The IR is translated to a Polars `LazyFrame` (no SQL) with casts to the Ibis output types. `EXISTS` and correlated scalar subqueries are rewritten as joins; window frames, ranks and `ntile` are computed from prefix sums and row positions. Passes all 551 Ibis cases and the 22 TPC-H queries. `Polars::register` takes a `DataFrame`; `Polars::lazy` returns the query as a `LazyFrame`.
- `ibis-rs`: `polars` feature and `connect("polars://")`.
- Conformance: Polars as a fourth backend; an `unsupported` status for backends still being built out (`PARTIAL`), which does not fail the run.

### Changed
- `ibis-rs`: `polars` is now the default feature (0.1.0 had no default backend).

## [ibis-rs 0.1.0] - 2026-11-14

### Added
- `ibis-rs` 0.1.0: the facade crate. Re-exports the API, one cargo feature per backend (`duckdb`, `sqlite`, `postgres`; none on by default), and `connect(url)` returning a `Box<dyn Backend>`.

## [0.1.0] - 2026-11-14

First release on crates.io: `ibis-core`, `ibis-sql`, `ibis-duckdb`, `ibis-postgres`, `ibis-sqlite`.

### Added
- `LICENSE-MIT`, `LICENSE-APACHE` (linked into each crate so packages ship them) and `NOTICE` with the Ibis attribution.
- `ibis-postgres`: Postgres backend (`postgres` crate, binary protocol including NUMERIC, `COPY` for table loads, server error detail surfaced). `scripts/pg.sh` and `mise run pg-start` / `pg-stop` run a throwaway local cluster.
- Bound column references: `t.col("x")` (Ibis `t.x`) next to unbound `col("x")` (Ibis `_.x`). Correlated subqueries, `EXISTS` (`.any()` over another table), scalar subqueries, `isin_col` / `notin_col`.
- Joins: all six kinds, general predicates, self joins through `view()`, Ibis's `_right` collision renaming. Set operations: `union` / `intersect` / `difference` with `distinct`.
- Table API: `mutate`, `drop`, `relocate`, `distinct`, `fill_null`, `drop_null`, `offset`, `head`.
- Expressions: `isin` / `notin`, `cases`, `coalesce`, `least` / `greatest`, `clip`, `isnan` / `isinf`, trigonometry, `log`, `radians` / `degrees`, xor; temporal extraction, `truncate`, `strftime`, date and timestamp constructors; window functions (`rank`, `dense_rank`, `percent_rank`, `cume_dist`, `ntile`, `lag`, `lead`, `first`, `last`, `nth`, cumulative aggregates, `over`).
- Conformance: 551 Ibis cases (was 108) across nine modules, one file per Ibis test module on each side; parquet goldens with an index; multi-table and in-memory fixtures; `schema` pseudo-backend comparing output names and types to Ibis's; a record of whether Python Ibis itself agrees across backends; a gate on goldens with no Rust port; `mise run check-ids`.
- TPC-H: Ibis's 22 queries ported and passing on DuckDB, Postgres and SQLite; `mise run bench` compares compile and execute time with Python Ibis.
- `ibis-core`: Ibis datatypes/schema with Arrow mapping; IR (`Rel`/`RelOp`, `Expr` with closed op enums documenting Ibis semantics); `Table`/`Expr` builder API with eager schema validation and type inference; `Backend` trait; Arrow <-> row conversions that conform results to the Ibis output schema.
- `ibis-sql`: IR -> SQL compiler (merge-or-wrap `Select` lowering) and the `Dialect` trait with per-op override hooks.
- `ibis-duckdb`: DuckDB backend (bundled, Arrow-native results).
- `ibis-sqlite`: SQLite backend with Rust polyfills (regex, padding, reverse, math, variance/stddev aggregates), LIKE -> GLOB for case-sensitive LIKE, declared-type round-tripping.
- Conformance suite: `conformance/cases.py` (108 ids ported from Ibis's test_string, test_numeric, test_aggregation), `gen_goldens.py` (goldens from Ibis 12.0.0 on DuckDB), `ibis-conformance` runner + `cargo test` gate. 108/108 pass on DuckDB and SQLite.
- `mise` tasks: setup, build, test, lint, conformance, goldens, dev.

- Spike `spikes/unparser`: DataFusion 55 Unparser conformance across Postgres 18, DuckDB, SQLite (62 cases; findings in `spikes/unparser/FINDINGS.md`).
- Design doc (`docs/design.md`): owned IR, backend plugins, Ibis-test-suite parity as the north star.
- Cargo workspace scaffold, `mise.toml` front door, `install-skills.sh`.

### Changed
- License: library crates are now `MIT OR Apache-2.0` (was Apache-2.0). `ibis-conformance` and `conformance/` stay Apache-2.0 because their cases are adapted from Ibis; see `NOTICE`. `ibis-conformance` is `publish = false`.
- Integer typing follows Ibis: integer literals take the smallest integer type, `+ - * %` widen by value bounds, `//` is always `int64`.
- Division follows IEEE 754 on every backend: `x / 0` is infinity and `0 / 0` is NaN (NULL on SQLite, which has no NaN). Postgres raised an error before.
- A sorted table stays sorted through later `filter` / `select` / `distinct`; a later `order_by` takes precedence and earlier keys break ties.
- A window with an ordering and no frame covers the whole partition, as in Ibis. SQL's default would make it a running aggregate.
- Set operations match columns by name, not position.
- `Dialect::agg` receives the `FILTER` and `OVER` clauses as a tail to place after the aggregate call.
- Every FROM source is aliased and column references are qualified.

### Fixed
- Ordering was dropped whenever the compiler nested a query.
- Windowed aggregates on Postgres and SQLite put `OVER` after the dialect's cast wrapper, which is invalid SQL.
- Joining a table to a table derived from itself resolved left-side columns to the right side.
- `INTERSECT ALL` / `EXCEPT ALL` on SQLite (unsupported natively; emulated with `ROW_NUMBER`).
- `drop_null` with an empty subset and `how = all` kept rows; it drops every row, as Ibis does.
