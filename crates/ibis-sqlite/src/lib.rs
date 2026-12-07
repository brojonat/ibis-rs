//! SQLite backend for ibis-rs.
//!
//! Two tools close the gap between SQLite and the Ibis semantics:
//!
//! - **Polyfills**: Rust implementations of functions SQLite lacks
//!   (`REVERSE`, `REPEAT`, `LPAD`, `REGEXP_*`, `STDDEV_SAMP`, ...), registered
//!   on the connection so the default SQL from `ibis-sql` runs unchanged.
//! - **Dialect overrides** where SQLite's *meaning* differs: LIKE is
//!   case-insensitive, dates are text, booleans are integers.
//!
//! Results are converted from SQLite's dynamic values to the Ibis output
//! schema. Column types round-trip through declared type names (`BOOLEAN`,
//! `TIMESTAMP`, ...), as Ibis's own SQLite backend does.

mod polyfill;

use std::sync::Mutex;

use arrow_array::RecordBatch;
use ibis_core::convert::{batch_to_rows, format_date, format_timestamp, rows_to_batch};
use ibis_core::{
    AggFunc, AggOptions, Backend, BinaryOp, DataType, Error, Expr, Field, Func, Result, Schema, Table, Value,
};
use ibis_sql::{Dialect, ExprCompiler, SqlClient, Target, compile, quote_str};
/// The rusqlite this crate is built with, for the connection given to
/// [`Sqlite::new`].
pub use rusqlite;
use rusqlite::Connection;
use rusqlite::types::Value as SqlValue;

pub struct SqliteDialect;

/// SQL LIKE pattern -> GLOB pattern (GLOB is case-sensitive, like Ibis's LIKE).
fn like_to_glob(p: &str) -> String {
    let mut out = String::new();
    for c in p.chars() {
        match c {
            '%' => out.push('*'),
            '_' => out.push('?'),
            '*' => out.push_str("[*]"),
            '?' => out.push_str("[?]"),
            '[' => out.push_str("[[]"),
            c => out.push(c),
        }
    }
    out
}

impl Dialect for SqliteDialect {
    fn has_rowid(&self) -> bool {
        true
    }

    fn name(&self) -> &str {
        "sqlite"
    }
    // A database is a file that is attached, `main` being the one opened;
    // no statement creates one.
    fn database_keyword(&self) -> Option<&'static str> {
        None
    }
    fn current_database_query(&self) -> &'static str {
        "SELECT 'main'"
    }
    fn list_databases_query(&self, _catalog: Option<&str>) -> String {
        "SELECT name FROM pragma_database_list ORDER BY seq".into()
    }
    fn version_query(&self) -> &'static str {
        "SELECT sqlite_version() AS version"
    }

    /// Declared types: chosen so SQLite's affinity rules store values sensibly
    /// *and* the name round-trips to the Ibis type in `Sqlite::table`.
    fn type_name(&self, t: &DataType) -> Result<String> {
        Ok(match t {
            DataType::Float64 => "DOUBLE".into(),
            DataType::Float32 => "FLOAT".into(),
            DataType::String | DataType::Uuid | DataType::MacAddr | DataType::Inet | DataType::Json => "TEXT".into(),
            DataType::Timestamp { .. } => "TIMESTAMP".into(),
            t if t.is_integer() || matches!(t, DataType::Boolean | DataType::Date | DataType::Binary) => {
                ibis_sql::default_type_name("sqlite", t)?
            }
            t => ibis_sql::default_type_name("sqlite", t)?,
        })
    }

    /// No TRUNCATE.
    fn truncate_table(&self, name: &str) -> String {
        format!("DELETE FROM {name}")
    }

    fn literal(&self, v: &Value, _t: &DataType) -> Result<Option<String>> {
        Ok(match v {
            Value::Bool(b) => Some((*b as i32).to_string()),
            // SQLite has no NaN (it becomes NULL); infinities are out-of-range literals
            Value::Float(f) if f.is_nan() => Some("NULL".into()),
            Value::Float(f) if f.is_infinite() => Some(if *f > 0.0 { "9e999" } else { "-9e999" }.into()),
            Value::Date(d) => Some(quote_str(&format_date(*d))),
            Value::Timestamp(t) => Some(quote_str(&format_timestamp(*t))),
            // a time of day is its text, like a date
            Value::Time(t) => Some(quote_str(&ibis_core::convert::format_time(*t))),
            _ => None,
        })
    }

    fn cast(&self, c: &ExprCompiler, e: &Expr, to: &DataType) -> Result<Option<String>> {
        let x = c.sql(e)?;
        Ok(match to {
            DataType::Date => Some(format!("DATE({x})")),
            // TIME drops what follows the seconds: the clock normalized,
            // the fraction as written
            DataType::Time => Some(format!(
                "CASE WHEN INSTR({x}, '.') > 0 THEN TIME({x}) || SUBSTR({x}, INSTR({x}, '.')) ELSE TIME({x}) END"
            )),
            DataType::Timestamp { .. } => match c.dtype(e)? {
                DataType::Timestamp { .. } => Some(x),
                // DATETIME drops what follows the seconds, and `subsec` keeps three
                // digits of it: the seconds normalized, the fraction as written
                DataType::String => Some(format!(
                    "CASE WHEN INSTR({x}, '.') > 0 \
                     THEN STRFTIME('%Y-%m-%d %H:%M:%S', {x}) || SUBSTR({x}, INSTR({x}, '.')) \
                     ELSE DATETIME({x}) END"
                )),
                _ => Some(format!("DATETIME({x})")),
            },
            DataType::Boolean => Some(format!("(CAST({x} AS INTEGER) <> 0)")),
            DataType::String => Some(format!("CAST({x} AS TEXT)")),
            DataType::Float32 | DataType::Float64 => Some(format!("CAST({x} AS REAL)")),
            t if t.is_integer() => Some(format!("CAST({x} AS INTEGER)")),
            _ => None,
        })
    }

    fn supports_intersect_except_all(&self) -> bool {
        false
    }

    /// SQLite has no bare OFFSET: `LIMIT -1` means no limit.
    fn limit_offset(&self, limit: Option<u64>, offset: u64) -> String {
        match (limit, offset) {
            (None, 0) => String::new(),
            (None, o) => format!(" LIMIT -1 OFFSET {o}"),
            (Some(n), 0) => format!(" LIMIT {n}"),
            (Some(n), o) => format!(" LIMIT {n} OFFSET {o}"),
        }
    }

    fn binary(&self, c: &ExprCompiler, op: BinaryOp, l: &Expr, r: &Expr) -> Result<Option<String>> {
        // SQLite gives NULL for x / 0. Ibis's `/` follows IEEE 754; SQLite has
        // infinities but no NaN, so 0 / 0 stays NULL.
        if op == BinaryOp::Div
            && !matches!(r, Expr::Literal(v, _) if !matches!(v, Value::Int(0)) && *v != Value::Float(0.0))
        {
            let (ls, rs) = (c.sql(l)?, c.sql(r)?);
            return Ok(Some(format!(
                "CASE WHEN {rs} = 0 THEN CASE WHEN {ls} > 0 THEN 9e999 WHEN {ls} < 0 THEN -9e999 END \
                 ELSE CAST({ls} AS REAL) / {rs} END"
            )));
        }
        // `%` on REAL operands truncates them to integers in SQLite.
        if op == BinaryOp::Mod && (c.dtype(l)?.is_floating() || c.dtype(r)?.is_floating()) {
            return Ok(Some(format!("FMOD({}, {})", c.sql(l)?, c.sql(r)?)));
        }
        Ok(None)
    }

    fn func(&self, c: &ExprCompiler, f: Func, args: &[Expr]) -> Result<Option<String>> {
        let a = |i: usize| c.sql(&args[i]);
        let extract = |fmt: &str| -> Result<Option<String>> {
            Ok(Some(format!("CAST(STRFTIME('{fmt}', {}) AS INTEGER)", a(0)?)))
        };
        Ok(match f {
            // in UTC, whatever zone the session is in
            Func::Now => Some("STRFTIME('%Y-%m-%d %H:%M:%f', 'now')".into()),
            Func::Today => Some("DATE('now')".into()),
            // a function this crate registers on the connection (polyfill.rs)
            Func::StringToTimestamp => Some(format!("ibis_strptime({}, {})", a(0)?, a(1)?)),
            Func::StringToDate => Some(format!("DATE(ibis_strptime({}, {}))", a(0)?, a(1)?)),
            Func::StringToTime => Some(format!("TIME(ibis_strptime({}, {}))", a(0)?, a(1)?)),
            Func::TimeFromHms => Some(format!("TIME(PRINTF('%02d:%02d:%02d', {}, {}, {}))", a(0)?, a(1)?, a(2)?)),
            Func::IsoYear => extract("%G")?,
            Func::EpochSeconds => extract("%s")?,
            Func::Like | Func::ILike => {
                let Expr::Literal(Value::String(p), _) = &args[1] else {
                    return Err(Error::Unsupported {
                        backend: "sqlite".into(),
                        op: "LIKE with a non-literal pattern".into(),
                    });
                };
                if f == Func::Like {
                    Some(format!("({} GLOB {})", a(0)?, quote_str(&like_to_glob(p))))
                } else {
                    Some(format!("(LOWER({}) LIKE LOWER({}))", a(0)?, a(1)?))
                }
            }
            // SQLite stores NaN as NULL, so there is nothing to test for
            Func::IsNan => return Err(Error::Unsupported { backend: "sqlite".into(), op: "isnan".into() }),
            Func::Ascii => Some(format!("UNICODE({})", a(0)?)),
            Func::Right => Some(format!("SUBSTR({}, -({}))", a(0)?, a(1)?)),
            Func::Year => extract("%Y")?,
            Func::Month => extract("%m")?,
            Func::Day => extract("%d")?,
            Func::Hour => extract("%H")?,
            Func::Minute => extract("%M")?,
            Func::Second => extract("%S")?,
            Func::DayOfWeekIndex => Some(format!("((CAST(STRFTIME('%w', {}) AS INTEGER) + 6) % 7)", a(0)?)),
            // no XOR: the bits in either, less the bits in both
            Func::BitwiseXor => {
                let (x, y) = (a(0)?, a(1)?);
                Some(format!("(({x} | {y}) - ({x} & {y}))"))
            }
            Func::BitwiseLeftShift => Some(format!("({} << {})", a(0)?, a(1)?)),
            Func::BitwiseRightShift => Some(format!("({} >> {})", a(0)?, a(1)?)),
            // No UUID function: 122 random bits as hex, with the version (4)
            // and the variant (8, 9, a or b) where a random UUID has them.
            Func::Uuid => Some(
                "LOWER(PRINTF('%s-%s-4%s-%s%s-%s', HEX(RANDOMBLOB(4)), HEX(RANDOMBLOB(2)), \
                 SUBSTR(HEX(RANDOMBLOB(2)), 2), SUBSTR('89ab', 1 + ABS(RANDOM() % 4), 1), \
                 SUBSTR(HEX(RANDOMBLOB(2)), 2), HEX(RANDOMBLOB(6))))"
                    .into(),
            ),
            // no URL functions: one in Rust (polyfill.rs), the part by name
            Func::UrlProtocol => Some(format!("IBIS_URL_PART({}, 'protocol')", a(0)?)),
            Func::UrlAuthority => Some(format!("IBIS_URL_PART({}, 'authority')", a(0)?)),
            Func::UrlUserinfo => Some(format!("IBIS_URL_PART({}, 'userinfo')", a(0)?)),
            Func::UrlHost => Some(format!("IBIS_URL_PART({}, 'host')", a(0)?)),
            Func::UrlFile => Some(format!("IBIS_URL_PART({}, 'file')", a(0)?)),
            Func::UrlPath => Some(format!("IBIS_URL_PART({}, 'path')", a(0)?)),
            Func::UrlQuery if args.len() == 2 => Some(format!("IBIS_URL_PART({}, 'query', {})", a(0)?, a(1)?)),
            Func::UrlQuery => Some(format!("IBIS_URL_PART({}, 'query')", a(0)?)),
            Func::UrlFragment => Some(format!("IBIS_URL_PART({}, 'fragment')", a(0)?)),
            // RANDOM() is any int64: 53 of its bits make a float in [0, 1)
            Func::Random => Some("((RANDOM() & 9007199254740991) / 9007199254740992.0)".into()),
            // no GREATEST: the scalar MAX. A longer string is left whole.
            Func::LPad => Some(format!("LPAD({x}, MAX(LENGTH({x}), {}), {})", a(1)?, a(2)?, x = a(0)?)),
            Func::RPad => Some(format!("RPAD({x}, MAX(LENGTH({x}), {}), {})", a(1)?, a(2)?, x = a(0)?)),
            // no arrays to split into or join from
            Func::StringSplit | Func::RegexSplit | Func::ArrayStringJoin => {
                return Err(Error::Unsupported { backend: "sqlite".into(), op: format!("{f:?}") });
            }
            // functions this crate registers on the connection (polyfill.rs)
            Func::Translate => Some(format!("ibis_translate({}, {}, {})", a(0)?, a(1)?, a(2)?)),
            Func::Levenshtein => Some(format!("ibis_levenshtein({}, {})", a(0)?, a(1)?)),
            // JSON is text; `->>` gives a scalar as an SQL value. No arrays or maps to turn a document into.
            Func::JsonUnwrap => {
                let x = a(0)?;
                let (kinds, value) = match ibis_core::expr::type_arg(&args[1])? {
                    DataType::String => ("'text'", format!("({x} ->> '$')")),
                    DataType::Int64 => ("'integer'", format!("CAST({x} ->> '$' AS INTEGER)")),
                    DataType::Float64 => ("'integer', 'real'", format!("CAST({x} ->> '$' AS REAL)")),
                    _ => ("'true', 'false'", format!("({x} ->> '$')")),
                };
                Some(format!("CASE WHEN JSON_TYPE({x}) IN ({kinds}) THEN {value} END"))
            }
            Func::JsonToMap | Func::JsonToArray => {
                return Err(Error::Unsupported {
                    backend: "sqlite".into(),
                    op: "a JSON document as a map or an array".into(),
                });
            }
            Func::Upper => Some(format!("ibis_upper({})", a(0)?)),
            Func::Lower => Some(format!("ibis_lower({})", a(0)?)),
            Func::IdenticalTo => Some(format!("({} IS {})", a(0)?, a(1)?)),
            // CAST gives 0 for text that is no number, and there is no SHA-256
            Func::TryCast | Func::HexDigest | Func::HashBytes => {
                return Err(Error::Unsupported { backend: "sqlite".into(), op: format!("{f:?}") });
            }
            // a function this crate registers on the connection (polyfill.rs)
            Func::Hash => Some(format!("ibis_hash({})", a(0)?)),
            Func::IsInf => Some(format!("(ABS({}) = 9e999)", a(0)?)),
            Func::Radians => Some(format!("({} * 0.017453292519943295)", a(0)?)),
            Func::Degrees => Some(format!("({} * 57.29577951308232)", a(0)?)),
            // SQLite's scalar MIN/MAX: NULL if any argument is NULL
            Func::Least => {
                Some(format!("MIN({})", args.iter().map(|x| c.sql(x)).collect::<Result<Vec<_>>>()?.join(", ")))
            }
            Func::Greatest => {
                Some(format!("MAX({})", args.iter().map(|x| c.sql(x)).collect::<Result<Vec<_>>>()?.join(", ")))
            }
            Func::Clip => {
                let open = |e: &Expr| matches!(e, Expr::Literal(Value::Null, _));
                let x = a(0)?;
                let mut s = x.clone();
                if !open(&args[1]) {
                    s = format!("MAX({s}, {})", a(1)?);
                }
                if !open(&args[2]) {
                    s = format!("MIN({s}, {})", a(2)?);
                }
                Some(format!("CASE WHEN {x} IS NULL THEN NULL ELSE {s} END"))
            }
            Func::DayOfYear => extract("%j")?,
            Func::WeekOfYear => extract("%V")?,
            Func::Quarter => Some(format!("((CAST(STRFTIME('%m', {}) AS INTEGER) + 2) / 3)", a(0)?)),
            // Timestamps are ISO text; STRFTIME's %f rounds to milliseconds,
            // so read the fraction's digits instead.
            Func::Microsecond | Func::Millisecond => {
                let x = a(0)?;
                let micros = format!(
                    "CASE WHEN INSTR({x}, '.') > 0 \
                     THEN CAST(SUBSTR(SUBSTR({x}, INSTR({x}, '.') + 1) || '000000', 1, 6) AS INTEGER) ELSE 0 END"
                );
                Some(if f == Func::Microsecond { format!("({micros})") } else { format!("(({micros}) / 1000)") })
            }
            Func::DayOfWeekName => Some(format!(
                "CASE STRFTIME('%w', {}) WHEN '0' THEN 'Sunday' WHEN '1' THEN 'Monday' WHEN '2' THEN 'Tuesday' \
                 WHEN '3' THEN 'Wednesday' WHEN '4' THEN 'Thursday' WHEN '5' THEN 'Friday' WHEN '6' THEN 'Saturday' END",
                a(0)?
            )),
            Func::Strftime => Some(format!("STRFTIME({}, {})", a(1)?, a(0)?)),
            Func::DateFromYmd => Some(format!("DATE(PRINTF('%04d-%02d-%02d', {}, {}, {}))", a(0)?, a(1)?, a(2)?)),
            Func::TimestampFromYmdhms => Some(format!(
                "DATETIME(PRINTF('%04d-%02d-%02d %02d:%02d:%02d', {}, {}, {}, {}, {}, {}))",
                a(0)?,
                a(1)?,
                a(2)?,
                a(3)?,
                a(4)?,
                a(5)?
            )),
            Func::Truncate => {
                let x = a(0)?;
                let s = match ExprCompiler::lit_str(&args[1]) {
                    Some("Y") => format!("DATETIME({x}, 'start of year')"),
                    Some("Q") => format!(
                        "DATETIME(STRFTIME('%Y', {x}) || '-' || \
                         PRINTF('%02d', ((CAST(STRFTIME('%m', {x}) AS INTEGER) - 1) / 3) * 3 + 1) || '-01')"
                    ),
                    Some("M") => format!("DATETIME({x}, 'start of month')"),
                    // back to Monday
                    Some("W") => format!(
                        "DATETIME({x}, 'start of day', '-' || ((CAST(STRFTIME('%w', {x}) AS INTEGER) + 6) % 7) || ' days')"
                    ),
                    Some("D") => format!("DATETIME({x}, 'start of day')"),
                    Some("h") => format!("STRFTIME('%Y-%m-%d %H:00:00', {x})"),
                    Some("m") => format!("STRFTIME('%Y-%m-%d %H:%M:00', {x})"),
                    Some("s") => format!("STRFTIME('%Y-%m-%d %H:%M:%S', {x})"),
                    Some("ms") => format!("STRFTIME('%Y-%m-%d %H:%M:%f', {x})"),
                    Some("us") => x,
                    _ => return Err(Error::Unsupported { backend: "sqlite".into(), op: "truncate unit".into() }),
                };
                Some(if c.dtype(&args[0])? == DataType::Date { format!("DATE({s})") } else { s })
            }
            _ => None,
        })
    }

    /// `COUNT(DISTINCT ...)` takes one argument.
    fn count_distinct_rows(&self, _: &[String], _: Option<&str>, _: &str) -> Result<Option<String>> {
        Ok(None)
    }
    fn agg(&self, c: &ExprCompiler, f: AggFunc, arg: Option<&Expr>, filter: &str) -> Result<Option<String>> {
        Ok(match (f, arg) {
            (AggFunc::Any, Some(x)) => Some(format!("(MAX({}){filter} <> 0)", c.sql(x)?)),
            (AggFunc::All, Some(x)) => Some(format!("(MIN({}){filter} <> 0)", c.sql(x)?)),
            (AggFunc::ApproxCountDistinct, Some(x)) => Some(format!("COUNT(DISTINCT {}){filter}", c.sql(x)?)),
            // aggregates this crate registers on the connection (polyfill.rs)
            (AggFunc::Mode, Some(x)) => c.call_agg("ibis_mode", x, filter)?,
            (AggFunc::BitAnd, Some(x)) => c.call_agg("ibis_bit_and", x, filter)?,
            (AggFunc::BitOr, Some(x)) => c.call_agg("ibis_bit_or", x, filter)?,
            (AggFunc::BitXor, Some(x)) => c.call_agg("ibis_bit_xor", x, filter)?,
            (AggFunc::First | AggFunc::Arbitrary, Some(x)) => c.call_agg("ibis_first", x, filter)?,
            (AggFunc::Last, Some(x)) => c.call_agg("ibis_last", x, filter)?,
            // no arrays to gather values into
            (AggFunc::Collect, _) => return Err(Error::Unsupported { backend: "sqlite".into(), op: "collect".into() }),
            _ => None,
        })
    }

    /// Months from the calendar fields, the rest from the seconds between
    /// the two (`UNIXEPOCH`, SQLite 3.38).
    fn date_diff(&self, unit: ibis_core::IntervalUnit, start: &str, end: &str) -> Result<Option<String>> {
        use ibis_core::IntervalUnit::*;
        let field = |fmt: &str, x: &str| format!("CAST(STRFTIME('{fmt}', {x}) AS INTEGER)");
        let months = format!(
            "(({} - {}) * 12 + {} - {})",
            field("%Y", end),
            field("%Y", start),
            field("%m", end),
            field("%m", start)
        );
        let seconds = format!("(UNIXEPOCH({end}) - UNIXEPOCH({start}))");
        Ok(Some(match unit {
            Year => format!("({months} / 12)"),
            Quarter => format!("({months} / 3)"),
            Month => months,
            Week => format!("({seconds} / 604800)"),
            Day => format!("({seconds} / 86400)"),
            Hour => format!("({seconds} / 3600)"),
            Minute => format!("({seconds} / 60)"),
            Second => seconds,
            Millisecond => format!("CAST(ROUND((JULIANDAY({end}) - JULIANDAY({start})) * 86400000) AS INTEGER)"),
            _ => {
                return Err(Error::Unsupported {
                    backend: "sqlite".into(),
                    op: "a delta finer than milliseconds".into(),
                });
            }
        }))
    }
    /// Timestamps are text: the seconds through `STRFTIME`, and the six
    /// digits after them written out (`subsec` stops at three).
    fn timestamp_from_micros(&self, micros: &str) -> Result<Option<String>> {
        let within = format!("((({micros}) % 1000000 + 1000000) % 1000000)");
        let seconds = format!("(({micros}) - {within}) / 1000000");
        Ok(Some(format!("(STRFTIME('%Y-%m-%d %H:%M:%S', {seconds}, 'unixepoch') || '.' || PRINTF('%06d', {within}))")))
    }
    /// No intervals: `DATETIME` and `DATE` take modifiers, `'+4 day'`.
    /// `floor` (SQLite 3.46) keeps January 31 plus a month in February;
    /// `subsec` keeps the milliseconds, which is as fine as SQLite reads.
    fn date_shift(
        &self,
        c: &ExprCompiler,
        moment: &str,
        t: &DataType,
        step: &ibis_core::Shift,
    ) -> Result<Option<String>> {
        use ibis_core::IntervalUnit::*;
        let unsupported = |op: &str| Err(Error::Unsupported { backend: "sqlite".into(), op: op.into() });
        let (name, floor) = match step.unit {
            Year => ("year", ", 'floor'"),
            Month => ("month", ", 'floor'"),
            Day => ("day", ""),
            Hour => ("hour", ""),
            Minute => ("minute", ""),
            Second | Millisecond => ("second", ""),
            _ => return unsupported("an interval finer than a millisecond"),
        };
        let thousandths = step.unit == Millisecond;
        let modifier = match (step.literal(), thousandths) {
            (Some(n), false) => format!("'{:+} {name}'", if step.back { -n } else { n }),
            (Some(n), true) => format!("'{:+.3} {name}'", if step.back { -n } else { n } as f64 / 1000.0),
            (None, _) => {
                let sign = if step.back { "-" } else { "" };
                let count = c.sql(&step.count)?;
                match thousandths {
                    true => format!("PRINTF('%+.3f {name}', {sign}({count}) / 1000.0)"),
                    false => format!("PRINTF('%+d {name}', {sign}({count}))"),
                }
            }
        };
        Ok(Some(match t {
            DataType::Date => format!("DATE({moment}, {modifier}{floor})"),
            _ => format!("DATETIME({moment}, {modifier}{floor}, 'subsec')"),
        }))
    }
    fn reduction(
        &self,
        c: &ExprCompiler,
        f: AggFunc,
        arg: &Expr,
        options: &AggOptions,
        tail: &str,
    ) -> Result<Option<String>> {
        if f == AggFunc::GroupConcat {
            c.unordered(options, "group_concat")?;
            return Ok(Some(format!("GROUP_CONCAT({}, {}){tail}", c.sql(arg)?, c.sql(&options.args[0])?)));
        }
        // aggregates this crate registers on the connection (polyfill.rs)
        let name = match (f, options.include_null) {
            (AggFunc::ArgMin, _) => "ibis_argmin",
            (AggFunc::ArgMax, _) => "ibis_argmax",
            (AggFunc::First, false) => "ibis_first",
            (AggFunc::First, true) => "ibis_first_null",
            (AggFunc::Last, false) => "ibis_last",
            (AggFunc::Last, true) => "ibis_last_null",
            _ => return Ok(None),
        };
        if let AggFunc::First | AggFunc::Last = f {
            return Ok(Some(format!("{name}({}){tail}", c.ordered(arg, options)?)));
        }
        Ok(Some(format!("{name}({}, {}){tail}", c.sql(arg)?, c.sql(&options.args[0])?)))
    }
}

pub struct Sqlite {
    conn: Mutex<Connection>,
    dialect: SqliteDialect,
}

fn exec_err(sql: &str, e: rusqlite::Error) -> Error {
    Error::Execution { backend: "sqlite".into(), sql: sql.into(), message: e.to_string() }
}

/// Declared column type -> Ibis type (inverse of `SqliteDialect::type_name`,
/// plus SQLite's own affinity rules for tables we didn't create).
fn parse_declared(decl: &str) -> DataType {
    let d = decl.to_ascii_uppercase();
    match d.as_str() {
        "BOOLEAN" => DataType::Boolean,
        "TINYINT" => DataType::Int8,
        "SMALLINT" => DataType::Int16,
        "INTEGER" => DataType::Int32,
        "BIGINT" | "INT" => DataType::Int64,
        "FLOAT" | "REAL" => DataType::Float32,
        "DOUBLE" => DataType::Float64,
        "DATE" => DataType::Date,
        "TIME" => DataType::Time,
        "TIMESTAMP" | "DATETIME" => DataType::Timestamp { tz: None, scale: 6 },
        "BLOB" => DataType::Binary,
        // DECIMAL(p, s): the name `type_name` gives a decimal
        d if d.starts_with("DECIMAL(") || d.starts_with("NUMERIC(") => {
            d.to_ascii_lowercase().replacen("numeric", "decimal", 1).parse().unwrap_or(DataType::Float64)
        }
        "DECIMAL" | "NUMERIC" => DataType::Float64,
        d if d.contains("INT") => DataType::Int64,
        d if d.contains("CHAR") || d.contains("CLOB") || d.contains("TEXT") => DataType::String,
        d if d.contains("REAL") || d.contains("FLOA") || d.contains("DOUB") => DataType::Float64,
        _ => DataType::String,
    }
}

fn to_sql_value(v: Value) -> SqlValue {
    match v {
        Value::Null => SqlValue::Null,
        Value::Bool(b) => SqlValue::Integer(b as i64),
        Value::Int(i) => SqlValue::Integer(i),
        Value::Float(f) => SqlValue::Real(f),
        Value::String(s) => SqlValue::Text(s),
        Value::Binary(b) => SqlValue::Blob(b),
        Value::Date(d) => SqlValue::Text(format_date(d)),
        Value::Timestamp(t) => SqlValue::Text(format_timestamp(t)),
        Value::Time(t) => SqlValue::Text(ibis_core::convert::format_time(t)),
        // no nested types; `create_table` refuses them before a value gets here
        other @ (Value::Array(_) | Value::Struct(_) | Value::Map(_)) => SqlValue::Text(format!("{other:?}")),
    }
}

fn from_sql_value(v: SqlValue) -> Value {
    match v {
        SqlValue::Null => Value::Null,
        SqlValue::Integer(i) => Value::Int(i),
        SqlValue::Real(f) => Value::Float(f),
        SqlValue::Text(s) => Value::String(s),
        SqlValue::Blob(b) => Value::Binary(b),
    }
}

impl Sqlite {
    /// A backend on a connection that is already open (Ibis
    /// `from_connection`). The functions SQLite lacks are registered on it.
    pub fn new(conn: Connection) -> Result<Self> {
        polyfill::register(&conn).map_err(|e| exec_err("<register polyfills>", e))?;
        Ok(Sqlite { conn: Mutex::new(conn), dialect: SqliteDialect })
    }

    pub fn open_in_memory() -> Result<Self> {
        Self::new(Connection::open_in_memory().map_err(|e| exec_err("<open>", e))?)
    }

    pub fn open(path: &str) -> Result<Self> {
        Self::new(Connection::open(path).map_err(|e| exec_err("<open>", e))?)
    }

    /// Run SQL, returning dynamically typed rows.
    pub fn raw_sql(&self, sql: &str) -> Result<Vec<Vec<Value>>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(sql).map_err(|e| exec_err(sql, e))?;
        let n = stmt.column_count();
        let rows = stmt
            .query_map([], |r| (0..n).map(|i| r.get::<_, SqlValue>(i).map(from_sql_value)).collect())
            .map_err(|e| exec_err(sql, e))?;
        rows.collect::<std::result::Result<_, _>>().map_err(|e| exec_err(sql, e))
    }
}

impl SqlClient for Sqlite {
    fn dialect(&self) -> &dyn Dialect {
        &self.dialect
    }

    fn statement(&self, sql: &str) -> Result<()> {
        self.conn.lock().unwrap().execute_batch(sql).map_err(|e| exec_err(sql, e))
    }

    fn load(&self, to: &Target, schema: &Schema, data: &[RecordBatch]) -> Result<()> {
        let q = to.into_sql(&self.dialect, schema)?;
        let mut conn = self.conn.lock().unwrap();
        let tx = conn.transaction().map_err(|e| exec_err("BEGIN", e))?;
        let placeholders = vec!["?"; schema.len()].join(", ");
        let ins = format!("INSERT INTO {q} VALUES ({placeholders})");
        {
            let mut stmt = tx.prepare(&ins).map_err(|e| exec_err(&ins, e))?;
            for b in data {
                for row in batch_to_rows(b)? {
                    let vals: Vec<SqlValue> = row.into_iter().map(to_sql_value).collect();
                    stmt.execute(rusqlite::params_from_iter(vals)).map_err(|e| exec_err(&ins, e))?;
                }
            }
        }
        tx.commit().map_err(|e| exec_err("COMMIT", e))
    }
}

impl Backend for Sqlite {
    ibis_sql::sql_client_methods!();
    fn name(&self) -> &str {
        "sqlite"
    }

    fn compile(&self, table: &Table) -> Result<String> {
        compile(&self.dialect, table)
    }

    fn execute(&self, table: &Table) -> Result<Vec<RecordBatch>> {
        ibis_sql::ddl::with_memtables(self, table, |table| {
            let sql = self.compile(table)?;
            let rows = self.raw_sql(&sql)?;
            Ok(vec![rows_to_batch(table.schema(), &rows)?])
        })
    }

    fn table(&self, name: &str) -> Result<Table> {
        let sql = format!("SELECT name, type, \"notnull\" FROM pragma_table_info({})", quote_str(name));
        let rows = self.raw_sql(&sql)?;
        if rows.is_empty() {
            return Err(Error::Other(format!("sqlite: no table {name:?}")));
        }
        let mut fields = rows
            .into_iter()
            .map(|r| match (&r[0], &r[1]) {
                (Value::String(n), Value::String(t)) => {
                    let mut field = Field::new(n, parse_declared(t));
                    field.nullable = r[2] != Value::Int(1);
                    Ok((field, t.is_empty()))
                }
                other => Err(Error::Other(format!("unexpected table_info row {other:?}"))),
            })
            .collect::<Result<Vec<_>>>()?;
        // A column of a view that is an expression has no declared type:
        // it gets the type of its value in the first row (as in Ibis).
        let q = |n: &str| self.dialect.quote_ident(n);
        let untyped: Vec<String> =
            fields.iter().filter(|(_, untyped)| *untyped).map(|(f, _)| format!("typeof({})", q(&f.name))).collect();
        if !untyped.is_empty() {
            let first = self.raw_sql(&format!("SELECT {} FROM {} LIMIT 1", untyped.join(", "), q(name)))?;
            let mut types = first.into_iter().next().unwrap_or_default().into_iter();
            for (field, _) in fields.iter_mut().filter(|(_, untyped)| *untyped) {
                field.dtype = match types.next() {
                    Some(Value::String(t)) if t == "integer" => DataType::Int64,
                    Some(Value::String(t)) if t == "real" => DataType::Float64,
                    Some(Value::String(t)) if t == "blob" => DataType::Binary,
                    _ => DataType::String,
                };
            }
        }
        let fields = fields.into_iter().map(|(field, _)| field).collect();
        Ok(Table::named(name, Schema::new(fields)))
    }

    fn list_tables(&self) -> Result<Vec<String>> {
        let rows = self.raw_sql("SELECT name FROM sqlite_master WHERE type IN ('table', 'view') ORDER BY 1")?;
        Ok(rows
            .into_iter()
            .filter_map(|r| match r.into_iter().next() {
                Some(Value::String(s)) => Some(s),
                _ => None,
            })
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use ibis_core::prelude::*;

    use super::*;

    #[test]
    fn like_is_case_sensitive_like_ibis() {
        assert_eq!(like_to_glob("6%_x*"), "6*?x[*]");
    }

    #[test]
    fn registered_aggregates_pass_over_nulls() {
        let con = Sqlite::open_in_memory().unwrap();
        let schema = Schema::of(&[("g", DataType::Int64), ("x", DataType::Int64)]);
        let row = |g: i64, x: Option<i64>| vec![Value::Int(g), x.map_or(Value::Null, Value::Int)];
        // group 1: a NULL at each end, 5 and 3 twice each (5 met first); group 2: only NULLs
        let rows = [row(1, None), row(1, Some(5)), row(1, Some(3)), row(1, Some(3)), row(1, Some(5)), row(1, Some(6))];
        let rows: Vec<_> = rows.into_iter().chain([row(1, None), row(2, None)]).collect();
        con.create_table("t", &[rows_to_batch(&schema, &rows).unwrap()]).unwrap();
        let x = || col("x");
        // argmin by -x is the largest x; of the two 3s, argmax by -x is either
        let reductions = [x().first(), x().last(), x().mode(), x().bit_and(), x().bit_or(), x().bit_xor()];
        let reductions = reductions.into_iter().chain([x().argmin(-x()), (x() * 10).argmax(-x())]);
        let named = reductions.into_iter().enumerate().map(|(i, e)| e.name(&format!("c{i}")));
        let q = con.table("t").unwrap().group_by(["g"]).agg(named).unwrap().order_by(["g"]).unwrap();
        let got = batch_to_rows(&con.execute(&q).unwrap()[0]).unwrap();
        let ints = |v: [i64; 9]| v.map(Value::Int).to_vec();
        // of 5, 3, 3, 5, 6: AND 0, OR 7, XOR 6
        assert_eq!(got[0], ints([1, 5, 6, 5, 0, 7, 6, 6, 30]));
        assert_eq!(got[1][1..], vec![Value::Null; 8]);
        // text read by a pattern: a function this crate registers
        let read = con.sql("SELECT ibis_strptime('11/01/10', '%m/%d/%y') AS a, ibis_strptime('x', '%m/%d/%y') AS b");
        let got = batch_to_rows(&con.execute(&read.unwrap()).unwrap()[0]).unwrap();
        assert_eq!(got[0], [Value::from("2010-11-01 00:00:00"), Value::Null]);
        // read in an order (SQLite 3.44 and later), NULLs passed over or kept
        let by_x = || [x().desc()];
        let ends =
            [x().first().order_by(by_x()), x().last().order_by(by_x()), x().last().order_by(by_x()).include_null()];
        let named = ends.into_iter().enumerate().map(|(i, e)| e.name(&format!("c{i}")));
        let q = con.table("t").unwrap().filter([col("g").eq(1)]).unwrap().aggregate(named).unwrap();
        let got = batch_to_rows(&con.execute(&q).unwrap()[0]).unwrap();
        assert_eq!(got[0], [Value::Int(6), Value::Int(3), Value::Null]);
    }

    #[test]
    fn end_to_end_with_polyfills_and_types() {
        let con = Sqlite::open_in_memory().unwrap();
        let schema = Schema::of(&[
            ("s", DataType::String),
            ("b", DataType::Boolean),
            ("ts", DataType::Timestamp { tz: None, scale: 6 }),
        ]);
        let rows = vec![
            vec![Value::from("Abc"), Value::Bool(true), Value::Timestamp(1_262_304_000_000_000)],
            vec![Value::from("abc"), Value::Bool(false), Value::Timestamp(1_262_390_400_000_000)],
        ];
        con.create_table("t", &[rows_to_batch(&schema, &rows).unwrap()]).unwrap();
        let t = con.table("t").unwrap();
        assert_eq!(t.schema(), &schema);
        let q = t
            .filter([col("s").like("A%")])
            .unwrap()
            .select([
                col("s").reverse().name("r"),
                col("s").lpad(5, "-").name("p"),
                col("ts").year().name("y"),
                col("b"),
            ])
            .unwrap();
        let out = batch_to_rows(&con.execute(&q).unwrap()[0]).unwrap();
        assert_eq!(out, vec![vec![Value::from("cbA"), Value::from("--Abc"), Value::Int(2010), Value::Bool(true)]]);
    }
}
