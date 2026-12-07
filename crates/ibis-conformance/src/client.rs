// SPDX-License-Identifier: Apache-2.0
// Adapted from Ibis (https://github.com/ibis-project/ibis), Copyright 2015 Ibis developers.
// Modified for ibis-rs; see NOTICE at the repository root.

//! Ibis's tests of the connection itself: creating, filling, renaming and
//! dropping tables and views (ibis/backends/tests/test_client.py, and the
//! tests of that kind in test_struct.py and test_map.py).
//!
//! Unlike the expression cases these have no golden result: each is a
//! procedure run against the backend, which passes if every check in it
//! holds. Ids are `client::<ibis module>::<pytest id>`.

use std::sync::atomic::{AtomicUsize, Ordering};

use ibis_core::convert::{batch_to_rows, rows_to_batch};
use ibis_core::prelude::*;
use ibis_core::{CreateOptions, Error, Result, Value};
use serde_json::json;

use crate::cases::NO_NESTED;
use crate::{Outcome, PARTIAL, Status, Target};

type Run = Box<dyn Fn(&dyn Backend, &Target) -> Result<()> + Send + Sync>;

pub struct ClientCase {
    /// The Ibis test module the test is in.
    pub module: &'static str,
    /// The pytest id within the module.
    pub id: String,
    run: Run,
    pub notimpl: Vec<&'static str>,
}

impl ClientCase {
    pub fn full_id(&self) -> String {
        format!("client::{}::{}", self.module, self.id)
    }

    pub(crate) fn notimpl(mut self, backends: &[&'static str]) -> Self {
        self.notimpl.extend(backends);
        self
    }
}

pub(crate) fn case(id: &str, run: impl Fn(&dyn Backend, &Target) -> Result<()> + Send + Sync + 'static) -> ClientCase {
    ClientCase { module: "test_client", id: id.into(), run: Box::new(run), notimpl: vec![] }
}

/// A check that did not hold: reported as a wrong answer, not as an error.
fn failed(what: impl Into<String>) -> Error {
    Error::Other(format!("check failed: {}", what.into()))
}

pub(crate) fn check(holds: bool, what: impl FnOnce() -> String) -> Result<()> {
    if holds { Ok(()) } else { Err(failed(what())) }
}

/// A table name no other test uses, and the table dropped when this goes.
struct Temp<'a> {
    backend: &'a dyn Backend,
    name: String,
    view: bool,
}

static NEXT: AtomicUsize = AtomicUsize::new(0);

impl<'a> Temp<'a> {
    fn table(backend: &'a dyn Backend) -> Temp<'a> {
        let name = format!("ibis_client_{}", NEXT.fetch_add(1, Ordering::Relaxed));
        Temp { backend, name, view: false }
    }

    fn view(backend: &'a dyn Backend) -> Temp<'a> {
        let mut temp = Temp::table(backend);
        temp.view = true;
        temp
    }
}

impl Drop for Temp<'_> {
    fn drop(&mut self) {
        // best effort: the test's own result is what matters
        let _ = match self.view {
            true => self.backend.drop_view(&self.name, true),
            false => self.backend.drop_table(&self.name, true),
        };
    }
}

/// A database no other test uses, dropped when this goes with the tables a
/// test that failed left in it.
struct TempDb<'a> {
    backend: &'a dyn Backend,
    name: String,
}

impl<'a> TempDb<'a> {
    fn create(backend: &'a dyn Backend) -> Result<TempDb<'a>> {
        let name = format!("ibis_db_{}_{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed));
        backend.create_database(&name, false)?;
        Ok(TempDb { backend, name })
    }

    /// The connection with this database's tables.
    fn tables(&self) -> Result<Box<dyn Backend>> {
        self.backend.database(&self.name)
    }
}

impl Drop for TempDb<'_> {
    fn drop(&mut self) {
        // best effort: the test's own result is what matters
        if let Ok(there) = self.tables() {
            for table in there.list_tables().unwrap_or_default() {
                let _ = there.drop_table(&table, true);
            }
        }
        let _ = self.backend.drop_database(&self.name, true);
    }
}

/// One column of integers as the data of a table.
fn integers(name: &str, values: &[i64]) -> Result<[arrow_array::RecordBatch; 1]> {
    let rows: Vec<Vec<Value>> = values.iter().map(|v| vec![Value::Int(*v)]).collect();
    Ok([rows_to_batch(&Schema::of(&[(name, DataType::Int64)]), &rows)?])
}

/// The row Ibis's memtable tests are made of: `(1, 2.0, "3")`.
fn mixed() -> Vec<Vec<Value>> {
    vec![vec![1.into(), 2.0.into(), "3".into()]]
}

/// `[(1, 2), (3, 4), (5, 6)]`.
fn pairs() -> Vec<Vec<Value>> {
    [(1, 2), (3, 4), (5, 6)].iter().map(|(x, y)| vec![Value::Int(*x), Value::Int(*y)]).collect()
}

fn narrow() -> Schema {
    Schema::of(&[("a", DataType::Int8), ("b", DataType::Float32), ("c", strings())])
}

/// The memtable `t` has the columns `schema` says, and run on `b`, sorted
/// by its first column, the rows `want`.
fn check_memtable(b: &dyn Backend, t: &Table, schema: &str, want: &[Vec<Value>]) -> Result<()> {
    check(t.schema().to_string() == schema, || format!("want {schema}, got {}", t.schema()))?;
    let first = t.schema().fields[0].name.clone();
    let got = rows(b, &t.order_by([first.as_str()])?)?;
    check(got == want, || format!("want {want:?}, got {got:?}"))
}

fn strings() -> DataType {
    DataType::String
}

fn employee_schema() -> Schema {
    Schema::of(&[
        ("first_name", strings()),
        ("last_name", strings()),
        ("department_name", strings()),
        ("salary", DataType::Float64),
    ])
}

type Employee = (&'static str, &'static str, &'static str, f64);

const EMPLOYEES_1: [Employee; 3] = [("A", "D", "AA", 100.0), ("B", "E", "BB", 200.0), ("C", "F", "CC", 300.0)];
const EMPLOYEES_2: [Employee; 3] = [("X", "A", "XX", 400.0), ("Y", "B", "YY", 500.0), ("Z", "C", "ZZ", 600.0)];
const EMPLOYEES_3: [Employee; 3] = [("B", "A", "XX", 400.0), ("Y", "B", "YY", 500.0), ("Z", "C", "ZZ", 600.0)];
/// `EMPLOYEES_1` after `EMPLOYEES_3` is upserted on the first name.
const EMPLOYEES_1_AND_3: [Employee; 5] = [
    ("A", "D", "AA", 100.0),
    ("B", "A", "XX", 400.0),
    ("C", "F", "CC", 300.0),
    ("Y", "B", "YY", 500.0),
    ("Z", "C", "ZZ", 600.0),
];

/// Engines with no temporary tables (Ibis marks Impala, PySpark and Trino),
/// and ClickHouse: its temporary tables last a session, and each statement
/// this client sends over HTTP is a session of its own.
const NO_TEMP_TABLES: [&str; 4] = ["clickhouse", "impala", "spark", "trino"];

/// Engines with no `MERGE INTO` (Ibis `NO_MERGE_SUPPORT`).
const NO_MERGE: [&str; 7] = ["clickhouse", "impala", "mysql", "polars", "spark", "sqlite", "trino"];

fn employees(rows: &[Employee]) -> Vec<Vec<Value>> {
    rows.iter().map(|(a, b, c, d)| vec![(*a).into(), (*b).into(), (*c).into(), (*d).into()]).collect()
}

fn create(b: &dyn Backend, name: &str, schema: &Schema, rows: &[Vec<Value>]) -> Result<()> {
    b.create_table(name, &[rows_to_batch(schema, rows)?])
}

/// The rows of the result of a query.
pub(crate) fn rows(b: &dyn Backend, t: &Table) -> Result<Vec<Vec<Value>>> {
    let mut rows = vec![];
    for batch in b.execute(t)? {
        rows.extend(batch_to_rows(&batch)?);
    }
    Ok(rows)
}

/// The rows of a table, sorted by its first column.
fn rows_of(b: &dyn Backend, name: &str) -> Result<Vec<Vec<Value>>> {
    let t = b.table(name)?;
    let first = t.schema().fields[0].name.clone();
    let mut rows = vec![];
    for batch in b.execute(&t.order_by([first.as_str()])?)? {
        rows.extend(batch_to_rows(&batch)?);
    }
    Ok(rows)
}

fn check_rows(b: &dyn Backend, name: &str, want: &[Vec<Value>]) -> Result<()> {
    let got = rows_of(b, name)?;
    check(got == want, || format!("table {name}: want {want:?}, got {got:?}"))
}

/// Column names and types as text, for comparing and for messages.
fn described(schema: &Schema) -> Vec<(String, String)> {
    schema.fields.iter().map(|f| (f.name.clone(), f.dtype.to_string())).collect()
}

pub fn all() -> Vec<ClientCase> {
    let mut v = vec![];

    // Ibis passes the same rows as a DataFrame or a PyArrow table, with the
    // schema given in four ways; here the data is always Arrow with a schema.
    for sch in ["no_schema", "dict_schema", "tuples", "schema"] {
        for func in ["dataframe", "pyarrow_table"] {
            v.push(case(&format!("test_create_table[{sch}-{func}]"), |b, _| {
                let t = Temp::table(b);
                let schema = Schema::of(&[("first_name", strings()), ("salary", DataType::Float64)]);
                let rows: Vec<Vec<Value>> = [("A", 100.0), ("B", 200.0), ("C", 300.0)]
                    .iter()
                    .map(|(n, s)| vec![(*n).into(), (*s).into()])
                    .collect();
                create(b, &t.name, &schema, &rows)?;
                check_rows(b, &t.name, &rows)
            }));
        }
    }
    for how in ["dataframe", "pyarrow table"] {
        v.push(case(&format!("test_load_data[{how}]"), |b, _| {
            let t = Temp::table(b);
            let rows = employees(&EMPLOYEES_1);
            // twice: the second replaces the first
            create(b, &t.name, &employee_schema(), &rows)?;
            create(b, &t.name, &employee_schema(), &rows)?;
            check_rows(b, &t.name, &rows)
        }));
    }
    v.push(case("test_query_schema[column]", |_, target| {
        let got = described(target.fx.alltypes.select(["string_col"])?.schema());
        check(got == [("string_col".to_string(), "string".to_string())], || format!("{got:?}"))
    }));
    v.push(case("test_query_schema[table]", |_, target| {
        let got = described(target.fx.alltypes.select(["string_col", "bigint_col"])?.schema());
        let want = [("string_col".to_string(), "string".to_string()), ("bigint_col".to_string(), "int64".to_string())];
        check(got == want, || format!("{got:?}"))
    }));

    let abc = || Schema::of(&[("a", strings()), ("b", DataType::Boolean), ("c", DataType::Int32)]);
    v.push(case("test_create_table_from_schema", move |b, _| {
        let t = Temp::table(b);
        b.create_empty_table(&t.name, &abc())?;
        let got = described(b.table(&t.name)?.schema());
        check(got == described(&abc()), || format!("want {:?}, got {got:?}", described(&abc())))?;
        check_rows(b, &t.name, &[])
    }));
    v.push(case("test_rename_table", move |b, _| {
        let (old, new) = (Temp::table(b), Temp::table(b));
        b.create_empty_table(&old.name, &abc())?;
        b.rename_table(&old.name, &new.name)?;
        let got = described(b.table(&new.name)?.schema());
        check(got == described(&abc()), || format!("want {:?}, got {got:?}", described(&abc())))?;
        let tables = b.list_tables()?;
        check(!tables.contains(&old.name), || format!("{} is still listed", old.name))
    }));
    v.push(case("test_create_drop_view", |b, target| {
        let view = Temp::view(b);
        b.create_view(&view.name, &target.fx.alltypes.limit(1, 0), false)?;
        check(b.list_tables()?.contains(&view.name), || format!("{} is not listed", view.name))?;
        let names = |t: &Table| -> Vec<String> {
            let mut names: Vec<String> = t.schema().names().map(|n| n.to_lowercase()).collect();
            names.sort();
            names
        };
        let (want, got) = (names(&target.fx.alltypes), names(&b.table(&view.name)?));
        check(got == want, || format!("the view's columns are {got:?}, the table's {want:?}"))?;
        b.drop_view(&view.name, false)?;
        check(!b.list_tables()?.contains(&view.name), || format!("{} is still listed", view.name))
    }));

    v.push(case("test_insert_no_overwrite_from_dataframe", |b, _| {
        let t = Temp::table(b);
        b.create_empty_table(&t.name, &employee_schema())?;
        b.insert(&t.name, &[rows_to_batch(&employee_schema(), &employees(&EMPLOYEES_2))?], false)?;
        check_rows(b, &t.name, &employees(&EMPLOYEES_2))
    }));
    v.push(case("test_insert_overwrite_from_dataframe", |b, _| {
        let t = Temp::table(b);
        create(b, &t.name, &employee_schema(), &employees(&EMPLOYEES_1))?;
        b.insert(&t.name, &[rows_to_batch(&employee_schema(), &employees(&EMPLOYEES_2))?], true)?;
        check_rows(b, &t.name, &employees(&EMPLOYEES_2))
    }));
    v.push(case("test_insert_no_overwrite_from_expr", |b, _| {
        let (t, from) = (Temp::table(b), Temp::table(b));
        b.create_empty_table(&t.name, &employee_schema())?;
        create(b, &from.name, &employee_schema(), &employees(&EMPLOYEES_2))?;
        b.insert_from(&t.name, &b.table(&from.name)?, false)?;
        check_rows(b, &t.name, &employees(&EMPLOYEES_2))
    }));
    v.push(case("test_insert_overwrite_from_expr", |b, _| {
        let (t, from) = (Temp::table(b), Temp::table(b));
        create(b, &t.name, &employee_schema(), &employees(&EMPLOYEES_1))?;
        create(b, &from.name, &employee_schema(), &employees(&EMPLOYEES_2))?;
        b.insert_from(&t.name, &b.table(&from.name)?, true)?;
        check_rows(b, &t.name, &employees(&EMPLOYEES_2))
    }));
    v.push(case("test_insert_overwrite_from_list", |b, _| {
        let t = Temp::table(b);
        create(b, &t.name, &employee_schema(), &employees(&EMPLOYEES_1))?;
        // a salary given as an integer, as in Ibis's list of dicts
        let rows = vec![
            vec!["Adam".into(), "Smith".into(), "Accounting".into(), 50000.0.into()],
            vec!["Mohammed".into(), "Ali".into(), "Boxing".into(), Value::Int(150000)],
            vec!["María".into(), "Gonzalez".into(), "Engineering".into(), 100000.0.into()],
        ];
        b.insert(&t.name, &[rows_to_batch(&employee_schema(), &rows)?], true)?;
        let got = rows_of(b, &t.name)?;
        check(got.len() == 3, || format!("want 3 rows, got {got:?}"))
    }));
    v.push(case("test_unsigned_integer_type", |b, _| {
        let t = Temp::table(b);
        let schema = Schema::of(&[
            ("a", DataType::UInt8),
            ("b", DataType::UInt16),
            ("c", DataType::UInt32),
            ("d", DataType::UInt64),
        ]);
        b.create_empty_table(&t.name, &schema)?;
        check(b.list_tables()?.contains(&t.name), || format!("{} is not listed", t.name))
    }));
    v.push(case("test_table_not_found", |b, _| {
        let missing = Temp::table(b);
        check(b.table(&missing.name).is_err(), || format!("the table {} is not there, yet was found", missing.name))
    }));

    for (id, temp, overwrite) in
        [("temp overwrite", true, true), ("no temp, overwrite", false, true), ("temp, no overwrite", true, false)]
    {
        let c = case(&format!("test_create_table_overwrite_temp[{id}]"), move |b, _| {
            let t = Temp::table(b);
            let rows = employees(&EMPLOYEES_1);
            let data = [rows_to_batch(&employee_schema(), &rows)?];
            let options = CreateOptions { overwrite, temp };
            b.create_table_with(&t.name, &employee_schema(), &data, options)?;
            if overwrite {
                b.create_table_with(&t.name, &employee_schema(), &data, options)?;
            }
            check_rows(b, &t.name, &rows)
        });
        v.push(if temp { c.notimpl(&NO_TEMP_TABLES) } else { c });
    }
    v.push(
        case("test_create_temporary_table_from_schema", move |b, target| {
            let t = Temp::table(b);
            b.create_table_with(&t.name, &abc(), &[], CreateOptions { overwrite: false, temp: true })?;
            let got = described(b.table(&t.name)?.schema());
            check(got == described(&abc()), || format!("want {:?}, got {got:?}", described(&abc())))?;
            // Ibis reconnects and looks again; a second connection sees what a new one would
            let tables = target.reconnect()?.list_tables()?;
            check(!tables.contains(&t.name), || format!("{} is listed for another connection", t.name))
        })
        .notimpl(&NO_TEMP_TABLES),
    );
    // Polars has no NOT NULL (Ibis: notimpl); Impala and Spark have no such columns (Ibis: never)
    v.push(
        case("test_nullable_input_output", |b, _| {
            let t = Temp::table(b);
            let mut schema =
                Schema::of(&[("foo", DataType::Int64), ("bar", DataType::Int64), ("baz", DataType::Boolean)]);
            schema.fields[1].nullable = false;
            b.create_empty_table(&t.name, &schema)?;
            let got: Vec<bool> = b.table(&t.name)?.schema().fields.iter().map(|f| f.nullable).collect();
            check(got == [true, false, true], || format!("nullable: want [true, false, true], got {got:?}"))
        })
        .notimpl(&["polars", "impala", "spark"]),
    );
    v.push(case("test_sql", |b, _| {
        let t = b.sql("SELECT * FROM functional_alltypes LIMIT 10")?;
        let rows: usize = b.execute(&t)?.iter().map(|batch| batch.num_rows()).sum();
        check(rows == 10, || format!("want 10 rows, got {rows}"))
    }));

    v.push(
        case("test_upsert_from_dataframe", |b, _| {
            let t = Temp::table(b);
            create(b, &t.name, &employee_schema(), &employees(&EMPLOYEES_1))?;
            b.upsert(&t.name, &[rows_to_batch(&employee_schema(), &employees(&EMPLOYEES_3))?], "first_name")?;
            check_rows(b, &t.name, &employees(&EMPLOYEES_1_AND_3))
        })
        .notimpl(&NO_MERGE),
    );
    for (id, with_order_by) in [("True", true), ("False", false)] {
        let run = move |b: &dyn Backend, _: &Target| {
            let (t, from) = (Temp::table(b), Temp::table(b));
            create(b, &t.name, &employee_schema(), &employees(&EMPLOYEES_1))?;
            create(b, &from.name, &employee_schema(), &employees(&EMPLOYEES_3))?;
            let mut source = b.table(&from.name)?;
            if with_order_by {
                source = source.filter([col("salary").gt(lit(0))])?.order_by(["first_name"])?;
            }
            b.upsert_from(&t.name, &source, "first_name")?;
            check_rows(b, &t.name, &employees(&EMPLOYEES_1_AND_3))
        };
        v.push(case(&format!("test_upsert_from_expr[{id}]"), run).notimpl(&NO_MERGE));
    }
    // x, y, z upserted on x by data that has some of the columns, in some order
    type Xyz = (i64, Option<f64>, &'static str);
    let all: &[Xyz] = &[(1, Some(4.0), "a"), (2, Some(8.0), "e"), (3, Some(7.0), "d"), (6, Some(9.0), "f")];
    let no_y: &[Xyz] = &[(1, Some(4.0), "a"), (2, Some(5.0), "e"), (3, Some(6.0), "d"), (6, None, "f")];
    let upserts: [(&[(&str, DataType)], Option<&'static [Xyz]>); 5] = [
        (&[("x", DataType::Int64), ("y", DataType::Float64), ("z", strings())], Some(all)),
        (&[("z", strings()), ("y", DataType::Float32), ("x", DataType::Int8)], Some(all)),
        // nothing to write
        (&[("x", DataType::Int64)], None),
        (&[("x", DataType::Int64), ("z", strings())], Some(no_y)),
        // no column to match on
        (&[("z", strings())], None),
    ];
    for (i, (columns, want)) in upserts.into_iter().enumerate() {
        let update = Schema::of(columns);
        let run = move |b: &dyn Backend, _: &Target| {
            let t = Temp::table(b);
            let schema = Schema::of(&[("x", DataType::Int64), ("y", DataType::Float64), ("z", strings())]);
            let first: Vec<Vec<Value>> = [(1, 4.0, "a"), (2, 5.0, "b"), (3, 6.0, "c")]
                .iter()
                .map(|(x, y, z)| vec![(*x).into(), (*y).into(), (*z).into()])
                .collect();
            b.create_empty_table(&t.name, &schema)?;
            b.upsert(&t.name, &[rows_to_batch(&schema, &first)?], "x")?;
            let cell = |name: &str, (x, y, z): (i64, f64, &str)| -> Value {
                match name {
                    "x" => x.into(),
                    "y" => y.into(),
                    _ => z.into(),
                }
            };
            let second: Vec<Vec<Value>> = [(3, 7.0, "d"), (2, 8.0, "e"), (6, 9.0, "f")]
                .into_iter()
                .map(|row| update.names().map(|n| cell(n, row)).collect())
                .collect();
            let upserted = b.upsert(&t.name, &[rows_to_batch(&update, &second)?], "x");
            let Some(want) = want else {
                return check(upserted.is_err(), || format!("an upsert of only {update} went through"));
            };
            upserted?;
            let want: Vec<Vec<Value>> = want
                .iter()
                .map(|(x, y, z)| vec![(*x).into(), y.map_or(Value::Null, Value::from), (*z).into()])
                .collect();
            check_rows(b, &t.name, &want)
        };
        v.push(case(&format!("test_upsert_from_memtable[sch{i}-expectation{i}]"), run).notimpl(&NO_MERGE));
    }

    // Ibis inserts a list of dicts, then of dicts in another order, then of bare tuples
    let ab = |a: &str, b: &str| Schema::of(&[(a, DataType::Int64), (b, DataType::Int64)]);
    for (id, second) in [
        ("column order reversed", (ab("b", "a"), [22, 11])),
        ("column order matching", (ab("a", "b"), [11, 22])),
        ("auto generated cols", (ab("col0", "col1"), [11, 22])),
    ] {
        v.push(case(&format!("test_insert_using_col_name_not_position[{id}]"), move |b, _| {
            let t = Temp::table(b);
            create(b, &t.name, &ab("a", "b"), &[vec![1.into(), 2.into()]])?;
            let (schema, row) = &second;
            b.insert(&t.name, &[rows_to_batch(schema, &[row.iter().map(|v| Value::Int(*v)).collect()])?], false)?;
            check_rows(b, &t.name, &[vec![1.into(), 2.into()], vec![11.into(), 22.into()]])
        }));
    }
    // Data with only some of a table's columns fills those; the others get
    // their defaults. The table is made with the engine's own SQL, which is
    // where a default is declared.
    v.push(
        case("test_insert_into_table_missing_columns", |b, _| {
            let t = Temp::table(b);
            let stored = match b.name() {
                "clickhouse" => " ENGINE = Memory",
                _ => "",
            };
            b.execute_statement(&format!("CREATE TABLE {} (a INT DEFAULT 1, b INT){stored}", t.name))?;
            b.insert(&t.name, &integers("b", &[1])?, false)?;
            check_rows(b, &t.name, &[vec![1.into(), 1.into()]])?;
            // and so with the rows of a query
            let two = Table::from_rows(&["b"], &[vec![Value::Int(2)]])?;
            b.insert_from(&t.name, &two, false)?;
            let got = rows(b, &b.table(&t.name)?.order_by(["b"])?)?;
            let want = [[1, 1], [1, 2]].map(|row| row.map(Value::Int).to_vec());
            check(got == want, || format!("want {want:?}, got {got:?}"))
        })
        .notimpl(&["polars", "impala"]),
    );
    // Ten columns of timestamps, to no digit of a second up to nine, come
    // back with the digits they were created with. Trino alone keeps
    // them, here as in Ibis.
    v.push(
        case("test_create_table_timestamp", |b, _| {
            let t = Temp::table(b);
            let column = |scale: u8| {
                ibis_core::Field::new(char::from(b'a' + scale).to_string(), DataType::Timestamp { tz: None, scale })
            };
            let schema = Schema::new((0..10).map(column).collect());
            b.create_table_with(&t.name, &schema, &[], CreateOptions::REPLACE)?;
            let (got, want) = (described(b.table(&t.name)?.schema()), described(&schema));
            check(got == want, || format!("created {want:?}, read back {got:?}"))
        })
        .notimpl(&["clickhouse", "duckdb", "impala", "mysql", "polars", "postgres", "spark", "sqlite"]),
    );
    v.push(case("test_overwrite", |b, _| {
        let (x, y) = (Temp::table(b), Temp::table(b));
        let count = |t: &Table| -> Result<usize> { Ok(b.execute(t)?.iter().map(|batch| batch.num_rows()).sum()) };
        let schema = Schema::of(&[("a", DataType::Int64)]);
        create(b, &x.name, &schema, &[vec![1.into()], vec![2.into()], vec![3.into()]])?;
        let small = b.table(&x.name)?.filter([col("a").lt(lit(3))])?;
        check(count(&small)? == 2, || "a < 3 does not keep 2 of 1, 2, 3".to_string())?;
        b.create_table_from(&y.name, &small, CreateOptions::default())?;
        check(count(&b.table(&y.name)?)? == 2, || format!("{} does not have 2 rows", y.name))?;
        // the table is replaced by a query that reads it
        b.create_table_from(&x.name, &small, CreateOptions::REPLACE)?;
        check(count(&b.table(&x.name)?)? == 2, || format!("{} does not have 2 rows", x.name))?;
        check(count(&small)? == 2, || "the query does not find 2 rows in the replaced table".to_string())
    }));

    // field names that are SQL keywords
    for id in ["nullable", "non-nullable"] {
        let run = |b: &dyn Backend, _: &Target| {
            let t = Temp::table(b);
            let fields = ["select", "from", "where", "order", "left join", "full outer join"];
            let keywords = DataType::Struct(fields.iter().map(|f| (f.to_string(), DataType::Int64)).collect());
            let schema = Schema::of(&[("struct", keywords)]);
            b.create_empty_table(&t.name, &schema)?;
            let got = described(b.table(&t.name)?.schema());
            check(got == described(&schema), || format!("want {:?}, got {got:?}", described(&schema)))?;
            check_rows(b, &t.name, &[])
        };
        let mut c = case(&format!("test_keyword_fields[{id}]"), run).notimpl(&NO_NESTED);
        c.module = "test_struct";
        v.push(c);
    }
    let mut c = case("test_map_create_table", |b, _| {
        let t = Temp::table(b);
        let schema = Schema::of(&[("xyz", DataType::map(strings(), strings()))]);
        b.create_empty_table(&t.name, &schema)?;
        let got = b.table(&t.name)?.schema().fields[0].dtype.clone();
        check(matches!(got, DataType::Map(..)), || format!("xyz is {got}, not a map"))
    })
    .notimpl(&NO_NESTED);
    c.module = "test_map";
    v.push(c);
    // Tables that hold their rows (Ibis `ibis.memtable`): they belong to no
    // backend, and the one that runs a query loads them for it.
    type Make = fn() -> Result<Table>;
    let in_memory: [(&str, Make, &str); 5] = [
        ("simple", || Table::from_rows(&["a", "b", "c"], &mixed()), "a: int64, b: float64, c: string"),
        ("simple_auto_named", || Table::from_rows(&[], &mixed()), "col0: int64, col1: float64, col2: string"),
        // the rows of Python values, read as the schema says
        (
            "simple_schema",
            || Table::in_memory(narrow(), vec![rows_to_batch(&narrow(), &mixed())?]),
            "a: int8, b: float32, c: string",
        ),
        ("dataframe", || memtable(vec![rows_to_batch(&narrow(), &mixed())?]), "a: int8, b: float32, c: string"),
        ("list_of_dicts", || Table::from_rows(&["a"], &[vec![1.into()], vec![2.into()]]), "a: int64"),
    ];
    for (id, make, schema) in in_memory {
        v.push(case(&format!("test_in_memory_table[{id}]"), move |b, _| {
            let want = if id == "list_of_dicts" { vec![vec![1.into()], vec![2.into()]] } else { mixed() };
            check_memtable(b, &make()?, schema, &want)
        }));
    }
    v.push(case("test_filter_memory_table", |b, _| {
        let t = Table::from_rows(&["x", "y"], &pairs())?;
        let got = rows(b, &t.filter([t.col("x").gt(1)])?.order_by(["x"])?)?;
        check(got == pairs()[1..], || format!("want the rows with x > 1, got {got:?}"))
    }));
    v.push(case("test_agg_memory_table", |b, _| {
        let t = Table::from_rows(&["x", "y"], &pairs())?;
        let got = rows(b, &t.aggregate([col("x").count().name("n")])?)?;
        check(got == [[Value::Int(3)]], || format!("want 3, got {got:?}"))
    }));
    v.push(case("test_self_join_memory_table", |b, _| {
        let row = |x: i64, y: i64, z: &str| vec![Value::Int(x), Value::Int(y), z.into()];
        let t = Table::from_rows(&["x", "y", "z"], &[row(1, 2, "a"), row(2, 1, "b")])?;
        let view = t.view();
        let joined = t.join(&view, [t.col("x").eq(view.col("y"))], JoinKind::Inner)?;
        let got = rows(b, &joined.select(["x", "y", "z", "z_right"])?.order_by(["x"])?)?;
        let want = [[row(1, 2, "a"), vec!["b".into()]].concat(), [row(2, 1, "b"), vec!["a".into()]].concat()];
        check(got == want, || format!("want {want:?}, got {got:?}"))
    }));
    v.push(case("test_insert_from_memtable", |b, _| {
        let t = Temp::table(b);
        let rows_of_x: Vec<Vec<Value>> = (0..3).map(|x| vec![Value::Int(x)]).collect();
        let mt = Table::from_rows(&["x"], &rows_of_x)?;
        b.create_empty_table(&t.name, mt.schema())?;
        b.insert_from(&t.name, &mt, false)?;
        b.insert_from(&t.name, &mt, false)?;
        let table = b.table(&t.name)?;
        let n = rows(b, &table)?.len();
        check(n == 6, || format!("want 6 rows, got {n}"))?;
        check(table.schema().to_string() == "x: int64", || format!("the table is {}", table.schema()))
    }));
    // What Ibis makes a table from, where Rust has it: Arrow batches, and a
    // memtable (a query like any other). The pandas, Polars and PyArrow
    // dataset ids are Python's.
    for (id, from_memtable, rows_given) in [
        ("pyarrow table", false, false),
        ("pyarrow_single_batch", false, false),
        ("memtable_list", true, true),
        ("memtable pyarrow", true, false),
    ] {
        v.push(case(&format!("test_create_table_in_memory[{id}]"), move |b, _| {
            let t = Temp::table(b);
            let schema = Schema::of(&[("a", strings()), ("b", DataType::Int64)]);
            let want = [vec![Value::from("a"), Value::Int(1)]];
            let batch = rows_to_batch(&schema, &want)?;
            match (from_memtable, rows_given) {
                (false, _) => b.create_table(&t.name, &[batch])?,
                (true, true) => {
                    b.create_table_from(&t.name, &Table::from_rows(&["a", "b"], &want)?, CreateOptions::default())?
                }
                (true, false) => b.create_table_from(&t.name, &memtable(vec![batch])?, CreateOptions::default())?,
            }
            check(b.list_tables()?.contains(&t.name), || format!("{} is not listed", t.name))?;
            check_rows(b, &t.name, &want)
        }));
    }
    // The same from a Polars frame, eager or lazy: as the data of the
    // table, and as a memtable the table is made from.
    for (id, from_memtable, lazy) in [
        ("polars dataframe", false, false),
        ("polars lazyframe", false, true),
        ("memtable polars dataframe", true, false),
        ("memtable polars lazyframe", true, true),
    ] {
        v.push(case(&format!("test_create_table_in_memory[{id}]"), move |b, _| {
            use ibis_polars::polars::prelude::{IntoLazy, df};
            let t = Temp::table(b);
            let frame = df!("a" => ["a"], "b" => [1i64]).map_err(|e| Error::Other(e.to_string()))?;
            match (from_memtable, lazy) {
                (false, false) => b.create_table(&t.name, &ibis_polars::to_arrow(frame)?)?,
                (false, true) => b.create_table(&t.name, &ibis_polars::to_arrow(frame.lazy())?)?,
                (true, false) => {
                    b.create_table_from(&t.name, &ibis_polars::memtable(frame)?, CreateOptions::default())?
                }
                (true, true) => {
                    b.create_table_from(&t.name, &ibis_polars::memtable(frame.lazy())?, CreateOptions::default())?
                }
            }
            check(b.list_tables()?.contains(&t.name), || format!("{} is not listed", t.name))?;
            check_rows(b, &t.name, &[vec![Value::from("a"), Value::Int(1)]])
        }));
    }
    // A table of the engine joined with the result of a query, held in
    // memory (a pandas frame in Ibis, Arrow batches here). The first reads
    // every column of awards_players, the second the year alone.
    for (id, year_only) in [("test_join_with_pandas", false), ("test_join_with_pandas_non_null_typed_columns", true)] {
        let mut c = case(id, move |b, target| {
            let early = |t: &Table| t.filter([col("yearID").lt(1900)]);
            let (mut batting, mut awards) = (early(&target.fx.batting)?, early(&target.fx.awards_players)?);
            if year_only {
                (batting, awards) = (batting.select(["yearID"])?, awards.select(["yearID"])?);
            }
            let held = memtable(b.execute(&awards)?)?;
            let years = batting.inner_join(&held, ["yearID"])?.aggregate([col("yearID").nunique().name("n")])?;
            let got = rows(b, &years)?;
            check(got == [[Value::Int(7)]], || format!("want 7 years, got {got:?}"))
        });
        c.module = "test_join";
        v.push(c);
    }
    // The rows of batting whose year is among the five with the most
    // rows, joined on with awards_players. Ibis spells the semi join three
    // ways (`semi_join`, `how="left_semi"`, `how="semi"`); ibis-rs has
    // `JoinKind::Semi`. Ibis skips SQLite, for the time the query takes
    // (minutes); it is not asked here either.
    for id in ["method", "how_left_semi", "how_semi"] {
        let mut c = case(&format!("test_semi_join_topk[{id}]"), |b, target| {
            if b.name() == "sqlite" {
                return Err(Error::Unsupported {
                    backend: "sqlite".into(),
                    op: "this query in reasonable time".into(),
                });
            }
            let batting = target.fx.batting.mutate([col("yearID").name("year")])?;
            let left = batting.join(&batting.topk("year", 5)?, ["year"], JoinKind::Semi)?.select(["year", "RBI"])?;
            let joined = left.join(&target.fx.awards_players, [("year", "yearID")], JoinKind::Inner)?;
            let got = rows(b, &joined.limit(5, 0))?;
            check(!got.is_empty(), || "no rows".into())
        });
        c.module = "test_join";
        v.push(c.notimpl(&["sqlite"]));
    }
    // Another connection to the same backend runs a query. (Ibis's test
    // connects by a Postgres URL whatever backend is under test; here it
    // is the URL, or the in-process engine, of the backend under test.)
    v.push(case("test_connect_url[postgresql]", |b, _| {
        let con = crate::open(b.name())?;
        let got = rows(con.as_ref(), &Table::of([lit(1).name("one")])?)?;
        check(got == [[Value::Int(1)]], || format!("want 1, got {got:?}"))
    }));
    // A backend made from a connection of its driver that is already open
    // runs a query. (Ibis's two ids make it from the module and from the
    // class of the connection; in Rust that is one constructor.) An HTTP
    // client has no connection to be given, and Polars has none at all.
    for id in ["True", "False"] {
        let c = case(&format!("test_from_connection[{id}]"), |b, _| {
            let con = crate::from_connection(b.name())?;
            let got = rows(con.as_ref(), &Table::of([lit(1).cast(DataType::Int64).name("one")])?)?;
            check(got == [[Value::Int(1)]], || format!("want 1, got {got:?}"))
        });
        v.push(c.notimpl(&["clickhouse", "trino", "polars"]));
    }
    // Two results kept as tables keep the columns of their queries, in
    // each query's order.
    v.push(case("test_schema_with_caching", |b, target| {
        let five = target.fx.alltypes.limit(5, 0);
        for columns in [["bigint_col", "string_col"], ["string_col", "bigint_col"]] {
            let query = five.select(columns)?;
            let cached = ibis_core::Cached::new(b, &query)?;
            check(cached.schema() == query.schema(), || {
                format!("the cached table is {}, the query {}", cached.schema(), query.schema())
            })?;
        }
        Ok(())
    }));
    // Rows joined by where they are. DuckDB and Polars only: Ibis marks
    // every other backend `never` ("users can implement this with
    // ibis.row_number()").
    let mut c = case("test_positional_join", |b, _| {
        let column = |xs: [i64; 3]| Table::from_rows(&["x"], &xs.map(|x| vec![Value::Int(x)]));
        let joined = column([1, 2, 3])?.positional_join(&column([3, 2, 1])?)?;
        let names: Vec<&str> = joined.schema().names().collect();
        check(names == ["x", "x_right"], || format!("the columns are {names:?}"))?;
        let got = rows(b, &joined)?;
        let want = [[1, 3], [2, 2], [3, 1]].map(|pair| pair.map(Value::Int).to_vec());
        check(got == want, || format!("want {want:?}, got {got:?}"))
    });
    c.module = "test_join";
    v.push(c.notimpl(&["sqlite", "postgres", "mysql", "clickhouse", "trino", "spark", "impala"]));
    // ibis/backends/tests/test_column.py: the number an engine gives each
    // row of a stored table, under the name `rowid` or another. DuckDB and
    // SQLite have one (as in Ibis).
    let mut c = case("test_rowid", |b, target| {
        for name in ["rowid", "myrowid"] {
            let t = target.fx.diamonds.select([rowid().name(name)])?;
            check(t.schema().to_string().contains(&format!("{name}: int64")), || {
                format!("the schema is {}", t.schema())
            })?;
            let got = rows(b, &t)?;
            let mut ids: Vec<i64> =
                got.iter().filter_map(|row| if let Value::Int(i) = row[0] { Some(i) } else { None }).collect();
            ids.sort_unstable();
            ids.dedup();
            check(!got.is_empty() && ids.len() == got.len(), || format!("{} rows, {} row ids", got.len(), ids.len()))?;
        }
        Ok(())
    });
    c.module = "test_column";
    v.push(c.notimpl(&["polars", "postgres", "mysql", "clickhouse", "trino", "spark", "impala"]));
    // ibis/backends/tests/test_expr_caching.py: a query's result kept as a
    // table (`Cached`, Ibis `table.cache()`). Where Python counts
    // references to one cache entry, a `Cached` is cloned, and the table
    // goes with the last clone. Whether it is there is asked by reading it.
    let caching = |id: &str, run: Run| ClientCase { module: "test_expr_caching", id: id.into(), run, notimpl: vec![] };
    fn calculated(target: &Target, other: &str) -> Result<Table> {
        target.fx.alltypes.mutate([lit("calculation").name("test_column"), lit(other).name("other_column")])
    }
    fn same_rows(b: &dyn Backend, cached: &Table, query: &Table) -> Result<()> {
        let (got, want) = (rows(b, &cached.order_by(["id"])?)?, rows(b, &query.order_by(["id"])?)?);
        check(got == want, || format!("the cached table has {} rows, the query {}", got.len(), want.len()))
    }
    fn gone(b: &dyn Backend, name: &str) -> Result<()> {
        check(b.table(name).and_then(|t| b.execute(&t)).is_err(), || format!("{name} is still there"))
    }
    v.push(caching(
        "test_persist_expression",
        Box::new(|b, target| {
            let query = calculated(target, "xyz")?;
            let cached = ibis_core::Cached::new(b, &query)?;
            same_rows(b, &cached, &query)
        }),
    ));
    v.push(caching(
        "test_persist_expression_contextmanager",
        Box::new(|b, target| {
            let query = calculated(target, "big calc")?;
            let name = {
                let cached = ibis_core::Cached::new(b, &query)?;
                same_rows(b, &cached, &query)?;
                cached.name().to_string()
            };
            gone(b, &name)
        }),
    ));
    v.push(caching(
        "test_persist_expression_multiple_refs",
        Box::new(|b, target| {
            let query = calculated(target, "big calc 2")?;
            let cached = ibis_core::Cached::new(b, &query)?;
            same_rows(b, &cached, &query)?;
            let (name, second) = (cached.name().to_string(), cached.clone());
            check(second.name() == name, || "a clone is another table".into())?;
            // one clone gone, the table stays; the last gone, it goes
            drop(second);
            same_rows(b, &cached, &query)?;
            drop(cached);
            gone(b, &name)
        }),
    ));
    v.push(caching(
        "test_persist_expression_repeated_cache",
        Box::new(|b, target| {
            let cached = ibis_core::Cached::new(b, &calculated(target, "big calc 2")?)?;
            let nested = ibis_core::Cached::new(b, &cached)?;
            let (name, nested_name) = (cached.name().to_string(), nested.name().to_string());
            check(!rows(b, &nested)?.is_empty(), || "the cache of a cache is empty".into())?;
            drop(nested);
            drop(cached);
            gone(b, &name).and(gone(b, &nested_name))
        }),
    ));
    v.push(caching(
        "test_persist_expression_release",
        Box::new(|b, target| {
            let cached = ibis_core::Cached::new(b, &calculated(target, "big calc 3")?)?;
            cached.release()?;
            // a second release does not hurt
            cached.release()?;
            gone(b, cached.name())
        }),
    ));
    // Catalogs and databases. A database is what an engine with catalogs
    // calls a schema. The names are those of this repository's test
    // servers, which are Ibis's but for MySQL's `ibis_testing` and Impala's
    // `default`.
    let no_catalogs = ["clickhouse", "impala", "mysql", "polars", "sqlite"];
    v.push(
        case("test_list_catalogs", |b, _| {
            let want: &[&str] = match b.name() {
                "duckdb" | "trino" => &["memory"],
                "postgres" => &["postgres", "ibis_testing"],
                "spark" => &["spark_catalog"],
                _ => &[],
            };
            let got = b.list_catalogs()?;
            let missing: Vec<&&str> = want.iter().filter(|c| !got.iter().any(|g| g == **c)).collect();
            check(missing.is_empty(), || format!("{missing:?} are not among the catalogs {got:?}"))
        })
        .notimpl(&no_catalogs),
    );
    v.push(
        case("test_list_database_contents", |b, _| {
            let want: &[&str] = match b.name() {
                "clickhouse" => &["system", "default", "ibis_testing"],
                "duckdb" => &["pg_catalog", "main", "information_schema"],
                "impala" => &["default", "_impala_builtins"],
                "mysql" => &["ibis_testing", "information_schema"],
                "postgres" => &["public", "information_schema"],
                "sqlite" => &["main"],
                "trino" => &["default", "information_schema"],
                _ => &[],
            };
            let got = b.list_databases()?;
            let missing: Vec<&&str> = want.iter().filter(|d| !got.iter().any(|g| g == **d)).collect();
            check(missing.is_empty(), || format!("{missing:?} are not among the databases {got:?}"))
        })
        .notimpl(&["polars"]),
    );
    // Catalogs created and dropped. Ibis runs these on the backends that
    // have a statement for it (SQL Server, DataFusion, Snowflake) and skips
    // them on the nine here, none of which creates a catalog in ibis-rs
    // either: the methods are there, and every backend says no.
    let scratch = |kind: &str| format!("ibis_{kind}_{}_{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed));
    v.push(
        case("test_create_catalog", move |b, _| {
            let catalog = scratch("catalog");
            b.create_catalog(&catalog, false)?;
            let listed = b.list_catalogs();
            b.drop_catalog(&catalog, false)?;
            let listed = listed?;
            check(listed.contains(&catalog), || format!("{catalog} is not among {listed:?}"))?;
            let left = b.list_catalogs()?;
            check(!left.contains(&catalog), || format!("{catalog} was dropped, yet is among {left:?}"))
        })
        .notimpl(&crate::ALL_BACKENDS),
    );
    for (id, listing) in [("test_create_catalog_database", false), ("test_list_catalogs_databases", true)] {
        let c = case(id, move |b, _| {
            let (catalog, database) = (scratch("catalog"), scratch("db"));
            b.create_catalog(&catalog, false)?;
            let in_catalog = || -> Result<()> {
                let there = b.catalog(&catalog)?;
                there.create_database(&database, false)?;
                let listed = there.list_databases();
                there.drop_database(&database, false)?;
                let listed = listed?;
                check(!listing || listed.contains(&database), || format!("{database} is not among {listed:?}"))
            };
            let done = in_catalog();
            b.drop_catalog(&catalog, false)?;
            done
        });
        v.push(c.notimpl(&crate::ALL_BACKENDS));
    }
    // Created, listed, dropped, gone: dropped by name, and by name within
    // the current catalog where the engine has catalogs.
    for (id, in_catalog) in [("None", false), ("current_catalog", true)] {
        let c = case(&format!("test_create_database[{id}]"), move |b, _| {
            let name = scratch("db");
            b.create_database(&name, false)?;
            let listed = b.list_databases();
            let catalog = match in_catalog.then(|| b.current_catalog()) {
                // no catalogs: Ibis's test passes None for the catalog there too
                None | Some(Err(Error::Unsupported { .. })) => None,
                Some(catalog) => Some(catalog?),
            };
            let dropped = match catalog {
                Some(catalog) => b.catalog(&catalog).and_then(|c| c.drop_database(&name, false)),
                None => b.drop_database(&name, false),
            };
            let listed = listed?;
            dropped?;
            check(listed.contains(&name), || format!("{name} is not among {listed:?}"))?;
            let left = b.list_databases()?;
            check(!left.contains(&name), || format!("{name} was dropped, yet is among {left:?}"))
        });
        v.push(c.notimpl(&["polars", "sqlite"]));
    }
    v.push(
        case("test_list_databases", |b, _| {
            let databases = b.list_databases()?;
            let unique: std::collections::HashSet<&String> = databases.iter().collect();
            check(unique.len() == databases.len(), || format!("a database is listed twice: {databases:?}"))
        })
        .notimpl(&["polars"]),
    );
    // A table created, filled, read and dropped in another database than
    // the current one: Ibis's `database=` argument is the connection asked
    // for that database's tables.
    let no_database = ["polars", "sqlite"];
    v.push(
        case("test_insert_with_database_specified", |b, _| {
            let db = TempDb::create(b)?;
            let there = db.tables()?;
            let t = Temp::table(there.as_ref());
            let data = integers("a", &[1, 2, 3])?;
            there.create_table(&t.name, &data)?;
            there.insert(&t.name, &data, false)?;
            let got = rows(b, &there.table(&t.name)?.aggregate([count().name("n")])?)?;
            check(got == [[Value::Int(6)]], || format!("want 6 rows, got {got:?}"))?;
            there.drop_table(&t.name, false)
        })
        .notimpl(&no_database),
    );
    // A name by itself is a table of the current database only.
    v.push(
        case("test_no_accidental_cross_database_table_load", |b, _| {
            let db = TempDb::create(b)?;
            let there = db.tables()?;
            let t = Temp::table(b);
            b.create_empty_table(&t.name, &Schema::of(&[("a", DataType::Int64)]))?;
            there.create_empty_table(&t.name, &Schema::of(&[("b", DataType::String)]))?;
            let here = b.table(&t.name)?.schema().to_string();
            check(here == "a: int64", || format!("the table of the current database is {here}"))?;
            b.drop_table(&t.name, false)?;
            check(b.table(&t.name).is_err(), || format!("{} was dropped, yet a name by itself finds one", t.name))?;
            let other = there.table(&t.name)?.schema().to_string();
            check(other == "b: string", || format!("the table of the other database is {other}"))?;
            there.drop_table(&t.name, false)?;
            b.drop_database(&db.name, false)
        })
        .notimpl(&no_database),
    );
    v.push(
        case("test_cross_database_join", |b, _| {
            let db = TempDb::create(b)?;
            let there = db.tables()?;
            let (left, right) = (Temp::table(b), Temp::table(there.as_ref()));
            let pair = |second: &str, values: [i64; 2]| -> Result<[arrow_array::RecordBatch; 1]> {
                let schema = Schema::of(&[("a", DataType::Int64), (second, DataType::Int64)]);
                Ok([rows_to_batch(&schema, &[values.map(Value::Int).to_vec()])?])
            };
            b.create_table(&left.name, &pair("b", [1, 2])?)?;
            there.create_table(&right.name, &pair("c", [1, 3])?)?;
            let joined = b.table(&left.name)?.join(&there.table(&right.name)?, ["a"], JoinKind::Inner)?;
            let names: Vec<&str> = joined.schema().names().collect();
            check(names == ["a", "b", "c"], || format!("the columns are {names:?}"))?;
            let got = rows(b, &joined)?;
            check(got == [[1, 2, 3].map(Value::Int)], || format!("want one row of 1, 2, 3, got {got:?}"))?;
            b.drop_table(&left.name, false)?;
            there.drop_table(&right.name, false)?;
            b.drop_database(&db.name, false)
        })
        .notimpl(&no_database),
    );

    // ibis/backends/tests/test_api.py: what a connection says of itself.
    let api = |id: &str, run: Run| ClientCase { module: "test_api", id: id.into(), run, notimpl: vec![] };
    v.push(
        api(
            "test_catalog_consistency",
            Box::new(|b, _| {
                let catalogs = b.list_catalogs()?;
                let current = b.current_catalog()?;
                check(catalogs.contains(&current), || {
                    format!("the current catalog {current:?} is not among {catalogs:?}")
                })
            }),
        )
        .notimpl(&no_catalogs),
    );
    v.push(api(
        "test_backend_name",
        Box::new(|b, target| {
            let (name, asked) = (b.name(), target.fx.backend.as_str());
            check(name == asked && crate::ALL_BACKENDS.contains(&name), || format!("{asked} calls itself {name:?}"))
        }),
    ));
    v.push(api(
        "test_version",
        Box::new(|b, _| {
            let version = b.version()?;
            check(version.chars().any(|c| c.is_ascii_digit()), || format!("the version is {version:?}"))
        }),
    ));
    v.push(api(
        "test_list_tables",
        Box::new(|b, _| {
            let tables = b.list_tables()?;
            check(tables.iter().any(|t| t.eq_ignore_ascii_case("functional_alltypes")), || {
                format!("functional_alltypes is not among {tables:?}")
            })
        }),
    ));
    // `con.tables[name]` is `con.table(name)`: a table that is there, an
    // error for one that is not, and the fixtures in the listing
    v.push(api(
        "test_tables_accessor_mapping",
        Box::new(|b, _| {
            let columns = b.table("functional_alltypes")?.schema().len();
            check(columns > 0, || "functional_alltypes has no columns".to_string())?;
            check(b.table("doesnt_exist").is_err(), || "a table that is not there was found".to_string())?;
            let tables = b.list_tables()?;
            check(crate::FIXTURES.iter().all(|f| tables.iter().any(|t| t.eq_ignore_ascii_case(f))), || {
                format!("the fixtures are not all among {tables:?}")
            })
        }),
    ));
    // a limit of a limit keeps the smaller
    for (id, first, second) in [("small_big", 5, 10), ("big_small", 10, 5)] {
        v.push(api(
            &format!("test_limit_chain[{id}]"),
            Box::new(move |b, target| {
                let got = rows(b, &target.fx.alltypes.limit(first, 0).limit(second, 0))?.len();
                check(got == 5, || format!("want 5 rows, got {got}"))
            }),
        ));
    }
    v.extend(crate::dot_sql::cases());
    v.extend(crate::reductions::cases());
    v.extend(crate::moments::cases());
    v.extend(crate::random::cases());
    v.extend(crate::strings::cases());
    v.extend(crate::engine::cases());
    v.extend(crate::frames::cases());
    v.extend(crate::export::cases());
    v.extend(crate::io::cases());
    v.extend(crate::impure::cases());
    v.extend(crate::json::cases());
    v.extend(crate::asof::cases());
    v
}

/// Run every client test whose id contains `filter` on one backend.
pub fn run(target: &Target, filter: &str) -> Vec<Outcome> {
    let backend = target.backend.as_ref();
    all()
        .into_iter()
        .filter(|c| c.full_id().contains(filter))
        .map(|c| {
            let (mut status, mut detail) = (Status::Pass, json!(null));
            if let Err(e) = (c.run)(backend, target) {
                let message = e.to_string();
                status = match &e {
                    Error::Unsupported { .. } if PARTIAL.contains(&backend.name()) => Status::Unsupported,
                    _ if message.starts_with("check failed: ") => Status::Fail,
                    _ => Status::Error,
                };
                detail = json!(message);
            }
            if c.notimpl.contains(&backend.name()) {
                status = if status == Status::Pass { Status::Xpass } else { Status::Xfail };
            }
            Outcome { id: c.full_id(), backend: backend.name().into(), status, sql: None, detail }
        })
        .collect()
}
