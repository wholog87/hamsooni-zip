//! 설정 내보내기·가져오기용 아주 작은 JSON (외부 라이브러리 없이). 깊이·크기·숫자 범위를 제한한다.

#[derive(Clone, Debug, PartialEq)]
pub enum Val {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<Val>),
    Obj(Vec<(String, Val)>),
}

/// JSON 문자열 따옴표·이스케이프
pub fn q(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 2);
    o.push('"');
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            c if (c as u32) < 0x20 => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

impl Val {
    pub fn to_json(&self) -> String {
        match self {
            Val::Null => "null".into(),
            Val::Bool(b) => b.to_string(),
            Val::Num(n) => {
                if n.fract() == 0.0 && n.abs() < 1e15 {
                    format!("{}", *n as i64)
                } else {
                    format!("{n}")
                }
            }
            Val::Str(s) => q(s),
            Val::Arr(a) => format!("[{}]", a.iter().map(|v| v.to_json()).collect::<Vec<_>>().join(", ")),
            Val::Obj(o) => format!("{{{}}}", o.iter().map(|(k, v)| format!("{}: {}", q(k), v.to_json())).collect::<Vec<_>>().join(", ")),
        }
    }
}

const MAX_DEPTH: usize = 8;

struct P<'a> {
    b: &'a [u8],
    i: usize,
}

impl P<'_> {
    fn ws(&mut self) {
        while self.i < self.b.len() && matches!(self.b[self.i], b' ' | b'\t' | b'\n' | b'\r') {
            self.i += 1;
        }
    }
    fn err(&self, what: &str) -> String {
        format!("{what} @{}", self.i)
    }
    fn lit(&mut self, s: &str, v: Val) -> Result<Val, String> {
        if self.b[self.i..].starts_with(s.as_bytes()) {
            self.i += s.len();
            Ok(v)
        } else {
            Err(self.err("bad literal"))
        }
    }
    fn val(&mut self, depth: usize) -> Result<Val, String> {
        if depth > MAX_DEPTH {
            return Err(self.err("too deep"));
        }
        self.ws();
        match self.b.get(self.i) {
            None => Err(self.err("unexpected end")),
            Some(b'n') => self.lit("null", Val::Null),
            Some(b't') => self.lit("true", Val::Bool(true)),
            Some(b'f') => self.lit("false", Val::Bool(false)),
            Some(b'"') => self.string().map(Val::Str),
            Some(b'[') => {
                self.i += 1;
                let mut a = Vec::new();
                self.ws();
                if self.b.get(self.i) == Some(&b']') {
                    self.i += 1;
                    return Ok(Val::Arr(a));
                }
                loop {
                    a.push(self.val(depth + 1)?);
                    self.ws();
                    match self.b.get(self.i) {
                        Some(b',') => self.i += 1,
                        Some(b']') => {
                            self.i += 1;
                            return Ok(Val::Arr(a));
                        }
                        _ => return Err(self.err("expected , or ]")),
                    }
                }
            }
            Some(b'{') => {
                self.i += 1;
                let mut o: Vec<(String, Val)> = Vec::new();
                self.ws();
                if self.b.get(self.i) == Some(&b'}') {
                    self.i += 1;
                    return Ok(Val::Obj(o));
                }
                loop {
                    self.ws();
                    if self.b.get(self.i) != Some(&b'"') {
                        return Err(self.err("expected key"));
                    }
                    let k = self.string()?;
                    self.ws();
                    if self.b.get(self.i) != Some(&b':') {
                        return Err(self.err("expected :"));
                    }
                    self.i += 1;
                    let v = self.val(depth + 1)?;
                    if o.iter().any(|(x, _)| *x == k) {
                        return Err(self.err("duplicate key"));
                    }
                    o.push((k, v));
                    self.ws();
                    match self.b.get(self.i) {
                        Some(b',') => self.i += 1,
                        Some(b'}') => {
                            self.i += 1;
                            return Ok(Val::Obj(o));
                        }
                        _ => return Err(self.err("expected , or }")),
                    }
                }
            }
            Some(c) if *c == b'-' || c.is_ascii_digit() => {
                let st = self.i;
                while self.i < self.b.len() && matches!(self.b[self.i], b'-' | b'+' | b'.' | b'e' | b'E' | b'0'..=b'9') {
                    self.i += 1;
                }
                let s = std::str::from_utf8(&self.b[st..self.i]).map_err(|_| self.err("bad number"))?;
                let n: f64 = s.parse().map_err(|_| self.err("bad number"))?;
                if !n.is_finite() {
                    return Err(self.err("bad number"));
                }
                Ok(Val::Num(n))
            }
            Some(_) => Err(self.err("unexpected character")),
        }
    }
    fn string(&mut self) -> Result<String, String> {
        self.i += 1; // "
        let mut out = String::new();
        loop {
            let Some(&c) = self.b.get(self.i) else { return Err(self.err("unterminated string")) };
            match c {
                b'"' => {
                    self.i += 1;
                    return Ok(out);
                }
                b'\\' => {
                    let e = *self.b.get(self.i + 1).ok_or_else(|| self.err("bad escape"))?;
                    self.i += 2;
                    match e {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'b' => out.push('\u{8}'),
                        b'f' => out.push('\u{c}'),
                        b'u' => {
                            let h = self.b.get(self.i..self.i + 4).ok_or_else(|| self.err("bad escape"))?;
                            let cp = u32::from_str_radix(std::str::from_utf8(h).map_err(|_| self.err("bad escape"))?, 16).map_err(|_| self.err("bad escape"))?;
                            self.i += 4;
                            out.push(char::from_u32(cp).unwrap_or('\u{fffd}'));
                        }
                        _ => return Err(self.err("bad escape")),
                    }
                }
                c if c < 0x20 => return Err(self.err("control character in string")),
                _ => {
                    // UTF-8 한 글자 통째로
                    let rest = &self.b[self.i..];
                    let len = match c {
                        0x00..=0x7f => 1,
                        0xc0..=0xdf => 2,
                        0xe0..=0xef => 3,
                        _ => 4,
                    };
                    let ch = std::str::from_utf8(rest.get(..len).ok_or_else(|| self.err("bad utf-8"))?).map_err(|_| self.err("bad utf-8"))?;
                    out.push_str(ch);
                    self.i += len;
                }
            }
            if out.len() > 4096 {
                return Err(self.err("string too long"));
            }
        }
    }
}

/// JSON 하나를 읽는다. 뒤에 다른 글자가 남으면 오류.
pub fn parse(text: &str) -> Result<Val, String> {
    let mut p = P { b: text.as_bytes(), i: 0 };
    let v = p.val(0)?;
    p.ws();
    if p.i != p.b.len() {
        return Err(p.err("trailing characters"));
    }
    Ok(v)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Settings;

    #[test]
    fn json_roundtrip_and_errors() {
        let v = parse(r#"{"a": [1, -2.5e1, true, null, "x\"\\\u00e9한"], "b": {}}"#).unwrap();
        assert_eq!(parse(&v.to_json()).unwrap(), v);
        for bad in ["", "{", "{\"a\" 1}", "[1,]", "{\"a\":1,\"a\":2}", "\"\u{1}\"", "1 2", "[[[[[[[[[[1]]]]]]]]]]", "nul", "1e999"] {
            assert!(parse(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn settings_export_import() {
        let mut s = Settings::default();
        s.lang = "ja".into();
        s.font_size = 2;
        s.verify_after = false;
        s.zip_method = Some(crate::compress::Method::Zstd);
        s.first_run_done = true;
        let j = s.export_json();
        // 경로·암호·첫 실행 여부는 들어가지 않음
        assert!(!j.contains("first_run") && !j.contains(":\\\\") && !j.contains("password"));
        let fresh = Settings::default();
        let (got, unknown) = fresh.import_json(&j).unwrap();
        assert!(unknown.is_empty());
        assert_eq!(got.lang, "ja");
        assert_eq!(got.font_size, 2);
        assert!(!got.verify_after);
        assert_eq!(got.zip_method, Some(crate::compress::Method::Zstd));
        assert!(!got.first_run_done, "첫 실행 여부는 가져오지 않음");
        // 하나라도 틀리면 아무것도 안 바꿈
        for bad in [
            j.replace("\"ja\"", "\"xx\""),
            j.replace("\"font_size\": \"large\"", "\"font_size\": 3"),
            j.replace("\"hamsooni-zip\"", "\"other\""),
            j.replace("\"format\": 1", "\"format\": 2"),
            "{}".to_string(),
            "[1]".to_string(),
            "x".repeat(70_000),
        ] {
            assert!(fresh.import_json(&bad).is_err(), "{}", &bad[..bad.len().min(80)]);
        }
        // 모르는 키는 무시하고 알려 줌 (예: 경로를 넣어도 쓰지 않음)
        let extra = j.replace("\"settings\": {", "\"settings\": {\n    \"last_folder\": \"C:\\\\Users\\\\x\",");
        let (_, unknown) = fresh.import_json(&extra).unwrap();
        assert_eq!(unknown, vec!["last_folder".to_string()]);
        // BOM 이 붙어도
        assert!(fresh.import_json(&format!("\u{feff}{j}")).is_ok());
    }
}
