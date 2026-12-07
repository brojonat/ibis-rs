//! Ibis datatypes and schemas, and their mapping to Arrow.

use std::fmt;
use std::str::FromStr;
use std::sync::Arc;

use arrow_schema::{DataType as ArrowType, Field as ArrowField, Schema as ArrowSchema, TimeUnit};

use crate::error::{Result, invalid};

/// What an interval counts (Ibis `interval('D')`), largest first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum IntervalUnit {
    Year,
    Quarter,
    Month,
    Week,
    Day,
    Hour,
    Minute,
    Second,
    Millisecond,
    Microsecond,
    Nanosecond,
}

impl IntervalUnit {
    const SHORT: [(IntervalUnit, &'static str); 11] = [
        (IntervalUnit::Year, "Y"),
        (IntervalUnit::Quarter, "Q"),
        (IntervalUnit::Month, "M"),
        (IntervalUnit::Week, "W"),
        (IntervalUnit::Day, "D"),
        (IntervalUnit::Hour, "h"),
        (IntervalUnit::Minute, "m"),
        (IntervalUnit::Second, "s"),
        (IntervalUnit::Millisecond, "ms"),
        (IntervalUnit::Microsecond, "us"),
        (IntervalUnit::Nanosecond, "ns"),
    ];

    /// Ibis's letter for the unit: `Y`, `Q`, `M`, `W`, `D`, `h`, `m`, `s`, `ms`, `us`, `ns`.
    pub fn short(self) -> &'static str {
        Self::SHORT.iter().find(|(u, _)| *u == self).map_or("", |(_, s)| s)
    }

    /// A day or longer: what a date can be moved by.
    pub fn is_date(self) -> bool {
        self <= IntervalUnit::Day
    }

    /// The length of a week or a shorter unit in nanoseconds; a month has
    /// none.
    pub fn nanos(self) -> Option<i64> {
        Some(match self {
            IntervalUnit::Week => 604_800_000_000_000,
            IntervalUnit::Day => 86_400_000_000_000,
            IntervalUnit::Hour => 3_600_000_000_000,
            IntervalUnit::Minute => 60_000_000_000,
            IntervalUnit::Second => 1_000_000_000,
            IntervalUnit::Millisecond => 1_000_000,
            IntervalUnit::Microsecond => 1_000,
            IntervalUnit::Nanosecond => 1,
            _ => return None,
        })
    }

    /// The months in a year, a quarter and a month; the shorter units are
    /// not counted in months.
    pub fn months(self) -> Option<i64> {
        match self {
            IntervalUnit::Year => Some(12),
            IntervalUnit::Quarter => Some(3),
            IntervalUnit::Month => Some(1),
            _ => None,
        }
    }

    /// How many of the unit Arrow holds an interval of this unit in (see
    /// `DataType::to_arrow`) one of it is: a day is 86,400 seconds, a
    /// year 12 months, and a millisecond one millisecond.
    pub fn arrow_units(self) -> i64 {
        match self {
            IntervalUnit::Year => 12,
            IntervalUnit::Quarter => 3,
            IntervalUnit::Week => 604_800,
            IntervalUnit::Day => 86_400,
            IntervalUnit::Hour => 3_600,
            IntervalUnit::Minute => 60,
            _ => 1,
        }
    }
}

impl FromStr for IntervalUnit {
    type Err = crate::error::Error;

    fn from_str(s: &str) -> Result<IntervalUnit> {
        match Self::SHORT.iter().find(|(_, short)| *short == s) {
            Some((unit, _)) => Ok(*unit),
            None => invalid(format!("no interval unit {s:?}: one of Y, Q, M, W, D, h, m, s, ms, us, ns")),
        }
    }
}

/// Logical types, following Ibis's dtype names (`int32`, `float64`, `string`, ...).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum DataType {
    /// The type of an untyped NULL literal; unifies with anything.
    Null,
    Boolean,
    Int8,
    Int16,
    Int32,
    Int64,
    UInt8,
    UInt16,
    UInt32,
    UInt64,
    Float32,
    Float64,
    Decimal {
        precision: u8,
        scale: i8,
    },
    String,
    Binary,
    /// A universally unique identifier (Ibis `uuid`). Its values are text
    /// in the form `08f48812-7948-4718-96c7-27fa6a398db6`: a column of
    /// them in a result is an Arrow string column.
    Uuid,
    /// A hardware address, as text: `00:00:0A:BB:28:FC` (Ibis `macaddr`).
    MacAddr,
    /// An IPv4 or IPv6 address, as text: `127.0.0.1` (Ibis `inet`).
    Inet,
    /// A JSON document (Ibis `json`): an object, an array, a string, a
    /// number, a boolean or `null`. In a result it is the document's text.
    Json,
    Date,
    /// A time of day (Ibis `time`): microseconds since midnight.
    Time,
    /// Timestamp without (or with) a time zone, to `scale` digits of a
    /// second (Ibis `timestamp(scale)`). The scale is 6, microseconds,
    /// unless another is asked for ([`DataType::TIMESTAMP_SCALE`]); a
    /// `Value` holds microseconds whatever the scale, and a column of a
    /// scale past 6 is nanoseconds in Arrow.
    Timestamp {
        tz: Option<String>,
        scale: u8,
    },
    /// A count of units of time (Ibis `interval('D')`): what a timestamp
    /// or a date is moved by, and the difference of two of them. As a
    /// value it is that count, which a result holds as an Arrow duration
    /// (see `to_arrow`).
    Interval(IntervalUnit),
    /// A variable-length list of values of one type (Ibis `array<T>`).
    Array(Box<DataType>),
    /// Named fields, in order (Ibis `struct<a: T, b: U>`).
    Struct(Vec<(String, DataType)>),
    /// Keys of one type to values of another (Ibis `map<K, V>`).
    Map(Box<DataType>, Box<DataType>),
}

impl DataType {
    /// The scale of a timestamp when none is asked for: microseconds.
    pub const TIMESTAMP_SCALE: u8 = 6;

    /// `array<item>`
    pub fn array(item: DataType) -> DataType {
        DataType::Array(Box::new(item))
    }
    /// `map<key, value>`
    pub fn map(key: DataType, value: DataType) -> DataType {
        DataType::Map(Box::new(key), Box::new(value))
    }
    /// `struct<name: type, ...>`
    pub fn structure(fields: &[(&str, DataType)]) -> DataType {
        DataType::Struct(fields.iter().map(|(n, t)| (n.to_string(), t.clone())).collect())
    }
    pub fn is_nested(&self) -> bool {
        matches!(self, DataType::Array(_) | DataType::Struct(_) | DataType::Map(..))
    }
    /// The element type of an array.
    pub fn item(&self) -> Option<&DataType> {
        match self {
            DataType::Array(t) => Some(t),
            _ => None,
        }
    }
    /// The type of a struct's field.
    pub fn field(&self, name: &str) -> Option<&DataType> {
        match self {
            DataType::Struct(fields) => fields.iter().find(|(n, _)| n == name).map(|(_, t)| t),
            _ => None,
        }
    }

    /// The type both values are implicitly cast to where they meet (the
    /// branches of a CASE, the elements of an array, ...). NULL unifies with
    /// anything, numbers promote, nested types unify part by part.
    pub fn unify(a: &DataType, b: &DataType) -> Result<DataType> {
        use DataType::*;
        if a == b {
            return Ok(a.clone());
        }
        Ok(match (a, b) {
            (Null, x) | (x, Null) => x.clone(),
            (x, y) if x.is_numeric() && y.is_numeric() => DataType::promote(x, y)?,
            (Array(x), Array(y)) => DataType::array(DataType::unify(x, y)?),
            (Map(k1, v1), Map(k2, v2)) => DataType::map(DataType::unify(k1, k2)?, DataType::unify(v1, v2)?),
            (Struct(x), Struct(y)) if x.len() == y.len() && x.iter().zip(y).all(|(f, g)| f.0 == g.0) => Struct(
                x.iter().zip(y).map(|(f, g)| Ok((f.0.clone(), DataType::unify(&f.1, &g.1)?))).collect::<Result<_>>()?,
            ),
            _ => return invalid(format!("incompatible types {a} and {b}")),
        })
    }

    pub fn is_integer(&self) -> bool {
        use DataType::*;
        matches!(self, Int8 | Int16 | Int32 | Int64 | UInt8 | UInt16 | UInt32 | UInt64)
    }
    pub fn is_floating(&self) -> bool {
        matches!(self, DataType::Float32 | DataType::Float64)
    }
    pub fn is_decimal(&self) -> bool {
        matches!(self, DataType::Decimal { .. })
    }
    pub fn is_numeric(&self) -> bool {
        self.is_integer() || self.is_floating() || matches!(self, DataType::Decimal { .. })
    }
    pub fn is_temporal(&self) -> bool {
        matches!(self, DataType::Date | DataType::Timestamp { .. })
    }
    /// The zone of a timestamp whose wall clock is not UTC's: `None` for
    /// every other type, for a timestamp without a zone, and for UTC under
    /// any of its names.
    pub fn foreign_zone(&self) -> Option<&str> {
        match self {
            DataType::Timestamp { tz: Some(tz), .. } if !matches!(tz.as_str(), "UTC" | "Etc/UTC" | "Z" | "+00:00") => {
                Some(tz)
            }
            _ => None,
        }
    }

    fn int_width(&self) -> u8 {
        use DataType::*;
        match self {
            Int8 | UInt8 => 8,
            Int16 | UInt16 => 16,
            Int32 | UInt32 => 32,
            _ => 64,
        }
    }

    /// Smallest signed integer type holding `v` (Ibis `dt.infer(int)`);
    /// int64 if nothing does.
    /// This type with every signed integer as int64, inside arrays, structs
    /// and maps too: what Ibis reads rows of Python values as.
    pub fn widest_ints(self) -> DataType {
        use DataType::*;
        match self {
            Int8 | Int16 | Int32 => Int64,
            Array(item) => DataType::array(item.widest_ints()),
            Map(key, value) => DataType::map(key.widest_ints(), value.widest_ints()),
            Struct(fields) => Struct(fields.into_iter().map(|(n, t)| (n, t.widest_ints())).collect()),
            other => other,
        }
    }

    pub fn smallest_int(v: i128) -> DataType {
        use DataType::*;
        [Int8, Int16, Int32]
            .into_iter()
            .find(|t| t.int_bounds().is_some_and(|(lo, hi)| lo <= v && v <= hi))
            .unwrap_or(Int64)
    }

    /// (min, max) of an integer type.
    pub fn int_bounds(&self) -> Option<(i128, i128)> {
        use DataType::*;
        Some(match self {
            Int8 => (i8::MIN as i128, i8::MAX as i128),
            Int16 => (i16::MIN as i128, i16::MAX as i128),
            Int32 => (i32::MIN as i128, i32::MAX as i128),
            Int64 => (i64::MIN as i128, i64::MAX as i128),
            UInt8 => (0, u8::MAX as i128),
            UInt16 => (0, u16::MAX as i128),
            UInt32 => (0, u32::MAX as i128),
            UInt64 => (0, u64::MAX as i128),
            _ => return None,
        })
    }

    /// The type both operands of an arithmetic op are promoted to.
    pub fn promote(a: &DataType, b: &DataType) -> Result<DataType> {
        use DataType::*;
        Ok(match (a, b) {
            (Null, x) | (x, Null) => x.clone(),
            (x, y) if x == y => x.clone(),
            // Ibis: the wider of two decimals
            (Decimal { precision: p1, scale: s1 }, Decimal { precision: p2, scale: s2 }) => {
                Decimal { precision: *p1.max(p2), scale: *s1.max(s2) }
            }
            (Float32, Float32) => Float32,
            (x, y) if x.is_floating() || y.is_floating() => Float64,
            (Decimal { .. }, y) | (y, Decimal { .. }) if y.is_integer() => a_or_decimal(a, b),
            (x, y) if x.is_integer() && y.is_integer() => match x.int_width().max(y.int_width()) {
                8 => Int8,
                16 => Int16,
                32 => Int32,
                _ => Int64,
            },
            (x, y) if x.is_numeric() && y.is_numeric() => Float64,
            (x, y) => return invalid(format!("cannot combine {x} and {y}")),
        })
    }

    pub fn to_arrow(&self) -> ArrowType {
        use DataType::*;
        match self {
            Null => ArrowType::Null,
            Boolean => ArrowType::Boolean,
            Int8 => ArrowType::Int8,
            Int16 => ArrowType::Int16,
            Int32 => ArrowType::Int32,
            Int64 => ArrowType::Int64,
            UInt8 => ArrowType::UInt8,
            UInt16 => ArrowType::UInt16,
            UInt32 => ArrowType::UInt32,
            UInt64 => ArrowType::UInt64,
            Float32 => ArrowType::Float32,
            Float64 => ArrowType::Float64,
            // 38 digits fit in 128 bits
            Decimal { precision, scale } if *precision > 38 => ArrowType::Decimal256(*precision, *scale),
            Decimal { precision, scale } => ArrowType::Decimal128(*precision, *scale),
            String | Uuid | MacAddr | Inet | Json => ArrowType::Utf8,
            Binary => ArrowType::Binary,
            Date => ArrowType::Date32,
            Timestamp { tz, scale } => {
                let unit = if *scale > Self::TIMESTAMP_SCALE { TimeUnit::Nanosecond } else { TimeUnit::Microsecond };
                ArrowType::Timestamp(unit, tz.as_deref().map(Into::into))
            }
            Time => ArrowType::Time64(TimeUnit::Microsecond),
            // A length of time: a duration in the unit where Arrow has it,
            // in seconds for minutes to weeks. Months have no length, and
            // are counted.
            Interval(unit) => match unit {
                IntervalUnit::Year | IntervalUnit::Quarter | IntervalUnit::Month => {
                    ArrowType::Interval(arrow_schema::IntervalUnit::YearMonth)
                }
                IntervalUnit::Millisecond => ArrowType::Duration(TimeUnit::Millisecond),
                IntervalUnit::Microsecond => ArrowType::Duration(TimeUnit::Microsecond),
                IntervalUnit::Nanosecond => ArrowType::Duration(TimeUnit::Nanosecond),
                _ => ArrowType::Duration(TimeUnit::Second),
            },
            Array(item) => ArrowType::List(Arc::new(ArrowField::new("item", item.to_arrow(), true))),
            Struct(fields) => {
                ArrowType::Struct(fields.iter().map(|(n, t)| ArrowField::new(n, t.to_arrow(), true)).collect())
            }
            Map(key, value) => ArrowType::Map(
                Arc::new(ArrowField::new(
                    "entries",
                    ArrowType::Struct(
                        vec![
                            ArrowField::new("key", key.to_arrow(), false),
                            ArrowField::new("value", value.to_arrow(), true),
                        ]
                        .into(),
                    ),
                    false,
                )),
                false,
            ),
        }
    }

    pub fn from_arrow(t: &ArrowType) -> Result<DataType> {
        use DataType::*;
        Ok(match t {
            ArrowType::Null => Null,
            ArrowType::Boolean => Boolean,
            ArrowType::Int8 => Int8,
            ArrowType::Int16 => Int16,
            ArrowType::Int32 => Int32,
            ArrowType::Int64 => Int64,
            ArrowType::UInt8 => UInt8,
            ArrowType::UInt16 => UInt16,
            ArrowType::UInt32 => UInt32,
            ArrowType::UInt64 => UInt64,
            ArrowType::Float16 | ArrowType::Float32 => Float32,
            ArrowType::Float64 => Float64,
            ArrowType::Decimal128(p, s) | ArrowType::Decimal256(p, s) => Decimal { precision: *p, scale: *s },
            ArrowType::Utf8 | ArrowType::LargeUtf8 | ArrowType::Utf8View => String,
            ArrowType::Binary | ArrowType::LargeBinary | ArrowType::BinaryView => Binary,
            ArrowType::Date32 | ArrowType::Date64 => Date,
            ArrowType::Time32(_) | ArrowType::Time64(_) => Time,
            ArrowType::Duration(unit) => Interval(match unit {
                TimeUnit::Second => IntervalUnit::Second,
                TimeUnit::Millisecond => IntervalUnit::Millisecond,
                TimeUnit::Microsecond => IntervalUnit::Microsecond,
                TimeUnit::Nanosecond => IntervalUnit::Nanosecond,
            }),
            ArrowType::Timestamp(unit, tz) => Timestamp {
                tz: tz.as_ref().map(|s| s.to_string()),
                scale: if *unit == TimeUnit::Nanosecond { 9 } else { Self::TIMESTAMP_SCALE },
            },
            ArrowType::List(f) | ArrowType::LargeList(f) | ArrowType::FixedSizeList(f, _) => {
                DataType::array(DataType::from_arrow(f.data_type())?)
            }
            ArrowType::Struct(fields) => Struct(
                fields
                    .iter()
                    .map(|f| Ok((f.name().clone(), DataType::from_arrow(f.data_type())?)))
                    .collect::<Result<_>>()?,
            ),
            ArrowType::Map(entries, _) => match entries.data_type() {
                ArrowType::Struct(kv) if kv.len() == 2 => {
                    DataType::map(DataType::from_arrow(kv[0].data_type())?, DataType::from_arrow(kv[1].data_type())?)
                }
                other => return invalid(format!("unsupported arrow map entries {other}")),
            },
            other => return invalid(format!("unsupported arrow type {other}")),
        })
    }
}

fn a_or_decimal(a: &DataType, b: &DataType) -> DataType {
    if matches!(a, DataType::Decimal { .. }) { a.clone() } else { b.clone() }
}

impl fmt::Display for DataType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        use DataType::*;
        let s = match self {
            Null => "null",
            Boolean => "boolean",
            Int8 => "int8",
            Int16 => "int16",
            Int32 => "int32",
            Int64 => "int64",
            UInt8 => "uint8",
            UInt16 => "uint16",
            UInt32 => "uint32",
            UInt64 => "uint64",
            Float32 => "float32",
            Float64 => "float64",
            Decimal { precision, scale } => return write!(f, "decimal({precision}, {scale})"),
            String => "string",
            Binary => "binary",
            Uuid => "uuid",
            MacAddr => "macaddr",
            Inet => "inet",
            Json => "json",
            Date => "date",
            Time => "time",
            Timestamp { tz: None, scale: Self::TIMESTAMP_SCALE } => "timestamp",
            Timestamp { tz: None, scale } => return write!(f, "timestamp({scale})"),
            Timestamp { tz: Some(tz), scale: Self::TIMESTAMP_SCALE } => return write!(f, "timestamp('{tz}')"),
            Timestamp { tz: Some(tz), scale } => return write!(f, "timestamp('{tz}', {scale})"),
            Interval(unit) => return write!(f, "interval('{}')", unit.short()),
            Array(item) => return write!(f, "array<{item}>"),
            Map(key, value) => return write!(f, "map<{key}, {value}>"),
            Struct(fields) => {
                f.write_str("struct<")?;
                for (i, (name, t)) in fields.iter().enumerate() {
                    write!(f, "{}{name}: {t}", if i > 0 { ", " } else { "" })?;
                }
                return f.write_str(">");
            }
        };
        f.write_str(s)
    }
}

/// Ibis's spelling of a type: `int64`, `array<string>`, `map<string, int64>`,
/// `struct<a: float64, b: string>`, `decimal(10, 2)`, `timestamp('UTC')`.
/// A leading `!` (Ibis's "not nullable") is accepted and ignored.
impl FromStr for DataType {
    type Err = crate::error::Error;

    fn from_str(s: &str) -> Result<DataType> {
        let mut p = TypeParser { rest: s };
        let t = p.dtype()?;
        if !p.rest.trim().is_empty() {
            return invalid(format!("type {s:?}: unexpected {:?}", p.rest.trim()));
        }
        Ok(t)
    }
}

struct TypeParser<'a> {
    rest: &'a str,
}

impl TypeParser<'_> {
    fn eat(&mut self, token: &str) -> bool {
        let t = self.rest.trim_start();
        match t.strip_prefix(token) {
            Some(after) => {
                self.rest = after;
                true
            }
            None => false,
        }
    }

    fn expect(&mut self, token: &str) -> Result<()> {
        if self.eat(token) { Ok(()) } else { invalid(format!("type: expected {token:?} before {:?}", self.rest)) }
    }

    fn word(&mut self) -> &str {
        let t = self.rest.trim_start();
        let end = t.find(|c: char| !(c.is_alphanumeric() || c == '_')).unwrap_or(t.len());
        self.rest = &t[end..];
        &t[..end]
    }

    fn number<T: FromStr>(&mut self) -> Result<T> {
        let t = self.rest.trim_start();
        let end = t.find(|c: char| !(c.is_ascii_digit() || c == '-')).unwrap_or(t.len());
        self.rest = &t[end..];
        t[..end].parse().or_else(|_| invalid(format!("type: expected a number, got {:?}", &t[..end])))
    }

    fn dtype(&mut self) -> Result<DataType> {
        use DataType::*;
        self.eat("!");
        Ok(match self.word().to_ascii_lowercase().as_str() {
            "null" => Null,
            "boolean" | "bool" => Boolean,
            "int8" => Int8,
            "int16" => Int16,
            "int32" => Int32,
            "int64" => Int64,
            "uint8" => UInt8,
            "uint16" => UInt16,
            "uint32" => UInt32,
            "uint64" => UInt64,
            // no engine has a half-precision float: it is held in single
            "float16" | "float32" => Float32,
            "float64" | "float" | "double" => Float64,
            "string" | "str" => String,
            "binary" | "bytes" => Binary,
            "uuid" => Uuid,
            "macaddr" => MacAddr,
            "inet" => Inet,
            "json" => Json,
            "date" => Date,
            "time" => Time,
            "decimal" => {
                self.expect("(")?;
                let precision = self.number()?;
                self.expect(",")?;
                let scale = self.number()?;
                self.expect(")")?;
                Decimal { precision, scale }
            }
            "timestamp" => {
                let (mut tz, mut scale) = (None, DataType::TIMESTAMP_SCALE);
                if self.eat("(") {
                    let t = self.rest.trim_start();
                    match t.strip_prefix('\'').and_then(|q| q.split_once('\'')) {
                        Some((zone, after)) => {
                            tz = Some(zone.to_string());
                            self.rest = after;
                            // an optional scale after the zone
                            if self.eat(",") {
                                scale = self.number::<u8>()?;
                            }
                        }
                        // a scale alone, e.g. timestamp(6)
                        None => scale = self.number::<u8>()?,
                    }
                    self.expect(")")?;
                }
                if scale > 9 {
                    return invalid(format!("type: a timestamp of {scale} digits of a second (9 is the most)"));
                }
                Timestamp { tz, scale }
            }
            "interval" => {
                self.expect("(")?;
                let t = self.rest.trim_start();
                let Some((unit, after)) = t.strip_prefix('\'').and_then(|q| q.split_once('\'')) else {
                    return invalid(format!("type: expected a quoted interval unit at {t:?}"));
                };
                self.rest = after;
                self.expect(")")?;
                Interval(unit.parse()?)
            }
            "array" => {
                self.expect("<")?;
                let item = self.dtype()?;
                self.expect(">")?;
                DataType::array(item)
            }
            "map" => {
                self.expect("<")?;
                let key = self.dtype()?;
                self.expect(",")?;
                let value = self.dtype()?;
                self.expect(">")?;
                DataType::map(key, value)
            }
            "struct" => {
                self.expect("<")?;
                let mut fields = vec![];
                while !self.eat(">") {
                    if !fields.is_empty() {
                        self.expect(",")?;
                    }
                    // a field name is anything up to the colon: `left join: int64`
                    let rest = self.rest.trim_start();
                    let Some((name, after)) = rest.split_once(':') else {
                        return invalid(format!("type: expected `name: type` at {rest:?}"));
                    };
                    let name = name.trim_end().to_string();
                    self.rest = after;
                    fields.push((name, self.dtype()?));
                }
                Struct(fields)
            }
            other => return invalid(format!("unknown type {other:?}")),
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Field {
    pub name: String,
    pub dtype: DataType,
    pub nullable: bool,
}

impl Field {
    pub fn new(name: impl Into<String>, dtype: DataType) -> Self {
        Field { name: name.into(), dtype, nullable: true }
    }
}

/// An ordered list of named, typed columns.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Schema {
    pub fields: Vec<Field>,
}

impl Schema {
    pub fn new(fields: Vec<Field>) -> Self {
        Schema { fields }
    }

    /// `Schema::of(&[("id", DataType::Int64), ...])`
    pub fn of(cols: &[(&str, DataType)]) -> Self {
        Schema::new(cols.iter().map(|(n, t)| Field::new(*n, t.clone())).collect())
    }

    pub fn field(&self, name: &str) -> Option<&Field> {
        self.fields.iter().find(|f| f.name == name)
    }

    pub fn index_of(&self, name: &str) -> Option<usize> {
        self.fields.iter().position(|f| f.name == name)
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.fields.iter().map(|f| f.name.as_str())
    }

    pub fn len(&self) -> usize {
        self.fields.len()
    }

    pub fn is_empty(&self) -> bool {
        self.fields.is_empty()
    }

    pub fn to_arrow(&self) -> ArrowSchema {
        ArrowSchema::new(
            self.fields.iter().map(|f| ArrowField::new(&f.name, f.dtype.to_arrow(), f.nullable)).collect::<Vec<_>>(),
        )
    }

    pub fn from_arrow(s: &ArrowSchema) -> Result<Schema> {
        let fields = s
            .fields()
            .iter()
            .map(|f| {
                Ok(Field {
                    name: f.name().clone(),
                    dtype: DataType::from_arrow(f.data_type())?,
                    nullable: f.is_nullable(),
                })
            })
            .collect::<Result<_>>()?;
        Ok(Schema { fields })
    }
}

impl fmt::Display for Schema {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (i, fld) in self.fields.iter().enumerate() {
            if i > 0 {
                f.write_str(", ")?;
            }
            write!(f, "{}: {}", fld.name, fld.dtype)?;
        }
        Ok(())
    }
}
