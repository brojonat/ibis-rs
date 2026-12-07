//! The plugin boundary: what every backend implements.

use std::sync::atomic::{AtomicUsize, Ordering};

use arrow_array::RecordBatch;

use crate::datatypes::Schema;
use crate::error::{Error, Result};
use crate::table::Table;

/// How a table is created (Ibis `create_table(..., overwrite=, temp=)`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CreateOptions {
    /// Replace a table of the same name. Without it, a table that is
    /// already there is an error.
    pub overwrite: bool,
    /// A temporary table: one that goes when the connection does.
    pub temp: bool,
}

impl CreateOptions {
    /// A lasting table that replaces one of the same name.
    pub const REPLACE: CreateOptions = CreateOptions { overwrite: true, temp: false };
}

/// A name for a table or view the library creates and drops again.
pub fn scratch_name(purpose: &str) -> String {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    format!("ibis_{purpose}_{}_{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed))
}

/// The result of a query, kept as a table for as long as this value or a
/// clone of it lives (Ibis `table.cache()`). It reads as the [`Table`] it
/// holds: `cached.filter(..)`, `con.execute(&cached)`.
///
/// The table is a temporary one where the engine has them and a plain one
/// elsewhere. It is dropped when the last clone goes, or by [`Cached::release`].
#[derive(Clone)]
pub struct Cached<'a> {
    kept: std::sync::Arc<Kept<'a>>,
}

struct Kept<'a> {
    backend: &'a dyn Backend,
    name: String,
    table: Table,
    released: std::sync::atomic::AtomicBool,
}

impl<'a> Cached<'a> {
    /// Run `query` on `backend` and keep its rows.
    pub fn new(backend: &'a dyn Backend, query: &Table) -> Result<Cached<'a>> {
        let name = scratch_name("cache");
        let temporary = CreateOptions { overwrite: false, temp: true };
        match backend.create_table_from(&name, query, temporary) {
            // no temporary tables: a plain one, dropped all the same
            Err(Error::Unsupported { .. }) => backend.create_table_from(&name, query, CreateOptions::default())?,
            other => other?,
        }
        let kept = Kept { backend, table: backend.table(&name)?, name, released: false.into() };
        Ok(Cached { kept: std::sync::Arc::new(kept) })
    }

    /// The name of the table the rows are kept in.
    pub fn name(&self) -> &str {
        &self.kept.name
    }

    /// Drop the table now, for every clone. Releasing twice does no harm.
    pub fn release(&self) -> Result<()> {
        self.kept.release()
    }
}

impl Kept<'_> {
    fn release(&self) -> Result<()> {
        match self.released.swap(true, Ordering::SeqCst) {
            true => Ok(()),
            false => self.backend.drop_table(&self.name, true),
        }
    }
}

impl Drop for Kept<'_> {
    fn drop(&mut self) {
        // nowhere to report a failure to: the table is temporary, or stays
        let _ = self.release();
    }
}

impl std::ops::Deref for Cached<'_> {
    type Target = Table;

    fn deref(&self) -> &Table {
        &self.kept.table
    }
}

fn no<T>(backend: &str, op: &str) -> Result<T> {
    Err(Error::Unsupported { backend: backend.to_string(), op: op.to_string() })
}

/// A backend compiles the IR to something its engine runs, runs it, and
/// returns Arrow data shaped like the Ibis output schema (`table.schema()`).
pub trait Backend: Send + Sync {
    /// Short identifier: "duckdb", "sqlite", ...
    fn name(&self) -> &str;

    /// The version of the engine, as it reports it (Ibis `con.version`).
    fn version(&self) -> Result<String> {
        Err(Error::Unsupported { backend: self.name().to_string(), op: "version".into() })
    }

    /// The query this backend would run, for inspection (Ibis `to_sql`).
    fn compile(&self, table: &Table) -> Result<String>;

    /// Run the query. The returned batches use `table.schema()` as their schema.
    fn execute(&self, table: &Table) -> Result<Vec<RecordBatch>>;

    /// Run the query, and return its result in batches of at most
    /// `max_rows` rows each (Ibis `to_pyarrow_batches(chunk_size=)`). The
    /// whole result is fetched before it is cut: this bounds the size of a
    /// batch, for whatever takes them one at a time, and not the memory
    /// the result takes.
    fn execute_chunked(&self, table: &Table, max_rows: usize) -> Result<Vec<RecordBatch>> {
        if max_rows == 0 {
            return Err(Error::Invalid("execute_chunked: a batch of no rows".into()));
        }
        let mut chunks = vec![];
        for batch in self.execute(table)? {
            let rows = batch.num_rows();
            match rows {
                0 => chunks.push(batch),
                _ => chunks.extend((0..rows).step_by(max_rows).map(|at| batch.slice(at, max_rows.min(rows - at)))),
            }
        }
        Ok(chunks)
    }

    /// Bind a catalog table, reading its schema from the backend.
    fn table(&self, name: &str) -> Result<Table>;

    /// Create a table with this schema and fill it with `data` (which may
    /// be empty). A column whose field is not nullable is created `NOT
    /// NULL`. The data's columns are matched to the schema's by name, or by
    /// position when the names differ, and cast to their types.
    fn create_table_with(
        &self,
        name: &str,
        schema: &Schema,
        data: &[RecordBatch],
        options: CreateOptions,
    ) -> Result<()>;

    fn list_tables(&self) -> Result<Vec<String>>;

    /// The database a table's name is looked up in (Ibis
    /// `con.current_database`). In the engines that keep their databases in
    /// catalogs, a database is what their SQL calls a schema.
    fn current_database(&self) -> Result<String> {
        no(self.name(), "databases")
    }

    /// The databases there are (Ibis `con.list_databases`): those of the
    /// current catalog, or of the one this is a [`Backend::catalog`] of.
    fn list_databases(&self) -> Result<Vec<String>> {
        no(self.name(), "databases")
    }

    /// Create a database (Ibis `con.create_database`). With `force`, one
    /// that is already there is not an error.
    fn create_database(&self, name: &str, force: bool) -> Result<()> {
        let _ = (name, force);
        no(self.name(), "create_database")
    }

    /// Drop a database (Ibis `con.drop_database`). With `force`, one that
    /// is not there is not an error.
    fn drop_database(&self, name: &str, force: bool) -> Result<()> {
        let _ = (name, force);
        no(self.name(), "drop_database")
    }

    /// This connection with the tables of the database `name` in place of
    /// those of the current one (Ibis's `database=` argument): `table`,
    /// `create_table`, `insert`, `drop_table`, `list_tables` and the rest
    /// work on that database's tables.
    ///
    /// A table bound there says where it is, so a query may read tables of
    /// several databases, and may be run on either connection.
    fn database(&self, name: &str) -> Result<Box<dyn Backend>> {
        let _ = name;
        no(self.name(), "databases")
    }

    /// The catalog the current database is in (Ibis `con.current_catalog`).
    fn current_catalog(&self) -> Result<String> {
        no(self.name(), "catalogs")
    }

    /// The catalogs there are (Ibis `con.list_catalogs`).
    fn list_catalogs(&self) -> Result<Vec<String>> {
        no(self.name(), "catalogs")
    }

    /// Create a catalog (Ibis `con.create_catalog`). With `force`, one that
    /// is already there is not an error.
    fn create_catalog(&self, name: &str, force: bool) -> Result<()> {
        let _ = (name, force);
        no(self.name(), "create_catalog")
    }

    /// Drop a catalog (Ibis `con.drop_catalog`). With `force`, one that is
    /// not there is not an error.
    fn drop_catalog(&self, name: &str, force: bool) -> Result<()> {
        let _ = (name, force);
        no(self.name(), "drop_catalog")
    }

    /// This connection with the databases of the catalog `name` in place of
    /// those of the current one (Ibis's `catalog=` argument):
    /// `list_databases`, `create_database`, `drop_database` and `database`
    /// work on that catalog's databases.
    fn catalog(&self, name: &str) -> Result<Box<dyn Backend>> {
        let _ = name;
        no(self.name(), "catalogs")
    }

    /// Create (or replace) a table from Arrow data, with the data's schema.
    fn create_table(&self, name: &str, data: &[RecordBatch]) -> Result<()> {
        let Some(first) = data.first() else {
            return Err(Error::Invalid("create_table needs at least one batch (for the schema)".into()));
        };
        self.create_table_with(name, &Schema::from_arrow(&first.schema())?, data, CreateOptions::REPLACE)
    }

    /// Create an empty table with this schema, replacing one of the same
    /// name (Ibis `con.create_table(name, schema=...)`).
    fn create_empty_table(&self, name: &str, schema: &Schema) -> Result<()> {
        self.create_table_with(name, schema, &[], CreateOptions::REPLACE)
    }

    /// Create a table from the result of a query on this backend. The query
    /// is run before anything is dropped, so it may read the table it
    /// replaces.
    fn create_table_from(&self, name: &str, source: &Table, options: CreateOptions) -> Result<()> {
        let mut schema = source.schema().clone();
        // what a query returns can always be NULL
        schema.fields.iter_mut().for_each(|f| f.nullable = true);
        self.create_table_with(name, &schema, &self.execute(source)?, options)
    }

    /// Drop a table. With `force`, a table that is not there is not an error.
    fn drop_table(&self, name: &str, force: bool) -> Result<()> {
        let _ = (name, force);
        self.unsupported("drop_table")
    }

    /// Run one statement in the engine's own SQL for its effect, as written
    /// (Ibis `con.raw_sql`): what the methods here have no word for, such as
    /// an index or a column default. For the rows of a query, see
    /// [`Backend::sql`].
    fn execute_statement(&self, sql: &str) -> Result<()> {
        let _ = sql;
        self.unsupported("execute_statement")
    }

    /// Append rows to a table, or with `overwrite` replace its rows (Ibis
    /// `con.insert`). The data's columns are matched to the table's by
    /// name, or by position when the names differ, and cast to their types.
    /// Data with only some of the table's columns, by name, fills those:
    /// the others get their default, which is NULL unless the table was
    /// created with another.
    fn insert(&self, name: &str, data: &[RecordBatch], overwrite: bool) -> Result<()> {
        let _ = (name, data, overwrite);
        self.unsupported("insert")
    }

    /// `insert` with the result of a query on this backend as the data.
    fn insert_from(&self, name: &str, source: &Table, overwrite: bool) -> Result<()> {
        self.insert(name, &self.execute(source)?, overwrite)
    }

    /// Update the rows of a table whose `on` column matches a row of
    /// `data`, and insert the rows of `data` that match none (Ibis
    /// `con.upsert`). The data may have only some of the table's columns:
    /// the others keep their values, and are NULL in inserted rows.
    fn upsert(&self, name: &str, data: &[RecordBatch], on: &str) -> Result<()> {
        // the data goes through a table of its own, so the engine can merge it
        let staging = scratch_name("upsert");
        self.create_table(&staging, data)?;
        let merged = self.table(&staging).and_then(|source| self.upsert_from(name, &source, on));
        self.drop_table(&staging, true)?;
        merged
    }

    /// `upsert` with the result of a query on this backend as the data.
    fn upsert_from(&self, name: &str, source: &Table, on: &str) -> Result<()> {
        let _ = (name, source, on);
        self.unsupported("upsert")
    }

    fn rename_table(&self, old: &str, new: &str) -> Result<()> {
        let _ = (old, new);
        self.unsupported("rename_table")
    }

    /// Define a view over a query. With `overwrite`, a view of the same
    /// name is replaced; without, it is an error.
    fn create_view(&self, name: &str, source: &Table, overwrite: bool) -> Result<()> {
        let _ = (name, source, overwrite);
        self.unsupported("create_view")
    }

    /// Drop a view. With `force`, a view that is not there is not an error.
    fn drop_view(&self, name: &str, force: bool) -> Result<()> {
        let _ = (name, force);
        self.unsupported("drop_view")
    }

    /// A query in the backend's own SQL as a table expression (Ibis
    /// `con.sql`): its columns are read from the backend, and further
    /// operations compile around it.
    fn sql(&self, query: &str) -> Result<Table> {
        let _ = query;
        Err(Error::Unsupported { backend: self.name().to_string(), op: "sql".into() })
    }

    /// `sql` for a query that also reads the tables `table` names with
    /// [`Table::alias`], each as a table of that name (Ibis
    /// `table.sql(query)`).
    fn sql_over(&self, table: &Table, query: &str) -> Result<Table> {
        let _ = (table, query);
        Err(Error::Unsupported { backend: self.name().to_string(), op: "sql over a table expression".into() })
    }

    /// Parquet files as a table (Ibis `read_parquet`). A path may be a
    /// pattern (`data/*.parquet`).
    ///
    /// An engine that reads files does so itself, when the table is
    /// queried. For the others the files are read here, with ibis-core's
    /// `parquet` feature: with a `table_name` their rows are loaded into a
    /// table of that name, which replaces one already there, and without
    /// one they are a table in memory ([`Table::in_memory`]), loaded for
    /// each query that reads it.
    fn read_parquet(&self, paths: &[&str], table_name: Option<&str>) -> Result<Table> {
        #[cfg(feature = "parquet")]
        return self.loaded(crate::read::load_parquet(paths)?, table_name);
        #[cfg(not(feature = "parquet"))]
        self.no_reader("parquet", (paths, table_name))
    }

    /// CSV files with a header line as a table (Ibis `read_csv`), on the
    /// terms of [`Backend::read_parquet`], with ibis-core's `csv` feature.
    /// The types of the columns are inferred.
    fn read_csv(&self, paths: &[&str], table_name: Option<&str>) -> Result<Table> {
        #[cfg(feature = "csv")]
        return self.loaded(crate::read::load_csv(paths)?, table_name);
        #[cfg(not(feature = "csv"))]
        self.no_reader("csv", (paths, table_name))
    }

    /// Files of one JSON object per line as a table (Ibis `read_json`), on
    /// the terms of [`Backend::read_parquet`], with ibis-core's `json`
    /// feature. The columns and their types are inferred.
    fn read_json(&self, paths: &[&str], table_name: Option<&str>) -> Result<Table> {
        #[cfg(feature = "json")]
        return self.loaded(crate::read::load_json(paths)?, table_name);
        #[cfg(not(feature = "json"))]
        self.no_reader("json", (paths, table_name))
    }

    /// The current version of a Delta Lake table as a table (Ibis
    /// `read_delta`), on the terms of [`Backend::read_parquet`], with
    /// ibis-core's `delta` feature. See [`crate::read::delta`] for the
    /// tables it refuses.
    fn read_delta(&self, path: &str, table_name: Option<&str>) -> Result<Table> {
        #[cfg(feature = "delta")]
        return self.loaded(crate::read::load_delta(path)?, table_name);
        #[cfg(not(feature = "delta"))]
        self.no_reader("delta", (&[path], table_name))
    }

    /// What a reader read, as a table of this backend.
    #[doc(hidden)]
    fn loaded(&self, (schema, data): (Schema, Vec<RecordBatch>), table_name: Option<&str>) -> Result<Table> {
        let Some(name) = table_name else {
            return Table::in_memory(schema, data);
        };
        self.create_table_with(name, &schema, &data, CreateOptions::REPLACE)?;
        self.table(name)
    }

    #[doc(hidden)]
    fn no_reader(&self, format: &str, _unused: (&[&str], Option<&str>)) -> Result<Table> {
        let op = format!("read_{format} (ibis-core is built without its `{format}` feature)");
        Err(Error::Unsupported { backend: self.name().to_string(), op })
    }

    /// Run the query and write its result as one Parquet file (Ibis
    /// `to_parquet`). For other writer properties, pass the result of
    /// `execute` to [`crate::write::parquet`].
    #[cfg(feature = "parquet")]
    fn to_parquet(&self, table: &Table, path: &std::path::Path) -> Result<()> {
        crate::write::parquet(path, table.schema(), &self.execute(table)?, Default::default())
    }

    /// Run the query and write its result as Parquet files in a directory
    /// for each value of the `by` columns, named for it: `year=1999/...`
    /// (Ibis `to_parquet(partition_by=)`). Where the engine writes such
    /// directories itself, which of these backends is DuckDB, as in Ibis.
    fn to_parquet_partitioned(&self, table: &Table, dir: &std::path::Path, by: &[&str]) -> Result<()> {
        let _ = (table, dir, by);
        self.unsupported("to_parquet_partitioned")
    }

    /// Run the query and write its result as a directory of Parquet files
    /// of at most `max_rows_per_file` rows each (Ibis `to_parquet_dir`).
    #[cfg(feature = "parquet")]
    fn to_parquet_dir(&self, table: &Table, dir: &std::path::Path, max_rows_per_file: usize) -> Result<()> {
        let batches = self.execute(table)?;
        crate::write::parquet_dir(dir, table.schema(), &batches, max_rows_per_file, Default::default())
    }

    /// Run the query and write its result as a CSV file with a header line
    /// (Ibis `to_csv`). For another delimiter, pass the result of `execute`
    /// to [`crate::write::csv`].
    #[cfg(feature = "csv")]
    fn to_csv(&self, table: &Table, path: &std::path::Path) -> Result<()> {
        crate::write::csv(path, table.schema(), &self.execute(table)?, Default::default())
    }

    /// Run the query and write its result as a JSON array of one object
    /// per row (Ibis `to_json`).
    #[cfg(feature = "json")]
    fn to_json(&self, table: &Table, path: &std::path::Path) -> Result<()> {
        crate::write::json(path, &self.execute(table)?)
    }

    /// Run the query and write its result as a new Delta Lake table (Ibis
    /// `to_delta`).
    #[cfg(feature = "delta")]
    fn to_delta(&self, table: &Table, path: &std::path::Path) -> Result<()> {
        crate::write::delta(path, table.schema(), &self.execute(table)?)
    }

    #[doc(hidden)]
    fn unsupported(&self, op: &str) -> Result<()> {
        Err(Error::Unsupported { backend: self.name().to_string(), op: op.to_string() })
    }
}
