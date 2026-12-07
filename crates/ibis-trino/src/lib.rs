//! Trino backend for ibis-rs.
//!
//! Statements go over Trino's HTTP protocol: one POST starts a query, and the
//! JSON pages it answers with are followed until there is no next one. Each
//! cell is read according to the column type the page reports, then converted
//! to the Ibis output schema.
//!
//! Three things about Trino to know:
//! - Identifiers are case-insensitive and stored in lower case, so
//!   [`Backend::table`] reports a column created as `playerID` as `playerid`.
//! - It is strictly typed: `1.5` is an exact decimal, so floats are written
//!   with an exponent, and inserted rows are cast to the column types.
//! - The protocol has no bulk load. [`Backend::create_table`] sends the rows
//!   inside `INSERT` statements, a few megabytes at a time: fine for test data
//!   and small tables, not a way to load a warehouse.

mod dialect;
mod nested;
#[cfg(test)]
mod tests;

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use arrow_array::RecordBatch;
use ibis_core::convert::{batch_to_rows, format_date, format_timestamp, parse_date, parse_timestamp, rows_to_batch};
use ibis_core::{Backend, DataType, Error, Field, Namespace, Result, Schema, Table, Value};
use ibis_sql::json::{value_from_json, value_to_json};
use ibis_sql::{Dialect, SqlClient, Target, compile, quote_str};
use serde_json::Value as Json;

pub use dialect::TrinoDialect;

/// Rows are inserted in statements of about this many bytes; the server
/// refuses one longer than a million characters.
const INSERT_BYTES: usize = 700_000;
/// Insert statements in flight at once.
const INSERT_WORKERS: usize = 4;

pub struct Trino {
    agent: ureq::Agent,
    /// `http://host:port`
    endpoint: String,
    user: String,
    /// `Basic ...`, when the URL carries a password.
    authorization: Option<String>,
    catalog: String,
    schema: String,
    /// Where this connection's tables are: see `Backend::database`.
    namespace: Namespace,
    dialect: TrinoDialect,
}

fn exec_err(sql: &str, message: impl std::fmt::Display) -> Error {
    Error::Execution { backend: "trino".into(), sql: sql.into(), message: message.to_string() }
}

/// The parts of `scheme://user[:password]@host[:port]/catalog[/schema]`.
struct Url<'a> {
    scheme: &'a str,
    user: &'a str,
    password: &'a str,
    host: &'a str,
    catalog: &'a str,
    schema: &'a str,
}

fn parse_url(url: &str) -> Result<Url<'_>> {
    let bad =
        || Error::Invalid(format!("trino: expected trino://user[:password]@host[:port]/catalog[/schema], got {url:?}"));
    let (scheme, rest) = url.split_once("://").ok_or_else(bad)?;
    let scheme = match scheme {
        "trino" | "http" => "http",
        "trinos" | "https" => "https",
        _ => return Err(bad()),
    };
    let (authority, path) = rest.split_once('/').ok_or_else(bad)?;
    let (credentials, host) = authority.rsplit_once('@').unwrap_or(("", authority));
    let (user, password) = credentials.split_once(':').unwrap_or((credentials, ""));
    let (catalog, schema) = path.trim_end_matches('/').split_once('/').unwrap_or((path.trim_end_matches('/'), ""));
    if host.is_empty() || catalog.is_empty() {
        return Err(bad());
    }
    Ok(Url { scheme, user, password, host, catalog, schema })
}

/// The bytes of padded base64 text; `None` for text that is not.
fn unbase64(text: &str) -> Option<Vec<u8>> {
    let digit = |c: u8| match c {
        b'A'..=b'Z' => Some(c - b'A'),
        b'a'..=b'z' => Some(c - b'a' + 26),
        b'0'..=b'9' => Some(c - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    };
    if !text.len().is_multiple_of(4) {
        return None;
    }
    let mut out = vec![];
    for chunk in text.as_bytes().chunks(4) {
        let digits = chunk.iter().take_while(|c| **c != b'=').map(|c| digit(*c)).collect::<Option<Vec<u8>>>()?;
        if digits.len() < 2 || chunk[digits.len()..].iter().any(|c| *c != b'=') {
            return None;
        }
        let n = digits.iter().fold(0u32, |n, d| n << 6 | *d as u32) << (6 * (4 - digits.len()));
        out.extend((0..digits.len() - 1).map(|i| (n >> (16 - 8 * i)) as u8));
    }
    Some(out)
}

fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let n = chunk.iter().fold(0u32, |n, b| n << 8 | *b as u32) << (8 * (3 - chunk.len()));
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(ALPHABET[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// A Trino type name (`bigint`, `decimal(15, 2)`, `timestamp(6) with time zone`)
/// as an Ibis type.
fn parse_type(name: &str) -> DataType {
    if let Some(nested) = nested::parse_type(name, &parse_type) {
        return nested;
    }
    let name = name.to_ascii_lowercase();
    match name.as_str() {
        "boolean" => DataType::Boolean,
        "tinyint" => DataType::Int8,
        "smallint" => DataType::Int16,
        "integer" => DataType::Int32,
        "bigint" => DataType::Int64,
        "real" => DataType::Float32,
        "double" => DataType::Float64,
        "date" => DataType::Date,
        "time" => DataType::Time,
        "varbinary" => DataType::Binary,
        "uuid" => DataType::Uuid,
        "json" => DataType::Json,
        "unknown" => DataType::Null,
        _ => {
            if let Some(args) = name.strip_prefix("decimal(").and_then(|s| s.strip_suffix(')'))
                && let Some((p, s)) = args.split_once(',')
                && let (Ok(precision), Ok(scale)) = (p.trim().parse(), s.trim().parse())
            {
                return DataType::Decimal { precision, scale };
            }
            if let Some(rest) = name.strip_prefix("timestamp") {
                // `timestamp(3)`, `timestamp(3) with time zone`; the digits are 3 where none are said
                let digits = rest.strip_prefix('(').and_then(|r| r.split_once(')')).and_then(|(p, _)| p.parse().ok());
                return DataType::Timestamp {
                    tz: name.ends_with("with time zone").then(|| "UTC".to_string()),
                    scale: digits.unwrap_or(3),
                };
            }
            DataType::String
        }
    }
}

/// A nested result cell with its JSON documents as JSON: a value of the
/// JSON type arrives as a string that holds the document's text, also
/// inside an array or a map.
fn documents(j: &Json, dtype: &DataType) -> Json {
    match (j, dtype) {
        (Json::String(text), DataType::Json) => serde_json::from_str(text).unwrap_or_else(|_| j.clone()),
        (Json::Array(items), DataType::Array(item)) => Json::Array(items.iter().map(|x| documents(x, item)).collect()),
        (Json::Object(entries), DataType::Map(_, value)) => {
            Json::Object(entries.iter().map(|(k, x)| (k.clone(), documents(x, value))).collect())
        }
        (Json::Array(items), DataType::Struct(fields)) => {
            Json::Array(items.iter().zip(fields).map(|(x, (_, t))| documents(x, t)).collect())
        }
        _ => j.clone(),
    }
}

/// A result cell (JSON) as a value of its column's type.
fn cell(j: &Json, dtype: &DataType) -> Value {
    match (j, dtype) {
        (Json::Null, _) => Value::Null,
        (Json::Bool(b), _) => Value::Bool(*b),
        (Json::Number(n), t) if t.is_integer() => n.as_i64().map_or_else(|| Value::String(n.to_string()), Value::Int),
        (Json::Number(n), _) => n.as_f64().map_or_else(|| Value::String(n.to_string()), Value::Float),
        // JSON has no NaN or infinity: they arrive as strings
        (Json::String(s), DataType::Float32 | DataType::Float64) => match s.as_str() {
            "NaN" => Value::Float(f64::NAN),
            "Infinity" => Value::Float(f64::INFINITY),
            "-Infinity" => Value::Float(f64::NEG_INFINITY),
            other => other.parse().map_or_else(|_| Value::String(s.clone()), Value::Float),
        },
        (Json::String(s), DataType::Date) => parse_date(s).map_or_else(|| Value::String(s.clone()), Value::Date),
        (Json::String(s), DataType::Timestamp { .. }) => {
            // "2020-01-02 03:04:05.000000 UTC": the zone is a third word
            let end = s.match_indices(' ').nth(1).map_or(s.len(), |(i, _)| i);
            parse_timestamp(&s[..end]).map_or_else(|| Value::String(s.clone()), Value::Timestamp)
        }
        // bytes arrive as base64
        (Json::String(s), DataType::Binary) => unbase64(s).map_or_else(|| Value::String(s.clone()), Value::Binary),
        // decimals stay text and are parsed to the output type
        (Json::String(s), _) => Value::String(s.clone()),
        // an array, a map (an object) or a row (an array of its fields)
        (other, t) if t.is_nested() => value_from_json(&documents(other, t), t),
        (other, _) => Value::String(other.to_string()),
    }
}

/// One value as the text `CAST(... AS dtype)` reads back; `None` is NULL.
fn insert_text(v: &Value, dtype: &DataType) -> Option<String> {
    Some(match v {
        Value::Null => return None,
        Value::Bool(b) => b.to_string(),
        Value::Int(i) => i.to_string(),
        Value::Float(f) if f.is_nan() => "NaN".into(),
        Value::Float(f) if f.is_infinite() => if *f > 0.0 { "Infinity" } else { "-Infinity" }.into(),
        // a decimal does not read an exponent
        Value::Float(f) => match dtype {
            DataType::Decimal { scale, .. } => format!("{f:.*}", (*scale).max(0) as usize),
            _ => format!("{f:?}"),
        },
        Value::String(s) => s.clone(),
        Value::Binary(b) => b.iter().map(|byte| format!("{byte:02x}")).collect(),
        Value::Date(d) => format_date(*d),
        Value::Timestamp(t) => format_timestamp(*t),
        Value::Time(t) => ibis_core::convert::format_time(*t),
        Value::Array(_) | Value::Struct(_) | Value::Map(_) => value_to_json(v).to_string(),
    })
}

impl Trino {
    /// Connect over HTTP: `trino://user[:password]@host[:port]/catalog[/schema]`
    /// (`trinos://` for HTTPS; `http://` and `https://` work too). The schema
    /// defaults to `default`. A password is sent as HTTP basic authentication,
    /// which Trino only accepts over HTTPS.
    pub fn connect(url: &str) -> Result<Self> {
        let u = parse_url(url)?;
        let config = ureq::Agent::config_builder().http_status_as_error(false).build();
        let trino = Trino {
            agent: ureq::Agent::new_with_config(config),
            endpoint: format!("{}://{}", u.scheme, u.host),
            user: if u.user.is_empty() { "ibis" } else { u.user }.to_string(),
            authorization: (!u.password.is_empty())
                .then(|| format!("Basic {}", base64(format!("{}:{}", u.user, u.password).as_bytes()))),
            catalog: u.catalog.to_string(),
            schema: if u.schema.is_empty() { "default" } else { u.schema }.to_string(),
            namespace: Namespace::default(),
            dialect: TrinoDialect,
        };
        trino.run("SELECT 1")?;
        Ok(trino)
    }

    /// The `information_schema` of the catalog this connection's tables are in.
    fn information_schema(&self) -> String {
        let catalog = self.namespace.catalog.as_deref().map(|c| format!("{}.", self.dialect.quote_ident(c)));
        format!("{}information_schema", catalog.unwrap_or_default())
    }

    /// The schema this connection's tables are in, as SQL. Trino keeps the
    /// names of schemas in lower case.
    fn schema_sql(&self) -> String {
        self.namespace.database.as_deref().map_or("current_schema".to_string(), |s| quote_str(&s.to_lowercase()))
    }

    /// One protocol request: start `sql`, or fetch the page at `next`.
    fn request(&self, sql: &str, next: Option<&str>) -> Result<Json> {
        let mut busy = 0;
        loop {
            let res = match next {
                None => {
                    let mut req = self
                        .agent
                        .post(format!("{}/v1/statement", self.endpoint))
                        .header("X-Trino-User", &self.user)
                        .header("X-Trino-Catalog", &self.catalog)
                        .header("X-Trino-Schema", &self.schema)
                        .header("X-Trino-Time-Zone", "UTC")
                        .header("X-Trino-Source", "ibis-rs")
                        // without it, timestamps arrive cut to milliseconds
                        .header("X-Trino-Client-Capabilities", "PARAMETRIC_DATETIME");
                    if let Some(auth) = &self.authorization {
                        req = req.header("Authorization", auth);
                    }
                    req.send(sql)
                }
                Some(uri) => {
                    let mut req = self.agent.get(uri).header("X-Trino-User", &self.user);
                    if let Some(auth) = &self.authorization {
                        req = req.header("Authorization", auth);
                    }
                    req.call()
                }
            };
            let mut res = res.map_err(|e| exec_err(sql, e))?;
            let status = res.status();
            // the protocol's "try again": the server is busy
            if matches!(status.as_u16(), 502..=504) && busy < 100 {
                busy += 1;
                std::thread::sleep(Duration::from_millis(100));
                continue;
            }
            let body = res.body_mut().with_config().limit(u64::MAX).read_to_string().map_err(|e| exec_err(sql, e))?;
            if !status.is_success() {
                return Err(exec_err(sql, format!("HTTP {status}: {}", body.trim())));
            }
            return serde_json::from_str(&body).map_err(|e| exec_err(sql, format!("unreadable response: {e}")));
        }
    }

    /// Run one statement to completion: rows typed by what Trino says each column is.
    fn run(&self, sql: &str) -> Result<Vec<Vec<Value>>> {
        self.fetch(sql).map(|(_, rows)| rows)
    }

    /// `run`, with the columns Trino says the result has.
    fn fetch(&self, sql: &str) -> Result<(Vec<Field>, Vec<Vec<Value>>)> {
        let mut page = self.request(sql, None)?;
        let mut fields: Vec<Field> = vec![];
        let mut rows = vec![];
        loop {
            if let Some(error) = page.get("error") {
                let name = error["errorName"].as_str().unwrap_or("ERROR");
                return Err(exec_err(sql, format!("{name}: {}", error["message"].as_str().unwrap_or("no message"))));
            }
            if fields.is_empty()
                && let Some(columns) = page["columns"].as_array()
            {
                let field = |c: &Json| {
                    Field::new(c["name"].as_str().unwrap_or(""), parse_type(c["type"].as_str().unwrap_or("")))
                };
                fields = columns.iter().map(field).collect();
            }
            for row in page["data"].as_array().into_iter().flatten() {
                rows.push(row.as_array().into_iter().flatten().zip(&fields).map(|(j, f)| cell(j, &f.dtype)).collect());
            }
            let Some(next) = page["nextUri"].as_str().map(String::from) else { break };
            page = self.request(sql, Some(&next))?;
        }
        Ok((fields, rows))
    }

    /// Run one statement that returns no rows.
    pub fn execute_statement(&self, sql: &str) -> Result<()> {
        self.run(sql).map(|_| ())
    }

    /// Run a query, returning rows typed by what Trino says each column is.
    pub fn raw_sql(&self, sql: &str) -> Result<Vec<Vec<Value>>> {
        self.run(sql)
    }

    fn strings(&self, sql: &str) -> Result<Vec<String>> {
        Ok(self
            .run(sql)?
            .into_iter()
            .filter_map(|r| match r.into_iter().next() {
                Some(Value::String(s)) => Some(s),
                _ => None,
            })
            .collect())
    }
}

/// `INSERT` statements carrying `data` into the table `q`, whose columns are `schema`'s.
///
/// The rows travel column-wise: one JSON array of strings per column,
/// unnested side by side and cast to the column types. A `VALUES` list reads
/// more plainly, but Trino plans an expression per cell and keeps the plans of
/// finished queries for minutes; 100,000 rows sent that way cost it gigabytes.
fn insert_statements(d: &TrinoDialect, q: &str, schema: &Schema, data: &[RecordBatch]) -> Result<Vec<String>> {
    let select = schema
        .fields
        .iter()
        .enumerate()
        .map(|(i, f)| {
            Ok(match f.dtype {
                DataType::Binary => format!("FROM_HEX(c{i})"),
                // sent as JSON text
                ref t if t.is_nested() => format!("CAST(JSON_PARSE(c{i}) AS {})", d.type_name(t)?),
                _ => format!("CAST(c{i} AS {})", d.type_name(&f.dtype)?),
            })
        })
        .collect::<Result<Vec<_>>>()?;
    let names: Vec<String> = (0..schema.len()).map(|i| format!("c{i}")).collect();
    let statement = |columns: &[String]| {
        let arrays: Vec<String> =
            columns.iter().map(|json| format!("CAST(JSON_PARSE('[{json}]') AS ARRAY(VARCHAR))")).collect();
        format!(
            "INSERT INTO {q} SELECT {} FROM UNNEST({}) AS v ({})",
            select.join(", "),
            arrays.join(", "),
            names.join(", ")
        )
    };
    let mut statements = vec![];
    // per column, the elements of its JSON array so far, as they sit inside a SQL string literal
    let mut columns = vec![String::new(); schema.len()];
    for b in data {
        for row in batch_to_rows(b)? {
            for ((v, f), column) in row.iter().zip(&schema.fields).zip(&mut columns) {
                if !column.is_empty() {
                    column.push(',');
                }
                match insert_text(v, &f.dtype) {
                    Some(text) => column.push_str(&Json::String(text).to_string().replace('\'', "''")),
                    None => column.push_str("null"),
                }
            }
            if columns.iter().map(String::len).sum::<usize>() >= INSERT_BYTES {
                statements.push(statement(&columns));
                columns.iter_mut().for_each(String::clear);
            }
        }
    }
    if columns.iter().any(|c| !c.is_empty()) {
        statements.push(statement(&columns));
    }
    Ok(statements)
}

impl SqlClient for Trino {
    fn dialect(&self) -> &dyn Dialect {
        &self.dialect
    }

    fn statement(&self, sql: &str) -> Result<()> {
        self.execute_statement(sql)
    }

    /// Trino reports a result's columns with the result, and a view cannot
    /// have a column without a name: the query is run for no rows.
    fn query_schema(&self, query: &str) -> Result<Schema> {
        let (fields, _) = self.fetch(&format!("SELECT * FROM ({query}) AS ibis_sql LIMIT 0"))?;
        Ok(Schema::new(fields))
    }

    fn namespace(&self) -> &Namespace {
        &self.namespace
    }

    fn scoped(&self, namespace: Namespace) -> Result<Box<dyn Backend>> {
        Ok(Box::new(Trino {
            agent: self.agent.clone(),
            endpoint: self.endpoint.clone(),
            user: self.user.clone(),
            authorization: self.authorization.clone(),
            catalog: self.catalog.clone(),
            schema: self.schema.clone(),
            namespace,
            dialect: TrinoDialect,
        }))
    }

    fn load(&self, to: &Target, schema: &Schema, data: &[RecordBatch]) -> Result<()> {
        let statements = insert_statements(&self.dialect, &to.into_sql(&self.dialect, schema)?, schema, data)?;
        let next = AtomicUsize::new(0);
        let worker = || -> Result<()> {
            while let Some(stmt) = statements.get(next.fetch_add(1, Ordering::Relaxed)) {
                self.execute_statement(stmt)?;
            }
            Ok(())
        };
        std::thread::scope(|scope| {
            let workers: Vec<_> = (0..INSERT_WORKERS.min(statements.len())).map(|_| scope.spawn(worker)).collect();
            workers.into_iter().try_for_each(|w| w.join().expect("insert worker panicked"))
        })
    }
}

impl Backend for Trino {
    ibis_sql::sql_client_methods!();
    fn name(&self) -> &str {
        "trino"
    }

    fn compile(&self, table: &Table) -> Result<String> {
        compile(&self.dialect, table)
    }

    fn execute(&self, table: &Table) -> Result<Vec<RecordBatch>> {
        ibis_sql::ddl::with_memtables(self, table, |table| {
            let rows = self.run(&self.compile(table)?)?;
            Ok(vec![rows_to_batch(table.schema(), &rows)?])
        })
    }

    fn table(&self, name: &str) -> Result<Table> {
        let rows = self.run(&format!(
            "SELECT column_name, data_type, is_nullable FROM {}.columns \
             WHERE table_schema = {} AND table_name = {} ORDER BY ordinal_position",
            self.information_schema(),
            self.schema_sql(),
            quote_str(&name.to_lowercase())
        ))?;
        if rows.is_empty() {
            return Err(Error::Other(format!("trino: no table {name:?}")));
        }
        let fields = rows
            .iter()
            .map(|r| match (&r[0], &r[1]) {
                (Value::String(col), Value::String(ty)) => {
                    let mut field = Field::new(col, parse_type(ty));
                    field.nullable = r[2] != Value::from("NO");
                    Ok(field)
                }
                other => Err(Error::Other(format!("trino: unexpected information_schema.columns row {other:?}"))),
            })
            .collect::<Result<Vec<_>>>()?;
        Ok(Table::named_in(&self.namespace, name, Schema::new(fields)))
    }

    fn list_tables(&self) -> Result<Vec<String>> {
        self.strings(&format!(
            "SELECT table_name FROM {}.tables WHERE table_schema = {} ORDER BY table_name",
            self.information_schema(),
            self.schema_sql()
        ))
    }
}
