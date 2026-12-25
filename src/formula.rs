//! 数式の構文解析・文字列化・参照の付け替え。
//! 参照は「数式セルからの相対位置」で持つので、コピーやフィルでは同じ木をそのまま共有できる。
use crate::funcs;
use crate::i18n;
use crate::value::*;
use std::fmt::Write;
use std::rc::Rc;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct RefA {
    pub row: i32,
    pub col: i32,
    pub ra: bool,
    pub ca: bool,
}
impl RefA {
    pub fn make(r: u32, c: u16, ra: bool, ca: bool, base: (u32, u16)) -> RefA {
        RefA { row: if ra { r as i32 } else { r as i32 - base.0 as i32 }, col: if ca { c as i32 } else { c as i32 - base.1 as i32 }, ra, ca }
    }
    pub fn at(&self, base: (u32, u16)) -> Option<(u32, u16)> {
        let r = if self.ra { self.row } else { self.row + base.0 as i32 };
        let c = if self.ca { self.col } else { self.col + base.1 as i32 };
        ((0..=MAX_ROW as i32).contains(&r) && (0..=MAX_COL as i32).contains(&c)).then_some((r as u32, c as u16))
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Sh {
    Own,
    One(u16),
    Span(u16, u16),
}
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Op {
    Add,
    Sub,
    Mul,
    Div,
    Pow,
    Cat,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}
impl Op {
    fn text(self) -> &'static str {
        ["+", "-", "*", "/", "^", "&", "=", "<>", "<", "<=", ">", ">="][self as usize]
    }
    fn prec(self) -> u8 {
        match self {
            Op::Pow => 5,
            Op::Mul | Op::Div => 4,
            Op::Add | Op::Sub => 3,
            Op::Cat => 2,
            _ => 1,
        }
    }
}
/// 構造化参照の対象部分
pub const T_ALL: u8 = 1;
pub const T_HEAD: u8 = 2;
pub const T_DATA: u8 = 4;
pub const T_TOTAL: u8 = 8;
pub const T_THIS: u8 = 16;

#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub enum Expr {
    Num(u64),
    Str(Rc<str>),
    Bool(bool),
    Err(Er),
    Missing,
    Cell(Sh, RefA),
    Range(Sh, RefA, RefA),
    Name(Sh, Rc<str>),
    Table { name: Rc<str>, part: u8, c1: Option<Rc<str>>, c2: Option<Rc<str>> },
    Spill(Box<Expr>),
    At(Box<Expr>),
    Bin(Op, Box<Expr>, Box<Expr>),
    Neg(Box<Expr>),
    Plus(Box<Expr>),
    Pct(Box<Expr>),
    Func(u16, Vec<Expr>),
    Call(Box<Expr>, Vec<Expr>),
    Array(Vec<Vec<Expr>>),
    Paren(Box<Expr>),
    Union(Vec<Expr>),
    Inter(Box<Expr>, Box<Expr>),
    Colon(Box<Expr>, Box<Expr>),
}

#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct Formula {
    pub ast: Expr,
    /// 解釈できない式（外部ブック参照など）。文字のまま保持し、保存済みの値を表示し続ける。
    pub opaque: Option<Rc<str>>,
    /// 旧形式（暗黙の共通部分）で読み込んだ式
    pub legacy: bool,
    /// Ctrl+Shift+Enter の配列数式（行数, 列数）
    pub cse: Option<(u32, u16)>,
}

pub struct Parser<'a> {
    s: Vec<char>,
    i: usize,
    base: (u32, u16),
    sheet: &'a dyn Fn(&str) -> Option<u16>,
    depth: u32,
}
type PR = Result<Expr, String>;

pub fn parse(src: &str, base: (u32, u16), sheet: &dyn Fn(&str) -> Option<u16>) -> PR {
    // Excel の上限と同じ。細工された長い式で、計算や解放の再帰があふれないように
    if src.chars().count() > 8192 {
        return Err(i18n::t("数式が長すぎます（8192 文字まで）").into());
    }
    let src = src.strip_prefix('=').unwrap_or(src);
    let mut p = Parser { s: src.chars().collect(), i: 0, base, sheet, depth: 0 };
    let e = p.expr(0)?;
    p.ws();
    if p.i < p.s.len() {
        return Err(crate::tf!("「{0}」の位置の記述を解釈できません", p.s[p.i..].iter().take(12).collect::<String>()));
    }
    Ok(e)
}

fn ident_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '.' | '\\' | '$' | '?' | 'ー' | '々' | '・')
}

impl Parser<'_> {
    fn peek(&self) -> char {
        self.s.get(self.i).copied().unwrap_or('\0')
    }
    fn at(&self, i: usize) -> char {
        self.s.get(i).copied().unwrap_or('\0')
    }
    fn ws(&mut self) {
        while matches!(self.peek(), ' ' | '\n' | '\r' | '\t' | '\u{3000}') {
            self.i += 1;
        }
    }
    fn eat(&mut self, c: char) -> bool {
        self.ws();
        if self.peek() == c {
            self.i += 1;
            return true;
        }
        false
    }
    fn expect(&mut self, c: char) -> Result<(), String> {
        if self.eat(c) {
            Ok(())
        } else {
            Err(crate::tf!("「{0}」が足りません", c))
        }
    }
    fn op(&mut self) -> Option<(Op, usize)> {
        self.ws();
        let n = self.at(self.i + 1);
        Some(match self.peek() {
            '+' => (Op::Add, 1),
            '-' => (Op::Sub, 1),
            '*' => (Op::Mul, 1),
            '/' => (Op::Div, 1),
            '^' => (Op::Pow, 1),
            '&' => (Op::Cat, 1),
            '=' => (Op::Eq, 1),
            '<' if n == '>' => (Op::Ne, 2),
            '<' if n == '=' => (Op::Le, 2),
            '<' => (Op::Lt, 1),
            '>' if n == '=' => (Op::Ge, 2),
            '>' => (Op::Gt, 1),
            _ => return None,
        })
    }
    fn enter(&mut self) -> Result<(), String> {
        self.depth += 1;
        if self.depth > 400 {
            return Err(i18n::t("入れ子が深すぎます").into());
        }
        Ok(())
    }
    fn expr(&mut self, min: u8) -> PR {
        self.enter()?;
        let mut l = self.unary()?;
        while let Some((op, n)) = self.op() {
            if op.prec() <= min {
                break;
            }
            self.i += n;
            let r = self.expr(op.prec())?;
            l = Expr::Bin(op, Box::new(l), Box::new(r));
        }
        self.depth -= 1;
        Ok(l)
    }
    fn unary(&mut self) -> PR {
        self.enter()?;
        self.ws();
        let r = match self.peek() {
            '-' => {
                self.i += 1;
                Expr::Neg(Box::new(self.unary()?))
            }
            '+' => {
                self.i += 1;
                Expr::Plus(Box::new(self.unary()?))
            }
            '@' => {
                self.i += 1;
                Expr::At(Box::new(self.unary()?))
            }
            _ => {
                let mut e = self.refop()?;
                while self.eat('%') {
                    e = Expr::Pct(Box::new(e));
                }
                e
            }
        };
        self.depth -= 1;
        Ok(r)
    }
    fn reflike(e: &Expr) -> bool {
        matches!(e, Expr::Cell(..) | Expr::Range(..) | Expr::Name(..) | Expr::Table { .. } | Expr::Func(..) | Expr::Paren(_) | Expr::Colon(..) | Expr::Inter(..) | Expr::Spill(_))
    }
    fn refop(&mut self) -> PR {
        let mut l = self.postfix()?;
        loop {
            let save = self.i;
            self.ws();
            let c = self.peek();
            if c == ':' {
                self.i += 1;
                self.ws();
                let r = self.postfix()?;
                l = Expr::Colon(Box::new(l), Box::new(r));
            } else if self.i > save && Self::reflike(&l) && (ident_char(c) || c == '\'' || c == '(') {
                let r = self.postfix()?;
                l = Expr::Inter(Box::new(l), Box::new(r));
            } else {
                self.i = save;
                return Ok(l);
            }
        }
    }
    fn postfix(&mut self) -> PR {
        let mut e = self.primary()?;
        loop {
            match self.peek() {
                '#' if Self::reflike(&e) => {
                    self.i += 1;
                    e = Expr::Spill(Box::new(e));
                }
                '(' if matches!(e, Expr::Func(..) | Expr::Call(..) | Expr::Paren(_)) => {
                    self.i += 1;
                    let a = self.args()?;
                    e = Expr::Call(Box::new(e), a);
                }
                _ => return Ok(e),
            }
        }
    }
    fn args(&mut self) -> Result<Vec<Expr>, String> {
        let mut v = Vec::new();
        if self.eat(')') {
            return Ok(v);
        }
        loop {
            self.ws();
            if matches!(self.peek(), ',' | ')') {
                v.push(Expr::Missing);
            } else {
                v.push(self.expr(0)?);
            }
            if self.eat(',') {
                continue;
            }
            self.expect(')')?;
            return Ok(v);
        }
    }
    fn ident(&mut self) -> String {
        let a = self.i;
        while ident_char(self.peek()) {
            self.i += 1;
        }
        self.s[a..self.i].iter().collect()
    }
    fn quoted(&mut self, q: char) -> Result<String, String> {
        self.i += 1;
        let mut t = String::new();
        loop {
            let c = self.peek();
            if c == '\0' {
                return Err(crate::tf!("「{0}」が閉じていません", q));
            }
            self.i += 1;
            if c == q {
                if self.peek() != q {
                    return Ok(t);
                }
                self.i += 1;
            }
            t.push(c);
        }
    }
    fn primary(&mut self) -> PR {
        self.ws();
        let c = self.peek();
        match c {
            '\0' => Err(i18n::t("式が途中で終わっています").into()),
            '(' => {
                self.i += 1;
                let e = self.expr(0)?;
                self.ws();
                if self.peek() == ',' {
                    let mut v = vec![e];
                    while self.eat(',') {
                        v.push(self.expr(0)?);
                    }
                    self.expect(')')?;
                    return Ok(Expr::Paren(Box::new(Expr::Union(v))));
                }
                self.expect(')')?;
                Ok(Expr::Paren(Box::new(e)))
            }
            '"' => Ok(Expr::Str(self.quoted('"')?.into())),
            '{' => self.array(),
            '#' => {
                let rest: String = self.s[self.i..].iter().take(8).collect::<String>().to_uppercase();
                for e in Er::ALL {
                    if rest.starts_with(e.text()) {
                        self.i += e.text().len();
                        return Ok(Expr::Err(e));
                    }
                }
                Err(i18n::t("不明なエラー値です").into())
            }
            '\'' => {
                let t = self.quoted('\'')?;
                if self.peek() != '!' {
                    return Err(i18n::t("シート名の後に「!」が必要です").into());
                }
                self.i += 1;
                let sh = self.sheetspec(&t)?;
                self.after_sheet(sh)
            }
            '[' => self.table("".into()),
            '0'..='9' | '.' => {
                // 行範囲 3:5
                let save = self.i;
                let id = self.ident();
                if self.peek() == ':' && id.bytes().all(|b| b.is_ascii_digit()) {
                    self.i += 1;
                    let id2 = self.ident();
                    if let Some(e) = self.rowrange(Sh::Own, &id, &id2) {
                        return Ok(e);
                    }
                }
                self.i = save;
                self.number()
            }
            c if ident_char(c) => {
                let save = self.i;
                let id = self.ident();
                if self.peek() == '!' {
                    self.i += 1;
                    let sh = self.sheetspec(&id)?;
                    return self.after_sheet(sh);
                }
                // Sheet1:Sheet3!A1
                if self.peek() == ':' {
                    self.i += 1;
                    let id2 = self.ident();
                    if self.peek() == '!' && !id2.is_empty() {
                        // A1:Sheet1!B2 のような式ではなくシート範囲のとき
                        if let Ok(sh @ Sh::Span(..)) = self.sheetspec(&format!("{id}:{id2}")) {
                            self.i += 1;
                            return self.after_sheet(sh);
                        }
                    }
                }
                self.i = save;
                self.after_sheet(Sh::Own)
            }
            c => Err(crate::tf!("「{0}」はここに書けません", c)),
        }
    }
    fn array(&mut self) -> PR {
        self.i += 1;
        let mut rows = vec![vec![]];
        loop {
            let e = match self.unary()? {
                Expr::Neg(x) => match *x {
                    Expr::Num(n) => Expr::Num((-f64::from_bits(n)).to_bits()),
                    _ => return Err(i18n::t("配列定数には値だけを書けます").into()),
                },
                Expr::Plus(x) => *x,
                e => e,
            };
            if !matches!(e, Expr::Num(_) | Expr::Str(_) | Expr::Bool(_) | Expr::Err(_)) {
                return Err(i18n::t("配列定数には値だけを書けます").into());
            }
            rows.last_mut().unwrap().push(e);
            if self.eat(',') {
                continue;
            }
            if self.eat(';') {
                rows.push(vec![]);
                continue;
            }
            self.expect('}')?;
            break;
        }
        if rows.iter().any(|r| r.len() != rows[0].len()) {
            return Err(i18n::t("配列定数の列数がそろっていません").into());
        }
        Ok(Expr::Array(rows))
    }
    fn number(&mut self) -> PR {
        let a = self.i;
        while self.peek().is_ascii_digit() || self.peek() == '.' {
            self.i += 1;
        }
        if matches!(self.peek(), 'e' | 'E') {
            let mut j = self.i + 1;
            if matches!(self.at(j), '+' | '-') {
                j += 1;
            }
            if self.at(j).is_ascii_digit() {
                while self.at(j).is_ascii_digit() {
                    j += 1;
                }
                self.i = j;
            }
        }
        let t: String = self.s[a..self.i].iter().collect();
        crate::numfmt::parse15(&t).map(|n| Expr::Num(n.to_bits())).ok_or_else(|| crate::tf!("「{0}」は数値ではありません", t))
    }
    fn sheetspec(&self, t: &str) -> Result<Sh, String> {
        if t.contains('[') {
            return Err(i18n::t("外部ブックへの参照は計算できません").into());
        }
        let f = |n: &str| (self.sheet)(n).ok_or_else(|| crate::tf!("シート「{0}」がありません", n));
        if let Ok(i) = f(t) {
            return Ok(Sh::One(i));
        }
        if let Some((a, b)) = t.split_once(':') {
            return Ok(Sh::Span(f(a)?, f(b)?));
        }
        Err(crate::tf!("シート「{0}」がありません", t))
    }
    fn cellref(&self, id: &str) -> Option<RefA> {
        let (ca, rest) = id.strip_prefix('$').map_or((false, id), |r| (true, r));
        let k = rest.find(|c: char| c == '$' || c.is_ascii_digit())?;
        let (cs, rs) = rest.split_at(k);
        let (ra, rs) = rs.strip_prefix('$').map_or((false, rs), |r| (true, r));
        if !rs.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let (r, c) = parse_cell(&format!("{cs}{rs}"))?;
        Some(RefA::make(r, c, ra, ca, self.base))
    }
    fn colref(&self, id: &str) -> Option<(u16, bool)> {
        let (ca, rest) = id.strip_prefix('$').map_or((false, id), |r| (true, r));
        parse_col(rest).map(|c| (c, ca))
    }
    fn rowrange(&self, sh: Sh, a: &str, b: &str) -> Option<Expr> {
        let f = |s: &str| {
            let (ab, r) = s.strip_prefix('$').map_or((false, s), |r| (true, r));
            let n: u32 = r.parse().ok()?;
            (1..=MAX_ROW + 1).contains(&n).then(|| (n - 1, ab))
        };
        let ((r1, a1), (r2, a2)) = (f(a)?, f(b)?);
        Some(Expr::Range(sh, RefA::make(r1, 0, a1, true, self.base), RefA::make(r2, MAX_COL, a2, true, self.base)))
    }
    fn func(&mut self, sh: Sh, id: &str) -> PR {
        self.i += 1;
        let mut n = id.to_uppercase();
        for p in ["_XLFN.", "_XLWS.", "_XLUDF."] {
            n = n.strip_prefix(p).map(String::from).unwrap_or(n);
        }
        let mut a = self.args()?;
        if n == "SINGLE" && a.len() == 1 {
            return Ok(Expr::At(Box::new(a.remove(0))));
        }
        if n == "ANCHORARRAY" && a.len() == 1 {
            return Ok(Expr::Spill(Box::new(a.remove(0))));
        }
        match funcs::lookup(&n) {
            Some(f) => {
                let d = &funcs::all()[f as usize];
                if a.len() < d.min as usize || a.len() > d.max as usize {
                    return Err(crate::tf!("{0} の引数の数が正しくありません: {1}", n, d.sig()));
                }
                Ok(Expr::Func(f, a))
            }
            None => {
                let id = id.strip_prefix("_xlpm.").unwrap_or(id);
                Ok(Expr::Call(Box::new(Expr::Name(sh, id.into())), a))
            }
        }
    }
    fn after_sheet(&mut self, sh: Sh) -> PR {
        if self.peek() == '#' {
            return self.primary();
        }
        let id = self.ident();
        if id.is_empty() {
            return Err(i18n::t("参照が必要です").into());
        }
        let next = self.peek();
        if next == '(' && !id.contains('$') {
            return self.func(sh, &id);
        }
        if let Some(a) = self.cellref(&id) {
            if next == ':' {
                let save = self.i;
                self.i += 1;
                let id2 = self.ident();
                if !matches!(self.peek(), '(' | '!') {
                    if let Some(b) = self.cellref(&id2) {
                        return Ok(Expr::Range(sh, a, b));
                    }
                }
                self.i = save;
            }
            return Ok(Expr::Cell(sh, a));
        }
        if next == ':' {
            let save = self.i;
            self.i += 1;
            let id2 = self.ident();
            if let (Some((c1, a1)), Some((c2, a2))) = (self.colref(&id), self.colref(&id2)) {
                return Ok(Expr::Range(sh, RefA::make(0, c1, true, a1, self.base), RefA::make(MAX_ROW, c2, true, a2, self.base)));
            }
            if let Some(e) = self.rowrange(sh, &id, &id2) {
                return Ok(e);
            }
            self.i = save;
        }
        if id.eq_ignore_ascii_case("TRUE") {
            return Ok(Expr::Bool(true));
        }
        if id.eq_ignore_ascii_case("FALSE") {
            return Ok(Expr::Bool(false));
        }
        if next == '[' {
            return self.table(id.into());
        }
        if id.contains('$') || id.starts_with(|c: char| c.is_ascii_digit()) {
            return Err(crate::tf!("「{0}」を解釈できません", id));
        }
        let id = id.strip_prefix("_xlpm.").unwrap_or(&id);
        Ok(Expr::Name(sh, id.into()))
    }
    /// 構造化参照の [] の中身を読む。' はエスケープ。
    fn bracket(&mut self, nested: bool) -> Result<String, String> {
        let mut t = String::new();
        loop {
            match self.peek() {
                '\0' => return Err(i18n::t("「]」が足りません").into()),
                '\'' => {
                    if self.at(self.i + 1) != '\0' {
                        t.push(self.at(self.i + 1));
                    }
                    self.i += 2;
                }
                ']' => {
                    self.i += 1;
                    return Ok(t);
                }
                '[' if !nested => return Err(i18n::t("「[」の位置が正しくありません").into()),
                c => {
                    t.push(c);
                    self.i += 1;
                }
            }
        }
    }
    fn table(&mut self, name: Rc<str>) -> PR {
        self.i += 1;
        let mut part = 0u8;
        let mut cols: Vec<Rc<str>> = vec![];
        let special = |t: &str| match t.to_lowercase().as_str() {
            "#all" | "#すべて" => Some(T_ALL),
            "#headers" | "#見出し" => Some(T_HEAD),
            "#data" | "#データ" => Some(T_DATA),
            "#totals" | "#集計" => Some(T_TOTAL),
            "#this row" | "#この行" => Some(T_THIS),
            _ => None,
        };
        self.ws();
        if self.peek() == '@' {
            part = T_THIS;
            self.i += 1;
        }
        self.ws();
        if self.peek() == '[' {
            loop {
                self.ws();
                if self.peek() != '[' {
                    return Err(i18n::t("構造化参照を解釈できません").into());
                }
                self.i += 1;
                let t = self.bracket(true)?;
                match special(t.trim()) {
                    Some(p) => part |= p,
                    None => cols.push(t.trim().into()),
                }
                self.ws();
                match self.peek() {
                    ',' | ':' => self.i += 1,
                    ']' => {
                        self.i += 1;
                        break;
                    }
                    _ => return Err(i18n::t("構造化参照を解釈できません").into()),
                }
            }
        } else {
            let t = self.bracket(false)?;
            let t = t.trim();
            match special(t) {
                Some(p) => part |= p,
                None if t.is_empty() => {}
                None => cols.push(t.into()),
            }
        }
        if cols.len() > 2 {
            return Err(i18n::t("構造化参照の列が多すぎます").into());
        }
        let mut it = cols.into_iter();
        Ok(Expr::Table { name, part, c1: it.next(), c2: it.next() })
    }
}

// ───────── 文字列化 ─────────
pub struct Printer<'a> {
    pub base: (u32, u16),
    pub sheet: &'a dyn Fn(u16) -> Option<String>,
    /// xlsx 保存用（_xlfn. などの接頭辞を付ける）
    pub file: bool,
    pub bound: Vec<Rc<str>>,
    pub r1c1: bool,
}

pub fn quote_sheet(n: &str) -> String {
    let plain = !n.is_empty() && n.chars().all(|c| c.is_alphanumeric() || c == '_' || c == 'ー') && !n.starts_with(|c: char| c.is_ascii_digit()) && parse_cell(n).is_none() && parse_col(n).is_none();
    if plain {
        n.into()
    } else {
        format!("'{}'", n.replace('\'', "''"))
    }
}

impl Printer<'_> {
    fn sh(&self, o: &mut String, s: &Sh) -> bool {
        match s {
            Sh::Own => true,
            Sh::One(i) => match (self.sheet)(*i) {
                Some(n) => {
                    let _ = write!(o, "{}!", quote_sheet(&n));
                    true
                }
                None => false,
            },
            Sh::Span(a, b) => match ((self.sheet)(*a), (self.sheet)(*b)) {
                (Some(a), Some(b)) => {
                    if quote_sheet(&a) == a && quote_sheet(&b) == b {
                        let _ = write!(o, "{a}:{b}!");
                    } else {
                        let _ = write!(o, "'{}:{}'!", a.replace('\'', "''"), b.replace('\'', "''"));
                    }
                    true
                }
                _ => false,
            },
        }
    }
    fn cell(&self, o: &mut String, a: &RefA) -> bool {
        let Some((r, c)) = a.at(self.base) else { return false };
        if self.r1c1 {
            let f = |p: &str, v: i32, ab: bool| {
                if ab {
                    format!("{p}{}", v + 1)
                } else if v == 0 {
                    p.into()
                } else {
                    format!("{p}[{v}]")
                }
            };
            let _ = write!(o, "{}{}", f("R", a.row, a.ra), f("C", a.col, a.ca));
            return true;
        }
        let d = |x: bool| if x { "$" } else { "" };
        let _ = write!(o, "{}{}{}{}", d(a.ca), col_name(c), d(a.ra), r + 1);
        true
    }
    fn range(&self, o: &mut String, a: &RefA, b: &RefA) -> bool {
        let (Some((r1, c1)), Some((r2, c2))) = (a.at(self.base), b.at(self.base)) else { return false };
        let d = |x: bool| if x { "$" } else { "" };
        if !self.r1c1 && a.ra && b.ra && r1 == 0 && r2 == MAX_ROW {
            let _ = write!(o, "{}{}:{}{}", d(a.ca), col_name(c1), d(b.ca), col_name(c2));
            return true;
        }
        if !self.r1c1 && a.ca && b.ca && c1 == 0 && c2 == MAX_COL {
            let _ = write!(o, "{}{}:{}{}", d(a.ra), r1 + 1, d(b.ra), r2 + 1);
            return true;
        }
        let x = self.cell(o, a);
        o.push(':');
        x && self.cell(o, b)
    }
    fn table(&self, o: &mut String, name: &str, part: u8, c1: &Option<Rc<str>>, c2: &Option<Rc<str>>) {
        let esc = |s: &str| {
            let mut t = String::new();
            for c in s.chars() {
                if matches!(c, '[' | ']' | '#' | '\'' | '@') {
                    t.push('\'');
                }
                t.push(c);
            }
            t
        };
        o.push_str(name);
        if part == T_THIS && !self.file {
            let t = match (c1, c2) {
                (None, _) => "[@]".into(),
                (Some(a), None) if a.chars().all(char::is_alphanumeric) => format!("[@{a}]"),
                (Some(a), None) => format!("[@[{}]]", esc(a)),
                (Some(a), Some(b)) => format!("[@[{}]:[{}]]", esc(a), esc(b)),
            };
            o.push_str(&t);
            return;
        }
        let mut v = vec![];
        for (f, t) in [(T_ALL, "#All"), (T_HEAD, "#Headers"), (T_DATA, "#Data"), (T_TOTAL, "#Totals"), (T_THIS, "#This Row")] {
            if part & f != 0 {
                v.push(format!("[{t}]"));
            }
        }
        match (c1, c2) {
            (Some(a), Some(b)) => v.push(format!("[{}]:[{}]", esc(a), esc(b))),
            (Some(a), None) => v.push(format!("[{}]", esc(a))),
            _ => {}
        }
        if v.len() == 1 && c2.is_none() {
            o.push_str(&v[0]);
        } else {
            let _ = write!(o, "[{}]", v.join(","));
        }
    }
    pub fn p(&mut self, o: &mut String, e: &Expr) {
        match e {
            Expr::Num(n) => o.push_str(&crate::numfmt::full(f64::from_bits(*n))),
            Expr::Str(s) => {
                let _ = write!(o, "\"{}\"", s.replace('"', "\"\""));
            }
            Expr::Bool(b) => o.push_str(if *b { "TRUE" } else { "FALSE" }),
            Expr::Err(e) => o.push_str(e.text()),
            Expr::Missing => {}
            Expr::Cell(s, a) => {
                let l = o.len();
                if !(self.sh(o, s) && self.cell(o, a)) {
                    o.truncate(l);
                    o.push_str("#REF!");
                }
            }
            Expr::Range(s, a, b) => {
                let l = o.len();
                if !(self.sh(o, s) && self.range(o, a, b)) {
                    o.truncate(l);
                    o.push_str("#REF!");
                }
            }
            Expr::Name(s, n) => {
                if !self.sh(o, s) {
                    o.push_str("#REF!");
                    return;
                }
                if self.file && self.bound.iter().any(|b| b.eq_ignore_ascii_case(n)) {
                    o.push_str("_xlpm.");
                }
                o.push_str(n);
            }
            Expr::Table { name, part, c1, c2 } => self.table(o, name, *part, c1, c2),
            Expr::Spill(a) => {
                o.push_str(if self.file { "_xlfn.ANCHORARRAY(" } else { "" });
                self.p(o, a);
                o.push(if self.file { ')' } else { '#' });
            }
            Expr::At(a) => {
                o.push_str(if self.file { "_xlfn.SINGLE(" } else { "@" });
                self.p(o, a);
                o.push_str(if self.file { ")" } else { "" });
            }
            Expr::Bin(op, a, b) => {
                self.p(o, a);
                o.push_str(op.text());
                self.p(o, b);
            }
            Expr::Neg(a) => {
                o.push('-');
                self.p(o, a);
            }
            Expr::Plus(a) => {
                o.push('+');
                self.p(o, a);
            }
            Expr::Pct(a) => {
                self.p(o, a);
                o.push('%');
            }
            Expr::Func(f, a) => {
                let name = funcs::all()[*f as usize].name;
                if self.file {
                    o.push_str(funcs::file_prefix(name));
                }
                // 日本語版の関数名とファイル上の名前の対応
                o.push_str(match name {
                    "JIS" if self.file => "DBCS",
                    "YEN" if self.file => "DOLLAR",
                    "DOLLAR" if self.file => "USDOLLAR",
                    n => n,
                });
                let n = self.bound.len();
                if self.file && (name == "LET" || name == "LAMBDA") {
                    let step = if name == "LET" { 2 } else { 1 };
                    for x in a[..a.len().saturating_sub(1)].iter().step_by(step) {
                        if let Expr::Name(_, n) = x {
                            self.bound.push(n.clone());
                        }
                    }
                }
                self.list(o, a);
                self.bound.truncate(n);
            }
            Expr::Call(f, a) => {
                self.p(o, f);
                self.list(o, a);
            }
            Expr::Array(rows) => {
                o.push('{');
                for (i, r) in rows.iter().enumerate() {
                    if i > 0 {
                        o.push(';');
                    }
                    for (j, x) in r.iter().enumerate() {
                        if j > 0 {
                            o.push(',');
                        }
                        self.p(o, x);
                    }
                }
                o.push('}');
            }
            Expr::Paren(a) => {
                o.push('(');
                self.p(o, a);
                o.push(')');
            }
            Expr::Union(v) => {
                for (i, x) in v.iter().enumerate() {
                    if i > 0 {
                        o.push(',');
                    }
                    self.p(o, x);
                }
            }
            Expr::Inter(a, b) => {
                self.p(o, a);
                o.push(' ');
                self.p(o, b);
            }
            Expr::Colon(a, b) => {
                self.p(o, a);
                o.push(':');
                self.p(o, b);
            }
        }
    }
    fn list(&mut self, o: &mut String, a: &[Expr]) {
        o.push('(');
        for (i, x) in a.iter().enumerate() {
            if i > 0 {
                o.push(',');
            }
            self.p(o, x);
        }
        o.push(')');
    }
}

// ───────── 変換 ─────────
impl Expr {
    /// 子を f で写した木を作る。
    pub fn map(&self, f: &mut dyn FnMut(&Expr) -> Expr) -> Expr {
        match self {
            Expr::Spill(a) => Expr::Spill(Box::new(f(a))),
            Expr::At(a) => Expr::At(Box::new(f(a))),
            Expr::Neg(a) => Expr::Neg(Box::new(f(a))),
            Expr::Plus(a) => Expr::Plus(Box::new(f(a))),
            Expr::Pct(a) => Expr::Pct(Box::new(f(a))),
            Expr::Paren(a) => Expr::Paren(Box::new(f(a))),
            Expr::Bin(o, x, y) => Expr::Bin(*o, Box::new(f(x)), Box::new(f(y))),
            Expr::Inter(x, y) => Expr::Inter(Box::new(f(x)), Box::new(f(y))),
            Expr::Colon(x, y) => Expr::Colon(Box::new(f(x)), Box::new(f(y))),
            Expr::Func(i, a) => Expr::Func(*i, a.iter().map(f).collect()),
            Expr::Union(a) => Expr::Union(a.iter().map(f).collect()),
            Expr::Call(g, a) => {
                let g = Box::new(f(g));
                Expr::Call(g, a.iter().map(f).collect())
            }
            e => e.clone(),
        }
    }
    pub fn walk(&self, f: &mut dyn FnMut(&Expr)) {
        self.walk_if(&mut |e| {
            f(e);
            true
        });
    }
    /// f が false を返した所より下は見ない
    pub fn walk_if(&self, f: &mut dyn FnMut(&Expr) -> bool) {
        if !f(self) {
            return;
        }
        match self {
            Expr::Spill(a) | Expr::At(a) | Expr::Neg(a) | Expr::Plus(a) | Expr::Pct(a) | Expr::Paren(a) => a.walk_if(f),
            Expr::Bin(_, x, y) | Expr::Inter(x, y) | Expr::Colon(x, y) => {
                x.walk_if(f);
                y.walk_if(f);
            }
            Expr::Func(_, a) | Expr::Union(a) => a.iter().for_each(|x| x.walk_if(f)),
            Expr::Call(g, a) => {
                g.walk_if(f);
                a.iter().for_each(|x| x.walk_if(f));
            }
            _ => {}
        }
    }
    /// 参照の付け替え。own は式が置かれた（移動前の）シート、own2 は移動後のシート。
    /// f は絶対範囲→新しい絶対範囲（None は #REF!）。
    pub fn adjust(&self, own: u16, own2: u16, old: (u32, u16), new: (u32, u16), f: &dyn Fn(Range) -> Option<Range>) -> Expr {
        let sid = |s: &Sh| match s {
            Sh::Own => own,
            Sh::One(i) | Sh::Span(i, _) => *i,
        };
        let out = |s: &Sh, n: u16| match s {
            Sh::Span(..) => *s,
            Sh::Own if n == own2 => Sh::Own,
            _ => Sh::One(n),
        };
        match self {
            Expr::Cell(s, a) => {
                let Some((r, c)) = a.at(old) else { return Expr::Err(Er::Ref) };
                match f(Range::cell(sid(s), r, c)) {
                    Some(n) => Expr::Cell(out(s, n.sheet), RefA::make(n.r1, n.c1, a.ra, a.ca, new)),
                    None => Expr::Err(Er::Ref),
                }
            }
            Expr::Range(s, a, b) => {
                let (Some((r1, c1)), Some((r2, c2))) = (a.at(old), b.at(old)) else { return Expr::Err(Er::Ref) };
                match f(Range::new(sid(s), r1, c1, r2, c2)) {
                    Some(n) => {
                        let (ra, rb) = if r1 <= r2 { (n.r1, n.r2) } else { (n.r2, n.r1) };
                        let (ca, cb) = if c1 <= c2 { (n.c1, n.c2) } else { (n.c2, n.c1) };
                        Expr::Range(out(s, n.sheet), RefA::make(ra, ca, a.ra, a.ca, new), RefA::make(rb, cb, b.ra, b.ca, new))
                    }
                    None => Expr::Err(Er::Ref),
                }
            }
            e => e.map(&mut |x| x.adjust(own, own2, old, new, f)),
        }
    }
}

/// F4: カーソル位置の参照を A1 → $A$1 → A$1 → $A1 と切り替える。戻り値は (新文字列, 開始, 終了)（文字数）。
pub fn cycle_abs(text: &str, caret: usize) -> Option<(String, usize, usize)> {
    let s: Vec<char> = text.chars().collect();
    let ok = |c: char| c.is_ascii_alphanumeric() || c == '$';
    let mut a = caret.min(s.len());
    while a > 0 && ok(s[a - 1]) {
        a -= 1;
    }
    let mut b = caret.min(s.len());
    while b < s.len() && ok(s[b]) {
        b += 1;
    }
    let w: String = s[a..b].iter().collect();
    let plain: String = w.chars().filter(|c| *c != '$').collect();
    let (r, c) = parse_cell(&plain)?;
    let (nc, nr) = match (w.starts_with('$'), w[1..].contains('$')) {
        (false, false) => (true, true),
        (true, true) => (false, true),
        (false, true) => (true, false),
        (true, false) => (false, false),
    };
    let d = |x: bool| if x { "$" } else { "" };
    let n = format!("{}{}{}{}", d(nc), col_name(c), d(nr), r + 1);
    let end = a + n.chars().count();
    Some((s[..a].iter().collect::<String>() + &n + &s[b..].iter().collect::<String>(), a, end))
}
