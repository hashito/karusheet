//! 値・範囲・エラーの基本型。
use std::rc::Rc;

pub const MAX_ROW: u32 = 1_048_575;
pub const MAX_COL: u16 = 16_383;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Er {
    Null,
    Div0,
    Value,
    Ref,
    Name,
    Num,
    NA,
    Spill,
    Calc,
}
impl Er {
    pub const ALL: [Er; 9] = [Er::Null, Er::Div0, Er::Value, Er::Ref, Er::Name, Er::Num, Er::NA, Er::Spill, Er::Calc];
    pub fn text(self) -> &'static str {
        match self {
            Er::Null => "#NULL!",
            Er::Div0 => "#DIV/0!",
            Er::Value => "#VALUE!",
            Er::Ref => "#REF!",
            Er::Name => "#NAME?",
            Er::Num => "#NUM!",
            Er::NA => "#N/A",
            Er::Spill => "#SPILL!",
            Er::Calc => "#CALC!",
        }
    }
    pub fn parse(s: &str) -> Option<Er> {
        Er::ALL.into_iter().find(|e| e.text().eq_ignore_ascii_case(s))
    }
}

/// シートIDつきの矩形範囲（両端を含む）。
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub struct Range {
    pub sheet: u16,
    pub c1: u16,
    pub c2: u16,
    pub r1: u32,
    pub r2: u32,
}
impl Range {
    pub fn new(sheet: u16, r1: u32, c1: u16, r2: u32, c2: u16) -> Range {
        Range { sheet, r1: r1.min(r2), c1: c1.min(c2), r2: r1.max(r2), c2: c1.max(c2) }
    }
    pub fn cell(sheet: u16, r: u32, c: u16) -> Range {
        Range { sheet, r1: r, c1: c, r2: r, c2: c }
    }
    pub fn rows(&self) -> usize {
        (self.r2 - self.r1 + 1) as usize
    }
    pub fn cols(&self) -> usize {
        (self.c2 - self.c1 + 1) as usize
    }
    pub fn is_cell(&self) -> bool {
        self.r1 == self.r2 && self.c1 == self.c2
    }
    pub fn has(&self, r: u32, c: u16) -> bool {
        r >= self.r1 && r <= self.r2 && c >= self.c1 && c <= self.c2
    }
    pub fn intersect(&self, o: &Range) -> Option<Range> {
        let (r1, r2) = (self.r1.max(o.r1), self.r2.min(o.r2));
        let (c1, c2) = (self.c1.max(o.c1), self.c2.min(o.c2));
        (self.sheet == o.sheet && r1 <= r2 && c1 <= c2).then_some(Range { sheet: self.sheet, r1, c1, r2, c2 })
    }
    pub fn union(&self, o: &Range) -> Range {
        Range { sheet: self.sheet, r1: self.r1.min(o.r1), c1: self.c1.min(o.c1), r2: self.r2.max(o.r2), c2: self.c2.max(o.c2) }
    }
    pub fn a1(&self) -> String {
        if self.r1 == 0 && self.r2 == MAX_ROW {
            return format!("{}:{}", col_name(self.c1), col_name(self.c2));
        }
        if self.c1 == 0 && self.c2 == MAX_COL {
            return format!("{}:{}", self.r1 + 1, self.r2 + 1);
        }
        if self.is_cell() {
            cell_name(self.r1, self.c1)
        } else {
            format!("{}:{}", cell_name(self.r1, self.c1), cell_name(self.r2, self.c2))
        }
    }
    pub fn abs_a1(&self) -> String {
        let one = |r: u32, c: u16| format!("${}${}", col_name(c), r + 1);
        if self.r1 == 0 && self.r2 == MAX_ROW {
            format!("${}:${}", col_name(self.c1), col_name(self.c2))
        } else if self.c1 == 0 && self.c2 == MAX_COL {
            format!("${}:${}", self.r1 + 1, self.r2 + 1)
        } else if self.is_cell() {
            one(self.r1, self.c1)
        } else {
            format!("{}:{}", one(self.r1, self.c1), one(self.r2, self.c2))
        }
    }
    /// "A1", "$A$1:B2", "A:C", "3:5" を解釈する。
    pub fn parse(sheet: u16, s: &str) -> Option<Range> {
        let s: String = s.chars().filter(|c| *c != '$').collect();
        let (a, b) = s.split_once(':').unwrap_or((&s, &s));
        if let (Some((r1, c1)), Some((r2, c2))) = (parse_cell(a), parse_cell(b)) {
            return Some(Range::new(sheet, r1, c1, r2, c2));
        }
        if !s.contains(':') {
            return None;
        }
        if let (Some(x), Some(y)) = (parse_col(a), parse_col(b)) {
            return Some(Range::new(sheet, 0, x, MAX_ROW, y));
        }
        if let (Ok(x), Ok(y)) = (a.parse::<u32>(), b.parse::<u32>()) {
            if x > 0 && y > 0 && x <= MAX_ROW + 1 && y <= MAX_ROW + 1 {
                return Some(Range::new(sheet, x - 1, 0, y - 1, MAX_COL));
            }
        }
        None
    }
}

pub fn col_name(c: u16) -> String {
    let mut n = c as u32 + 1;
    let mut v = Vec::new();
    while n > 0 {
        v.push(b'A' + ((n - 1) % 26) as u8);
        n = (n - 1) / 26;
    }
    v.reverse();
    String::from_utf8(v).unwrap()
}
pub fn cell_name(r: u32, c: u16) -> String {
    format!("{}{}", col_name(c), r + 1)
}
pub fn parse_col(s: &str) -> Option<u16> {
    if s.is_empty() || s.len() > 3 {
        return None;
    }
    let mut n = 0u32;
    for b in s.bytes() {
        if !b.is_ascii_alphabetic() {
            return None;
        }
        n = n * 26 + (b.to_ascii_uppercase() - b'A') as u32 + 1;
    }
    (n <= MAX_COL as u32 + 1).then(|| (n - 1) as u16)
}
pub fn parse_cell(s: &str) -> Option<(u32, u16)> {
    let i = s.find(|c: char| c.is_ascii_digit())?;
    let c = parse_col(&s[..i])?;
    let d = &s[i..];
    if d.len() > 7 || d.starts_with('0') || !d.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let r: u32 = d.parse().ok()?;
    (1..=MAX_ROW + 1).contains(&r).then(|| (r - 1, c))
}

#[derive(Clone, Debug)]
pub struct Arr {
    pub rows: usize,
    pub cols: usize,
    pub data: Vec<Value>,
}
impl Arr {
    pub fn new(rows: usize, cols: usize, data: Vec<Value>) -> Arr {
        debug_assert_eq!(rows * cols, data.len());
        Arr { rows, cols, data }
    }
    pub fn at(&self, r: usize, c: usize) -> &Value {
        &self.data[r * self.cols + c]
    }
    /// ブロードキャスト付き参照。1行/1列は引き延ばし、範囲外は #N/A。
    pub fn bc(&self, r: usize, c: usize) -> Value {
        let r = if self.rows == 1 { 0 } else { r };
        let c = if self.cols == 1 { 0 } else { c };
        if r < self.rows && c < self.cols {
            self.at(r, c).clone()
        } else {
            Value::Err(Er::NA)
        }
    }
    pub fn transpose(&self) -> Arr {
        let mut d = Vec::with_capacity(self.data.len());
        for c in 0..self.cols {
            for r in 0..self.rows {
                d.push(self.at(r, c).clone());
            }
        }
        Arr::new(self.cols, self.rows, d)
    }
    pub fn row(&self, r: usize) -> &[Value] {
        &self.data[r * self.cols..(r + 1) * self.cols]
    }
    pub fn from_rows(rows: Vec<Vec<Value>>) -> Arr {
        let cols = rows.first().map_or(0, |r| r.len());
        Arr { rows: rows.len(), cols, data: rows.into_iter().flatten().collect() }
    }
    pub fn col_vec(v: Vec<Value>) -> Arr {
        Arr { rows: v.len(), cols: 1, data: v }
    }
}

#[derive(Debug)]
pub struct Lambda {
    pub params: Vec<Rc<str>>,
    pub body: crate::formula::Expr,
    pub env: Vec<(Rc<str>, Value)>,
    /// 関数名だけを渡したとき（=MAP(A1:A3,ABS) など）の関数番号
    pub builtin: Option<u16>,
}

#[derive(Clone, Debug, Default)]
pub enum Value {
    #[default]
    Empty,
    Num(f64),
    Bool(bool),
    Err(Er),
    Str(Rc<str>),
    Arr(Rc<Arr>),
    Ref(Range),
    Refs(Rc<Vec<Range>>),
    Lambda(Rc<Lambda>),
    Missing,
}

impl From<f64> for Value {
    fn from(n: f64) -> Value {
        if n.is_finite() {
            Value::Num(if n == 0.0 { 0.0 } else { n })
        } else {
            Value::Err(Er::Num)
        }
    }
}
impl From<bool> for Value {
    fn from(b: bool) -> Value {
        Value::Bool(b)
    }
}
impl From<&str> for Value {
    fn from(s: &str) -> Value {
        Value::Str(s.into())
    }
}
impl From<String> for Value {
    fn from(s: String) -> Value {
        Value::Str(s.into())
    }
}
impl From<Er> for Value {
    fn from(e: Er) -> Value {
        Value::Err(e)
    }
}
impl From<Arr> for Value {
    fn from(a: Arr) -> Value {
        if a.rows == 0 || a.cols == 0 {
            return Value::Err(Er::Calc);
        }
        if a.rows == 1 && a.cols == 1 {
            return a.data.into_iter().next().unwrap();
        }
        Value::Arr(Rc::new(a))
    }
}

impl Value {
    pub fn is_empty(&self) -> bool {
        matches!(self, Value::Empty | Value::Missing)
    }
    pub fn num(&self) -> Result<f64, Er> {
        match self {
            Value::Num(n) => Ok(*n),
            Value::Empty | Value::Missing => Ok(0.0),
            Value::Bool(b) => Ok(*b as u8 as f64),
            Value::Err(e) => Err(*e),
            Value::Str(s) => crate::numfmt::parse_number(s).map(|x| x.0).ok_or(Er::Value),
            Value::Arr(a) => a.data[0].num(),
            _ => Err(Er::Value),
        }
    }
    pub fn boolean(&self) -> Result<bool, Er> {
        match self {
            Value::Num(n) => Ok(*n != 0.0),
            Value::Empty | Value::Missing => Ok(false),
            Value::Bool(b) => Ok(*b),
            Value::Err(e) => Err(*e),
            Value::Str(s) if s.eq_ignore_ascii_case("TRUE") => Ok(true),
            Value::Str(s) if s.eq_ignore_ascii_case("FALSE") => Ok(false),
            Value::Arr(a) => a.data[0].boolean(),
            _ => Err(Er::Value),
        }
    }
    pub fn text(&self) -> Result<Rc<str>, Er> {
        match self {
            Value::Num(n) => Ok(crate::numfmt::general(*n).into()),
            Value::Empty | Value::Missing => Ok("".into()),
            Value::Bool(b) => Ok(if *b { "TRUE".into() } else { "FALSE".into() }),
            Value::Err(e) => Err(*e),
            Value::Str(s) => Ok(s.clone()),
            Value::Arr(a) => a.data[0].text(),
            _ => Err(Er::Value),
        }
    }
    /// 表示用の文字列（エラーもそのまま文字にする）。
    pub fn show(&self) -> String {
        match self {
            Value::Err(e) => e.text().into(),
            Value::Lambda(_) => "#CALC!".into(),
            v => v.text().map(|s| s.to_string()).unwrap_or_else(|e| e.text().into()),
        }
    }
    fn rank(&self) -> u8 {
        match self {
            Value::Num(_) => 1,
            Value::Str(_) => 2,
            Value::Bool(_) => 3,
            Value::Err(_) => 4,
            _ => 5,
        }
    }
    /// Excel の比較順（数値 < 文字列 < 論理値 < エラー < 空白）。文字列は大文字小文字を区別しない。
    pub fn cmp(&self, o: &Value) -> std::cmp::Ordering {
        use std::cmp::Ordering::*;
        match (self, o) {
            (Value::Num(a), Value::Num(b)) => a.partial_cmp(b).unwrap_or(Equal),
            (Value::Str(a), Value::Str(b)) => cmp_text(a, b),
            (Value::Bool(a), Value::Bool(b)) => a.cmp(b),
            _ => self.rank().cmp(&o.rank()),
        }
    }
    /// 数式の比較演算子用。空白は相手の型の既定値とみなす。
    pub fn cmp_op(&self, o: &Value) -> std::cmp::Ordering {
        let fix = |v: &Value, other: &Value| -> Value {
            if !v.is_empty() {
                return v.clone();
            }
            match other {
                Value::Str(_) => "".into(),
                Value::Bool(_) => Value::Bool(false),
                _ => Value::Num(0.0),
            }
        };
        match (self, o) {
            (Value::Num(a), Value::Num(b)) => {
                // Excel は 15 桁で比較する
                if a == b || (a - b).abs() <= a.abs().max(b.abs()) * 4e-16 {
                    std::cmp::Ordering::Equal
                } else {
                    a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal)
                }
            }
            _ => fix(self, o).cmp(&fix(o, self)),
        }
    }
    pub fn same(&self, o: &Value) -> bool {
        match (self, o) {
            (Value::Empty, Value::Empty) | (Value::Missing, Value::Missing) => true,
            (Value::Num(a), Value::Num(b)) => a == b,
            (Value::Str(a), Value::Str(b)) => a == b,
            (Value::Bool(a), Value::Bool(b)) => a == b,
            (Value::Err(a), Value::Err(b)) => a == b,
            _ => false,
        }
    }
}

pub fn cmp_text(a: &str, b: &str) -> std::cmp::Ordering {
    if a.is_ascii() && b.is_ascii() {
        return a.bytes().map(|c| c.to_ascii_lowercase()).cmp(b.bytes().map(|c| c.to_ascii_lowercase()));
    }
    a.chars().flat_map(char::to_lowercase).cmp(b.chars().flat_map(char::to_lowercase))
}

/// 軽量ハッシュ（キーは信頼できる内部値だけなので HashDoS 対策は不要）。
#[derive(Default, Clone)]
pub struct Fx(u64);
impl std::hash::Hasher for Fx {
    fn finish(&self) -> u64 {
        self.0 ^ (self.0 >> 32)
    }
    fn write(&mut self, b: &[u8]) {
        for x in b {
            self.write_u64(*x as u64);
        }
    }
    fn write_u64(&mut self, x: u64) {
        self.0 = (self.0.rotate_left(5) ^ x).wrapping_mul(0x517c_c1b7_2722_0a95);
    }
    fn write_u32(&mut self, x: u32) {
        self.write_u64(x as u64)
    }
    fn write_u16(&mut self, x: u16) {
        self.write_u64(x as u64)
    }
    fn write_usize(&mut self, x: usize) {
        self.write_u64(x as u64)
    }
}
pub type FxB = std::hash::BuildHasherDefault<Fx>;
pub type Map<K, V> = std::collections::HashMap<K, V, FxB>;
pub type Set<K> = std::collections::HashSet<K, FxB>;
