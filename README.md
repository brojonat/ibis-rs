# ibis-rs

[![ci](https://github.com/brojonat/ibis-rs/actions/workflows/ci.yml/badge.svg)](https://github.com/brojonat/ibis-rs/actions/workflows/ci.yml)
[Parity with the Ibis test suite](https://brojonat.github.io/ibis-rs/)

A portable dataframe API for Rust, modeled on Python's
[Ibis](https://ibis-project.org): write a query once against a lazy
`Table`/`Expr` API, then compile and run it on any backend. Develop against
SQLite, switch to Postgres, MySQL, DuckDB, ClickHouse, Trino, Spark or Impala by changing the connection. Backends are
plugins: a core plus one crate per engine.

**North star: Ibis parity, measured by Ibis's own backend test suite.** Each
conformance case is a ported Ibis test (same pytest id), and its expected result
comes from running the real Python Ibis expression. The shape to grow into is
Ibis's [backend support matrix](https://ibis-project.org/backends/support/matrix).
The [parity site](https://brojonat.github.io/ibis-rs/) lists every Ibis backend
test, whether it is ported, and how each backend does on it: all 1,667
applicable test ids have a port. See [docs/design.md](docs/design.md).

Status: pre-alpha. Nine backends, 1,571 ported Ibis tests (1,223 expression
cases with a result from Python Ibis, 348 tests that are procedures: the
connection API, tables held in memory, results as Arrow, files read and
written, SQL as text, reductions and windows whose answer is the engine's to
choose, random numbers, UUIDs, JSON, the parts of a URL, as-of joins, cached tables, hashes, intervals, samples, databases and catalogs), Ibis's 22 TPC-H queries, and on DuckDB all 99 TPC-DS queries:

| backend | Ibis tests (1,571) | TPC-H (22) | TPC-DS (99) |
|---|---|---|---|
| DuckDB | 1,549 (22 expected failures: a timestamp column is created with the engine's own precision whatever digits are asked for (Trino alone keeps them, as in Ibis), and as in Ibis no sample correlation, no URL functions, no decimal of more than 38 digits and no statement that creates a catalog (three tests, which no backend here passes); NaN is not NULL, and an interval's type is an integer; and a table expression that is read twice is written out twice, so the two sides of a self-join on a generated `uuid()` do not match) | 22 | 99 |
| Polars (default) | 1,466 (105 expected failures, a timestamp column is created with the engine's own precision whatever digits are asked for (Trino alone keeps them, as in Ibis), a result ends at the microsecond (DuckDB alone returns nanoseconds), no databases or catalogs, no connection to make a backend from, no partitioned parquet (DuckDB alone has it, here and in Ibis), no statement in SQL to declare a column's default with, no SHA-256 and no frame bounded by a length of time, as in Ibis but for JSON and as-of joins, which Ibis has on Polars, and a compressed CSV file, which only DuckDB reads here: no URL functions, no row id, no decimal of more than 38 digits, no window frame over a range of values, no `random()` (so no `sample`) or `uuid()`, `translate`, `levenshtein`, `typeof` or `hexdigest`, a regular expression to split by is one for the whole column, no `upsert`, no `NOT NULL` columns, no SQL text for an expression, no median or quantile of strings, one quantile at a time, `group_concat` with a literal separator only and not over a window) | 22 | not run |
| Trino | 1,515 (56 expected failures: a result ends at the microsecond (DuckDB alone returns nanoseconds), no creating a catalog, no connection to make a backend from (it is an HTTP client), no partitioned parquet, no positional join, no seed for a sample, no row id, no decimal of more than 38 digits, an interval's type is an integer, no `authority` or `userinfo` of a URL (as in Ibis), the two every backend but DuckDB shares (no compressed CSV, the self-join on a generated key), a timestamp cannot be tried as a number, no column of the null type, no temporary tables, no `MERGE` in the test catalog, no `mode` of a column or an array, no exact median or quantile (so no `describe`), no sample correlation, no interval of microseconds) | 22 | not run |
| Postgres | 1,507 (64 expected failures: the two shared ones, a timestamp column is created with the engine's own precision whatever digits are asked for (Trino alone keeps them, as in Ibis), a result ends at the microsecond (DuckDB alone returns nanoseconds), no partitioned parquet, no creating a catalog, no positional join, no row id, an interval's type is an integer, and as in Ibis no URL functions, no `try_cast`, no column of the null type, no arrays of arrays, no kurtosis, no sample correlation) | 22 | not run |
| Spark SQL | 1,489 (82 expected failures: the two shared ones, a timestamp column is created with the engine's own precision whatever digits are asked for (Trino alone keeps them, as in Ibis), a result ends at the microsecond (DuckDB alone returns nanoseconds), no partitioned parquet, no creating a catalog, no positional join, no time of day (the Thrift server refuses the type), no seed for a sample, no row id, no decimal of more than 38 digits, no JSON document as a map or an array (as in Ibis), a timestamp cannot be tried as a number, no loading of a column of the null type, no temporary tables, `MERGE` or `NOT NULL` columns, a union of 129 queries is more than the test server's memory plans, and as in Ibis no `mode` of a column or an array, no kurtosis or bitwise reductions, no median or quantile of strings or dates, no reduction that reads its rows in an order, no `collect` that keeps NULLs) | 22 | not run |
| ClickHouse | 1,429 (142 expected failures: the two shared ones, a timestamp column is created with the engine's own precision whatever digits are asked for (Trino alone keeps them, as in Ibis), a result ends at the microsecond (DuckDB alone returns nanoseconds), no connection to make a backend from (it is an HTTP client), no partitioned parquet, no catalogs, no positional join, no frame bounded by a length of time, no time of day, no seed for a sample, no row id, an interval's type is an integer, and as in Ibis no JSON, no `userinfo` of a URL and a `host` thrown by a password, two `random()` or `uuid()` calls in one select are computed once, a timestamp tried as a number is its seconds, no column of the null type, a regular expression to split by is one for the whole column, an array, struct or map cannot be NULL there, `x IN (NULL)` is false, no `MERGE`, no `mode` or kurtosis, no median or quantile of strings or decimals, no population correlation, no reduction that reads its rows in an order, no `first`, `last` or `collect` that keeps NULLs; and no temporary tables over HTTP) | 22 | not run |
| SQLite | 1,114 (457 expected failures: the two shared ones, a timestamp column is created with the engine's own precision whatever digits are asked for (Trino alone keeps them, as in Ibis), a result ends at the microsecond (DuckDB alone returns nanoseconds), no partitioned parquet, no catalogs, no creating a database or reaching the tables of an attached one, no positional join, no SHA-256, no frame bounded by a length of time, no seed for a sample, no JSON document as a map or an array (as in Ibis), a value drawn at random in one select is drawn again by the next (as in Ibis), a semi join on the most frequent values takes minutes and is not asked (Ibis skips it too), no `try_cast` or `hexdigest`, no arrays, structs or maps (so no `split`), no NaN, no `MERGE`, no median, quantile (so no `describe` of numbers), kurtosis, covariance or correlation, no ordered `group_concat`, no count of distinct rows, no interval of microseconds) | 22 | not run |
| Impala | 1,071 (500 expected failures: the two shared ones, a timestamp column is created with the engine's own precision whatever digits are asked for (Trino alone keeps them, as in Ibis), a result ends at the microsecond (DuckDB alone returns nanoseconds), no partitioned parquet, no catalogs, no column default on a Parquet table (as in Ibis), no positional join, no frame bounded by a length of time, bytes that are not text are garbled in a result, no time of day, no seed for a sample, no row id, no decimal of more than 38 digits, and as in Ibis no JSON, `rand()` is one number per query and `uuid()` a new one per mention, a timestamp tried as a number is its seconds, no column of the null type, no window frame over a range of values, no array, struct or map support (so no `split`), no `NTH_VALUE`, `IN (subquery)` only in `WHERE`, no temporary tables, `MERGE` or `NOT NULL`, and of `mode`, the medians and quantiles, kurtosis, the bitwise reductions, `first`/`last` (so no `distinct_on`), `arbitrary`, `argmin`/`argmax`, covariance and correlation only the approximate median; `group_concat` neither ordered nor over a window) | 22 | not run |
| MySQL | 1,056 (515 expected failures: the two shared ones, a timestamp column is created with the engine's own precision whatever digits are asked for (Trino alone keeps them, as in Ibis), a result ends at the microsecond (DuckDB alone returns nanoseconds), no partitioned parquet, no catalogs, no positional join, a frame bounded by a length of time takes one sort key, no seed for a sample, no row id, no decimal of more than 38 digits, no URL functions, no JSON document as a map or an array (as in Ibis), UUIDs are version 1 (so the tests of random ones are not asked), a value drawn at random in one select is drawn again by the next, no `try_cast` or `typeof`, no column of the null type, no window frame over a range of values, no arrays, structs or maps (so no `split`), no `translate` or `levenshtein`, no NaN or infinity, no `MERGE`, no `mode`, median, quantile, kurtosis, `first`/`last` (so no `distinct_on`), `arbitrary`, `argmin`/`argmax`, covariance or correlation; `group_concat` with a literal separator only and not over a window) | 22 | not run |

Output column names and types match Ibis's on all 1,223 expression cases but
one (Ibis's `decimal` without a precision; an ibis-rs decimal always has one).
Ported so far: `test_generic`, `test_numeric`, `test_string`, `test_aggregation`,
`test_temporal`, `test_join`, `test_window`, `test_set_ops`,
`test_conditionals`, `test_column`, `test_param`, `test_array`, `test_struct`, `test_map`,
`test_dot_sql`, `test_api`, `test_io`, `test_uuid`, `test_impure`, `test_expr_caching`, `test_network`, `test_binary`, `test_json`, `test_asof_join`, most of `test_export` and two thirds of `test_client`. What's next is in [TODO.md](TODO.md).

## Usage

```toml
[dependencies]
ibis-rs = "0.2"                                                   # Polars, in process
ibis-rs = { version = "0.2", features = ["sqlite", "postgres"] }  # more engines: duckdb, sqlite, postgres, mysql, clickhouse, trino, spark, impala
```

```rust
use ibis_rs::prelude::*;

// "polars://", "duckdb://", "sqlite://app.db", "postgres://user@host/db",
// "mysql://user:pass@host/db", "clickhouse://user:pass@host:8123/db",
// "trino://user@host:8080/catalog/schema", "spark://user@host:10000/db", "impala://host:21050/db": same code, different engine
let con = ibis_rs::connect(&std::env::var("DATABASE_URL")?)?;
let t = con.table("functional_alltypes")?;

let expr = t
    .filter([col("int_col").gt(lit(2))])?
    .group_by(["string_col"])
    .agg([col("double_col").mean().name("avg"), count().name("n")])?
    .order_by([desc("avg")])?
    .limit(10, 0);

println!("{}", con.compile(&expr)?);          // the SQL, like ibis.to_sql()
println!("{} {}", con.name(), con.version()?);  // the engine and its version
let batches = con.execute(&expr)?;            // Vec<arrow RecordBatch>
let batches = con.execute_chunked(&expr, 2048)?;  // ... of at most 2,048 rows each
```

`ibis-rs` is the front door: it re-exports the API and puts each backend behind
a cargo feature. (`duckdb` also has a `duckdb-linked` variant, which links a
prebuilt DuckDB instead of compiling it.) Polars is the default: it runs in process, needs no server
and no C++ toolchain, and holds its tables in memory (`create_table` from Arrow
batches, or `ibis_rs::polars::Polars::register` for a Polars `DataFrame`).
A backend can also be made from a connection of its driver that is already
open (Ibis `from_connection`): `DuckDb::new(conn)`, `Sqlite::new(conn)`,
`Postgres::new(client)`, `MySql::new(conn)`, `Spark::new(conn)`,
`Impala::new(conn)`. Each crate re-exports the driver it is built with
(`ibis_rs::duckdb::duckdb`, `ibis_rs::postgres::postgres`, ...), so the
connection is of the right version. ClickHouse and Trino are HTTP clients
of their own and are only connected by URL.
`connect` returns a `Box<dyn Backend>`; the concrete types
(`ibis_rs::polars::Polars`, `ibis_rs::sqlite::Sqlite`, `ibis_rs::duckdb::DuckDb`,
`ibis_rs::postgres::Postgres`, `ibis_rs::mysql::MySql`, `ibis_rs::clickhouse::ClickHouse`,
`ibis_rs::trino::Trino`) add engine-specific methods such as `raw_sql` or
`Polars::lazy`, which hands back the Polars `LazyFrame` for a query. The crates
behind it (`ibis-core`, `ibis-sql`, `ibis-polars`, `ibis-duckdb`, `ibis-sqlite`,
`ibis-postgres`, `ibis-mysql`, `ibis-clickhouse`, `ibis-trino`, `ibis-spark`, `ibis-impala`) can also be used directly; a compiled example of that is
`cargo run -p ibis-duckdb --example readme` (after `mise run setup`).

### Tables and views

A connection also creates and fills tables, as Ibis's does:

```rust
con.create_table("employees", &batches)?;           // from Arrow data; replaces a table of that name
con.create_empty_table("audit", &schema)?;          // from a schema
con.create_table_with("scratch", &schema, &batches, CreateOptions { temp: true, overwrite: false })?;
con.create_table_from("top", &t.order_by([desc("salary")])?.limit(10, 0), CreateOptions::REPLACE)?;
con.insert("employees", &more_batches, false)?;     // append; `true` replaces the rows
con.insert("employees", &names_only, false)?;       // only some columns: the others get their defaults
con.execute_statement("CREATE INDEX by_name ON employees (name)")?;  // the engine's own SQL, for its effect
con.insert_from("audit", &t.filter([col("salary").gt(100)])?, false)?;  // INSERT INTO ... SELECT
con.upsert("employees", &changed_batches, "id")?;   // update the rows whose id matches, insert the rest
con.upsert_from("employees", &con.table("staging")?, "id")?;
con.create_view("well_paid", &t.filter([col("salary").gt(100)])?, false)?;
con.rename_table("audit", "audit_2026")?;
con.drop_view("well_paid", true)?;                  // `true`: fine if it is not there
con.drop_table("audit_2026", false)?;

let recent = con.sql("SELECT * FROM events WHERE ts > now() - INTERVAL 1 DAY")?;  // the engine's own SQL
let per_user = recent.group_by(["user_id"]).agg([count().name("n")])?;           // ... as a table expression
let busy = per_user.filter([col("n").gt(100)])?.alias("busy");                    // a name for an expression ...
let ranked = con.sql_over(&busy, "SELECT *, rank() OVER (ORDER BY n DESC) AS r FROM busy")?;  // ... that SQL reads
```

Inserted data is matched to the table's columns by name (by position if the
names differ) and cast to their types. Data (or a query, with `insert_from`)
that has only some of the table's columns, by name, fills those: the others
get their default, which is NULL unless the table was created with another
(`execute_statement` is how: `CREATE TABLE t (a INT DEFAULT 1, b INT)`). The
options and what each engine does with them:

- `CreateOptions { overwrite, temp }`: without `overwrite`, creating a table
  that is already there is an error (`create_table` and `create_empty_table`
  replace it). `temp` makes a table that goes with the connection; Trino,
  Spark and Impala have none, and ClickHouse's need a session this HTTP client
  does not keep.
- A field with `nullable: false` becomes a `NOT NULL` column, and `con.table`
  reads that back (not on Polars, Spark or Impala, which have no such
  columns). Only a stored table's schema carries it: the schema of anything
  derived from the table is nullable throughout, but for a column selected
  as `x.non_nullable()` (Ibis's cast to a type that takes no NULL,
  `"!string"`): that one is `NOT NULL` in the expression's schema and in
  the Arrow data of its result, and a NULL that turns up is an error when
  the result is built.
- `upsert` is `MERGE INTO`, on the engines that have it: DuckDB and Postgres.
  The data may have only some of the table's columns; the rest keep their
  values, and are NULL in new rows.
- `sql` takes the engine's own SQL, as written: nothing translates it from
  another dialect (Ibis has sqlglot for that). On a SQL backend its columns
  are read through a view that exists for just that long (Trino: by running
  it for no rows); on Polars the query goes to Polars's SQL (`polars-sql`),
  over the connection's tables and views. Executed with nothing built on it,
  the query runs exactly as given, `ORDER BY` included.
- `sql_over(&table, query)` is Ibis's `table.sql(query)`: the query also
  reads every expression in `table` that was named with `alias`, as a table
  of that name (a common table expression on SQL backends). An alias is
  visible only to SQL run over an expression that contains it.

### Databases and catalogs

```rust
con.current_database()?;                    // where a name by itself is looked up
con.list_databases()?;
con.create_database("staging", false)?;     // `true`: fine if it is already there
con.drop_database("staging", false)?;

let staging = con.database("staging")?;     // the same connection, with that database's tables
staging.create_table("events", &batches)?;
staging.insert("events", &more_batches, false)?;
let events = staging.table("events")?;      // the table says where it is ...
let joined = con.table("users")?.join(&events, ["user_id"], JoinKind::Inner)?;
con.execute(&joined)?;                      // ... so one query reads both databases

con.current_catalog()?;
con.list_catalogs()?;
con.catalog("lake")?.list_databases()?;     // the databases of another catalog
con.catalog("lake")?.database("raw")?.table("events")?;
```

`con.database(name)` is Ibis's `database=` argument: every method that takes
a table's name (`table`, `create_table`, `insert`, `drop_table`,
`list_tables`, `create_view`, ...) works on that database's tables. A table
bound there is written `"staging"."events"` in the SQL, and a query runs on
either connection.

- A database is what an engine with catalogs calls a schema: DuckDB,
  Postgres, Trino. MySQL, ClickHouse, Impala and Spark call it a database.
- Catalogs are DuckDB's (attached database files), Postgres's (its
  databases; a connection is to one, so `catalog` takes only the current
  one), Trino's and Spark's. The others have none (`Unsupported`), and no
  backend here creates one: `create_catalog` and `drop_catalog` are
  `Unsupported` everywhere.
- SQLite lists its attached databases (`main`, `temp`, ...), but
  `database`, `create_database` and `drop_database` are `Unsupported`
  there. Polars has no databases.
- A temporary table is the connection's, not a database's:
  `CreateOptions { temp: true, .. }` on `con.database(..)` is `Unsupported`.
  So is `rename_table`.
- An in-memory table read by a query is staged in the connection's current
  database, whichever database the query is run from.

### Joins, groups and ranks

```rust
let sales = orders.inner_join(&customers, [("customer_id", "id")])?;    // keys by name: the left's, the right's
let late = orders.left_join(&shipments, [orders.col("id").eq(shipments.col("order_id")), shipments.col("days").gt(30)])?;
let pairs = sizes.cross_join(&colors)?;                                // every row with every row
let big = orders.group_by(["customer_id"]).having([count().ge(10)]).agg([col("total").sum().name("spent")])?;
let totals = sales.rollup(["region", "city"]).agg([col("amount").sum().name("total"), grouping("city").name("of_region")])?;
let placed = staff.mutate([(rank().over(WindowSpec::new().partition_by(["dept"]).order_by([desc("salary")])) + 1).name("place")])?;
```

- A column both tables have is the right's as `name_right`. An inner join
  on `l.k = r.k` gives `k` once; `right.col("k")` still reads it.
- When a third table has the column too, `name_right` is taken, and the
  column has no name. As in Ibis, the chain may be joined further and
  columns chosen from it by table (`joined.select([a.col("x"),
  c.col("x").name("cx")])`); `Table::collisions` lists such names, and a
  backend refuses to run a query whose result still has them.
- A table joined to something that already holds its columns (`facts.join(&dates)`
  twice, or a table joined to an aggregate of itself) is given a new
  identity, and a column bound to it on the right of a comparison is the
  new one's: `left.join(&t, [col("a").ne(t.col("b"))])`. Use `t.view()`
  to name the two apart everywhere else.
- `having` conditions are reductions over a group, computed with the
  metrics and filtered on.
- `rollup` is `group_by` with the totals: a row for each region and city,
  one for each region, and one for everything (`GROUP BY ROLLUP`). A key a
  row totals over is NULL in it, and `grouping(key)` is 1 there, which
  tells a total from a group whose key is NULL. DuckDB only so far; Ibis
  12 has no rollup at all.
- `rank()` and `dense_rank()` are functions of the window's order, and
  count from 0, as in Ibis.

### Tables in memory

A table can also hold its rows (Ibis `ibis.memtable`). It belongs to no
connection; the one that runs a query on it loads it for that query:

```rust
let batches: Vec<RecordBatch> = other_con.execute(&report)?;           // Arrow data from anywhere
let held = memtable(batches)?;                                          // its names and types
let typed = Table::in_memory(schema, more_batches)?;                    // a schema: renames by position, casts
let small = Table::from_rows(&["id", "tag"], &[vec![1.into(), "a".into()], vec![2.into(), Value::Null]])?;

let joined = con.table("events")?.inner_join(&small, ["id"])?;         // with a table of the engine
con.execute(&joined)?;
con.insert_from("tags", &small, false)?;                                // or as the data of an insert

let frame = ibis_polars::memtable(polars_frame)?;                       // a Polars DataFrame or LazyFrame, for any backend
con.create_table("stones", &ibis_polars::to_arrow(lazy_frame)?)?;       // ... or its rows as Arrow data
```

- On a SQL backend a memtable becomes a table of a new name for the length of
  the query (`Table::staged`, `ibis_sql::ddl::with_memtables`), dropped again
  whether the query fails or not: a temporary table where the engine has
  them, a plain one on Trino, Spark, Impala and ClickHouse, and on MySQL when
  the query reads the memtable twice (it cannot reopen a temporary table).
  Each run loads it again: data that many queries read belongs in
  `create_table`. Polars reads the Arrow data where it is.
- Ibis keeps a memtable registered on the connection until Python collects
  it. ibis-rs has no such moment, so nothing outlives the query, and a view
  over a memtable is refused (`create_table_from` makes a table of it).
- `ibis_polars::memtable` and `to_arrow` collect a lazy frame when called;
  `to_arrow` gives a batch to each chunk of the frame.
  `ibis_polars::polars` is the Polars the crate is built with, to make the
  frames with.
- `Table::from_rows` reads integers as int64 and gives a column the type its
  values have in common; with no names the columns are `col0`, `col1`, ...

### Reshaping and summaries

```rust
t.distinct_on(&["cut"], Keep::First)?;                  // one row per cut; Keep::Last, or Keep::None: only cuts with one row
t.pivot_longer(&["x", "y", "z"], "pos", "xyz")?;        // three columns stacked into a name and a value
t.pivot_wider(&["color"], "cut", ["Fair", "Good"], col("carat").mean())?;  // a column per name
t.info()?;                                              // a row per column: type, NULLs, position
t.describe()?;                                          // a row per column: count, distinct, mean, quartiles, mode
```

- `distinct_on` is an aggregate by the `on` columns that takes the engine's
  `first` or `last` of every other column: not on MySQL or Impala, which have
  neither.
- `pivot_wider` takes the names of the new columns. Ibis finds them with a
  query while it builds the expression; building an ibis-rs expression never
  runs one, so `t.select(["cut"])?.distinct()` is yours to run first.
- `pivot_longer`, `info` and `describe` are unions of one query per column,
  so the table is read once for each (as Ibis reads it for `info` and
  `describe`; its `pivot_longer` unnests an array instead, where the engine
  has arrays). `describe` needs `quantile` for numbers and `mode` for strings,
  which not every engine has.

### Samples, row ids, tables of one row and other odds and ends

```rust
t.sample(0.1)?;                                                        // about a tenth of the rows, drawn by row
t.sample_with(0.1, Sampling { block: true, seed: None })?;            // ... by block of storage
t.sample_with(0.1, Sampling { block: false, seed: Some(1234) })?;     // ... the same rows each time
t.select([rowid().name("id")])?;                                       // the number the engine gives each row
Table::of([lit(1).name("one"), now().name("at")])?;                    // one row of values that read no table
left.positional_join(&right)?;                                         // row with row, by where they are
col("bid").sum().over(WindowSpec::new().order_by([asc("at")]).range_by(Second, Some(10), Some(0)));  // the ten seconds before
col("name").hashbytes();                                               // SHA-256, as 32 bytes
```

- `sample` keeps each row or not by a random number, so it reads the whole
  table. By block, DuckDB, Postgres (a stored table only) and Trino pick whole
  blocks of storage with `TABLESAMPLE SYSTEM` and read about that fraction;
  the other engines sample by row whatever is asked, as in Ibis.
- A seed is DuckDB's and Postgres's (a stored table only) to take; elsewhere
  it is `Unsupported`.
- `rowid()` is the `rowid` of a table as DuckDB and SQLite store it: unique,
  and nothing more is promised.
- A positional join is DuckDB's and Polars's, as in Ibis: no other engine
  promises an order to pair rows by.
- A frame bounded by a length of time (`range_by`) needs an engine that takes
  an interval there: DuckDB, Postgres, Trino and Spark.

### Files

Reading and writing files are cargo features of `ibis-rs`, one per format and
none on by default: `parquet`, `csv`, `json`, `delta`.

```rust
con.to_parquet(&t, Path::new("out.parquet"))?;                 // run the query, write its result
con.to_parquet_dir(&t, Path::new("out"), 100_000)?;            // part-0.parquet, part-1.parquet, ...: 100,000 rows each at most
con.to_parquet_partitioned(&t, Path::new("by_year"), &["year"])?;  // year=1999/..., year=2000/...: DuckDB only, as in Ibis
con.to_csv(&t, Path::new("out.csv"))?;                         // a header line; NULL is an empty field
con.to_json(&t, Path::new("out.json"))?;                       // an array of one object per row
con.to_delta(&t, Path::new("out.delta"))?;                     // a new Delta Lake table

let events = con.read_parquet(&["data/*.parquet"], None)?;     // a path may be a pattern
let stones = con.read_csv(&["a.csv", "b.csv"], Some("stones"))?;  // under a name: `con.table("stones")` later
let rows = con.read_json(&["rows.json"], None)?;               // one object per line, or an array of them
let sales = con.read_delta("out.delta", None)?;                // the current version of a Delta Lake table

// the writers' own options, on what `execute` returned
use ibis_rs::parquet::{basic::Compression, file::properties::WriterProperties};
let props = WriterProperties::builder().set_compression(Compression::ZSTD(Default::default())).build();
ibis_rs::write::parquet(Path::new("out.parquet"), t.schema(), &con.execute(&t)?, props)?;
let tabs = ibis_rs::arrow_csv::WriterBuilder::new().with_delimiter(b'\t');
ibis_rs::write::csv(Path::new("out.tsv"), t.schema(), &con.execute(&t)?, tabs)?;
```

- A writer takes the batches `execute` returned (`ibis_rs::write`), so the
  whole result is in memory before the file is written.
- DuckDB reads files itself: `read_*` there is a temporary view over
  `read_parquet`, `read_csv` or `read_json`, which reads when it is queried
  and only what the query needs, compressed files too. It needs no cargo
  feature (but `read_delta` does).
- Every other backend reads with the Arrow crates, whole files into memory.
  With a table name the rows are loaded into a table of that name, which
  replaces one already there; without one they are a
  [table in memory](#tables-in-memory), loaded again by each query that reads
  it. The types of CSV and JSON columns are inferred from the first file. No
  compressed CSV.
- `ibis_rs::read::{parquet, csv, json, delta}` are the same readers without a
  connection: they return the table in memory.
- `delta` brings in Delta Lake's crate (`deltalake-core`) and about 90
  packages behind it, tokio, rustls and an arrow of its own among them.
  `to_delta` creates a table and refuses one that is there; `read_delta`
  refuses a partitioned table and one with deletion vectors or column
  mapping, where the Parquet files are not the whole story.

### UUIDs and values drawn at random

```rust
uuid()                                                          // a new random UUID for each row
lit_as("08f48812-7948-4718-96c7-27fa6a398db6", DataType::Uuid)  // a given one; or a cast of text
random()                                                        // a float in [0, 1)
```

- `DataType::Uuid` is the engine's UUID type on DuckDB, Postgres, Trino and
  ClickHouse and text on the others. In a result a UUID is text (an Arrow
  string column). `uuid()` is not on Polars; MySQL's are version 1.
- A value drawn in one `select` and read twice by the next is one value, on
  the engines that keep the inner query whole. MySQL and SQLite fold it into
  the outer one and draw once per mention; Impala does for `uuid()`.
- A table expression that is read twice (a self-join) is written out twice
  in the SQL, so what it draws is drawn twice: the two sides of a self-join
  on a generated key do not match. Keep it first, to draw once:

```rust
let keyed = Cached::new(&con, &t.mutate([uuid().name("key")])?)?;  // Ibis `t.cache()`: the rows, in a table
let pairs = keyed.inner_join(&keyed.filter([col("idx").lt(3)])?, ["key"])?;
con.execute(&pairs)?;
// the table (temporary, where the engine has them) goes with `keyed`, or at `keyed.release()`
```

### As-of joins

```rust
// each trade with the latest quote at or before it, for its symbol, if that is within two seconds
trades.asof_join(&quotes, ("time", "time"), AsOf::Backward, &["symbol"], Some(interval(2, IntervalUnit::Second)))?;
```

- `AsOf::Backward` takes the last row of the right table at or before each
  row (Ibis `left.time >= right.time`), `AsOf::Forward` the first at or
  after. A row with no such row, or none within the tolerance, keeps NULLs
  for the right table's columns, which follow the left's as in a left join
  (`time_right` for a name both have).
- It compiles to a left join on the inequality and a window that keeps the
  nearest pair: every SQL backend runs it, at the cost of comparing each row
  with all the rows of its key on that side of it. Not on Polars yet.

### JSON

```rust
let js = col("js").cast(DataType::Json);          // or lit_as(r#"{"scale": 100}"#, DataType::Json)
js.clone().get("a")                               // a member of an object, as JSON (Ibis `js["a"]`)
js.clone().at(1)                                  // an element of an array, 0-based (Ibis `js[1]`)
js.clone().unwrap_as(DataType::Int64)             // a number as an int64; NULL for any other document
js.clone().json_map()                             // an object as map<string, json>
js.json_array()                                   // an array as array<json>
```

- A document in a result is its text (an Arrow string column), written the
  way the engine writes it: parse it before comparing.
- `DataType::Json` is `JSON` on DuckDB, Trino and MySQL, `JSONB` on Postgres
  and text on SQLite and Spark. `unwrap_as` takes string, int64, float64 or
  boolean. MySQL, SQLite and Spark have no `json_map` or `json_array`.
  ClickHouse, Impala and Polars have no JSON here.

### URLs, addresses and bytes

```rust
col("url").host()                // also protocol, authority, userinfo, file, path, query, fragment
col("url").query_key("page")     // one parameter of the query
lit_as("127.0.0.1", DataType::Inet)             // and DataType::MacAddr: text on every engine
lit(Value::Binary(b"\x00\xff".to_vec()))        // bytes
range(timestamp("2017-01-01 00:00:00"), timestamp("2017-01-02 00:00:00"), interval(1, IntervalUnit::Hour))
```

- The parts of a URL are NULL where the URL has none. They are on Trino
  (no `authority` or `userinfo`), ClickHouse (no `userinfo`; `host` is thrown
  by a password in the URL), Impala, Spark and SQLite; DuckDB, Postgres,
  MySQL and Polars have no URL functions.
- `range` over timestamps takes a literal step of one unit, which may be
  negative, and gives an array: on the backends that have arrays.

### Arrays, structs and maps

`DataType` has `Array`, `Struct` and `Map` (`"array<struct<a: int64>>".parse()`
reads Ibis's spelling), `Value` has the matching values, and expressions have
Ibis's operations on them:

```rust
let t = con.table("orders")?;                        // items: array<struct<sku: string, qty: int64>>
let lines = t.unnest("items", Some("line"), false)?  // one row per element, its position in `line`
    .mutate([col("items").field("sku").name("sku"), col("items").field("qty").name("qty")])?;

array([col("a"), col("b")]).map(|x| x * 2).filter(|x| x.gt(10)).sort();  // lambdas are Rust closures
col("tags").contains("urgent");  col("tags").length();  col("tags").at(-1);  col("tags") + lit(vec!["new"]);
map(col("keys"), col("values")).get_or("k", 0);       col("attrs").keys();
struct_([("x", col("a")), ("y", lit(1))]).field("x");  t.unpack(&["point"])?;
col("x").collect();                                    // aggregate a column into an array
col("x").collect().distinct().order_by([col("x").desc()]).include_null();  // each value once, in an order, NULLs kept
```

Positions count from 0 everywhere, a negative one counts from the end, and an
index out of range or a missing map key is NULL, whatever the engine does by
itself. What each engine stores them as:

| backend | array | struct | map | limits |
|---|---|---|---|---|
| DuckDB | `T[]` | `STRUCT` | `MAP` | |
| Trino | `ARRAY` | `ROW` | `MAP` | no `modes` |
| Spark | `ARRAY` | `STRUCT` | `MAP` | no `modes` |
| ClickHouse | `Array` | named `Tuple` | `Map` | none of the three can be NULL: a NULL one is stored as an empty array or map, or a struct of NULLs |
| Postgres | `T[]` | `JSONB` | `JSONB` | no arrays of arrays; `create_table` records the Ibis type of each such column in a column comment, and `table` reads it back |
| Polars | list | struct | list of `{key, value}` structs | ops Polars has no expression for (zip, map lookups, `index`, `remove`, ...) run row by row in Rust; `map`/`filter` with a function that reads a column is not supported |
| SQLite, MySQL, Impala | | | | no such types (as in Ibis) |

Column references come in two forms, as in Ibis: `col("x")` is unbound (Ibis's
`_.x`) and resolves against whatever table it is used on; `t.col("x")` is bound
to `t` (Ibis's `t.x`), which is what joins, correlated subqueries and
`EXISTS` need.

### Dates, times and intervals

```rust
use ibis_rs::IntervalUnit::*;

col("ts") + interval(4, Day) - interval(2, Hour);                // a timestamp, moved
col("ts").date() - col("n").as_interval(Month);                  // a count from a column; a date stays a date
col("ts") + (interval(1, Week) - col("n").as_interval(Quarter)); // sums and differences of intervals

col("ts").delta(col("since"), Hour);        // how many times the hour turns over between the two
col("day").epoch_days();  col("ts").epoch_seconds();  col("ts").iso_year();
col("seconds").cast(DataType::Timestamp { tz: None, scale: 6 });  // a number as a timestamp: seconds since 1970
lit("2023-01-07 13:20:05.561000231").cast("timestamp(9)".parse()?);  // to the nanosecond: the digits of a second are the scale
col("millis").as_timestamp(Millisecond);                 // ... or another unit, down to nanoseconds
col("text").as_timestamp("%m/%d/%y");  col("text").as_date("%m/%d/%y");  // a string, by a C strptime pattern
col("ts").bucket(interval(5, Minute));                   // the start of the 5-minute bucket it falls in

col("ended") - col("started");               // an interval: the whole seconds between two timestamps
col("due").date() - date("2026-01-01");      // ... and the days between two dates
col("ts").time();  time("16:20:00");  time_from_hms(col("h"), 30, 0);   // a time of day
col("text").as_time("%H:%M:%S");  time("23:59:59").delta(col("ts").time(), Hour);

let utc = DataType::Timestamp { tz: Some("UTC".into()), scale: 6 };
col("ts").cast(utc.clone()).ge(now() - interval(1, Day));   // a zone for a timestamp; the moment the query runs
today();                                                     // ... and its date, in UTC
```

An interval is what a timestamp or a date is moved by. It compiles as part of
that arithmetic, one step for each interval in it, so a sum of intervals works
on the engines that have no interval values (SQLite) or take only one in an
addition (MySQL, Impala). A week is 7 days and a quarter 3 months. Units go
down to the microsecond (the millisecond on SQLite and Trino).

An interval by itself is a number, the count of its unit, on every engine:
`interval(90, Minute)`, an integer cast to one, sums of them (in the finer of
their units), the whole seconds between two timestamps (rounded down) and the
days between two dates. No engine's own interval type is used, so MySQL,
SQLite and Impala have interval values like the rest, and what an engine
calls the type of one is an integer. A result holds the column as an Arrow
duration: in seconds for seconds and longer units, in the unit itself below
that. Months, quarters and years have no length and come back as Arrow's
year-month interval. `delta` is the difference as a number in a unit of your
choice: it counts the boundaries of the unit between the two, so from 23:59
to 00:01 is one day.

A time of day (`DataType::Time`, Arrow `time64[us]`) comes from text, from a
timestamp or from its fields, has `hour`, `minute`, `second`, `millisecond`
and `microsecond`, and two of them are a `delta` apart. DuckDB, Postgres,
MySQL, Trino, SQLite (as text) and Polars have the type; ClickHouse and Impala
have none, and Spark's Thrift server refuses its own, so it is `Unsupported`
on those three. A number becomes the same timestamp on
every engine, whatever time zone its session is in. A pattern is C's
(`%Y-%m-%d`), translated to each engine's own; where the text does not match
the result is NULL. Buckets are of a fixed width (weeks or shorter), counted
from 1970-01-01 00:00:00.

A timestamp without a zone is a moment in UTC. Giving it a zone
(`timestamp('Europe/London')`) changes its type and not the moment: on a SQL
backend the value stays a zoneless timestamp holding UTC's wall clock, and the
result comes back as Arrow's timestamp with that zone. What would need the
wall clock of another zone (its hour, its date, a format, taking the zone away
again) is `Unsupported` there rather than answered in UTC. ibis-polars uses
Polars's own zones. `now()` and `today()` are UTC's on every engine, whatever
zone the session is in.

A timestamp has a scale, the digits of a second it keeps (Ibis
`timestamp(3)`): 6, microseconds, unless another is asked for. Trino
creates and reports a column with the digits asked for (`TIMESTAMP(3)`);
the other engines create their ordinary timestamp. Past 6 the Arrow column
of a result is nanoseconds, and DuckDB (`TIMESTAMP_NS`) keeps them. A
`Value` holds microseconds whatever the scale, so the nanoseconds are in
the Arrow data of a result and not in what `batch_to_rows` makes of it, and
the backends that build their results from values (all but DuckDB) end at
the microsecond.

## Requirements

- Rust (edition 2024) and [mise](https://mise.jdx.dev/).
- Docker with the compose plugin. Server backends run as containers defined in
  `compose.yaml` (Postgres on localhost:54330, MySQL on 13306, ClickHouse on
  18123, Trino on 18080, the Spark Thrift server on 20000, Impala on 21050),
  holding throwaway test data. (On a Postgres of your own, `levenshtein` needs
  `CREATE EXTENSION fuzzystrmatch`, and `upper`/`lower` follow the database's
  `LC_CTYPE`.) Nothing else needs installing per backend. All
  of them together use about 10 GB of memory: Trino 3.4, Spark 2.3, Impala's
  four containers 2, the rest under 1 each. Start only the ones you are
  working on if that is too much.
- `uv`, for the Python side (goldens, benchmark, id check). mise installs it.

Run tests through mise. `IBIS_TESTING_DATA` and the backend URLs
(`IBIS_TESTING_<BACKEND>_URL`, one per server backend) are set in
`mise.toml`; a bare `cargo test` fails without them.

A backend whose container is not running is skipped with a note on stderr, so
`mise run test` works with whatever is up. `mise run setup` starts Postgres;
`mise run up` starts everything; `mise run up clickhouse` starts one. CI sets
`IBIS_TESTING_STRICT=1`, which turns a skipped backend into a failure.

## Layout

| path | what |
|---|---|
| `crates/ibis-rs` | the crate users depend on: re-exports, a feature per backend, `connect(url)` |
| `crates/ibis-core` | datatypes, schema, IR (`Rel`, `Expr`), `Table`/`Expr` API, `Backend` trait; file readers and writers (`read`, `write`) behind the features `parquet`, `csv`, `json`, `delta` |
| `crates/ibis-sql` | IR → SQL compiler; the `Dialect` trait is the SQL plugin seam |
| `crates/ibis-polars` | Polars backend: the IR becomes a `LazyFrame`, no SQL; subqueries are rewritten as joins |
| `crates/ibis-duckdb` | DuckDB backend (bundled DuckDB, Arrow-native results) |
| `crates/ibis-postgres` | Postgres backend (`postgres` crate, binary protocol, `COPY` for loads) |
| `crates/ibis-sqlite` | SQLite backend (bundled SQLite, Rust polyfills for missing functions) |
| `crates/ibis-mysql` | MySQL backend (`mysql` crate, text protocol; no boolean, NaN, `FILTER` or `FULL JOIN`, each rewritten) |
| `crates/ibis-clickhouse` | ClickHouse backend (HTTP interface, tab-separated results, every type `Nullable`) |
| `crates/ibis-trino` | Trino backend (HTTP protocol, JSON pages; identifiers fold to lower case) |
| `crates/ibis-hiveserver2` | HiveServer2 client (Thrift binary protocol written by hand, no dependencies): what Spark and Impala are reached over |
| `crates/ibis-spark` | Spark SQL backend, over the Spark Thrift server (not the cluster master, not Spark Connect) |
| `crates/ibis-impala` | Impala backend (no `FILTER`, `INTERSECT ALL` or `NTH_VALUE`; `OFFSET` needs an `ORDER BY`) |
| `crates/ibis-conformance` | Rust side of the suite: `src/cases/<module>.rs`, `src/tpch.rs`, `src/tpcds/` (Ibis's TPC-DS queries), the runner, `tpch-bench`, `polars-bench` |
| `conformance/` | Python side: `cases/test_<module>.py` (the Ibis expressions), `gen_goldens.py`, `gen_tpcds.py` (the results of Ibis's TPC-DS queries), `check_ids.py`, `memtables.json`, `golden/` (parquet + `index.json`), `site.py` and `not_applicable.json` (the parity site) |
| `compose.yaml`, `docker/` | one container per server backend (four for Impala: metastore, statestore, catalog, daemon) |
| `.github/workflows/ci.yml` | lint, unit tests, one conformance run on every backend (DuckDB linked prebuilt) that gates the build and feeds the parity site, published to GitHub Pages from `main` |
| `bench/` | TPC-H and TPC-DS data generation, the Python Ibis baseline, the report script |
| `scripts/` | `download-data.sh` (Ibis testing data) |
| `spikes/unparser` | spike: DataFusion's Unparser as a multi-backend compiler ([findings](spikes/unparser/FINDINGS.md)) |

## Commands

`mise tasks` lists everything. The main ones:

| task | does |
|---|---|
| `mise run setup` | start the Postgres container, download Ibis testing data, generate TPC-H sf=0.01 (DuckDB, SQLite, Postgres; MySQL, ClickHouse, Trino, Spark and Impala load it on first use) and TPC-DS sf=0.45 (DuckDB; about 150 MB) |
| `mise run up [service...]` / `down` | start backend containers and wait until healthy (all of them if none is named) / stop them and delete their data |
| `mise run build` | `cargo build --workspace` |
| `mise run test` | unit tests + conformance + TPC-H on every backend that is up (and TPC-DS on DuckDB), under a 12 GB memory cap |
| `mise run unit` | unit tests and doctests only; no containers needed |
| `mise run lint` | `cargo fmt --check` + `cargo clippy -D warnings` |
| `mise run conformance` | run the runner: JSONL to `logs/conformance.jsonl`, matrix to stderr and `logs/conformance.txt` |
| `mise run site` | run conformance, then build the parity site into `site/` (open `site/index.html`) |
| `mise run goldens` | regenerate `conformance/golden/` with Python Ibis |
| `mise run goldens-tpcds` | regenerate `conformance/golden/tpcds/` by running Ibis's own TPC-DS queries on Python Ibis (and the benchmark's SQL for the nine Ibis has not written) |
| `mise run check-ids` | check every case id is a real Ibis pytest id |
| `mise run bench` | TPC-H: Python Ibis vs ibis-rs, report in `logs/bench.md` (about 10 minutes) |
| `mise run bench-polars` | TPC-H sf=1: ibis-polars vs Polars used directly, one JSON line per query in `logs/bench-polars.jsonl` (generates 310 MB of parquet the first time; about 5 GB of memory) |
| `mise run dev` | rerun conformance on every file change, tee to `logs/dev.log` |

The first build compiles DuckDB from source (10+ minutes) and Polars (about 5).
To skip the DuckDB compile, build without `ibis-duckdb`'s `bundled` feature: the
`duckdb` crate then downloads a prebuilt `libduckdb.so` and links that. CI does
this through `IBIS_CARGO_FLAGS` (see `.github/workflows/ci.yml`), which replaces
the `--workspace --all-features` the mise tasks otherwise pass to cargo; a
binary started outside cargo then needs the library's directory
(`target/duckdb-download/<target>/<version>`) in `LD_LIBRARY_PATH`.
Dev builds keep line tables only, not full debug info: with it, `target/` grew
past 180 GB. It is about 9 GB now; `cargo clean` when it creeps up.
On a machine short of memory, `CARGO_BUILD_JOBS=4`. Build with `--workspace`:
`cargo build -p one-crate` picks a different feature set and compiles DuckDB
all over again.

### Conformance runner

```
ibis-conformance [--backend clickhouse,duckdb,impala,mysql,polars,postgres,spark,sqlite,trino] [ID_SUBSTRING]
```

stdout: one JSON object per (case, backend):
`{"id": "test_string[upper]", "backend": "sqlite", "status": "pass|fail|error|xfail|xpass|no_golden|unsupported", "detail": ...}`.
Besides the seven engines there is a `schema` pseudo-backend: it checks each
case's output column names and inferred types against Ibis's, without running
anything. stderr: a matrix of non-passing cases, per-backend totals, how often
Python Ibis itself agrees with its own DuckDB result on SQLite and Postgres, and
any golden that has no Rust port. Exit status is non-zero if any case fails that
isn't marked `notimpl` for that backend, or a marked case unexpectedly passes.
Without `--backend`, a backend that is not running is skipped; one named with
`--backend` must be up.

How a case is checked:

- The golden is Python Ibis 12.0.0 running the expression on DuckDB. Every
  backend must match that one result.
- Rows compare as a multiset unless the case is `ordered`. Floats compare with a
  tolerance (1e-9 absolute + 1e-6 relative).
- `notimpl` mirrors Ibis's `pytest.mark.notimpl`: the case must fail on that
  backend, and passing is reported as `xpass`.
- `unsupported` is for a backend still being built out (listed in `PARTIAL`;
  today only Polars): it said it cannot run the op yet. That does not fail the
  run; a wrong answer or any other error does.
- TPC-H goldens are per backend, from Python Ibis on the same engine and data.
  Polars, MySQL, ClickHouse, Trino, Spark and Impala share DuckDB's: they
  load the same parquet files.
- TPC-DS runs on DuckDB only, at the scale factor Ibis's suite uses (0.45):
  all 99 queries, compared row for row and in order. For 90 of them the
  expected result is what Python Ibis returns for the same query. The other
  nine need `ROLLUP`, which Ibis 12 does not have: they are not written in
  Ibis (its tests of them are expected failures), so here they are written
  from the benchmark's SQL as Ibis ships it, and compared with that SQL's
  result, which is what Ibis's own tests compare every query with. Ibis
  also runs TPC-DS on ClickHouse and Trino; ibis-rs does not yet.
- A backend listed in `EXPERIMENTAL` (none today) is run and reported, but its
  failures do not fail the run and `cargo test` leaves it out. That is how a
  new backend lands before it passes everything.

### Parity site

`mise run site` writes `site/`: an index of Ibis's backend test modules with how
many test ids are ported, and a page per module with one row per Ibis test id,
linked to the Ibis source, our Python case and our Rust case, with the result
and the generated query on each backend. `site/parity.json` has the same data.
Ibis tests that cannot apply to a Rust library (Python UDFs, pandas output,
snapshots of Ibis's SQL text) are listed in `conformance/not_applicable.json`
with the reason, and are not counted as missing. CI publishes the site from
`main` to <https://brojonat.github.io/ibis-rs/>.

### Benchmark

`mise run bench` runs Ibis's 22 TPC-H queries (taken from Ibis's own test
suite) in Python Ibis and in ibis-rs against identical databases, and checks
row counts agree. At sf=0.01, minimum of 3 runs, totals over the 22 queries:

| backend | compile, Python → Rust | execute, Python → Rust |
|---|---|---|
| DuckDB | 114 ms → 8.4 ms | 330 ms → 170 ms |
| Postgres | 108 ms → 10 ms | 24.7 s → 24.4 s |
| SQLite | 117 ms → 8.7 ms | 118.7 s → 33.0 s |

Execute time is mostly the engine's. Postgres is dominated by Q20 (24 s, no
indexes on the tables); the SQLite gap comes from Q21 and Q4, where the two
libraries emit different SQL.

`mise run bench-polars` holds ibis-polars to Polars itself: Ibis's TPC-H
queries at sf=1 on ibis-polars, and for seven of them the same query in Polars
used directly, on the same frames in the same process. "As Ibis wrote it" is
Ibis's query by hand in Polars (its join order, its decimal arithmetic);
"as published" is the query in Polars's own benchmark
(pola-rs/polars-benchmark), which joins the tables in an order chosen by hand.
Polars runs joins in the order they are written, and so does ibis-polars.
Seconds, minimum of 3 runs, 16 cores:

| query | ibis-polars | Polars, as Ibis wrote it | Polars, as published |
|---|---|---|---|
| h01 | 0.607 | 0.557 | 0.380 (floats) |
| h06 | 0.120 | | 0.120 |
| h07 | 0.190 | 0.175 | 0.035 |
| h09 | 0.468 | 0.468 | 0.111 |
| h13 | 0.126 | | 0.122 |
| h18 | 0.094 | | 0.101 |
| h21 | 0.319 | 0.295 | 0.075 |

All 22 take 2.6 s on ibis-polars (DuckDB: 0.55 s).

## Adding things

- **A test case:** add the Ibis expression to `conformance/cases/test_<module>.py`
  under its real pytest id, port it to
  `crates/ibis-conformance/src/cases/<module>.rs` under the same id, then
  `mise run goldens` and `mise run conformance <id>`. `mise run check-ids`
  confirms the id exists in Ibis.
- **An op:** add the IR variant in `ibis-core` with its type inference and API
  method, the default SQL in `ibis-sql`, and dialect overrides where engines
  differ. Port the Ibis tests that cover it.
- **A SQL backend:** a crate with a `Dialect` impl plus a `Backend` impl that
  executes SQL and returns Arrow; implementing `ibis_sql::SqlClient` (run a
  statement, load rows) and putting `ibis_sql::sql_client_methods!()` in the
  `impl Backend` gives it the table, view, upsert and `sql` methods (`ibis-clickhouse` and `ibis-trino` are the
  smallest examples; `ibis-mysql` shows an engine far from the defaults, and
  `ibis-spark` one reached over HiveServer2: an engine that speaks it needs
  only a dialect on top of `ibis-hiveserver2`).
  Add a service to `compose.yaml` and `IBIS_TESTING_<BACKEND>_URL` to
  `mise.toml`; add the backend to `ALL_BACKENDS`, `EXPERIMENTAL`, `SERVERS`,
  `connect()` and `tpch_backend()` in `crates/ibis-conformance/src/lib.rs`, a
  feature and URL scheme to `crates/ibis-rs`, and a column to `BACKENDS` in
  `conformance/site.py`. Run `mise run up <backend>` and
  `mise run conformance --backend <backend>`, fix what fails, and take it out
  of `EXPERIMENTAL` when it passes. Optional: the fixture loaders in
  `conformance/gen_goldens.py` (the Python Ibis cross-check) and
  `bench/tpch_data.py`.

## License

The library crates are licensed under either of [MIT](LICENSE-MIT) or
[Apache-2.0](LICENSE-APACHE), at your option. The conformance suite
(`conformance/`, `crates/ibis-conformance/`) is Apache-2.0 only: its cases are
adapted from Ibis's Apache-2.0 test suite. Details in [NOTICE](NOTICE).

ibis-rs is an independent project, not affiliated with the Ibis project.
