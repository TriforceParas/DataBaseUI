//! Turns database values into the display strings shown in the data grid.
//!
//! Every engine goes through a [`CellText`] adapter that decodes by the column's real type
//! instead of guessing Rust types until one fits. Values of a type we don't model are still
//! shown — as text when the bytes are readable, otherwise as hex — never as an error marker.
//! The Postgres binary decoding is kept as pure functions over bytes so it can be unit tested.

use chrono::{Duration, NaiveDate, NaiveDateTime, NaiveTime};
use sqlx::{Row, TypeInfo, ValueRef};
use std::fmt::Write;

pub(crate) const NULL_TEXT: &str = "NULL";

/// Display text for one cell of a result row.
pub(crate) trait CellText {
    fn cell_text(&self, index: usize) -> String;
}

// --- shared helpers ---------------------------------------------------------------------

fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        let _ = write!(out, "{byte:02x}");
    }
    out
}

/// Readable text if the bytes are UTF-8 without control characters (other than whitespace).
fn readable_text(bytes: &[u8]) -> Option<&str> {
    let text = std::str::from_utf8(bytes).ok()?;
    let printable = text
        .chars()
        .all(|c| !c.is_control() || matches!(c, '\n' | '\r' | '\t'));
    printable.then_some(text)
}

/// Text when readable, otherwise hex with the engine's literal prefix (e.g. `\x` or `0x`).
pub(crate) fn text_or_hex(bytes: &[u8], hex_prefix: &str) -> String {
    match readable_text(bytes) {
        Some(text) => text.to_string(),
        None => format!("{hex_prefix}{}", hex(bytes)),
    }
}

fn bit_string(bytes: &[u8], bit_len: usize) -> String {
    (0..bit_len.min(bytes.len() * 8))
        .map(|i| {
            if (bytes[i / 8] >> (7 - i % 8)) & 1 == 1 {
                '1'
            } else {
                '0'
            }
        })
        .collect()
}

// --- Postgres binary format --------------------------------------------------------------

/// Bounds-checked big-endian reader over a binary wire value.
struct Reader<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, pos: 0 }
    }

    fn take(&mut self, len: usize) -> Option<&'a [u8]> {
        let end = self.pos.checked_add(len)?;
        let slice = self.bytes.get(self.pos..end)?;
        self.pos = end;
        Some(slice)
    }

    fn u8(&mut self) -> Option<u8> {
        Some(self.take(1)?[0])
    }

    fn i16(&mut self) -> Option<i16> {
        Some(i16::from_be_bytes(self.take(2)?.try_into().ok()?))
    }

    fn u16(&mut self) -> Option<u16> {
        Some(u16::from_be_bytes(self.take(2)?.try_into().ok()?))
    }

    fn i32(&mut self) -> Option<i32> {
        Some(i32::from_be_bytes(self.take(4)?.try_into().ok()?))
    }

    fn u32(&mut self) -> Option<u32> {
        Some(u32::from_be_bytes(self.take(4)?.try_into().ok()?))
    }

    fn i64(&mut self) -> Option<i64> {
        Some(i64::from_be_bytes(self.take(8)?.try_into().ok()?))
    }

    fn f32(&mut self) -> Option<f32> {
        Some(f32::from_be_bytes(self.take(4)?.try_into().ok()?))
    }

    fn f64(&mut self) -> Option<f64> {
        Some(f64::from_be_bytes(self.take(8)?.try_into().ok()?))
    }

    /// A length-prefixed nested value; `None` inside means SQL NULL.
    fn nested(&mut self) -> Option<Option<&'a [u8]>> {
        let len = self.i32()?;
        if len < 0 {
            return Some(None);
        }
        Some(Some(self.take(len as usize)?))
    }

    fn done(&self) -> bool {
        self.pos == self.bytes.len()
    }
}

mod oid {
    pub const BOOL: u32 = 16;
    pub const BYTEA: u32 = 17;
    pub const CHAR: u32 = 18;
    pub const NAME: u32 = 19;
    pub const INT8: u32 = 20;
    pub const INT2: u32 = 21;
    pub const INT4: u32 = 23;
    pub const REGPROC: u32 = 24;
    pub const TEXT: u32 = 25;
    pub const OID: u32 = 26;
    pub const TID: u32 = 27;
    pub const XID: u32 = 28;
    pub const CID: u32 = 29;
    pub const JSON: u32 = 114;
    pub const XML: u32 = 142;
    pub const POINT: u32 = 600;
    pub const LSEG: u32 = 601;
    pub const PATH: u32 = 602;
    pub const BOX: u32 = 603;
    pub const POLYGON: u32 = 604;
    pub const LINE: u32 = 628;
    pub const CIDR: u32 = 650;
    pub const FLOAT4: u32 = 700;
    pub const FLOAT8: u32 = 701;
    pub const UNKNOWN: u32 = 705;
    pub const CIRCLE: u32 = 718;
    pub const MACADDR8: u32 = 774;
    pub const MONEY: u32 = 790;
    pub const MACADDR: u32 = 829;
    pub const INET: u32 = 869;
    pub const BPCHAR: u32 = 1042;
    pub const VARCHAR: u32 = 1043;
    pub const DATE: u32 = 1082;
    pub const TIME: u32 = 1083;
    pub const TIMESTAMP: u32 = 1114;
    pub const TIMESTAMPTZ: u32 = 1184;
    pub const INTERVAL: u32 = 1186;
    pub const TIMETZ: u32 = 1266;
    pub const BIT: u32 = 1560;
    pub const VARBIT: u32 = 1562;
    pub const NUMERIC: u32 = 1700;
    pub const REGCLASS: u32 = 2205;
    pub const RECORD: u32 = 2249;
    pub const UUID: u32 = 2950;
    pub const JSONB: u32 = 3802;
    pub const INT4RANGE: u32 = 3904;
    pub const NUMRANGE: u32 = 3906;
    pub const TSRANGE: u32 = 3908;
    pub const TSTZRANGE: u32 = 3910;
    pub const DATERANGE: u32 = 3912;
    pub const INT8RANGE: u32 = 3926;
}

fn pg_epoch() -> NaiveDateTime {
    NaiveDate::from_ymd_opt(2000, 1, 1)
        .and_then(|d| d.and_hms_opt(0, 0, 0))
        .expect("valid epoch")
}

fn pg_timestamp(micros: i64) -> Option<NaiveDateTime> {
    pg_epoch().checked_add_signed(Duration::microseconds(micros))
}

fn pg_date(days: i32) -> String {
    match days {
        i32::MAX => "infinity".into(),
        i32::MIN => "-infinity".into(),
        _ => pg_epoch()
            .date()
            .checked_add_signed(Duration::days(days.into()))
            .map(|d| d.to_string())
            .unwrap_or_else(|| days.to_string()),
    }
}

fn time_from_micros(micros: i64) -> Option<NaiveTime> {
    let secs = u32::try_from(micros.div_euclid(1_000_000)).ok()?;
    let nanos = u32::try_from(micros.rem_euclid(1_000_000) * 1_000).ok()?;
    NaiveTime::from_num_seconds_from_midnight_opt(secs, nanos)
}

fn utc_offset(seconds_east: i32) -> String {
    let sign = if seconds_east < 0 { '-' } else { '+' };
    let abs = seconds_east.unsigned_abs();
    let (h, m, s) = (abs / 3600, (abs / 60) % 60, abs % 60);
    if s != 0 {
        format!("{sign}{h:02}:{m:02}:{s:02}")
    } else {
        format!("{sign}{h:02}:{m:02}")
    }
}

fn pg_numeric(bytes: &[u8]) -> Option<String> {
    let mut r = Reader::new(bytes);
    let ndigits = usize::try_from(r.i16()?).ok()?;
    let weight = i32::from(r.i16()?);
    let sign = r.u16()?;
    let dscale = usize::from(r.u16()?);
    match sign {
        0xC000 => return Some("NaN".into()),
        0xD000 => return Some("Infinity".into()),
        0xF000 => return Some("-Infinity".into()),
        _ => {}
    }
    let digits = (0..ndigits).map(|_| r.i16()).collect::<Option<Vec<_>>>()?;
    // Digit `i` is a base-10000 group worth 10000^(weight - i).
    let digit = |i: i32| {
        usize::try_from(i)
            .ok()
            .and_then(|i| digits.get(i).copied())
            .unwrap_or(0)
    };

    let mut out = String::new();
    if sign == 0x4000 && digits.iter().any(|d| *d != 0) {
        out.push('-');
    }
    if weight < 0 {
        out.push('0');
    } else {
        for i in 0..=weight {
            if i == 0 {
                let _ = write!(out, "{}", digit(i));
            } else {
                let _ = write!(out, "{:04}", digit(i));
            }
        }
    }
    if dscale > 0 {
        let mut fraction = String::new();
        let mut i = weight + 1;
        while fraction.len() < dscale {
            let _ = write!(fraction, "{:04}", digit(i));
            i += 1;
        }
        fraction.truncate(dscale);
        out.push('.');
        out.push_str(&fraction);
    }
    Some(out)
}

fn pg_interval(bytes: &[u8]) -> Option<String> {
    let mut r = Reader::new(bytes);
    let micros = r.i64()?;
    let days = r.i32()?;
    let months = r.i32()?;
    let unit = |n: i32, singular: &str, plural: &str| {
        format!("{n} {}", if n.abs() == 1 { singular } else { plural })
    };

    let mut parts = Vec::new();
    if months / 12 != 0 {
        parts.push(unit(months / 12, "year", "years"));
    }
    if months % 12 != 0 {
        parts.push(unit(months % 12, "mon", "mons"));
    }
    if days != 0 {
        parts.push(unit(days, "day", "days"));
    }
    if micros != 0 || parts.is_empty() {
        let abs = micros.unsigned_abs();
        let mut time = format!(
            "{}{:02}:{:02}:{:02}",
            if micros < 0 { "-" } else { "" },
            abs / 3_600_000_000,
            (abs / 60_000_000) % 60,
            (abs / 1_000_000) % 60
        );
        let fraction = abs % 1_000_000;
        if fraction != 0 {
            time.push_str(format!(".{fraction:06}").trim_end_matches('0'));
        }
        parts.push(time);
    }
    Some(parts.join(" "))
}

fn pg_inet(bytes: &[u8]) -> Option<String> {
    let mut r = Reader::new(bytes);
    let family = r.u8()?;
    let bits = r.u8()?;
    let is_cidr = r.u8()? == 1;
    let len = usize::from(r.u8()?);
    let addr = r.take(len)?;
    let (ip, max_bits) = match (family, len) {
        (2, 4) => (
            std::net::Ipv4Addr::new(addr[0], addr[1], addr[2], addr[3]).to_string(),
            32,
        ),
        (3, 16) => (
            std::net::Ipv6Addr::from(<[u8; 16]>::try_from(addr).ok()?).to_string(),
            128,
        ),
        _ => return None,
    };
    Some(if is_cidr || bits != max_bits {
        format!("{ip}/{bits}")
    } else {
        ip
    })
}

fn pg_points(r: &mut Reader, count: usize) -> Option<Vec<String>> {
    (0..count)
        .map(|_| Some(format!("({},{})", r.f64()?, r.f64()?)))
        .collect()
}

fn pg_geometry(type_oid: u32, bytes: &[u8]) -> Option<String> {
    let mut r = Reader::new(bytes);
    Some(match type_oid {
        oid::POINT => pg_points(&mut r, 1)?.concat(),
        oid::LSEG => format!("[{}]", pg_points(&mut r, 2)?.join(",")),
        oid::BOX => pg_points(&mut r, 2)?.join(","),
        oid::LINE => format!("{{{},{},{}}}", r.f64()?, r.f64()?, r.f64()?),
        oid::CIRCLE => format!("<({},{}),{}>", r.f64()?, r.f64()?, r.f64()?),
        oid::PATH => {
            let closed = r.u8()? == 1;
            let count = usize::try_from(r.i32()?).ok()?;
            let points = pg_points(&mut r, count)?.join(",");
            if closed {
                format!("({points})")
            } else {
                format!("[{points}]")
            }
        }
        oid::POLYGON => {
            let count = usize::try_from(r.i32()?).ok()?;
            format!("({})", pg_points(&mut r, count)?.join(","))
        }
        _ => return None,
    })
}

/// Quotes an element inside an array/record/range literal the way psql does.
fn quote_element(text: &str) -> String {
    let needs_quotes = text.is_empty()
        || text.eq_ignore_ascii_case("null")
        || text.chars().any(|c| {
            matches!(c, '{' | '}' | '(' | ')' | '[' | ']' | ',' | '"' | '\\') || c.is_whitespace()
        });
    if needs_quotes {
        format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
    } else {
        text.to_string()
    }
}

fn pg_array(bytes: &[u8]) -> Option<String> {
    let mut r = Reader::new(bytes);
    let ndim = usize::try_from(r.i32()?).ok()?;
    let _has_nulls = r.i32()?;
    let element_oid = r.u32()?;
    if ndim == 0 {
        return Some("{}".into());
    }
    let mut dims = Vec::with_capacity(ndim);
    for _ in 0..ndim {
        dims.push(usize::try_from(r.i32()?).ok()?);
        let _lower_bound = r.i32()?;
    }

    fn render(dims: &[usize], r: &mut Reader, element_oid: u32, out: &mut String) -> Option<()> {
        out.push('{');
        for i in 0..dims[0] {
            if i > 0 {
                out.push(',');
            }
            if dims.len() > 1 {
                render(&dims[1..], r, element_oid, out)?;
            } else {
                match r.nested()? {
                    None => out.push_str(NULL_TEXT),
                    Some(value) => {
                        out.push_str(&quote_element(&pg_value_text(element_oid, "", value)))
                    }
                }
            }
        }
        out.push('}');
        Some(())
    }

    let mut out = String::new();
    render(&dims, &mut r, element_oid, &mut out)?;
    Some(out)
}

fn pg_record(bytes: &[u8]) -> Option<String> {
    let mut r = Reader::new(bytes);
    let count = usize::try_from(r.i32()?).ok()?;
    let mut fields = Vec::with_capacity(count);
    for _ in 0..count {
        let field_oid = r.u32()?;
        fields.push(match r.nested()? {
            None => String::new(),
            Some(value) => quote_element(&pg_value_text(field_oid, "", value)),
        });
    }
    Some(format!("({})", fields.join(",")))
}

fn pg_range(element_oid: u32, bytes: &[u8]) -> Option<String> {
    let mut r = Reader::new(bytes);
    let flags = r.u8()?;
    if flags & 0x01 != 0 {
        return Some("empty".into());
    }
    let mut bound = |infinite: bool| -> Option<String> {
        if infinite {
            return Some(String::new());
        }
        let value = r.nested()??;
        Some(quote_element(&pg_value_text(element_oid, "", value)))
    };
    let lower = bound(flags & 0x08 != 0)?;
    let upper = bound(flags & 0x10 != 0)?;
    Some(format!(
        "{}{lower},{upper}{}",
        if flags & 0x02 != 0 { '[' } else { '(' },
        if flags & 0x04 != 0 { ']' } else { ')' }
    ))
}

fn pg_hstore(bytes: &[u8]) -> Option<String> {
    let mut r = Reader::new(bytes);
    let count = usize::try_from(r.i32()?).ok()?;
    let mut pairs = Vec::with_capacity(count);
    for _ in 0..count {
        let key = std::str::from_utf8(r.nested()??).ok()?;
        let value = match r.nested()? {
            None => NULL_TEXT.to_string(),
            Some(value) => format!(
                "\"{}\"",
                std::str::from_utf8(value).ok()?.replace('"', "\\\"")
            ),
        };
        pairs.push(format!("\"{}\"=>{value}", key.replace('"', "\\\"")));
    }
    Some(pairs.join(", "))
}

fn decode_pg(type_oid: u32, type_name: &str, bytes: &[u8]) -> Option<String> {
    let mut r = Reader::new(bytes);
    let text = match type_oid {
        oid::BOOL => (r.u8()? != 0).to_string(),
        oid::INT2 => r.i16()?.to_string(),
        oid::INT4 => r.i32()?.to_string(),
        oid::INT8 => r.i64()?.to_string(),
        oid::OID | oid::XID | oid::CID | oid::REGPROC | oid::REGCLASS => r.u32()?.to_string(),
        oid::FLOAT4 => r.f32()?.to_string(),
        oid::FLOAT8 => r.f64()?.to_string(),
        oid::NUMERIC => return pg_numeric(bytes),
        oid::MONEY => {
            let cents = r.i64()?;
            let abs = cents.unsigned_abs();
            format!(
                "{}{}.{:02}",
                if cents < 0 { "-" } else { "" },
                abs / 100,
                abs % 100
            )
        }
        oid::TEXT
        | oid::VARCHAR
        | oid::BPCHAR
        | oid::NAME
        | oid::CHAR
        | oid::UNKNOWN
        | oid::JSON
        | oid::XML => std::str::from_utf8(bytes).ok()?.to_string(),
        oid::JSONB => {
            // Version byte (1) followed by the JSON text.
            let (&1, json) = bytes.split_first()? else {
                return None;
            };
            std::str::from_utf8(json).ok()?.to_string()
        }
        oid::BYTEA => format!("\\x{}", hex(bytes)),
        oid::UUID => uuid::Uuid::from_slice(bytes).ok()?.to_string(),
        oid::DATE => pg_date(r.i32()?),
        oid::TIMESTAMP | oid::TIMESTAMPTZ => {
            let micros = r.i64()?;
            match micros {
                i64::MAX => "infinity".into(),
                i64::MIN => "-infinity".into(),
                _ => {
                    let ts = pg_timestamp(micros)?;
                    if type_oid == oid::TIMESTAMPTZ {
                        ts.and_utc().to_string()
                    } else {
                        ts.to_string()
                    }
                }
            }
        }
        oid::TIME => time_from_micros(r.i64()?)?.to_string(),
        oid::TIMETZ => {
            let time = time_from_micros(r.i64()?)?;
            // Stored as seconds *west* of UTC.
            format!("{time}{}", utc_offset(-r.i32()?))
        }
        oid::INTERVAL => return pg_interval(bytes),
        oid::INET | oid::CIDR => return pg_inet(bytes),
        oid::MACADDR | oid::MACADDR8 => bytes
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<Vec<_>>()
            .join(":"),
        oid::BIT | oid::VARBIT => {
            let bit_len = usize::try_from(r.i32()?).ok()?;
            bit_string(r.take(bytes.len() - 4)?, bit_len)
        }
        oid::TID => format!("({},{})", r.u32()?, r.u16()?),
        oid::POINT | oid::LSEG | oid::BOX | oid::LINE | oid::CIRCLE | oid::PATH | oid::POLYGON => {
            return pg_geometry(type_oid, bytes)
        }
        oid::RECORD => return pg_record(bytes),
        oid::INT4RANGE => return pg_range(oid::INT4, bytes),
        oid::INT8RANGE => return pg_range(oid::INT8, bytes),
        oid::NUMRANGE => return pg_range(oid::NUMERIC, bytes),
        oid::TSRANGE => return pg_range(oid::TIMESTAMP, bytes),
        oid::TSTZRANGE => return pg_range(oid::TIMESTAMPTZ, bytes),
        oid::DATERANGE => return pg_range(oid::DATE, bytes),
        _ => {
            let name = type_name.to_ascii_lowercase();
            return if name.ends_with("[]") || name.starts_with('_') {
                pg_array(bytes)
            } else if name == "hstore" {
                pg_hstore(bytes)
            } else if matches!(name.as_str(), "ltree" | "lquery" | "ltxtquery") {
                // Extension types prefixed with a version byte.
                bytes
                    .split_first()
                    .and_then(|(_, text)| std::str::from_utf8(text).ok())
                    .map(str::to_string)
            } else {
                None
            };
        }
    };
    // A fixed-width value with trailing bytes means we misjudged the type; fall back.
    let fixed_width = !matches!(
        type_oid,
        oid::TEXT
            | oid::VARCHAR
            | oid::BPCHAR
            | oid::NAME
            | oid::CHAR
            | oid::UNKNOWN
            | oid::JSON
            | oid::XML
            | oid::JSONB
            | oid::BYTEA
            | oid::UUID
            | oid::MACADDR
            | oid::MACADDR8
            | oid::BIT
            | oid::VARBIT
    );
    (!fixed_width || r.done()).then_some(text)
}

/// Display text for a Postgres binary-format value. Enums, domains of text, extension types
/// and anything unrecognised fall back to readable text, then to `\x`-prefixed hex.
pub(crate) fn pg_value_text(type_oid: u32, type_name: &str, bytes: &[u8]) -> String {
    decode_pg(type_oid, type_name, bytes).unwrap_or_else(|| text_or_hex(bytes, "\\x"))
}

impl CellText for sqlx::postgres::PgRow {
    fn cell_text(&self, index: usize) -> String {
        use sqlx::postgres::{PgTypeInfo, PgTypeKind, PgValueFormat};

        let raw = match self.try_get_raw(index) {
            Ok(raw) => raw,
            Err(error) => return format!("<{error}>"),
        };
        if raw.is_null() {
            return NULL_TEXT.into();
        }
        if raw.format() == PgValueFormat::Text {
            // Simple-protocol results are already in Postgres' own text output format.
            return raw.as_str().map(str::to_string).unwrap_or_default();
        }

        // Domains share their base type's wire format.
        fn base(info: &PgTypeInfo) -> &PgTypeInfo {
            match info.kind() {
                PgTypeKind::Domain(inner) => base(inner),
                _ => info,
            }
        }
        let type_info = raw.type_info();
        let info = base(&type_info);
        let bytes = raw.as_bytes().unwrap_or_default();
        match info.kind() {
            PgTypeKind::Array(_) => pg_array(bytes).unwrap_or_else(|| text_or_hex(bytes, "\\x")),
            PgTypeKind::Composite(_) => {
                pg_record(bytes).unwrap_or_else(|| text_or_hex(bytes, "\\x"))
            }
            _ => pg_value_text(info.oid().map_or(0, |o| o.0), info.name(), bytes),
        }
    }
}

// --- MySQL ------------------------------------------------------------------------------

impl CellText for sqlx::mysql::MySqlRow {
    fn cell_text(&self, index: usize) -> String {
        let type_name = match self.try_get_raw(index) {
            Ok(raw) if raw.is_null() => return NULL_TEXT.into(),
            Ok(raw) => raw.type_info().name().to_string(),
            Err(error) => return format!("<{error}>"),
        };

        macro_rules! try_as {
            ($ty:ty) => {
                if let Ok(value) = self.try_get::<$ty, _>(index) {
                    return value.to_string();
                }
            };
        }

        match type_name.as_str() {
            "YEAR" => try_as!(u16),
            "BIT" => {
                if let Ok(bytes) = self.try_get_unchecked::<Vec<u8>, _>(index) {
                    return format!("b'{}'", bit_string(&bytes, bytes.len() * 8));
                }
            }
            "GEOMETRY" => {
                if let Ok(bytes) = self.try_get_unchecked::<Vec<u8>, _>(index) {
                    return format!("0x{}", hex(&bytes));
                }
            }
            _ => {}
        }
        if type_name.ends_with("UNSIGNED") {
            try_as!(u64);
        }
        try_as!(String);
        try_as!(i64);
        try_as!(f64);
        try_as!(f32);
        try_as!(rust_decimal::Decimal);
        try_as!(bool);
        try_as!(chrono::NaiveDateTime);
        try_as!(chrono::DateTime<chrono::Utc>);
        try_as!(chrono::NaiveDate);
        try_as!(sqlx::mysql::types::MySqlTime);

        // DECIMAL beyond rust_decimal's range, JSON, ENUM/SET and binary strings all arrive
        // as raw bytes; show them as text when readable.
        match self.try_get_unchecked::<Vec<u8>, _>(index) {
            Ok(bytes) => text_or_hex(&bytes, "0x"),
            Err(error) => format!("<{error}>"),
        }
    }
}

// --- SQLite -----------------------------------------------------------------------------

impl CellText for sqlx::sqlite::SqliteRow {
    fn cell_text(&self, index: usize) -> String {
        // SQLite is dynamically typed: decode by the value's storage class, not the declared type.
        let storage = match self.try_get_raw(index) {
            Ok(raw) if raw.is_null() => return NULL_TEXT.into(),
            Ok(raw) => raw.type_info().name().to_string(),
            Err(error) => return format!("<{error}>"),
        };
        let text = match storage.as_str() {
            "INTEGER" => self
                .try_get_unchecked::<i64, _>(index)
                .map(|v| v.to_string()),
            "REAL" => self
                .try_get_unchecked::<f64, _>(index)
                .map(|v| v.to_string()),
            "BLOB" => self
                .try_get_unchecked::<Vec<u8>, _>(index)
                .map(|bytes| match readable_text(&bytes) {
                    Some(text) => text.to_string(),
                    None => format!("x'{}'", hex(&bytes).to_uppercase()),
                }),
            _ => self.try_get_unchecked::<String, _>(index),
        };
        text.unwrap_or_else(|error| format!("<{error}>"))
    }
}

// --- SQL Server (tiberius) date/time ----------------------------------------------------

fn days_after(year: i32, days: i64) -> Option<NaiveDate> {
    NaiveDate::from_ymd_opt(year, 1, 1)?.checked_add_signed(Duration::days(days))
}

/// `date`: days since 0001-01-01.
pub(crate) fn mssql_date(days: u32) -> Option<NaiveDate> {
    days_after(1, days.into())
}

/// `time` / the time part of `datetime2`: increments of 10^-scale seconds since midnight.
pub(crate) fn mssql_time(increments: u64, scale: u8) -> Option<NaiveTime> {
    let nanos = increments.checked_mul(10u64.checked_pow(9u32.checked_sub(scale.into())?)?)?;
    NaiveTime::from_num_seconds_from_midnight_opt(
        u32::try_from(nanos / 1_000_000_000).ok()?,
        u32::try_from(nanos % 1_000_000_000).ok()?,
    )
}

/// Legacy `datetime`: days since 1900-01-01 plus 1/300-second ticks.
pub(crate) fn mssql_datetime(days: i32, ticks: u32) -> Option<NaiveDateTime> {
    let nanos = u64::from(ticks) * 1_000_000_000 / 300;
    Some(days_after(1900, days.into())?.and_hms_opt(0, 0, 0)? + Duration::nanoseconds(nanos as i64))
}

/// `smalldatetime`: days since 1900-01-01 plus minutes.
pub(crate) fn mssql_smalldatetime(days: u16, minutes: u16) -> Option<NaiveDateTime> {
    Some(days_after(1900, days.into())?.and_hms_opt(0, 0, 0)? + Duration::minutes(minutes.into()))
}

/// `datetimeoffset`: a UTC instant shown in its original offset, e.g. `2026-01-01 10:00:00 +05:30`.
pub(crate) fn mssql_datetimeoffset(utc: NaiveDateTime, offset_minutes: i16) -> String {
    let local = utc + Duration::minutes(offset_minutes.into());
    format!("{local} {}", utc_offset(i32::from(offset_minutes) * 60))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn numeric(ndigits: i16, weight: i16, sign: u16, dscale: u16, digits: &[i16]) -> Vec<u8> {
        let mut bytes = Vec::new();
        for part in [
            ndigits.to_be_bytes(),
            weight.to_be_bytes(),
            sign.to_be_bytes(),
            dscale.to_be_bytes(),
        ] {
            bytes.extend_from_slice(&part);
        }
        for digit in digits {
            bytes.extend_from_slice(&digit.to_be_bytes());
        }
        bytes
    }

    #[test]
    fn uuid_and_json_types_render_as_text() {
        let id = uuid::Uuid::parse_str("2f1b6c1e-6a1d-4c2e-9f3a-1b2c3d4e5f60").unwrap();
        assert_eq!(
            pg_value_text(oid::UUID, "UUID", id.as_bytes()),
            "2f1b6c1e-6a1d-4c2e-9f3a-1b2c3d4e5f60"
        );
        assert_eq!(
            pg_value_text(oid::JSONB, "JSONB", b"\x01{\"a\": 1}"),
            "{\"a\": 1}"
        );
        assert_eq!(pg_value_text(oid::JSON, "JSON", b"[1,2]"), "[1,2]");
    }

    #[test]
    fn numerics_keep_full_precision() {
        // 12345.6789 → groups [1, 2345, 6789], weight 1
        assert_eq!(
            pg_numeric(&numeric(3, 1, 0, 4, &[1, 2345, 6789])).unwrap(),
            "12345.6789"
        );
        // -0.0001 → group [1], weight -1
        assert_eq!(
            pg_numeric(&numeric(1, -1, 0x4000, 4, &[1])).unwrap(),
            "-0.0001"
        );
        // 10^40, beyond rust_decimal's range
        let big = pg_numeric(&numeric(1, 10, 0, 0, &[1])).unwrap();
        assert_eq!(big, format!("1{}", "0".repeat(40)));
        assert_eq!(pg_numeric(&numeric(0, 0, 0xC000, 0, &[])).unwrap(), "NaN");
        assert_eq!(pg_numeric(&numeric(0, 0, 0, 2, &[])).unwrap(), "0.00");
    }

    #[test]
    fn small_ints_floats_and_money() {
        assert_eq!(
            pg_value_text(oid::INT2, "INT2", &(-7i16).to_be_bytes()),
            "-7"
        );
        assert_eq!(
            pg_value_text(oid::FLOAT4, "FLOAT4", &1.5f32.to_be_bytes()),
            "1.5"
        );
        assert_eq!(
            pg_value_text(oid::MONEY, "MONEY", &(-12345i64).to_be_bytes()),
            "-123.45"
        );
        assert_eq!(pg_value_text(oid::BOOL, "BOOL", &[1]), "true");
    }

    #[test]
    fn dates_times_and_intervals() {
        assert_eq!(
            pg_value_text(oid::DATE, "DATE", &0i32.to_be_bytes()),
            "2000-01-01"
        );
        assert_eq!(
            pg_value_text(oid::DATE, "DATE", &i32::MAX.to_be_bytes()),
            "infinity"
        );
        let noon = 12 * 3_600_000_000i64;
        assert_eq!(
            pg_value_text(oid::TIME, "TIME", &noon.to_be_bytes()),
            "12:00:00"
        );
        assert_eq!(
            pg_value_text(oid::TIMESTAMP, "TIMESTAMP", &(noon + 1_500).to_be_bytes()),
            "2000-01-01 12:00:00.001500"
        );

        let mut timetz = noon.to_be_bytes().to_vec();
        timetz.extend_from_slice(&(-19_800i32).to_be_bytes()); // UTC+05:30 is stored as -19800
        assert_eq!(
            pg_value_text(oid::TIMETZ, "TIMETZ", &timetz),
            "12:00:00+05:30"
        );

        let mut interval = (3_723_000_000i64 + 500_000).to_be_bytes().to_vec();
        interval.extend_from_slice(&3i32.to_be_bytes());
        interval.extend_from_slice(&14i32.to_be_bytes());
        assert_eq!(
            pg_value_text(oid::INTERVAL, "INTERVAL", &interval),
            "1 year 2 mons 3 days 01:02:03.5"
        );
    }

    #[test]
    fn network_and_bit_types() {
        assert_eq!(
            pg_value_text(oid::INET, "INET", &[2, 32, 0, 4, 10, 0, 0, 1]),
            "10.0.0.1"
        );
        assert_eq!(
            pg_value_text(oid::CIDR, "CIDR", &[2, 24, 1, 4, 10, 0, 0, 0]),
            "10.0.0.0/24"
        );
        let mut v6 = vec![3, 128, 0, 16];
        v6.extend_from_slice(&std::net::Ipv6Addr::LOCALHOST.octets());
        assert_eq!(pg_value_text(oid::INET, "INET", &v6), "::1");
        assert_eq!(
            pg_value_text(oid::MACADDR, "MACADDR", &[8, 0, 0x2b, 1, 2, 3]),
            "08:00:2b:01:02:03"
        );
        assert_eq!(
            pg_value_text(oid::VARBIT, "VARBIT", &[0, 0, 0, 5, 0b1010_1000]),
            "10101"
        );
    }

    #[test]
    fn arrays_ranges_and_records() {
        // uuid[] with one value and a NULL
        let id = uuid::Uuid::nil();
        let mut array = Vec::new();
        for part in [1i32, 1] {
            array.extend_from_slice(&part.to_be_bytes());
        }
        array.extend_from_slice(&oid::UUID.to_be_bytes());
        array.extend_from_slice(&2i32.to_be_bytes());
        array.extend_from_slice(&1i32.to_be_bytes());
        array.extend_from_slice(&16i32.to_be_bytes());
        array.extend_from_slice(id.as_bytes());
        array.extend_from_slice(&(-1i32).to_be_bytes());
        assert_eq!(
            pg_value_text(0, "UUID[]", &array),
            "{00000000-0000-0000-0000-000000000000,NULL}"
        );

        // text[] quoting
        let mut texts = Vec::new();
        for part in [1i32, 0] {
            texts.extend_from_slice(&part.to_be_bytes());
        }
        texts.extend_from_slice(&oid::TEXT.to_be_bytes());
        texts.extend_from_slice(&2i32.to_be_bytes());
        texts.extend_from_slice(&1i32.to_be_bytes());
        for value in ["plain", "has space"] {
            texts.extend_from_slice(&(value.len() as i32).to_be_bytes());
            texts.extend_from_slice(value.as_bytes());
        }
        assert_eq!(pg_value_text(0, "TEXT[]", &texts), "{plain,\"has space\"}");

        // int4range [1,10)
        let mut range = vec![0x02];
        for bound in [1i32, 10] {
            range.extend_from_slice(&4i32.to_be_bytes());
            range.extend_from_slice(&bound.to_be_bytes());
        }
        assert_eq!(pg_value_text(oid::INT4RANGE, "INT4RANGE", &range), "[1,10)");
        assert_eq!(pg_value_text(oid::INT4RANGE, "INT4RANGE", &[0x01]), "empty");

        // record (42, NULL)
        let mut record = 2i32.to_be_bytes().to_vec();
        record.extend_from_slice(&oid::INT4.to_be_bytes());
        record.extend_from_slice(&4i32.to_be_bytes());
        record.extend_from_slice(&42i32.to_be_bytes());
        record.extend_from_slice(&oid::TEXT.to_be_bytes());
        record.extend_from_slice(&(-1i32).to_be_bytes());
        assert_eq!(pg_value_text(oid::RECORD, "RECORD", &record), "(42,)");
    }

    #[test]
    fn unknown_types_fall_back_to_text_or_hex_never_errors() {
        // A custom enum value arrives as its label.
        assert_eq!(pg_value_text(99_999, "mood", b"happy"), "happy");
        assert_eq!(
            pg_value_text(99_999, "blob_like", &[0, 159, 255]),
            "\\x009fff"
        );
        assert_eq!(pg_value_text(oid::BYTEA, "BYTEA", b"hi"), "\\x6869");
        // A truncated fixed-width value is shown as hex rather than misread.
        assert_eq!(pg_value_text(oid::INT4, "INT4", &[0, 1]), "\\x0001");
        assert_eq!(text_or_hex(&[0xff, 0xfe], "0x"), "0xfffe");
    }

    #[test]
    fn sql_server_temporal_types() {
        assert_eq!(mssql_date(0).unwrap().to_string(), "0001-01-01");
        assert_eq!(
            mssql_time(123_456_789, 7).unwrap().to_string(),
            "00:00:12.345678900"
        );
        assert_eq!(
            mssql_datetime(0, 300).unwrap().to_string(),
            "1900-01-01 00:00:01"
        );
        assert_eq!(
            mssql_smalldatetime(1, 90).unwrap().to_string(),
            "1900-01-02 01:30:00"
        );
        let utc = NaiveDate::from_ymd_opt(2026, 1, 1)
            .unwrap()
            .and_hms_opt(4, 30, 0)
            .unwrap();
        assert_eq!(mssql_datetimeoffset(utc, 330), "2026-01-01 10:00:00 +05:30");
    }
}
