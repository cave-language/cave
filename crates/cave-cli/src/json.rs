//! A minimal, dependency-free JSON reader with two entry points:
//!
//! - [`parse`] — the **lenient** reader used by offline `search` (ADR 0089). It
//!   parses objects, arrays, strings (with `\" \\ \/ \n \t \r \b \f \uXXXX`
//!   escapes), numbers (stored as `f64`), booleans, and null, and rejects trailing
//!   garbage. Its behavior is deliberately left byte-for-byte unchanged.
//! - [`parse_strict`] — a **stricter** reader used by `cave verify` (A2 freshness
//!   check). It additionally rejects unescaped control characters, leading-`+`
//!   numbers, malformed `\u` escapes, **duplicate object keys** (compared on the
//!   decoded key, so two different escape spellings of the same key still collide),
//!   and nesting deeper than [`STRICT_MAX_DEPTH`]. It stores a number as its exact
//!   source token ([`Json::RawNum`]) so a schema version can be validated as an
//!   exact integer, never through an `f64` that would silently round.
//!
//! The two parsers are separate structs on purpose: `search`'s accepted-manifest
//! set must not shift when `verify`'s stricter rules change.

use std::collections::HashSet;

#[derive(Debug, Clone)]
#[allow(dead_code)] // a complete JSON value model; not every variant/accessor is used yet
pub enum Json {
    Null,
    Bool(bool),
    /// A number from the lenient [`parse`] reader, as `f64`.
    Num(f64),
    /// A number from the strict [`parse_strict`] reader, kept as its exact source
    /// token so an integer schema version can be checked without `f64` rounding.
    RawNum(String),
    Str(String),
    Arr(Vec<Json>),
    Obj(Vec<(String, Json)>),
}

impl Json {
    /// The value for `key` in an object, or `None`.
    pub fn get(&self, key: &str) -> Option<&Json> {
        match self {
            Json::Obj(m) => m.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Json::Str(s) => Some(s),
            _ => None,
        }
    }
    #[allow(dead_code)]
    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Json::Bool(b) => Some(*b),
            _ => None,
        }
    }
    pub fn as_arr(&self) -> Option<&[Json]> {
        match self {
            Json::Arr(a) => Some(a),
            _ => None,
        }
    }
    pub fn as_u64(&self) -> Option<u64> {
        match self {
            Json::Num(n) if *n >= 0.0 && n.fract() == 0.0 => Some(*n as u64),
            _ => None,
        }
    }
    /// A strict-parsed ([`Json::RawNum`]) number as a `u64`, **only** when its exact
    /// source token is a non-negative integer that fits `u64` — no sign, no fraction,
    /// no exponent, no overflow. Returns `None` otherwise (including a negative or
    /// `u64`-overflowing integer token: those are present but *unsupported*, which the
    /// caller distinguishes from "missing/non-integer" via [`integer_token`]). Never
    /// goes through `f64`, so float precision can never hide a bad version.
    #[allow(dead_code)]
    pub fn as_exact_u64(&self) -> Option<u64> {
        match self {
            Json::RawNum(s) if !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()) => {
                s.parse::<u64>().ok()
            }
            _ => None,
        }
    }
    /// If this is a strict-parsed integer token (a [`Json::RawNum`] with no `.`, `e`,
    /// or `E`), its exact source text — e.g. `"-1"`, `"4294967297"`, or an overflowing
    /// `"18446744073709551616"`. `None` for a fractional/exponent number or a
    /// non-number. Lets a caller report a *present but unsupported* version by its
    /// exact token, separately from a missing or non-integer one.
    #[allow(dead_code)]
    pub fn integer_token(&self) -> Option<&str> {
        match self {
            Json::RawNum(s) if !s.contains(['.', 'e', 'E']) => Some(s),
            _ => None,
        }
    }
}

/// Parse one JSON document. Errors on malformed input or trailing data.
pub fn parse(s: &str) -> Result<Json, String> {
    let mut p = Parser {
        b: s.as_bytes(),
        i: 0,
    };
    p.ws();
    let v = p.value()?;
    p.ws();
    if p.i != p.b.len() {
        return Err("trailing data after JSON value".into());
    }
    Ok(v)
}

struct Parser<'a> {
    b: &'a [u8],
    i: usize,
}

impl Parser<'_> {
    fn ws(&mut self) {
        while self.i < self.b.len() && matches!(self.b[self.i], b' ' | b'\t' | b'\n' | b'\r') {
            self.i += 1;
        }
    }

    fn value(&mut self) -> Result<Json, String> {
        self.ws();
        if self.i >= self.b.len() {
            return Err("unexpected end of input".into());
        }
        match self.b[self.i] {
            b'{' => self.object(),
            b'[' => self.array(),
            b'"' => Ok(Json::Str(self.string()?)),
            b't' => {
                self.lit("true")?;
                Ok(Json::Bool(true))
            }
            b'f' => {
                self.lit("false")?;
                Ok(Json::Bool(false))
            }
            b'n' => {
                self.lit("null")?;
                Ok(Json::Null)
            }
            _ => self.number(),
        }
    }

    fn lit(&mut self, s: &str) -> Result<(), String> {
        if self.b[self.i..].starts_with(s.as_bytes()) {
            self.i += s.len();
            Ok(())
        } else {
            Err(format!("expected `{s}`"))
        }
    }

    fn object(&mut self) -> Result<Json, String> {
        self.i += 1; // consume '{'
        let mut m = Vec::new();
        self.ws();
        if self.i < self.b.len() && self.b[self.i] == b'}' {
            self.i += 1;
            return Ok(Json::Obj(m));
        }
        loop {
            self.ws();
            let k = self.string()?;
            self.ws();
            if self.i >= self.b.len() || self.b[self.i] != b':' {
                return Err("expected `:` in object".into());
            }
            self.i += 1;
            let v = self.value()?;
            m.push((k, v));
            self.ws();
            if self.i >= self.b.len() {
                return Err("unterminated object".into());
            }
            match self.b[self.i] {
                b',' => self.i += 1,
                b'}' => {
                    self.i += 1;
                    break;
                }
                _ => return Err("expected `,` or `}` in object".into()),
            }
        }
        Ok(Json::Obj(m))
    }

    fn array(&mut self) -> Result<Json, String> {
        self.i += 1; // consume '['
        let mut a = Vec::new();
        self.ws();
        if self.i < self.b.len() && self.b[self.i] == b']' {
            self.i += 1;
            return Ok(Json::Arr(a));
        }
        loop {
            let v = self.value()?;
            a.push(v);
            self.ws();
            if self.i >= self.b.len() {
                return Err("unterminated array".into());
            }
            match self.b[self.i] {
                b',' => self.i += 1,
                b']' => {
                    self.i += 1;
                    break;
                }
                _ => return Err("expected `,` or `]` in array".into()),
            }
        }
        Ok(Json::Arr(a))
    }

    fn string(&mut self) -> Result<String, String> {
        if self.i >= self.b.len() || self.b[self.i] != b'"' {
            return Err("expected a string".into());
        }
        self.i += 1;
        let mut out: Vec<u8> = Vec::new();
        while self.i < self.b.len() {
            let c = self.b[self.i];
            self.i += 1;
            match c {
                b'"' => {
                    return String::from_utf8(out).map_err(|_| "invalid UTF-8 in string".into())
                }
                b'\\' => {
                    if self.i >= self.b.len() {
                        return Err("unterminated escape".into());
                    }
                    let e = self.b[self.i];
                    self.i += 1;
                    match e {
                        b'"' => out.push(b'"'),
                        b'\\' => out.push(b'\\'),
                        b'/' => out.push(b'/'),
                        b'n' => out.push(b'\n'),
                        b't' => out.push(b'\t'),
                        b'r' => out.push(b'\r'),
                        b'b' => out.push(0x08),
                        b'f' => out.push(0x0c),
                        b'u' => {
                            if self.i + 4 > self.b.len() {
                                return Err("bad \\u escape".into());
                            }
                            let hex = std::str::from_utf8(&self.b[self.i..self.i + 4])
                                .map_err(|_| "bad \\u escape".to_string())?;
                            let cp = u32::from_str_radix(hex, 16)
                                .map_err(|_| "bad \\u escape".to_string())?;
                            self.i += 4;
                            let ch = char::from_u32(cp).unwrap_or('\u{fffd}');
                            let mut buf = [0u8; 4];
                            out.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
                        }
                        _ => return Err("invalid escape".into()),
                    }
                }
                _ => out.push(c),
            }
        }
        Err("unterminated string".into())
    }

    fn number(&mut self) -> Result<Json, String> {
        let start = self.i;
        while self.i < self.b.len()
            && matches!(
                self.b[self.i],
                b'0'..=b'9' | b'-' | b'+' | b'.' | b'e' | b'E'
            )
        {
            self.i += 1;
        }
        if self.i == start {
            return Err("expected a value".into());
        }
        let s =
            std::str::from_utf8(&self.b[start..self.i]).map_err(|_| "bad number".to_string())?;
        s.parse::<f64>()
            .map(Json::Num)
            .map_err(|_| "bad number".into())
    }
}

// ----- strict reader (cave verify) ---------------------------------------

/// Maximum object/array nesting the strict reader accepts. A manifest is shallow;
/// this bounds work and stack use on adversarial input, so deeply nested JSON is
/// rejected with a diagnostic rather than exhausting the stack.
pub const STRICT_MAX_DEPTH: usize = 64;

/// Parse one JSON document with the stricter rules (see the module docs). Errors on
/// malformed input, duplicate keys, excessive nesting, or trailing data.
pub fn parse_strict(s: &str) -> Result<Json, String> {
    let mut p = StrictParser {
        b: s.as_bytes(),
        i: 0,
        depth: 0,
    };
    p.ws();
    let v = p.value()?;
    p.ws();
    if p.i != p.b.len() {
        return Err("trailing data after JSON value".into());
    }
    Ok(v)
}

struct StrictParser<'a> {
    b: &'a [u8],
    i: usize,
    depth: usize,
}

impl StrictParser<'_> {
    fn ws(&mut self) {
        while self.i < self.b.len() && matches!(self.b[self.i], b' ' | b'\t' | b'\n' | b'\r') {
            self.i += 1;
        }
    }

    fn value(&mut self) -> Result<Json, String> {
        self.ws();
        if self.i >= self.b.len() {
            return Err("unexpected end of input".into());
        }
        match self.b[self.i] {
            b'{' => self.object(),
            b'[' => self.array(),
            b'"' => Ok(Json::Str(self.string()?)),
            b't' => {
                self.lit("true")?;
                Ok(Json::Bool(true))
            }
            b'f' => {
                self.lit("false")?;
                Ok(Json::Bool(false))
            }
            b'n' => {
                self.lit("null")?;
                Ok(Json::Null)
            }
            b'-' | b'0'..=b'9' => self.number(),
            _ => Err("expected a JSON value".into()),
        }
    }

    fn lit(&mut self, s: &str) -> Result<(), String> {
        if self.b[self.i..].starts_with(s.as_bytes()) {
            self.i += s.len();
            Ok(())
        } else {
            Err(format!("expected `{s}`"))
        }
    }

    fn enter(&mut self) -> Result<(), String> {
        self.depth += 1;
        if self.depth > STRICT_MAX_DEPTH {
            return Err(format!("JSON nested deeper than {STRICT_MAX_DEPTH} levels"));
        }
        Ok(())
    }

    fn object(&mut self) -> Result<Json, String> {
        self.enter()?;
        self.i += 1; // consume '{'
        let mut m: Vec<(String, Json)> = Vec::new();
        // Duplicate detection on the DECODED key, so `"kind"` and `"kind"`
        // (two spellings of the same key) collide. A set keeps this linear.
        let mut seen: HashSet<String> = HashSet::new();
        self.ws();
        if self.i < self.b.len() && self.b[self.i] == b'}' {
            self.i += 1;
            self.depth -= 1;
            return Ok(Json::Obj(m));
        }
        loop {
            self.ws();
            let k = self.string()?;
            if !seen.insert(k.clone()) {
                return Err(format!("duplicate key `{k}` in object"));
            }
            self.ws();
            if self.i >= self.b.len() || self.b[self.i] != b':' {
                return Err("expected `:` in object".into());
            }
            self.i += 1;
            let v = self.value()?;
            m.push((k, v));
            self.ws();
            if self.i >= self.b.len() {
                return Err("unterminated object".into());
            }
            match self.b[self.i] {
                b',' => self.i += 1,
                b'}' => {
                    self.i += 1;
                    break;
                }
                _ => return Err("expected `,` or `}` in object".into()),
            }
        }
        self.depth -= 1;
        Ok(Json::Obj(m))
    }

    fn array(&mut self) -> Result<Json, String> {
        self.enter()?;
        self.i += 1; // consume '['
        let mut a = Vec::new();
        self.ws();
        if self.i < self.b.len() && self.b[self.i] == b']' {
            self.i += 1;
            self.depth -= 1;
            return Ok(Json::Arr(a));
        }
        loop {
            let v = self.value()?;
            a.push(v);
            self.ws();
            if self.i >= self.b.len() {
                return Err("unterminated array".into());
            }
            match self.b[self.i] {
                b',' => self.i += 1,
                b']' => {
                    self.i += 1;
                    break;
                }
                _ => return Err("expected `,` or `]` in array".into()),
            }
        }
        self.depth -= 1;
        Ok(Json::Arr(a))
    }

    fn string(&mut self) -> Result<String, String> {
        if self.i >= self.b.len() || self.b[self.i] != b'"' {
            return Err("expected a string".into());
        }
        self.i += 1;
        let mut out: Vec<u8> = Vec::new();
        while self.i < self.b.len() {
            let c = self.b[self.i];
            self.i += 1;
            match c {
                b'"' => {
                    return String::from_utf8(out).map_err(|_| "invalid UTF-8 in string".into())
                }
                b'\\' => {
                    if self.i >= self.b.len() {
                        return Err("unterminated escape".into());
                    }
                    let e = self.b[self.i];
                    self.i += 1;
                    match e {
                        b'"' => out.push(b'"'),
                        b'\\' => out.push(b'\\'),
                        b'/' => out.push(b'/'),
                        b'n' => out.push(b'\n'),
                        b't' => out.push(b'\t'),
                        b'r' => out.push(b'\r'),
                        b'b' => out.push(0x08),
                        b'f' => out.push(0x0c),
                        b'u' => {
                            let ch = self.unicode_escape()?;
                            let mut buf = [0u8; 4];
                            out.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
                        }
                        _ => return Err("invalid escape".into()),
                    }
                }
                // Unescaped control characters are not permitted in a JSON string.
                c if c < 0x20 => return Err("unescaped control character in string".into()),
                _ => out.push(c),
            }
        }
        Err("unterminated string".into())
    }

    /// A `\u` escape (the `\u` already consumed): exactly four hex digits, combining a
    /// high+low surrogate pair into one scalar. An unpaired surrogate is an error.
    fn unicode_escape(&mut self) -> Result<char, String> {
        let hi = self.read_hex4_strict()?;
        if (0xD800..=0xDBFF).contains(&hi) {
            // High surrogate: require a following `\uXXXX` low surrogate.
            if self.i + 1 < self.b.len() && self.b[self.i] == b'\\' && self.b[self.i + 1] == b'u' {
                self.i += 2;
                let lo = self.read_hex4_strict()?;
                if !(0xDC00..=0xDFFF).contains(&lo) {
                    return Err("invalid low surrogate in \\u escape".into());
                }
                let cp = 0x10000 + ((hi - 0xD800) << 10) + (lo - 0xDC00);
                char::from_u32(cp).ok_or_else(|| "invalid \\u code point".into())
            } else {
                Err("unpaired high surrogate in \\u escape".into())
            }
        } else if (0xDC00..=0xDFFF).contains(&hi) {
            Err("unpaired low surrogate in \\u escape".into())
        } else {
            char::from_u32(hi).ok_or_else(|| "invalid \\u code point".into())
        }
    }

    fn read_hex4_strict(&mut self) -> Result<u32, String> {
        if self.i + 4 > self.b.len() {
            return Err("bad \\u escape".into());
        }
        let mut cp: u32 = 0;
        for _ in 0..4 {
            let d = match self.b[self.i] {
                c @ b'0'..=b'9' => c - b'0',
                c @ b'a'..=b'f' => c - b'a' + 10,
                c @ b'A'..=b'F' => c - b'A' + 10,
                _ => return Err("bad \\u escape".into()),
            };
            cp = cp * 16 + d as u32;
            self.i += 1;
        }
        Ok(cp)
    }

    /// A JSON number, kept as its exact source token. Follows the JSON grammar, so a
    /// leading `+`, a leading zero, or a missing digit after `.`/`e` is rejected.
    fn number(&mut self) -> Result<Json, String> {
        let start = self.i;
        if self.i < self.b.len() && self.b[self.i] == b'-' {
            self.i += 1;
        }
        match self.peek() {
            Some(b'0') => self.i += 1,
            Some(b'1'..=b'9') => self.digits(),
            _ => return Err("invalid number".into()),
        }
        if self.peek() == Some(b'.') {
            self.i += 1;
            if !matches!(self.peek(), Some(b'0'..=b'9')) {
                return Err("invalid number (no digit after `.`)".into());
            }
            self.digits();
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            self.i += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.i += 1;
            }
            if !matches!(self.peek(), Some(b'0'..=b'9')) {
                return Err("invalid number (no digit in exponent)".into());
            }
            self.digits();
        }
        let tok = std::str::from_utf8(&self.b[start..self.i])
            .map_err(|_| "bad number".to_string())?
            .to_string();
        Ok(Json::RawNum(tok))
    }

    fn digits(&mut self) {
        while matches!(self.peek(), Some(b'0'..=b'9')) {
            self.i += 1;
        }
    }

    fn peek(&self) -> Option<u8> {
        self.b.get(self.i).copied()
    }
}
