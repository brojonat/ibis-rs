# TODO

North star: Ibis parity, measured by ported Ibis backend test ids passing per backend.
The target shape is Ibis's backend support matrix: https://ibis-project.org/backends/support/matrix (which backend supports which operation).
Current: 1,571 Ibis tests (1,223 expression cases, 348 procedures) + 22 TPC-H queries + 99 TPC-DS queries on DuckDB. DuckDB 1,549, Trino 1,515, Postgres 1,507, Spark 1,489, Polars 1,466, ClickHouse 1,429, SQLite 1,114, Impala 1,071, MySQL 1,056; everything else is an expected failure with its reason in the case file (README has the table).
Coverage of the Ibis suite: all 1,667 applicable test ids have a port (539 more are marked not applicable, each with its reason in `conformance/not_applicable.json`). What is left is in the expected failures: a port that fails on a backend, marked, is still a gap there; per module at https://brojonat.github.io/ibis-rs/

## Done
- [x] Spike: DataFusion Unparser across Postgres/DuckDB/SQLite (spikes/unparser)
- [x] Design doc, workspace scaffold, mise front door
- [x] ibis-core: datatypes, schema, IR, Table/Expr API, type inference, Backend trait
- [x] ibis-sql: Select-merging compiler + Dialect trait
- [x] ibis-duckdb, ibis-sqlite, ibis-postgres backends
- [x] Bound column refs (`t.col`), correlated subqueries, EXISTS, scalar subqueries, joins with general predicates
- [x] Order-preserving wrap: ordering carried in the IR and hoisted over nested selects
- [x] Conformance harness: per-module cases, parquet goldens, multi-table and in-memory fixtures
- [x] Output dtype parity (`schema` pseudo-backend)
- [x] Case ids verified against `pytest --collect-only` (`mise run check-ids`)
- [x] Ported: test_generic, test_numeric, test_string, test_aggregation (part), test_temporal (tier 1), test_join, test_window, test_set_ops, test_conditionals
- [x] ibis-polars backend (IR -> LazyFrame): 551/551 and 22/22; default backend of the facade
- [x] Facade crate `ibis-rs`: feature per backend, `connect(url)`
- [x] TPC-H: Ibis's 22 queries on every backend, benchmark against Python Ibis (`mise run bench`)
- [x] Backends in containers: `compose.yaml`, `mise run up` / `down`; the runner skips a backend that is down (`IBIS_TESTING_STRICT` makes that an error)
- [x] ibis-clickhouse backend (HTTP): 550/551 + 1 xfail, 22/22
- [x] Parity site (`mise run site`, conformance/site.py), published to GitHub Pages by CI
- [x] CI: lint + test on every backend + site (.github/workflows/ci.yml)
- [x] `mise run test` under a memory cap
- [x] Published 2026-11-15: ibis-sql 0.1.1, ibis-clickhouse 0.1.0, ibis-rs 0.1.2 (the `clickhouse` feature)
- [x] ibis-mysql backend: 531/551 + 20 xfail, 22/22. Full outer joins are emulated (Ibis's own MySQL backend has none)
- [x] ibis-trino backend (HTTP): 551/551, 22/22
- [x] Arrays, structs and maps: `DataType`/`Value`, the Ibis operations, lambdas, unnest, collect; test_array, test_struct and test_map ported (311 cases) on DuckDB, Postgres, ClickHouse, Trino and Spark
- [x] Polars: arrays, structs and maps (all 311 cases), unnest, collect, views. Lists, structs, and maps as lists of `{key, value}` structs; `crates/ibis-polars/src/nested.rs` has the split between Polars expressions and the row-by-row fallback

## Next: parity
- [x] test_temporal: all 163 applicable ids. `test_timestamp_precision_output[ns]` passes on DuckDB, whose `TIMESTAMP_NS` comes back as Arrow nanoseconds untouched; on ClickHouse and Polars, where Ibis passes, the result is built from values, which hold microseconds
  - [x] Intervals: `DataType::Interval`, `interval(n, unit)`, `as_interval`, a timestamp or a date moved by one (35 ids)
  - [x] Intervals as values: the count of the unit in SQL, an Arrow duration in a result (`test_temporal_binop[timestamp-subtract-timestamp]`, `[date-subtract-date]`, `test_interval_literal`: 3 ids)
  - [ ] An interval column an engine stores as its own type (Postgres `interval`, DuckDB `INTERVAL`) is not read: `Backend::table` and results know intervals only as the counts ibis-rs writes. Comparisons of intervals and a `time` moved by one are not there either, and a difference of timestamps cannot yet be what a date is moved by (`ts + (a - b)`: `Expr::shifts` has no types to tell it from a difference of intervals)
  - [x] A time of day: `DataType::Time`, `time`, `time_from_hms`, `Expr::time`, `as_time`, `delta` (`test_time_literal`, `test_string_as_time`, `test_extract_time_from_timestamp` (2), `test_delta[time]`); a pattern from a column (`test_strftime[column_format_str]`); `truncate("ns")`
  - [ ] A time of day on Spark (4.x has `TIME`, and the Thrift server answers `UNSUPPORTED_TIME_TYPE`: look for the setting that turns it on) and on ClickHouse (`Time`/`Time64` are new and behind a setting)
  - [x] `iso_year`, `epoch_seconds`, `epoch_days`, `delta` of dates and timestamps, numbers as timestamps (`cast`, `as_timestamp(unit)`), date and timestamp literals far from now, a date compared with a built one (32 ids; the 4 SQL-text snapshot ids are not applicable)
  - [x] `bucket` (7 ids); strings to timestamps and dates by a C pattern (2 ids; the two ids that pass Java's pattern through are not applicable)
  - [ ] `bucket` of months and years (no fixed width: needs calendar arithmetic)
  - [ ] The `time` type: `test_delta[time]`, `test_string_as_time`, `test_time_literal`, `test_extract_time_from_timestamp`
  - [ ] A `Value` for a timestamp finer than a microsecond (`Value::Timestamp` is microseconds: nanoseconds do not fit the years an i64 of them covers, 1677 to 2262, which tests of large dates leave): ClickHouse (`DateTime64(9)`), Polars (`Datetime(ns)`), `batch_to_rows`, and `test_timestamp_truncate[ns-ns]`, whose golden is the column itself
  - [x] Time zones as part of the type (casts, comparisons, results), `now` and `today` (18 ids)
  - [ ] The wall clock of a zone other than UTC on the SQL backends (`AT TIME ZONE` and its relatives): fields, dates, formats, a cast back to no zone. Today `Unsupported`
  - [ ] Reading a column that the engine stores with a zone (`timestamptz`): not looked at
  - [ ] strftime with a column format (1 id)
  - [ ] ibis-polars: `floordiv` goes through float64, so an int64 above 2^53 loses its last digits (a bucket of a timestamp after the year 2255)
- [x] test_aggregation: all 162 applicable ids
  - [x] Reductions of one argument: mode, median, approx_median, approx_nunique, kurtosis, bit_and/or/xor, arbitrary, first/last, notany/notall (27 ids; the Python-UDF ids are not applicable)
  - [x] `AggOptions` on `Expr::Agg` (further arguments, order, distinct, include_null) and `Dialect::reduction`; argmin/argmax and corr/cov on it (26 ids)
  - [x] quantile, quantiles, approx_quantile, approx_quantiles (10 ids)
  - [x] group_concat with a separator, a condition, an order, over a window (9 ids); `Expr::order_by` for a reduction's order
  - [x] first/last with `order_by` and `include_null` (16 ids), collect with `order_by`, `distinct`, `include_null` (16 ids), test_count_distinct_star (2 ids), `test_corr_cov[*-corr_samp]` (2 ids; a procedure, since DuckDB has no sample correlation to make a golden from)
  - [ ] ClickHouse and Spark: reductions that read their rows in an order (`first`, `last`, `collect`, `group_concat` with `order_by`). Both can sort an array of `(key, value)` pairs; Ibis does not either
  - [ ] An ordered `first`/`last` in a projection is `FIRST_VALUE` over an ordered window, which does not pass over NULLs (as in Ibis); `include_null` is not looked at there
  - [ ] A count of distinct rows on SQLite (one argument to `COUNT(DISTINCT ...)`), and on MySQL and Impala for rows with a NULL (they are not counted there)
  - [x] topk, value_counts, test_filter, test_grouped_case, test_group_by_expr, test_group_by_scalar, test_binds_are_cast, test_empty_sum, test_agg_sort, test_agg_name_in_output_column (13 ids)
  - [ ] Engines that have a reduction Ibis does not use there (Spark `mode`, `bit_and`, kurtosis; ClickHouse `kurtSamp`): today `Unsupported`, as in Ibis
  - [ ] MySQL `BIT_AND` of no rows is all ones, not NULL
- [x] test_numeric: all 156 applicable ids. Bitwise operators (`bitwise_and`/`or`/`xor`/`not`, `lshift`, `rshift`), `random()`, `histogram(nbins)`, typed and decimal literals, `log` with any base, decimal columns in memtables, a half-precision literal (held in single), a decimal of 76 digits (Arrow `Decimal256`); the three decimal literals that are infinite or NaN are not applicable
  - [ ] A decimal travels as an f64 between a backend and Arrow (`Value::Float`), so digits past the sixteenth are noise: a `Value::Decimal` (an i128 or i256 and a scale) would carry them
  - [ ] A decimal with no precision or scale (Ibis `dt.decimal`): `DataType::Decimal` always has both, so `test_decimal_literal[default]` differs from Ibis in its type (the one expected failure of the schema check)
  - [ ] `histogram` with a bin width or a base (Ibis `binwidth=`, `base=`)
  - [ ] ibis-polars: `random()` (needs a source of random numbers per row), `lshift`/`rshift` past bit 62 (they multiply and divide by a power of two)
  - [ ] Shifts by a negative count or by 64 and more differ between engines; untested
- [x] test_string: 126 of 127 applicable ids. `translate`, `find_in_set`, `split`, `re_split`, `join`, `levenshtein`, `substitute`, slices and negative indexes, strip of all whitespace, pads that do not cut, the tests on accents and an emoji (69 ids)
  - [x] `test_parse_url` (10 ids): `protocol`, `authority`, `userinfo`, `host`, `file`, `path`, `query`, `query_key`, `fragment`, as procedures on Trino, ClickHouse, Impala, Spark and SQLite (a Rust function)
  - [ ] The SQLite URL function does not decode `%xx` or `+` in a query parameter's value (Ibis's, Python's `parse_qs`, does)
  - [x] `test_string_methods_accents_and_emoji[find_in_set_w_comma]`: an item with a comma is never found, as Ibis documents (`find_in_set` leaves such an item out of its comparisons). A procedure with the test's own expectation: Python Ibis on DuckDB finds the item, so there is no golden for it
  - [ ] `translate` and `levenshtein` on MySQL and Polars; `split` by a delimiter that is not a literal on Spark and Polars; a pattern per row for `re_split` on ClickHouse and Polars
  - [ ] ibis-clickhouse: `SUBSTRING` (so `substr`, `capitalize`, `left`) counts bytes; `substringUTF8` counts characters
  - [ ] Revisit `test_empty_array_string_join`: it is a hand-written procedure (`crates/ibis-conformance/src/strings.rs`) that asserts NULL, as the Ibis test does, and ibis-rs wraps `ARRAY_TO_STRING` in a `CASE WHEN LEN(x) = 0 THEN NULL` on DuckDB to give it. But DuckDB 2 itself answers `''`, so here ibis-rs differs from what Python Ibis 12 returns on DuckDB 2.0.1 (where the Ibis test, which asserts NULL, presumably fails). Decide which is right when Ibis settles it (follow upstream's fix or mark), and whether the other engines should say NULL or `''`
  - [ ] `join` on SQLite before 3.44 (no `CONCAT_WS`); `strip` takes off Unicode whitespace on Polars and the six ASCII characters elsewhere
- [ ] test_generic (2 ids left of 230 applicable: the two of `test_memtable_construct_from_polars`)
  - [x] Literals of NULL and booleans, `identical_to`, a window in `filter`, `try_cast`, `typeof_`, `hash`, `hexdigest`, casts of arrays and structs, and the plain select, sort and union tests (34 ids)
  - [x] Table slices with negative bounds (`Table::slice`: 13 ids), `sample` by row (3), `order_by([random()])` (1)
  - [x] `sample` by block and with a seed (`Table::sample_with`, `RelOp::Sample`: 3 ids). Spark and Impala have a `TABLESAMPLE` too (before the alias on Spark; stored tables and blocks only on Impala) and sample by the filter for now
  - [ ] Revisit `Table::slice` from the end (`t[-3:]`): it numbers and counts every row with window functions (`ROW_NUMBER`, `COUNT(*) OVER ()`), a full table scan, and a sort where the table has an order. Ibis compiles a limit that is an expression (`LIMIT (SELECT COUNT(*) - 3 ...)`), which only counts, but most engines refuse it (so Ibis marks those backends as failing). Options: the computed limit on the engines that take one (DuckDB, and check Postgres, ClickHouse), keeping the window form elsewhere; or two statements (count, then a plain `LIMIT`/`OFFSET`) run by the backend; or refuse where neither is cheap
  - [x] `ibis.memtable` (`memtable`, `Table::in_memory`, `Table::from_rows`: 14 ids, and 13 of test_client, 2 of test_join), `distinct(on=, keep=)` (`Table::distinct_on`: 7), `pivot_longer`/`pivot_wider` (6), `info`/`describe` (7), the two error tests
  - [ ] A memtable is loaded again by every query that reads it (a temporary table made and dropped). Ibis loads it once per connection and drops it when Python collects it; ibis-rs has no such moment. Options: a handle the caller holds (`con.register(&memtable)` returning a guard that drops the table), or small memtables compiled into the query (`SELECT ... UNION ALL SELECT ...`), which would also need no right to create tables
  - [ ] `info`, `describe` and `pivot_longer` read the table once per column (a union of one query per column; Ibis does the same for `info` and `describe`). One aggregate with every statistic, then one row per column picked out of it (a join with the column names, or a common table expression), would read it once
  - [ ] Spark runs out of memory planning a union of 129 queries on the test server (1.5 GB heap), and the Thrift server dies of it: `test_table_info_large` and `test_table_describe_large` do not ask Spark. A hand-written `UNION ALL` of that many fails the same way, so the fix is the one above (fewer queries), or more memory
  - [ ] `pivot_wider` takes the names of the new columns (Ibis queries for them while building); Ibis's `names_prefix`, `names_sep`, `values_fill` and several `values_from` columns are not ported. `pivot_longer`'s `names_pattern`, `names_transform` and `values_transform` neither
  - [ ] `distinct_on` on MySQL and Impala (no `first`/`last` aggregate: a `ROW_NUMBER` per group would do, given an order)
  - [x] `test_memtable_construct_from_polars` (2 ids): `ibis_polars::memtable(frame)` is a Polars `DataFrame` or `LazyFrame` as a memtable any backend reads
  - [ ] `Table::of` (a table of one row of values, `test_named_literal`) is a one-row memtable underneath, so it is staged like one: a `SELECT` with no `FROM` would need a relation of its own
  - [x] `hashbytes` (SHA-256 as bytes, every SQL backend but SQLite)
  - [ ] ibis-impala: a result column of bytes is read as text, so bytes that are not UTF-8 are garbled (`test_hashbytes` is an expected failure there). ClickHouse had the same and now asks for the column as hexadecimal digits; bytes inside an array or a struct are still text on both
  - [ ] `hexdigest` and `hashbytes` with another algorithm than SHA-256, and on SQLite and Polars (needs a SHA-256 in Rust: a dependency)
  - [ ] `try_cast` on Postgres, MySQL and SQLite (a test of the text before the cast would do for numbers)
  - [x] `test_column_fill_null[nan_col]` (SQLite only), `test_literal_na[time]`, `test_try_cast[2023-01-01 00:00:00-int-1672531200]` (ClickHouse only)
- [x] test_param: all 21 ids. `param(dtype)` and `Table::bind`
  - [ ] An expression with a parameter left unbound compiles to SQL that names it (`_param_3`), and the engine reports an unknown column: the compiler should say which parameter has no value
  - [ ] `Backend::execute_with(table, values)` as a shorthand for `execute(&table.bind(values)?)`; a statement prepared once and run with several values
- [x] test_window: all applicable ids. `WindowSpec::range_by` is a frame bounded by a length of time (`test_range_expression_bounds`); MySQL could run it with a sort key that needs no second key to put NULLs last. `WindowSpec::range` (a frame over a range of values), `lag`/`lead`/`ntile` over a window with no order (checked up to ordering), a window ordered by a constant, a running sum over a tie, `percent_rank` partitioned by an expression; the six UDF ids are not applicable
  - [ ] `test_range_expression_bounds`: a range frame whose bounds are intervals over a timestamp order (`range=(-interval(seconds=10), 0)`); `Bound` holds a row count only
  - [ ] Range frames on Polars (`Unsupported`); on Impala and MySQL the engine has none with an offset
- [x] test_api: `Backend::version`, the name, the table listing, a limit of a limit (6 ids); seven ids on Python attribute access, repr, `unbind` and `get_backend` are not applicable
  - [x] `test_catalog_consistency`: `current_catalog` is among `list_catalogs`
- [x] test_export: all 43 applicable ids, as procedures (`crates/ibis-conformance/src/export.rs`): what `execute` returns, and the files `to_parquet`, `to_parquet_dir`, `to_csv`, `to_json` and `to_delta` write (cargo features `parquet`, `csv`, `json`, `delta` of ibis-core); 15 ids on pandas, Python Polars, torch and the Arrow C stream protocol are not applicable
  - [x] `test_roundtrip_partitioned_parquet`: `Backend::to_parquet_partitioned(table, dir, by)`, on DuckDB only as in Ibis (`COPY ... (PARTITION_BY ...)`); DuckDB's `read_parquet` with a pattern reads the directories back, the partition a column again
  - [ ] `to_parquet_partitioned` for the other backends: ibis-core's writer could write the directories from Arrow, but its reader does not put the partition back as a column
  - [ ] The writers take what `execute` returned, so a whole result is in memory first. DuckDB could write its own files (`COPY (query) TO`), and a streaming `execute` would let the others write batch by batch
  - [x] A chunk size for the batches (`to_pyarrow_batches(chunk_size=)`, 2 ids): `Backend::execute_chunked(table, max_rows)` cuts the result into batches of at most that many rows. It bounds a batch, not memory: the whole result is fetched first
  - [ ] A streaming `execute` (an iterator of batches the engine is read for as they are asked): DuckDB, Postgres and the HTTP clients can all page; `execute_chunked` and the file writers would then hold one batch at a time
  - [x] `test_cast_non_null`: `Expr::non_nullable()` marks a selected column `NOT NULL` in the expression's schema and in the Arrow data of its result (Ibis's cast to `"!string"`). The next operation on the table makes no promise again, and nothing is checked in the engine
  - [x] `test_to_pyarrow_decimal[decimal256]`: a decimal of more than 38 digits is Arrow's `Decimal256` (Postgres, ClickHouse, SQLite)
  - [ ] ibis-spark: load a column of the null type (`VOID`: the loader casts what it inserts, and nothing casts to `VOID`)
  - [ ] `to_delta` only creates a table (Ibis passes `mode=` on to append or overwrite); `deltalake-core` is on arrow 59, so batches are copied across as an IPC stream. Drop the copy when it moves to the workspace's arrow
- [x] test_io: all 12 ids, as procedures (`crates/ibis-conformance/src/io.rs`). `Backend::read_parquet`, `read_csv`, `read_json`, `read_delta`: views over DuckDB's own readers; on the other backends the Arrow crates, into a table (with a name) or a table in memory (without)
  - [ ] Every backend but DuckDB reads whole files into memory, and without a table name loads them again for each query (a memtable). Polars has lazy scans (`scan_parquet`, `scan_csv`, `scan_ndjson`: the `parquet`, `csv` and `json` features of the `polars` crate) that read only the columns and rows a query needs; ClickHouse, Spark, Trino and Impala can read files their server sees (a path on the server, not on the client)
  - [ ] Compressed CSV files (`test_read_csv_gz`: DuckDB only; Ibis also has it on Polars, ClickHouse and Spark). arrow-csv does not decompress: a dependency (`flate2`)
  - [ ] Reader options: a delimiter, no header line, a schema instead of inference, `union_by_name` (the first file's columns are every file's today)
  - [ ] `read_delta` refuses partitioned tables and tables with reader features (deletion vectors, column mapping); a version or a timestamp to read (`time travel`). On DuckDB the `delta` extension (`delta_scan`) would read lazily and without the cargo feature, at the cost of installing an extension at run time
  - [ ] The CSV tests write `diamonds.csv` from the Parquet file: download Ibis's `csv/` testing data instead
- [x] test_uuid and test_impure: `DataType::Uuid` (text in results), `uuid()`; 13 ids as procedures (`crates/ibis-conformance/src/impure.rs`), 7 not applicable (Python `uuid.UUID` objects and UDFs)
  - [ ] A relation that is read twice is written out twice (a self-join of a computed table computes it twice, and draws its `random()` and `uuid()` twice: `test_self_join_with_generated_keys` fails on every backend, where Ibis passes on DuckDB and Postgres). Write it once, as a common table expression: one scan instead of two where the engine materializes it
  - [ ] MySQL and SQLite merge a derived table into the query that reads it and evaluate `random()` once per mention (`test_impure_correlated`, `test_chained_selections`). `/*+ NO_MERGE(t) */` on MySQL and a `LIMIT -1` in the derived table on SQLite keep it whole
  - [ ] UUIDs on Polars (no type, no generator); a `uuid` column in `create_table` from Arrow data is untested on every backend; Arrow's canonical `arrow.uuid` extension type instead of text in results
- [x] test_array: all applicable ids. `range` over timestamps (10 ids) is a rewrite to the integer range, date arithmetic and the array `map` and `filter`
  - [ ] A range of timestamps takes a literal step of one unit (`interval(1, Hour)`, or its negation); a step that is a column, or of mixed units, is refused
- [x] test_expr_caching (5 ids): `Cached::new(&con, &query)`, Ibis `table.cache()`
  - [ ] Ibis caches by expression: a second `cache()` of the same expression is the same table. A `Cached` is cloned instead; two `Cached::new` of one query are two tables
- [x] test_json: all 13 ids, and test_json_to_pyarrow of test_client. `DataType::Json`; `get`/`at` on a document, `unwrap_as`, `json_map`, `json_array` (`crates/ibis-conformance/src/json.rs`)
  - [ ] JSON on Polars (Ibis has it there: `str.json_path_match`, `str.json_decode`; the `json` and `extract_jsonpath` features of the `polars` crate) and on ClickHouse (its `JSON` type; Ibis: "upstream is broken")
  - [ ] ibis-duckdb: `Backend::table` reads a `JSON` column as `string` (the type comes from the Arrow schema of a query, where JSON is text; `DESCRIBE` says `JSON`)
  - [ ] A member by a key or an index that is not a literal, on MySQL, Trino and Spark (the path is built at compile time); on Spark a string member comes back without its quotes, so unwrapping a member of a member there is unreliable
  - [ ] `json_map` and `json_array` on MySQL, SQLite and Spark (none in Ibis either); JSON `null` against SQL NULL is whatever the engine does
- [x] test_asof_join: all 8 ids. `Table::asof_join`, a rewrite to a left join on the inequality and a window that keeps the nearest pair
  - [ ] As-of joins on Polars (Ibis has them: `join_asof`). The rewrite needs a left join on an inequality, which ibis-polars does not have; either that, or the as-of join kept as a `RelOp` of its own for the backend to run natively (DuckDB's `ASOF JOIN` and ClickHouse's would then be one pass instead of a join and a window over every candidate pair)
  - [ ] The rewrite compares every left row with every right row of its key that is on the right side of it: on a long history that is many pairs per row. Native as-of joins (DuckDB, ClickHouse, Polars) avoid it
  - [ ] `on` is a pair of column names and `by` columns named alike on both sides; Ibis takes any inequality and any further predicates
- [x] test_network (3 ids: `DataType::MacAddr`, `DataType::Inet`, text everywhere) and test_binary (1 id: a literal of bytes)
- [ ] Nested types, loose ends: several `unnest`s in one projection on Trino and Spark (a join each today: a cross product, not DuckDB's side-by-side), a JSON type (Postgres `jsonb` columns that ibis-rs did not create come back as strings), Postgres arrays of arrays as JSONB
- [ ] test_client (203 ids), in slices. These test the connection API, not expressions: they run as procedural tests per backend (`crates/ibis-conformance/src/client.rs`, ids `client::<module>::<pytest id>`, no goldens)
  - [x] Slice 1, table lifecycle: `Backend::{drop_table, insert, insert_from, rename_table, create_view, drop_view, create_empty_table}`; shared DDL text in `ibis_sql::ddl` (`SqlClient`, `sql_client_methods!`); each backend's loader split from its `create_table` so `insert` reuses it. 25 ids ported, passing on all nine backends (Polars: views unsupported)
  - [x] Slice 1, the rest: test_insert_using_col_name_not_position (3), test_overwrite (`Backend::create_table_from`), views on Polars
  - [x] Slice 2: `Backend::create_table_with` with `CreateOptions { overwrite, temp }` (now the one method a backend implements to create a table), `NOT NULL` columns written and read back, `upsert`/`upsert_from` (`MERGE INTO`: DuckDB and Postgres), `Backend::sql` (`RelOp::Sql`). 18 ids ported; 43 of test_client's 83 applicable ids are still missing
  - [x] test_insert_into_table_missing_columns: `insert` and `insert_from` fill only the columns given (the loaders name them: `Target::partial`), and `Backend::execute_statement` runs the test's DDL
  - [x] test_create_table_timestamp: `DataType::Timestamp` has a `scale` (the digits of a second; 6 unless asked), and Trino creates and reports `TIMESTAMP(p)`. Trino only, as in Ibis
  - [ ] The scale in the other engines' DDL: Postgres `TIMESTAMP(p)` to 6, MySQL `DATETIME(p)` to 6, ClickHouse `DateTime64(p)` to 9, DuckDB `TIMESTAMP_S`/`_MS`/`_NS`; and reading it back from each. Today they create their ordinary timestamp and report scale 6
  - [ ] `insert` of some columns on Polars: there are no defaults there, and the columns left out would be NULL
  - [x] `con.sql` on Polars, through `polars-sql` (the Polars project's own crate, the `sql` feature of `polars`)
  - [ ] `upsert` where there is no `MERGE`: MySQL (`INSERT ... ON DUPLICATE KEY UPDATE`) and SQLite (`ON CONFLICT DO UPDATE`) have their own forms, both needing a unique index on the column; Ibis does not use them either
  - [ ] ClickHouse temporary tables: need a `session_id` on every request, and a session takes one request at a time
  - [x] Slice 3: catalogs and databases. `Backend::{current_database, list_databases, create_database, drop_database, current_catalog, list_catalogs}`; `Backend::database(name)` and `Backend::catalog(name)` are the connection with that database's tables or that catalog's databases (Ibis's `database=` and `catalog=`); `RelOp::Table` carries a `Namespace`. 11 ids ported, and the three create-catalog ids as expected failures on all nine (Ibis skips them on these backends)
  - [ ] `con.database(name)` on SQLite for an attached database (`"aux"."t"` works in SQL; `Sqlite::table` reads `pragma_table_info` of `main` only), and a way to attach one
  - [ ] `rename_table` on `con.database(..)`: whether a new name by itself stays in the table's database differs by engine (Postgres and DuckDB want it unqualified; MySQL and ClickHouse move the table to the current database)
  - [ ] `create_catalog` / `drop_catalog`: DuckDB's `ATTACH`/`DETACH` and Trino's `CREATE CATALOG ... USING connector` (which needs `catalog.management=dynamic` on the server) are the two candidates; neither is Ibis's `create_catalog`
  - [ ] `list_tables` on DuckDB lists the tables of every schema and catalog (a table name in two schemas is listed twice); on `con.database(..)` it lists that database's only
  - [x] Slice 4: `ibis.memtable`: test_in_memory_table (5), the filter, aggregate and self-join of one, test_insert_from_memtable, test_create_table_in_memory from Arrow batches and from a memtable (4). 25 of test_client's 78 applicable ids are still missing
  - [x] test_create_table_in_memory from a Polars `DataFrame` or `LazyFrame` (4 ids): `ibis_polars::to_arrow(frame)` is its rows as Arrow data, `ibis_polars::memtable(frame)` a memtable of them
  - [ ] `ibis_polars::to_arrow` goes through rows of `Value`s, as every result of the Polars backend does: Polars's own Arrow export (its arrays are polars-arrow's, not arrow-rs's) would skip the copy
  - [x] Marked not applicable in conformance/not_applicable.json (now keyed by `module::test` as well as by module): the default/set/get backend options, `__array__`, interactive repr and mimebundle, `has_operation`, memtable bookkeeping through a mock, the suite's own fixture test
  - [x] `test_from_connection` (2 ids, one constructor here): `DuckDb::new`, `Sqlite::new`, `Postgres::new`, `MySql::new`, `Spark::new` and `Impala::new` take a connection of the driver that is already open, and each crate re-exports its driver (`ibis_duckdb::duckdb`, `ibis_sqlite::rusqlite`, `ibis_postgres::postgres`, `ibis_mysql::mysql`, `hiveserver2`). ClickHouse and Trino are their own HTTP clients and have no connection to be given (expected failures); Polars has none at all, as in Ibis. `test_schema_with_caching` and `test_connect_url[postgresql]` are ported; `test_close_connection` and the two Spark-session ids of `test_connect_url` are not applicable
- [x] test_dot_sql: `Table::alias`, `Backend::sql_over` (Ibis `t.sql`), `Table::as_scalar`. 15 ids ported as procedures (`crates/ibis-conformance/src/dot_sql.rs`), passing on all nine backends; 45 ids not applicable (sqlglot transpiling between dialects, a repr test)
  - [ ] `test_order_by_no_projection` reads awards_players, not Ibis's astronauts table (not among the fixtures): load astronauts and use it
  - [ ] An alias inside a subquery expression (`ScalarSubquery`, `InSubquery`) is not found by `Table::aliases`
  - [ ] `con.sql(query, schema)` on the `Backend` trait for an explicit schema (today: `Table::sql(query, schema)` directly)
- [x] test_join: all 85 applicable ids. `JoinKind::Positional` (`test_positional_join`) is DuckDB's `POSITIONAL JOIN` and a horizontal concatenation on Polars; Ibis has it on those two only
- [x] test_column: `test_rowid` (`rowid()`, DuckDB and SQLite, as in Ibis). It reads the `rowid` of the table in the `FROM`, so over a query (a filter that became a subquery) the engine reports an unknown column
- [x] TPC-DS: all 99 queries on DuckDB at sf=0.45 (`crates/ibis-conformance/src/tpcds/`, `conformance/gen_tpcds.py`, `bench/tpcds_data.py`). The 90 Ibis has written are compared in order with Python Ibis's result; the nine it has not (5, 14, 18, 22, 67, 70, 77, 80, 86: they need `ROLLUP`) are written from the benchmark's SQL as Ibis ships it and compared with that SQL's result (`tpcds/rollups.rs`)
  - [ ] `Table::rollup` and `grouping()` on the other backends (`Dialect::supports_rollup` is DuckDB's alone): Postgres, Trino, Spark, ClickHouse and Impala take `GROUP BY ROLLUP (...)`, MySQL `WITH ROLLUP`, SQLite has none, and Polars would be a union of group-bys. Each needs a test first: there is none in Ibis 12 besides TPC-DS. `cube` and `grouping_sets` after that (Ibis's test of query 77 calls `ibis.rollup`, which 12.0.0 does not have: check what the next release names these)
  - [ ] TPC-DS on ClickHouse and Trino (Ibis runs it there, with fifteen or so queries marked as failing): the data has to be loaded (store_sales is 1.3 million rows at sf=0.45, too many for a loader that writes INSERT statements)
  - [ ] TPC-DS on Polars in the suite (83 of 90 pass by hand, see "Next: backends"): `bench/tpcds_data.py` would write parquet beside the DuckDB file (another 150 MB), `run_tpcds` needs a way not to ask a query (72 aborts the process at any memory cap), and CI's one conformance process would hold Polars's 5.6 GB beside everything else
  - [ ] A constant among the metrics of `agg` (`agg(total=..., kind=lit("s"))`): Ibis takes it; here it is a `mutate` after the `agg` (queries 4, 11, 36)
  - [ ] `relocate(before=)` and `rename` on `Table`; `Expr::coalesce(other)`; selectors (`s.startswith`, `s.across`): the ports write the columns out
  - [ ] `cross_join` on Polars (it is an inner join on `TRUE` in the IR; the Polars planner takes equalities)
  - [ ] A common table expression for a relation read several times: query 4 writes its three-way union out six times
- [ ] `GroupedTable.order_by().mutate()`
- [x] Timestamp scale in `DataType` (`Timestamp { tz, scale }`; scale 6 is written `timestamp`, as before)
- [ ] SQLite `least`/`greatest`: scalar MIN/MAX return NULL if any argument is NULL; Ibis skips NULLs
- [ ] Float literals are read as DECIMAL by DuckDB and NUMERIC by Postgres; emit typed literals
- [ ] Ordering is lost through a wrap when the sort column is dropped or a LIMIT sits between
- [ ] Review `conformance/not_applicable.json`: the module-level calls (307 ids) were made without reading every test

## Next: backends

One compose service + one crate each; start in `EXPERIMENTAL` (README: "Adding things").
- [ ] Decide the default feature of `ibis-rs` for 0.3.0 (a breaking change either way it moves). Recommended by the assessment below: no default feature, as in 0.1.0 and as in Ibis (`pip install ibis-framework` installs no backend), with the README leading with `features = ["duckdb"]`; second choice, keep Polars as the default and lead the docs with DuckDB all the same. Not bundled DuckDB as a default (a first build of five minutes, a C++ compiler, 11 GB at 8 jobs and more than 14 GB at 16), and not `duckdb-linked` (a 96 MB `libduckdb.so` to be found at run time)
- [x] Assessed 2026-12-08: Polars or DuckDB as the default of `ibis-rs`. As an engine DuckDB is ahead on every measure taken at run time; what Polars has is the build. The numbers (16 cores, 32 GB, release builds, DuckDB compiled from source, minimum of 3 runs, every table created with `create_table` from the same parquet files unless said otherwise):
  - parity: of the 1,571 ported Ibis tests 1,463 pass on both, 86 on DuckDB alone (`random()` 12, JSON 12, upsert 8, a left join on something other than an equality 8, `uuid()` 6, databases and catalogs 9, an array of quantiles 4, and smaller groups), 3 on Polars alone (sample correlation, an interval literal's type), 19 on neither. TPC-DS: 99 queries against 83. Ibis's goldens are DuckDB's results, and DuckDB is the engine Ibis itself runs an expression on when none is named
  - TPC-H sf=0.01, 22 queries: DuckDB 0.16 s, Polars 0.13 s
  - TPC-H sf=1, 22 queries: DuckDB 0.55 s, Polars 9.5 s. Five queries are 8.3 s of it (h21 3.5 s against 0.04, h09 1.7, h08 1.2, h01 0.93 against 0.03, h07 0.90); the other seventeen take 1.2 s against 0.38 (from 1.4 times DuckDB's time on h16 to 17 times on h06). Why was not looked into: h01 is one scan, a filter and sums of products of decimals
  - TPC-DS sf=0.45, the 83 queries both run: DuckDB 3.9 s, Polars 8.8 s; Polars is the faster on 51 of the 83 (the median query takes 0.71 of DuckDB's time) and loses the total on three (ds04 2.7 s against 0.19, ds11 1.0 against 0.12, ds95 0.77 against 0.05). The 16 it does not run: nine `ROLLUP`, five correlated subqueries, one range frame, and query 72, which runs out of memory
  - peak memory: TPC-H sf=1 2.2 GB on DuckDB (1.3 GB when it opens the database file instead) and 6.4 GB on Polars; TPC-DS 1.8 GB (1.35 GB from the file) and 6.1 GB (query 4 takes it from 1.5 to 6.1)
  - a million rows of `lineitem` returned as they are: DuckDB 0.31 s, Polars 3.3 s (ibis-polars builds a result as rows of `Value` before making Arrow of them). Creating the eight sf=1 tables (8.7 million rows): 5.5 s and 8.1 s
  - a cold build of the crate docs' example with 8 jobs, dependencies downloaded (debug / release, peak memory of the build, crates, stripped release binary, debug binary, `target/` after the debug build): SQLite 10 s / 55 s, 1.3 GB, 57 crates, 7 MB, 68 MB, 0.6 GB; `duckdb-linked` 16 s / 39 s, 2.2 GB, 113, 12 MB (and the 96 MB library), 227 MB, 1.5 GB; Polars 56 s / 145 s, 7.4 GB, 179, 67 MB, 1.7 GB, 5.6 GB; `duckdb` 283 s / 386 s, 11 GB, 122, 65 MB, 0.9 GB, 6.3 GB. With 16 jobs the bundled build was killed at a 14 GB limit (one `cc1plus` held 2.1 GB). Linux only: neither macOS nor Windows was tried
  - only DuckDB: a database in a file (`duckdb://app.db`), files read by the engine with no extra feature (`read_parquet` on Polars needs ibis-rs's `parquet` feature and loads the file whole), databases and catalogs, data larger than memory. Only Polars: no C++ compiler, and `Polars::lazy` and `register` for code that already holds Polars frames
  - a default feature reaches everyone who does not write `default-features = false`: a tool that talks to SQLite and Postgres (the project's own first use) builds Polars too, 122 more crates and a debug binary of about 1.7 GB where SQLite alone makes one of 68 MB
- [x] ibis-polars: Arrow in and out as Arrow, 2026-12-09: a column crosses as an Arrow IPC stream (`crates/ibis-polars/src/arrow.rs`), no `unsafe`. 1M lineitem-shaped rows: `execute` 3.77 s -> 0.13 s, `create_table` 0.86 s -> 0.15 s; 6M rows: 22.5 s -> 0.75 s and 5.4 s -> 1.4 s, peak memory 9.4 GB -> 4.4 GB (a synthetic table of lineitem's 16 columns, not the TPC-H files of the assessment above, where a million rows took 3.3 s and DuckDB 0.31 s)
- [ ] ibis-polars: `[ns]` timestamps stop at the microsecond (`to_pl` stores every timestamp as microseconds, and `create_table` resets the scale). With Arrow crossing as Arrow this is now a matter of storing `Datetime(ns)`; the conformance cases that expect the loss would change
- [ ] ibis-polars: the columns that still go a value at a time (intervals, the NULL type, decimals over 38 digits or of another scale than their Ibis type, timestamps in a zone Polars does not know); and `ibis_core::convert::conform_to`, which goes through values for any column whose Arrow type is not exactly the table's, before the data reaches a backend
- [ ] ibis-polars: the columns of a table could cross on several threads (one at a time today), and the copy could go altogether with the C Data Interface, at the price of `unsafe` (decided against, 2026-12-09)
- [ ] ibis-polars: the five TPC-H queries that take seconds at sf=1 (h01, h07, h08, h09, h21), and the memory of TPC-DS query 4
- [x] Published 2026-11-16: ibis-sql 0.1.2, ibis-duckdb 0.1.1, ibis-mysql 0.1.0, ibis-trino 0.1.0, ibis-rs 0.1.3 (the `mysql`, `trino` and `duckdb-linked` features)
- [ ] MySQL: TLS (the `mysql` crate is built without it), `caching_sha2_password` over plain TCP is untested (the test server has an empty root password)
- [ ] Trino: a load path that is not SQL text (`create_table` sends rows inside INSERT statements); the test server's memory catalog loses its tables on restart
- [x] ibis-spark (Spark Thrift server) 551/551, 22/22; ibis-impala 548/551 (3 xfail), 22/22; both over `ibis-hiveserver2`
- [x] Published 2026-11-16: ibis-sql 0.1.3, ibis-hiveserver2 0.1.0, ibis-spark 0.1.0, ibis-impala 0.1.0, ibis-rs 0.1.4 (the `spark` and `impala` features)
- [ ] ibis-hiveserver2: TLS, Kerberos, and the HTTP transport (today: a plain socket, with or without SASL PLAIN)
- [ ] Spark: Spark Connect as a second way in (Databricks and Spark 4 clusters often expose that and no Thrift server)
- [ ] Impala: `IN (subquery)` in a select list (2 xfail; a left join against the distinct subquery would do it), `NTH_VALUE` (1 xfail), `LENGTH` and friends count bytes on an Impala before 4.1 (later ones get `UTF8_MODE` from the connection)
- [ ] Spark and Impala: a load path that is not SQL text, as for Trino
- [ ] `rows()` and `insert_text()` are the same code in ibis-spark and ibis-impala (and `insert_text` in ibis-trino): share them once a fourth copy threatens
- [ ] Cloud-only backends (BigQuery, Snowflake): credentials from environment variables, tests skipped without them
- [ ] ClickHouse: the native protocol or Arrow format instead of tab-separated text for large results
- [ ] Add MySQL, ClickHouse, Trino, Spark and Impala to `mise run bench` and to the Python Ibis cross-check in gen_goldens.py
- [ ] `x IN (NULL)` on ClickHouse is false, not NULL (the one xfail)

## Next: parity site
- [ ] Per-backend operation matrix on the same site, shaped like Ibis's support matrix, generated from the cases and `notimpl` marks
- [ ] Rust line links are best-effort when a case id is built with `format!`; give cases a `file!()`/`line!()` at registration
- [ ] Trim page weight (6.6 MB with seven backends, more with nine; the generated queries are most of it)

## Next: Polars
- [ ] Arrow in and out through the C Data Interface. Today `create_table` and results go through rows of `Value`, which is slow and memory-hungry on large tables
- [ ] `polars://path`: scan a directory of parquet/CSV files lazily instead of holding tables in memory
- [ ] Add Polars to `mise run bench` (Rust side, and Python Ibis's Polars backend as the baseline)
- [ ] Nested ops that run row by row in Rust (`nested.rs`: zip, map get/contains/merge, `index`, `remove`, `unique`, `union`, `intersect`, `flatten`, `modes`, repeat, arrays of arrays) could be Polars expressions where one gives DuckDB's answer; `map`/`filter` with a function that reads a column needs the frame exploded and regrouped
- [ ] Not supported yet (reported as `Error::Unsupported`): RANGE window frames, min/max over frames wider than 256 rows, std/var over a frame, outer joins on non-equality conditions, correlated scalar subqueries outside a filter or correlated by a non-equality, uncorrelated EXISTS

## Next: performance
- [ ] Cache `Rel::deref_map()`; it is recomputed recursively, so join-chain queries take 1-3 ms to compile (TPC-H Q5, Q7, Q8, Q9)
- [ ] Benchmark at sf=1; add primary keys and indexes to the Postgres TPC-H tables (Q20 takes 24 s without)

## Next: release automation
Plan: lockstep versions (one `workspace.package.version`), hand-written CHANGELOG, tag-triggered publish.
`vX.Y.Z` tag -> CI gate -> `cargo publish --workspace` -> GitHub release with that version's CHANGELOG section.
Steps are in dependency order.
- [x] Repo is public (2026-11-15)
- [x] crates.io names checked 2026-11-14: ibis-core, ibis-sql, ibis-duckdb, ibis-sqlite, ibis-postgres and ibis-rs are free. `ibis` is taken (a 1.5 KB "WIP" placeholder published 2026-09-27, no repository), so the facade needs another name (`ibis-rs`) or a request to that owner. Names are held only once published
- [x] Licensing: library crates `MIT OR Apache-2.0`, conformance suite Apache-2.0 (adapted from Ibis), LICENSE files + NOTICE
- [ ] Ask the Ibis maintainers about the name before publishing (`ibis-rs`, a crate called `ibis`); the Apache license grants no trademark rights
- [x] Manifests: `repository`, `readme`, `keywords`, `categories` in each crate
- [ ] `rust-version` (MSRV) in each crate; needs older toolchains to verify
- [x] Internal deps carry versions; `cargo publish --workspace --dry-run` passes
- [x] ibis-duckdb: `bundled` is an opt-out default feature; ibis-rs has `duckdb-linked`
- [ ] The same for ibis-sqlite; add `duckdb-linked` to the docs.rs features if docs.rs builds can download the library
- [ ] CI no longer builds bundled DuckDB (same DuckDB commit as the prebuilt library, but the static build is only exercised locally): a weekly job with the default flags
- [ ] Pin the toolchain (`rust-toolchain.toml`) and set the MSRV
- [x] CI workflow (`.github/workflows/ci.yml`) on push and PR: `mise run lint`, `mise run up`, `mise run test`, `mise run site`
- [x] Versions were uneven (ibis-rs 0.1.4, ibis-sql 0.1.3, ibis-duckdb 0.1.1, the rest 0.1.0): realigned at 0.2.0, every crate on `workspace.package.version`
- [ ] CI is 7 minutes, 4 of them the conformance run, CPU-bound on a 4-core runner. Splitting the backends over two jobs (results merged for the site) would roughly halve that, and also eases memory: the containers take about 10 GB of the runner's 16
- [ ] Spark on versions before 3.4: `TIMESTAMP_NTZ`, `LIMIT ... OFFSET`, `STARTSWITH`/`CONTAINS`/`ILIKE` need older spellings; test against an older image
- [ ] `mise run release <version>`: bump the workspace version and internal dep versions, rename `[Unreleased]` in CHANGELOG.md to `[X.Y.Z] - date`, commit, tag. Pushing stays manual
- [ ] Release workflow (`.github/workflows/release.yml`) on `v*` tags: check tag == workspace version, run the gate, `cargo publish --workspace`, `gh release create` with the CHANGELOG section as the body
- [x] First publish: 0.1.0 of the five library crates is on crates.io (2026-11-14), tagged `v0.1.0`
- [x] Facade `ibis-rs` published (0.1.0 without a default backend, 0.1.1 with Polars as the default)
- [x] Published 2026-12-07: 0.2.0 of all thirteen crates (`cargo publish --workspace` after a dry run and a green CI on the release commit), tagged `v0.2.0`, with the first GitHub release (the changelog's 0.2.0 section as its notes). Everything since the 0.1.x releases is in it, with the breaking changes the changelog lists under Changed
- [ ] Configure trusted publishing per crate (repo, workflow file `release.yml`, environment `release`) so CI needs no stored token
- [ ] After 0.1.0 is on crates.io: `cargo-semver-checks` job in CI
- [ ] When there is a user-facing binary: `dist` (cargo-dist) for cross-platform binaries and installers on the same tags
- [ ] Alternative to the tag flow if release PRs are preferred: release-plz (needs a PAT or GitHub App, and its generated changelog turned off)

## Later
- [ ] `connect` with a registry, so third-party backends can add URL schemes
- [ ] ibis-datafusion backend: IR -> LogicalPlan; arrow 59 vs 60 needs C Data Interface hop
- [ ] More SQL backends: BigQuery, Snowflake, MSSQL, Oracle (dialect + driver each)
- [ ] Upstream DataFusion unparser bug reports from spikes/unparser/FINDINGS.md
- [ ] Selectors (s.numeric(), s.matches(...)), deferred-style sugar, typed derive layer
- [ ] UDF escape hatch
