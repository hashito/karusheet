//! AI からの操作で使う、小さな JSON の読み書き。
//! 読むときは少しゆるく、PowerShell 5.1 が引用符を落とした形（`{target:A1,values:[[1]]}`）も受け付ける。
use crate::i18n;
use std::fmt::Write;

#[derive(Clone, Debug, PartialEq)]
pub enum Json {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<Json>),
    /// 順序を保つ
    Obj(Vec<(String, Json)>),
}

impl Json {
    pub fn get(&self, k: &str) -> Option<&Json> {
        match self {
            Json::Obj(v) => v.iter().find(|x| x.0 == k).map(|x| &x.1),
            _ => None,
        }
    }
    pub fn str(&self, k: &str) -> Option<&str> {
        self.get(k).and_then(|v| v.as_str())
    }
    pub fn bool(&self, k: &str) -> bool {
        self.get(k).is_some_and(|v| v.truthy())
    }
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Json::Str(s) => Some(s),
            _ => None,
        }
    }
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Json::Num(n) => Some(*n),
            Json::Str(s) => s.trim().parse().ok(),
            _ => None,
        }
    }
    pub fn as_arr(&self) -> Option<&[Json]> {
        match self {
            Json::Arr(v) => Some(v),
            _ => None,
        }
    }
    /// true / 1 / "true" / "yes" / "はい"
    pub fn truthy(&self) -> bool {
        match self {
            Json::Bool(b) => *b,
            Json::Num(n) => *n != 0.0,
            Json::Str(s) => matches!(s.trim().to_lowercase().as_str(), "true" | "1" | "yes" | "on" | "はい"),
            _ => false,
        }
    }
    /// 文字として見たときの値（数は一般的な書き方）
    pub fn text(&self) -> String {
        match self {
            Json::Null => String::new(),
            Json::Bool(b) => if *b { "TRUE" } else { "FALSE" }.into(),
            Json::Num(n) => num(*n),
            Json::Str(s) => s.clone(),
            v => v.dump(),
        }
    }
    pub fn set(&mut self, k: &str, v: Json) {
        if let Json::Obj(o) = self {
            match o.iter_mut().find(|x| x.0 == k) {
                Some(x) => x.1 = v,
                None => o.push((k.into(), v)),
            }
        }
    }
    pub fn dump(&self) -> String {
        let mut o = String::new();
        self.write(&mut o);
        o
    }
    fn write(&self, o: &mut String) {
        match self {
            Json::Null => o.push_str("null"),
            Json::Bool(b) => o.push_str(if *b { "true" } else { "false" }),
            Json::Num(n) if n.is_finite() => o.push_str(&num(*n)),
            Json::Num(_) => o.push_str("null"),
            Json::Str(s) => quote(s, o),
            Json::Arr(v) => {
                o.push('[');
                for (i, x) in v.iter().enumerate() {
                    if i > 0 {
                        o.push(',');
                    }
                    x.write(o);
                }
                o.push(']');
            }
            Json::Obj(v) => {
                o.push('{');
                for (i, (k, x)) in v.iter().enumerate() {
                    if i > 0 {
                        o.push(',');
                    }
                    quote(k, o);
                    o.push(':');
                    x.write(o);
                }
                o.push('}');
            }
        }
    }
    pub fn parse(s: &str) -> Result<Json, String> {
        let mut p = P { s: s.trim_start_matches('\u{feff}').chars().collect(), i: 0, depth: 0 };
        let v = p.value(false)?;
        p.ws();
        if p.i < p.s.len() {
            return Err(crate::tf!("JSON の {0} 文字目の後ろに余分な文字があります", p.i));
        }
        Ok(v)
    }
}
fn num(n: f64) -> String {
    if n.fract() == 0.0 && n.abs() < 1e15 {
        format!("{}", n as i64)
    } else {
        format!("{n}")
    }
}
fn quote(s: &str, o: &mut String) {
    o.push('"');
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(o, "\\u{:04x}", c as u32);
            }
            c => o.push(c),
        }
    }
    o.push('"');
}
pub fn obj(v: Vec<(&str, Json)>) -> Json {
    Json::Obj(v.into_iter().map(|(k, v)| (k.to_string(), v)).collect())
}
pub fn s(t: impl Into<String>) -> Json {
    Json::Str(t.into())
}
impl From<bool> for Json {
    fn from(b: bool) -> Json {
        Json::Bool(b)
    }
}
impl From<f64> for Json {
    fn from(n: f64) -> Json {
        Json::Num(n)
    }
}
impl From<usize> for Json {
    fn from(n: usize) -> Json {
        Json::Num(n as f64)
    }
}
impl From<&str> for Json {
    fn from(t: &str) -> Json {
        Json::Str(t.into())
    }
}
impl From<String> for Json {
    fn from(t: String) -> Json {
        Json::Str(t)
    }
}
impl<T: Into<Json>> From<Vec<T>> for Json {
    fn from(v: Vec<T>) -> Json {
        Json::Arr(v.into_iter().map(Into::into).collect())
    }
}
impl<T: Into<Json>> From<Option<T>> for Json {
    fn from(v: Option<T>) -> Json {
        v.map_or(Json::Null, Into::into)
    }
}

struct P {
    s: Vec<char>,
    i: usize,
    depth: u32,
}
impl P {
    fn ws(&mut self) {
        while self.i < self.s.len() && self.s[self.i].is_whitespace() {
            self.i += 1;
        }
    }
    fn peek(&self) -> Option<char> {
        self.s.get(self.i).copied()
    }
    fn value(&mut self, key: bool) -> Result<Json, String> {
        self.ws();
        let Some(c) = self.peek() else { return Err(i18n::t("JSON が途中で終わっています").into()) };
        match c {
            '{' | '[' => {
                self.depth += 1;
                if self.depth > 64 {
                    return Err(i18n::t("JSON の入れ子が深すぎます").into());
                }
                self.i += 1;
                let close = if c == '{' { '}' } else { ']' };
                let mut arr = vec![];
                let mut o = vec![];
                loop {
                    self.ws();
                    if self.peek() == Some(close) {
                        self.i += 1;
                        break;
                    }
                    if c == '{' {
                        let k = self.value(true)?.text();
                        self.ws();
                        if self.peek() != Some(':') {
                            return Err(crate::tf!("JSON の {0} 文字目に : がありません", self.i));
                        }
                        self.i += 1;
                        o.push((k, self.value(false)?));
                    } else {
                        arr.push(self.value(false)?);
                    }
                    self.ws();
                    match self.peek() {
                        Some(',') => self.i += 1,
                        Some(x) if x == close => {}
                        _ => return Err(crate::tf!("JSON の {0} 文字目に , か {1} が要ります", self.i, close)),
                    }
                }
                self.depth -= 1;
                Ok(if c == '{' { Json::Obj(o) } else { Json::Arr(arr) })
            }
            '"' | '\'' => {
                self.i += 1;
                let mut t = String::new();
                loop {
                    let Some(x) = self.peek() else { return Err(i18n::t("文字列が閉じていません").into()) };
                    self.i += 1;
                    match x {
                        _ if x == c => break,
                        '\\' => {
                            let e = self.peek().ok_or(i18n::t("文字列が閉じていません"))?;
                            self.i += 1;
                            match e {
                                'n' => t.push('\n'),
                                'r' => t.push('\r'),
                                't' => t.push('\t'),
                                'b' => t.push('\u{8}'),
                                'f' => t.push('\u{c}'),
                                'u' => {
                                    let h: String = self.s.get(self.i..self.i + 4).ok_or(i18n::t("\\u の後ろが足りません"))?.iter().collect();
                                    self.i += 4;
                                    let mut u = u32::from_str_radix(&h, 16).map_err(|_| i18n::t("\\u の後ろが 16 進ではありません"))?;
                                    // サロゲート対
                                    if (0xD800..0xDC00).contains(&u) && self.s.get(self.i) == Some(&'\\') && self.s.get(self.i + 1) == Some(&'u') {
                                        let l: String = self.s.get(self.i + 2..self.i + 6).unwrap_or(&[]).iter().collect();
                                        if let Ok(l) = u32::from_str_radix(&l, 16) {
                                            if (0xDC00..0xE000).contains(&l) {
                                                u = 0x10000 + ((u - 0xD800) << 10) + (l - 0xDC00);
                                                self.i += 6;
                                            }
                                        }
                                    }
                                    t.push(char::from_u32(u).unwrap_or('\u{FFFD}'));
                                }
                                e => t.push(e),
                            }
                        }
                        x => t.push(x),
                    }
                }
                Ok(Json::Str(t))
            }
            _ => {
                // 引用符の無い語。キーは : まで、値は , ] } まで
                let start = self.i;
                while let Some(x) = self.peek() {
                    if matches!(x, ',' | ']' | '}') || (key && x == ':') || (x == '{' || x == '[') {
                        break;
                    }
                    self.i += 1;
                }
                let t: String = self.s[start..self.i].iter().collect::<String>().trim().to_string();
                if t.is_empty() {
                    return Err(crate::tf!("JSON の {0} 文字目に値がありません", start));
                }
                if key {
                    return Ok(Json::Str(t));
                }
                Ok(match t.as_str() {
                    "true" => Json::Bool(true),
                    "false" => Json::Bool(false),
                    "null" => Json::Null,
                    _ => match t.parse::<f64>() {
                        Ok(n) if n.is_finite() && t.chars().all(|c| c.is_ascii_digit() || "+-.eE".contains(c)) => Json::Num(n),
                        _ => Json::Str(t),
                    },
                })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn round_trip_and_loose() {
        let v = Json::parse(r#"{"a":[1,2.5,"x\n\u3042"],"b":true,"c":null}"#).unwrap();
        assert_eq!(v.dump(), "{\"a\":[1,2.5,\"x\\nあ\"],\"b\":true,\"c\":null}");
        let w = Json::parse("{target:Sheet1!A1:B2,values:[[品名,数],[りんご,3]]}").unwrap();
        assert_eq!(w.str("target"), Some("Sheet1!A1:B2"));
        assert_eq!(w.get("values").unwrap().as_arr().unwrap()[1].as_arr().unwrap()[1], Json::Num(3.0));
        assert!(Json::parse("[1,").is_err());
        assert!(Json::parse(&"[".repeat(100)).is_err());
    }
}
