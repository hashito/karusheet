//! ブック全体。編集 → 差分検出 → 依存セルだけ再計算、の流れと、元に戻す/やり直し。
use crate::eval::Ctx;
use crate::formula::*;
use crate::funcs;
use crate::i18n;
use crate::numfmt;
use crate::sheet::*;
use crate::style::*;
use crate::value::*;
use std::cell::{Cell as StdCell, RefCell};
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::rc::Rc;

pub type Key = (u16, u32, u16);

/// VLOOKUP などの完全一致を速くする索引
#[derive(Default)]
pub struct Index {
    nums: Map<u64, u32>,
    strs: std::collections::HashMap<String, u32>,
    bools: [Option<u32>; 2],
}
impl Index {
    pub fn find(&self, k: &Value) -> Option<u32> {
        match k {
            Value::Num(n) => self.nums.get(&(n + 0.0).to_bits()).copied(),
            Value::Str(s) => self.strs.get(&s.to_lowercase()).copied(),
            Value::Bool(b) => self.bools[*b as usize],
            _ => None,
        }
    }
}

#[derive(Default)]
struct Deps {
    prec: Map<Key, Box<[Range]>>,
    by: Map<Range, Set<Key>>,
    blocks: Map<(u16, u16, u32), Vec<Range>>,
    big: Vec<Range>,
    volatile: Set<Key>,
}
impl Deps {
    fn blocks_of(g: &Range) -> Option<Vec<(u16, u16, u32)>> {
        let n = g.cols() as u64 * ((g.r2 >> 8) - (g.r1 >> 8) + 1) as u64;
        (n <= 64).then(|| (g.c1..=g.c2).flat_map(|c| (g.r1 >> 8..=g.r2 >> 8).map(move |b| (g.sheet, c, b))).collect())
    }
    fn add(&mut self, k: Key, p: Vec<Range>, vol: bool) {
        for g in &p {
            let e = self.by.entry(*g).or_default();
            if e.is_empty() && !g.is_cell() {
                match Self::blocks_of(g) {
                    Some(v) => v.into_iter().for_each(|b| self.blocks.entry(b).or_default().push(*g)),
                    None => self.big.push(*g),
                }
            }
            e.insert(k);
        }
        if vol {
            self.volatile.insert(k);
        }
        self.prec.insert(k, p.into_boxed_slice());
    }
    fn remove(&mut self, k: &Key) {
        self.volatile.remove(k);
        let Some(p) = self.prec.remove(k) else { return };
        for g in p.iter() {
            let Some(e) = self.by.get_mut(g) else { continue };
            e.remove(k);
            if e.is_empty() {
                self.by.remove(g);
                if !g.is_cell() {
                    match Self::blocks_of(g) {
                        Some(v) => v.into_iter().for_each(|b| {
                            if let Some(l) = self.blocks.get_mut(&b) {
                                l.retain(|x| x != g);
                                if l.is_empty() {
                                    self.blocks.remove(&b);
                                }
                            }
                        }),
                        None => self.big.retain(|x| x != g),
                    }
                }
            }
        }
    }
    /// セルを含む参照範囲
    fn ranges(&self, k: &Key, f: &mut dyn FnMut(&Range)) {
        let c = Range::cell(k.0, k.1, k.2);
        if self.by.contains_key(&c) {
            f(&c);
        }
        if let Some(l) = self.blocks.get(&(k.0, k.2, k.1 >> 8)) {
            l.iter().filter(|g| g.has(k.1, k.2)).for_each(&mut *f);
        }
        self.big.iter().filter(|g| g.sheet == k.0 && g.has(k.1, k.2)).for_each(f);
    }
}

#[derive(Default)]
struct Dirty {
    m: Map<(u16, u16), BTreeSet<u32>>,
    n: usize,
}
impl Dirty {
    fn add(&mut self, k: Key) -> bool {
        let x = self.m.entry((k.0, k.2)).or_default().insert(k.1);
        self.n += x as usize;
        x
    }
    fn del(&mut self, k: &Key) {
        if let Some(s) = self.m.get_mut(&(k.0, k.2)) {
            self.n -= s.remove(&k.1) as usize;
            if s.is_empty() {
                self.m.remove(&(k.0, k.2));
            }
        }
    }
    fn first_in(&self, g: &Range, skip: Option<Key>) -> Option<Key> {
        if self.n == 0 {
            return None;
        }
        let look = |c: u16, s: &BTreeSet<u32>| s.range(g.r1..=g.r2).map(|r| (g.sheet, *r, c)).find(|k| Some(*k) != skip);
        if g.cols() <= self.m.len() {
            (g.c1..=g.c2).find_map(|c| self.m.get(&(g.sheet, c)).and_then(|s| look(c, s)))
        } else {
            self.m.iter().filter(|(k, _)| k.0 == g.sheet && k.1 >= g.c1 && k.1 <= g.c2).find_map(|(k, s)| look(k.1, s))
        }
    }
    fn first(&self) -> Option<Key> {
        self.m.iter().next().and_then(|(k, s)| s.iter().next().map(|r| (k.0, *r, k.1)))
    }
}

#[derive(Clone)]
pub struct Snap {
    pub sheets: Vec<Rc<Sheet>>,
    pub names: Rc<Vec<DefName>>,
    pub active: usize,
    pub label: String,
}

pub struct Book {
    pub sheets: Vec<Rc<Sheet>>,
    pub names: Rc<Vec<DefName>>,
    pub styles: Styles,
    pub path: Option<PathBuf>,
    pub active: usize,
    pub manual: bool,
    pub iterate: bool,
    pub max_iter: u32,
    pub max_change: f64,
    pub modified: bool,
    /// シート構成の保護
    pub locked: bool,
    /// 読み込んだが保存では残せない要素
    pub lossy: Vec<String>,
    pub circular: Option<Key>,
    pub undo: Vec<Snap>,
    pub redo: Vec<Snap>,
    next_id: u16,
    deps: Deps,
    dirty: Dirty,
    blocked: Set<Key>,
    index: RefCell<Map<Range, Rc<Index>>>,
    ext: StdCell<Option<(u32, u16)>>,
}

impl Default for Book {
    fn default() -> Book {
        Book::new()
    }
}
impl Book {
    pub fn empty() -> Book {
        Book {
            sheets: vec![],
            names: Default::default(),
            styles: Default::default(),
            path: None,
            active: 0,
            manual: false,
            iterate: false,
            max_iter: 100,
            max_change: 0.001,
            modified: false,
            locked: false,
            lossy: vec![],
            circular: None,
            undo: vec![],
            redo: vec![],
            next_id: 1,
            deps: Default::default(),
            dirty: Default::default(),
            blocked: Default::default(),
            index: Default::default(),
            ext: Default::default(),
        }
    }
    pub fn new() -> Book {
        let mut b = Book::empty();
        b.add_sheet("Sheet1", 0);
        b
    }
    // ───── 参照 ─────
    pub fn sheet(&self, id: u16) -> Option<&Sheet> {
        self.sheets.iter().find(|s| s.id == id).map(|s| &**s)
    }
    pub fn pos(&self, id: u16) -> Option<usize> {
        self.sheets.iter().position(|s| s.id == id)
    }
    pub fn sheet_by_name(&self, n: &str) -> Option<&Sheet> {
        self.sheets.iter().find(|s| cmp_text(&s.name, n).is_eq()).map(|s| &**s)
    }
    pub fn cur(&self) -> &Sheet {
        &self.sheets[self.active]
    }
    pub fn cur_mut(&mut self) -> &mut Sheet {
        Rc::make_mut(&mut self.sheets[self.active])
    }
    pub fn sheet_mut(&mut self, i: usize) -> &mut Sheet {
        Rc::make_mut(&mut self.sheets[i])
    }
    pub fn span(&self, a: u16, b: u16) -> Option<Vec<u16>> {
        let (p, q) = (self.pos(a)?, self.pos(b)?);
        Some(self.sheets[p.min(q)..=p.max(q)].iter().map(|s| s.id).collect())
    }
    pub fn add_sheet(&mut self, name: &str, at: usize) -> u16 {
        let id = self.next_id;
        self.next_id += 1;
        self.sheets.insert(at.min(self.sheets.len()), Rc::new(Sheet::new(id, name)));
        id
    }
    pub fn new_id(&mut self) -> u16 {
        self.next_id += 1;
        self.next_id - 1
    }
    pub fn file_name(&self) -> String {
        self.path.as_ref().and_then(|p| p.file_name()).map_or("Book1".into(), |s| s.to_string_lossy().into())
    }
    pub fn dir(&self) -> String {
        self.path.as_ref().and_then(|p| p.parent()).map_or(String::new(), |s| s.to_string_lossy().into())
    }
    pub fn find_name(&self, n: &str, scope: u16) -> Option<&DefName> {
        let eq = |d: &&DefName| cmp_text(&d.name, n).is_eq();
        self.names.iter().filter(eq).find(|d| d.scope == Some(scope)).or_else(|| self.names.iter().filter(eq).find(|d| d.scope.is_none()))
    }
    pub fn table(&self, n: &str) -> Option<&Rc<Table>> {
        self.sheets.iter().flat_map(|s| &s.tables).find(|t| cmp_text(&t.name, n).is_eq())
    }
    #[allow(clippy::too_many_arguments)]
    pub fn table_ref(&self, sheet: u16, r: u32, c: u16, name: &str, part: u8, c1: Option<&str>, c2: Option<&str>) -> Result<Range, Er> {
        let t = if name.is_empty() { self.sheet(sheet).and_then(|s| s.table_at(r, c)).ok_or(Er::Value)? } else { self.table(name).ok_or(Er::Name)? };
        let mut g = t.range;
        if let Some(a) = c1 {
            let f = |n: &str| t.cols.iter().position(|x| cmp_text(&x.name, n).is_eq()).ok_or(Er::Ref);
            let i = f(a)?;
            let j = c2.map_or(Ok(i), f)?;
            g.c2 = g.c1 + i.max(j) as u16;
            g.c1 += i.min(j) as u16;
        }
        let d = t.data();
        let (mut lo, mut hi) = (u32::MAX, 0);
        let mut inc = |a: u32, b: u32| {
            lo = lo.min(a);
            hi = hi.max(b);
        };
        if part & T_ALL != 0 {
            inc(g.r1, g.r2);
        }
        if part & T_HEAD != 0 && t.header {
            inc(t.range.r1, t.range.r1);
        }
        if part & T_TOTAL != 0 && t.totals {
            inc(t.range.r2, t.range.r2);
        }
        if part & T_DATA != 0 || part == 0 {
            inc(d.r1, d.r2);
        }
        if part & T_THIS != 0 {
            if r < d.r1 || r > d.r2 {
                return Err(Er::Value);
            }
            inc(r, r);
        }
        if lo == u32::MAX {
            return Err(Er::Ref);
        }
        Ok(Range { r1: lo, r2: hi, ..g })
    }
    pub fn extent(&self) -> (u32, u16) {
        if let Some(e) = self.ext.get() {
            return e;
        }
        let e = self.sheets.iter().filter_map(|s| s.used()).fold((0, 0), |a, b| (a.0.max(b.0), a.1.max(b.1)));
        self.ext.set(Some(e));
        e
    }
    pub fn index(&self, g: &Range) -> Rc<Index> {
        if let Some(i) = self.index.borrow().get(g) {
            return i.clone();
        }
        let mut x = Index::default();
        if let Some(s) = self.sheet(g.sheet) {
            for (r, c) in s.col_iter(g.c1, g.r1, g.r2) {
                let i = r - g.r1;
                match &c.v {
                    Value::Num(n) => {
                        x.nums.entry((n + 0.0).to_bits()).or_insert(i);
                    }
                    Value::Str(t) => {
                        x.strs.entry(t.to_lowercase()).or_insert(i);
                    }
                    Value::Bool(b) => {
                        x.bools[*b as usize].get_or_insert(i);
                    }
                    _ => {}
                }
            }
        }
        let x = Rc::new(x);
        self.index.borrow_mut().insert(*g, x.clone());
        x
    }
    pub fn dirty_in(&self, g: &Range, skip: Option<Key>) -> Option<Key> {
        self.dirty.first_in(g, skip)
    }

    // ───── 数式と文字列 ─────
    pub fn parse(&self, src: &str, r: u32, c: u16) -> Result<Rc<Formula>, String> {
        parse(src, (r, c), &|n| self.sheet_by_name(n).map(|s| s.id)).map(plain)
    }
    pub fn print(&self, f: &Formula, r: u32, c: u16, file: bool) -> String {
        if let Some(t) = &f.opaque {
            return t.to_string();
        }
        let mut o = String::new();
        Printer { base: (r, c), sheet: &|i| self.sheet(i).map(|s| s.name.clone()), file, bound: vec![], r1c1: false }.p(&mut o, &f.ast);
        o
    }
    pub fn formula_text(&self, sheet: u16, r: u32, c: u16) -> Option<String> {
        let f = self.sheet(sheet)?.get(r, c)?.f.clone()?;
        let t = self.print(&f, r, c, false);
        Some(if f.cse.is_some() { format!("{{={t}}}") } else { format!("={t}") })
    }
    /// 編集欄に出す文字列
    pub fn input_text(&self, sheet: u16, r: u32, c: u16) -> String {
        let Some(s) = self.sheet(sheet) else { return String::new() };
        let Some(x) = s.get(r, c) else { return String::new() };
        if let Some(f) = &x.f {
            return format!("={}", self.print(f, r, c, false));
        }
        if x.spill {
            return s.spill_anchor(r, c).and_then(|g| self.formula_text(sheet, g.r1, g.c1)).unwrap_or_default();
        }
        let st = self.styles.get(x.s);
        match &x.v {
            Value::Num(n) if numfmt::is_date(&st.fmt) && *n >= 0.0 && *n < 2958466.0 => {
                let f = if n.fract() == 0.0 {
                    "yyyy/m/d"
                } else if *n < 1.0 {
                    "h:mm:ss"
                } else {
                    "yyyy/m/d h:mm:ss"
                };
                numfmt::format_num(*n, f).text
            }
            Value::Num(n) if st.fmt.ends_with('%') => format!("{}%", numfmt::general(n * 100.0)),
            Value::Str(t) if st.quote || (&*st.fmt != "@" && (t.starts_with(['=', '\'']) || numfmt::parse_number(t).is_some())) => format!("'{t}"),
            v => v.show(),
        }
    }
    /// 表示文字列
    pub fn shown(&self, s: &Sheet, r: u32, c: u16) -> String {
        s.get(r, c).map_or(String::new(), |x| numfmt::format(&x.v, &self.styles.get(x.s).fmt).text)
    }

    // ───── 入力 ─────
    /// 入力文字列をセルに入れる（差分検出は commit 側）
    pub fn set_input(&mut self, si: usize, r: u32, c: u16, text: &str) -> Result<(), String> {
        let sid = self.sheets[si].id;
        let st = self.sheets[si].style_at(r, c);
        let style = self.styles.get(st).clone();
        let mut nst = st;
        let mut set_fmt = |b: &mut Book, f: &str| {
            if &*style.fmt == "General" {
                nst = b.styles.add(Style { fmt: f.into(), ..(*style).clone() });
            }
        };
        let mut cell = Cell::default();
        if text.is_empty() {
            let s = self.sheet_mut(si);
            match s.get(r, c) {
                Some(_) if st != 0 => {
                    let x = s.cell_mut(r, c);
                    x.v = Value::Empty;
                    x.f = None;
                    x.spill = false;
                }
                _ => {
                    s.remove(r, c);
                }
            }
            return Ok(());
        }
        if text.encode_utf16().count() > 32767 {
            return Err(i18n::t("1つのセルに入力できるのは 32,767 文字までです").into());
        }
        let text_fmt = numfmt::is_text(&style.fmt);
        let lead = text.chars().next().unwrap();
        let formula = !text_fmt && text.len() > 1 && (lead == '=' || (matches!(lead, '+' | '-' | '@') && numfmt::parse_number(text).is_none()));
        if formula {
            let f = self.parse(text, r, c)?;
            if &*style.fmt == "General" {
                if let Some(f) = self.auto_fmt(&f.ast, sid, r, c) {
                    set_fmt(self, &f);
                }
            }
            cell.f = Some(f);
        } else if let Some(t) = text.strip_prefix('\'') {
            cell.v = t.into();
            nst = self.styles.add(Style { quote: true, ..(*style).clone() });
        } else if text_fmt {
            cell.v = text.into();
        } else if let Some((n, f)) = numfmt::parse_number(text) {
            cell.v = Value::Num(n);
            // パーセント書式のセルに 5 と打てば 5%
            if style.fmt.ends_with('%') && f.is_none() && n.abs() >= 1.0 {
                cell.v = Value::Num(n / 100.0);
            }
            if let Some(f) = f {
                set_fmt(self, f);
            }
        } else if text.eq_ignore_ascii_case("TRUE") || text.eq_ignore_ascii_case("FALSE") {
            cell.v = Value::Bool(text.eq_ignore_ascii_case("TRUE"));
        } else if let Some(e) = Er::parse(text) {
            cell.v = Value::Err(e);
        } else {
            cell.v = text.into();
            if text.contains('\n') && !style.wrap {
                nst = self.styles.add(Style { wrap: true, ..(*style).clone() });
            }
        }
        cell.s = nst;
        self.sheet_mut(si).put(r, c, cell);
        Ok(())
    }
    /// 日付関数や参照先から表示形式を引き継ぐ
    fn auto_fmt(&self, e: &Expr, sheet: u16, r: u32, c: u16) -> Option<Rc<str>> {
        match e {
            Expr::Func(f, a) => match funcs::all()[*f as usize].name {
                "TODAY" | "DATE" | "DATEVALUE" => Some("yyyy/m/d".into()),
                "NOW" => Some("yyyy/m/d h:mm".into()),
                "TIME" => Some("h:mm AM/PM".into()),
                "PERCENTOF" => Some("0%".into()),
                "PMT" | "PV" | "FV" | "PPMT" | "IPMT" | "NPV" | "SLN" | "DB" | "DDB" | "SYD" => Some("\"¥\"#,##0;[Red]\"¥\"-#,##0".into()),
                "SUM" | "MAX" | "MIN" | "AVERAGE" | "SUMIF" | "IF" => self.auto_fmt(a.iter().rfind(|x| matches!(x, Expr::Cell(..) | Expr::Range(..)))?, sheet, r, c),
                _ => None,
            },
            Expr::Cell(s, a) | Expr::Range(s, a, _) => {
                let id = match s {
                    Sh::Own => sheet,
                    Sh::One(i) | Sh::Span(i, _) => *i,
                };
                let (r, c) = a.at((r, c))?;
                let s = self.sheet(id)?;
                let f = &self.styles.get(s.style_at(r, c)).fmt;
                (&**f != "General" && &**f != "@").then(|| f.clone())
            }
            Expr::Bin(Op::Add | Op::Sub, a, b) => {
                let (x, y) = (self.auto_fmt(a, sheet, r, c), self.auto_fmt(b, sheet, r, c));
                match (x, y) {
                    // 日付どうしの差は日数
                    (Some(p), Some(q)) if numfmt::is_date(&p) && numfmt::is_date(&q) && matches!(e, Expr::Bin(Op::Sub, ..)) && p.contains('d') => None,
                    (p, q) => p.or(q),
                }
            }
            Expr::Paren(a) | Expr::Neg(a) => self.auto_fmt(a, sheet, r, c),
            _ => None,
        }
    }

    // ───── 編集の確定 ─────
    pub fn snap(&self, label: &str) -> Snap {
        Snap { sheets: self.sheets.clone(), names: self.names.clone(), active: self.active, label: label.into() }
    }
    /// f の中の変更をひとまとまりの操作として記録し、必要な分だけ再計算する
    pub fn edit<T>(&mut self, label: &str, f: impl FnOnce(&mut Book) -> T) -> T {
        let before = self.snap(label);
        let r = f(self);
        self.commit(before);
        r
    }
    pub fn try_edit<T, E>(&mut self, label: &str, f: impl FnOnce(&mut Book) -> Result<T, E>) -> Result<T, E> {
        let before = self.snap(label);
        match f(self) {
            Ok(r) => {
                self.commit(before);
                Ok(r)
            }
            Err(e) => {
                self.sheets = before.sheets;
                self.names = before.names;
                self.active = before.active;
                Err(e)
            }
        }
    }
    fn unchanged(&self, s: &Snap) -> bool {
        Rc::ptr_eq(&self.names, &s.names) && self.sheets.len() == s.sheets.len() && self.sheets.iter().zip(&s.sheets).all(|(a, b)| Rc::ptr_eq(a, b))
    }
    pub fn commit(&mut self, before: Snap) {
        if self.unchanged(&before) {
            return;
        }
        self.after_change(&before);
        if self.sheets.iter().any(|s| !s.dtables.is_empty()) {
            self.refresh_tables();
        }
        self.undo.push(before);
        if self.undo.len() > 100 {
            self.undo.remove(0);
        }
        self.redo.clear();
        self.modified = true;
    }
    fn swap(&mut self, s: Snap) -> Snap {
        let now =
            Snap { sheets: std::mem::replace(&mut self.sheets, s.sheets), names: std::mem::replace(&mut self.names, s.names), active: std::mem::replace(&mut self.active, s.active), label: s.label };
        self.after_change(&now);
        self.modified = true;
        now
    }
    pub fn do_undo(&mut self) -> bool {
        let Some(s) = self.undo.pop() else { return false };
        let n = self.swap(s);
        self.redo.push(n);
        true
    }
    pub fn do_redo(&mut self) -> bool {
        let Some(s) = self.redo.pop() else { return false };
        let n = self.swap(s);
        self.undo.push(n);
        true
    }
    fn after_change(&mut self, old: &Snap) {
        self.index.borrow_mut().clear();
        self.ext.set(None);
        let shape = |v: &[Rc<Sheet>]| v.iter().map(|s| (s.id, s.name.clone())).collect::<Vec<_>>();
        let tables_same = self.sheets.iter().zip(&old.sheets).all(|(a, b)| a.tables.len() == b.tables.len() && a.tables.iter().zip(&b.tables).all(|(x, y)| Rc::ptr_eq(x, y)));
        if !Rc::ptr_eq(&self.names, &old.names) || shape(&self.sheets) != shape(&old.sheets) || !tables_same {
            self.rebuild();
            return;
        }
        let mut seeds = vec![];
        let mut fs: Vec<(Key, Option<Rc<Formula>>)> = vec![];
        for (n, o) in self.sheets.iter().zip(&old.sheets) {
            if Rc::ptr_eq(n, o) {
                continue;
            }
            let first = seeds.len();
            diff(o, n, &mut |r, c, a, b| {
                let k = (n.id, r, c);
                let (fa, fb) = (a.and_then(|x| x.f.as_ref()), b.and_then(|x| x.f.as_ref()));
                let same = match (fa, fb) {
                    (Some(x), Some(y)) => Rc::ptr_eq(x, y),
                    (None, None) => {
                        let v = |x: Option<&Cell>| x.map_or((Value::Empty, false), |x| (x.v.clone(), x.spill));
                        let (x, y) = (v(a), v(b));
                        x.0.same(&y.0) && x.1 == y.1
                    }
                    _ => false,
                };
                if !same {
                    if fa.is_some() || fb.is_some() {
                        fs.push((k, fb.cloned()));
                    }
                    seeds.push(k);
                }
            });
            // あふれ先や、あふれを妨げていたセルが変わったとき
            for (a, (h, w)) in &n.spills {
                let g = Range::new(n.id, a.0, a.1, a.0 + h - 1, a.1 + w - 1);
                if seeds[first..].iter().any(|k| g.has(k.1, k.2)) {
                    seeds.push((n.id, a.0, a.1));
                }
            }
            if seeds.len() > first {
                seeds.extend(self.blocked.iter().filter(|k| k.0 == n.id));
            }
            // 行の非表示が変わると SUBTOTAL が変わる
            if !Rc::ptr_eq(&n.rows, &o.rows) {
                for (r, i) in n.rows.iter() {
                    if o.rows.get(r).is_none_or(|j| j.off() != i.off()) {
                        seeds.extend((0..n.cols.len() as u16).map(|c| (n.id, *r, c)));
                    }
                }
                for (r, j) in o.rows.iter() {
                    if j.off() && !n.rows.contains_key(r) {
                        seeds.extend((0..n.cols.len() as u16).map(|c| (n.id, *r, c)));
                    }
                }
            }
        }
        for (k, f) in fs {
            self.deps.remove(&k);
            if let Some(f) = f {
                self.register(k, &f);
            }
        }
        seeds.extend(self.deps.volatile.iter());
        self.mark(seeds);
        if !self.manual {
            self.run();
        }
    }
    fn register(&mut self, k: Key, f: &Formula) {
        let mut v = vec![];
        let mut vol = false;
        self.precedents(k, &f.ast, &mut v, &mut vol, 0);
        v.sort();
        v.dedup();
        self.deps.add(k, v, vol);
    }
    /// 式が参照している範囲（名前やテーブルも展開する）
    fn precedents(&self, k: Key, e: &Expr, out: &mut Vec<Range>, vol: &mut bool, depth: u32) {
        if depth > 32 {
            return;
        }
        e.walk_if(&mut |x| {
            match x {
                Expr::Cell(s, a) | Expr::Range(s, a, _) => {
                    let b = if let Expr::Range(_, _, b) = x { b } else { a };
                    if let (Some((r1, c1)), Some((r2, c2))) = (a.at((k.1, k.2)), b.at((k.1, k.2))) {
                        match s {
                            Sh::Own => out.push(Range::new(k.0, r1, c1, r2, c2)),
                            Sh::One(i) => out.push(Range::new(*i, r1, c1, r2, c2)),
                            Sh::Span(p, q) => out.extend(self.span(*p, *q).unwrap_or_default().into_iter().map(|i| Range::new(i, r1, c1, r2, c2))),
                        }
                    }
                }
                Expr::Table { name, part, c1, c2 } => out.extend(self.table_ref(k.0, k.1, k.2, name, *part, c1.as_deref(), c2.as_deref())),
                Expr::Name(s, n) => {
                    let scope = if let Sh::One(i) = s { *i } else { k.0 };
                    if let Some(d) = self.find_name(n, scope) {
                        self.precedents(k, &d.f.ast, out, vol, depth + 1);
                    } else {
                        out.extend(self.table_ref(k.0, k.1, k.2, n, 0, None, None));
                    }
                }
                // 値ではなく位置だけを使う関数は、参照先の変化に左右されない
                Expr::Func(f, _) if matches!(funcs::all()[*f as usize].name, "ROW" | "COLUMN" | "ROWS" | "COLUMNS" | "AREAS" | "SHEET" | "ISREF") => return false,
                Expr::Func(f, _) => *vol |= funcs::volatile(*f),
                Expr::Colon(a, b) => {
                    let mut t = vec![];
                    self.precedents(k, a, &mut t, vol, depth + 1);
                    self.precedents(k, b, &mut t, vol, depth + 1);
                    *vol = true;
                }
                _ => {}
            }
            true
        });
    }
    /// 依存関係を作り直して全部計算する
    pub fn rebuild(&mut self) {
        self.deps = Default::default();
        self.dirty = Default::default();
        self.blocked.clear();
        let mut v = vec![];
        for s in &self.sheets {
            for (r, c, x) in s.iter(s.all()) {
                if let Some(f) = &x.f {
                    v.push(((s.id, r, c), f.clone()));
                }
            }
        }
        for (k, f) in v {
            self.register(k, &f);
            self.dirty.add(k);
        }
        if !self.manual {
            self.run();
        }
    }
    /// 依存関係だけ作る（ファイルの計算済みの値をそのまま使うとき）
    pub fn link_only(&mut self) {
        let m = std::mem::replace(&mut self.manual, true);
        self.rebuild();
        self.dirty = Default::default();
        let v: Vec<Key> = self.deps.volatile.iter().copied().collect();
        self.manual = m;
        self.mark(v);
        if !m {
            self.run();
        }
    }
    fn mark(&mut self, seeds: Vec<Key>) {
        if seeds.len() > 2000 && self.deps.big.len() > 2000 {
            let all: Vec<Key> = self.deps.prec.keys().copied().collect();
            all.into_iter().for_each(|k| {
                self.dirty.add(k);
            });
            return;
        }
        let mut seen: Set<Range> = Set::default();
        let mut q = seeds;
        let mut first = q.len();
        while let Some(k) = q.pop() {
            // 最初の種は値のセルかもしれない
            if q.len() < first {
                first = q.len();
            }
            if self.deps.prec.contains_key(&k) {
                self.dirty.add(k);
            }
            let Deps { by, .. } = &self.deps;
            let mut next = vec![];
            self.deps.ranges(&k, &mut |g| {
                if seen.insert(*g) {
                    if let Some(d) = by.get(g) {
                        next.extend(d.iter().copied());
                    }
                }
            });
            q.extend(next);
        }
    }
    /// F9
    pub fn calculate(&mut self, all: bool) {
        self.index.borrow_mut().clear();
        self.ext.set(None);
        if all {
            let k: Vec<Key> = self.deps.prec.keys().copied().collect();
            k.into_iter().for_each(|k| {
                self.dirty.add(k);
            });
        } else {
            let v: Vec<Key> = self.deps.volatile.iter().copied().collect();
            self.mark(v);
        }
        self.run();
    }
    pub fn pending(&self) -> bool {
        self.dirty.n > 0
    }
    fn run(&mut self) {
        self.circular = None;
        for _ in 0..30 {
            let mut changed = vec![];
            let mut cyc: Vec<Key> = vec![];
            while let Some(k) = self.dirty.first() {
                self.resolve(k, &mut changed, &mut cyc);
            }
            if !cyc.is_empty() {
                if self.iterate {
                    cyc.sort();
                    cyc.dedup();
                    for _ in 0..self.max_iter {
                        let mut d: f64 = 0.0;
                        for k in &cyc {
                            let a = self.sheet(k.0).map(|s| s.val(k.1, k.2));
                            self.calc(*k, &mut changed);
                            let b = self.sheet(k.0).map(|s| s.val(k.1, k.2));
                            if let (Some(Value::Num(a)), Some(Value::Num(b))) = (a, b) {
                                d = d.max((a - b).abs());
                            }
                        }
                        if d < self.max_change {
                            break;
                        }
                    }
                    // 循環の結果を使うセル
                    let s: Vec<Key> = cyc.clone();
                    self.mark(s);
                    for k in &cyc {
                        self.dirty.del(k);
                    }
                    let mut none = vec![];
                    while let Some(k) = self.dirty.first() {
                        self.resolve(k, &mut changed, &mut none);
                    }
                } else {
                    self.circular = cyc.first().copied();
                }
            }
            if changed.is_empty() {
                break;
            }
            self.index.borrow_mut().clear();
            self.ext.set(None);
            let mut seeds: Vec<Key> = vec![];
            let mut hit: Set<Key> = Set::default();
            for (g, anchor) in changed {
                for r in g.r1..=g.r2 {
                    for c in g.c1..=g.c2 {
                        self.deps.ranges(&(g.sheet, r, c), &mut |x| {
                            if let Some(d) = self.deps.by.get(x) {
                                hit.extend(d.iter().filter(|k| **k != anchor));
                            }
                        });
                    }
                }
            }
            seeds.extend(hit);
            if seeds.is_empty() {
                break;
            }
            self.mark(seeds);
        }
        self.dirty = Default::default();
        self.index.borrow_mut().clear();
        self.ext.set(None);
    }
    /// k を計算する。参照先が未計算なら先に片付ける（深い連鎖でも積み上がらないよう自前のスタックで回す）
    fn resolve(&mut self, k: Key, changed: &mut Vec<(Range, Key)>, cyc: &mut Vec<Key>) {
        let mut stack = vec![k];
        let mut on: Set<Key> = Set::default();
        on.insert(k);
        let mut need: Map<Key, Range> = Map::default();
        while let Some(&t) = stack.last() {
            let mut child = None;
            let mut loops = false;
            if let Some(p) = self.deps.prec.get(&t) {
                for g in p.iter().chain(need.get(&t)) {
                    if g.has(t.1, t.2) && g.sheet == t.0 {
                        loops = true;
                    }
                    if let Some(x) = self.dirty.first_in(g, Some(t)) {
                        if on.contains(&x) {
                            // 輪になっている
                            let i = stack.iter().position(|y| *y == x).unwrap_or(0);
                            cyc.extend(&stack[i..]);
                            loops = true;
                            // 輪以外の未計算セルも探す
                            child = self.dirty_not_on(g, &on);
                        } else {
                            child = Some(x);
                        }
                        if child.is_some() {
                            break;
                        }
                    }
                }
            }
            if let Some(x) = child {
                on.insert(x);
                stack.push(x);
                continue;
            }
            if loops && !self.iterate {
                cyc.push(t);
                self.store(t, Value::Num(0.0), changed);
            } else {
                if loops {
                    cyc.push(t);
                }
                if let Some(g) = self.calc(t, changed) {
                    if need.insert(t, g) != Some(g) {
                        continue;
                    }
                }
            }
            self.dirty.del(&t);
            on.remove(&t);
            stack.pop();
        }
    }
    fn dirty_not_on(&self, g: &Range, on: &Set<Key>) -> Option<Key> {
        self.dirty.m.iter().filter(|(k, _)| k.0 == g.sheet && k.1 >= g.c1 && k.1 <= g.c2).find_map(|(k, s)| s.range(g.r1..=g.r2).map(|r| (k.0, *r, k.1)).find(|x| !on.contains(x)))
    }
    /// 1セル計算する。先に計算すべき範囲が見つかったらそれを返す
    fn calc(&mut self, k: Key, changed: &mut Vec<(Range, Key)>) -> Option<Range> {
        let f = self.sheet(k.0)?.get(k.1, k.2)?.f.clone()?;
        if f.opaque.is_some() {
            return None;
        }
        let ctx = Ctx::new(self, k.0, k.1, k.2);
        let v = ctx.finish(&f);
        if let Some(g) = ctx.need.get() {
            return Some(g);
        }
        self.store(k, v, changed);
        None
    }
    fn store(&mut self, k: Key, v: Value, changed: &mut Vec<(Range, Key)>) {
        let Some(si) = self.pos(k.0) else { return };
        let (id, r, c) = k;
        let old = self.sheets[si].spills.get(&(r, c)).copied();
        let cse = self.sheets[si].get(r, c).and_then(|x| x.f.as_ref()).and_then(|f| f.cse);
        let v = match (cse, v) {
            (Some((1, 1)), Value::Arr(a)) => a.data[0].clone(),
            (Some((h, w)), v) if (h, w) != (1, 1) => {
                let a = match v {
                    Value::Arr(a) => a,
                    v => Rc::new(Arr::new(1, 1, vec![v])),
                };
                let mut d = vec![];
                for i in 0..h as usize {
                    d.extend((0..w as usize).map(|j| a.bc(i, j)));
                }
                Value::Arr(Rc::new(Arr::new(h as usize, w as usize, d)))
            }
            (_, v) => v,
        };
        self.blocked.remove(&k);
        let mut single = v.clone();
        let mut arr = None;
        if let Value::Arr(a) = v {
            let (h, w) = (a.rows as u64, a.cols as u64);
            let s = &self.sheets[si];
            let fits = r as u64 + h - 1 <= MAX_ROW as u64 && c as u64 + w - 1 <= MAX_COL as u64;
            let ok = fits && {
                let g = Range::new(id, r, c, r + h as u32 - 1, c + w as u16 - 1);
                let mine = old.map(|(h, w)| Range::new(id, r, c, r + h - 1, c + w - 1));
                !s.merges.iter().any(|m| m.intersect(&g).is_some()) && s.iter(g).all(|(i, j, x)| (i == r && j == c) || (!x.has_content() && (!x.spill || mine.is_some_and(|m| m.has(i, j)))))
            };
            if ok {
                single = a.data[0].clone();
                arr = Some(a);
            } else {
                single = Value::Err(Er::Spill);
                self.blocked.insert(k);
            }
        }
        // 変わっていなければ書かない（共有している塊を複製しないため）
        if !self.sheets[si].get(r, c).is_some_and(|x| x.v.same(&single)) {
            self.sheet_mut(si).cell_mut(r, c).v = single;
        }
        if old.is_none() && arr.is_none() {
            return;
        }
        let dim = arr.as_ref().map(|a| (a.rows as u32, a.cols as u16));
        let mut touched: Option<Range> = None;
        let mut hit = |g: Range| touched = Some(touched.map_or(g, |t| t.union(&g)));
        if let Some((h, w)) = old {
            for i in r..r + h {
                for j in c..c + w {
                    if (i, j) == (r, c) || dim.is_some_and(|(p, q)| i < r + p && j < c + q) {
                        continue;
                    }
                    if let Some(x) = self.sheets[si].get(i, j) {
                        if x.spill {
                            hit(Range::cell(id, i, j));
                            if x.s == 0 {
                                self.sheet_mut(si).remove(i, j);
                            } else {
                                let x = self.sheet_mut(si).cell_mut(i, j);
                                x.v = Value::Empty;
                                x.spill = false;
                            }
                        }
                    }
                }
            }
        }
        if let Some(a) = &arr {
            for i in 0..a.rows {
                for j in 0..a.cols {
                    if i == 0 && j == 0 {
                        continue;
                    }
                    let (rr, cc) = (r + i as u32, c + j as u16);
                    let v = a.at(i, j);
                    if self.sheets[si].get(rr, cc).is_some_and(|x| x.spill && x.v.same(v)) {
                        continue;
                    }
                    let st = self.sheets[si].style_at(rr, cc);
                    let s = self.sheet_mut(si);
                    let x = s.cell_mut(rr, cc);
                    x.v = v.clone();
                    x.spill = true;
                    x.s = st;
                    hit(Range::cell(id, rr, cc));
                }
            }
        }
        if old != dim {
            let s = self.sheet_mut(si);
            match dim {
                Some(d) => {
                    s.spills.insert((r, c), d);
                }
                None => {
                    s.spills.remove(&(r, c));
                }
            }
        }
        if let Some(g) = touched {
            changed.push((g, k));
        }
    }
    /// 書き換えたセルから計算し直す（履歴には残らない）
    pub(crate) fn recalc_from(&mut self, keys: Vec<Key>) {
        self.index.borrow_mut().clear();
        self.ext.set(None);
        self.mark(keys);
        self.run();
    }
    /// 値を1つ差し替えて計算する（ゴールシークなどの試し計算用。履歴には残らない）
    pub fn poke(&mut self, k: Key, v: Value) {
        let Some(i) = self.pos(k.0) else { return };
        self.sheet_mut(i).cell_mut(k.1, k.2).v = v;
        self.index.borrow_mut().clear();
        self.ext.set(None);
        self.mark(vec![k]);
        self.run();
    }
    /// 式を評価するだけ（条件付き書式・入力規則・ゴールシークなど）
    pub fn eval_at(&self, f: &Formula, sheet: u16, r: u32, c: u16) -> Value {
        Ctx::new(self, sheet, r, c).finish(f)
    }
    pub fn eval_raw(&self, f: &Formula, sheet: u16, r: u32, c: u16) -> Value {
        Ctx::new(self, sheet, r, c).eval(&f.ast, &mut vec![])
    }
    pub fn precedents_of(&self, k: Key) -> Vec<Range> {
        self.deps.prec.get(&k).map_or(vec![], |p| p.to_vec())
    }
    pub fn dependents_of(&self, k: Key) -> Vec<Key> {
        let mut v: Vec<Key> = vec![];
        self.deps.ranges(&k, &mut |g| v.extend(self.deps.by.get(g).into_iter().flatten()));
        v.sort();
        v.dedup();
        v
    }
    pub fn formula_count(&self) -> usize {
        self.deps.prec.len()
    }
}

/// 2つの版のシートで、中身の違うセルを列挙する。共有している塊は見ずに飛ばす
pub fn diff(a: &Sheet, b: &Sheet, f: &mut dyn FnMut(u32, u16, Option<&Cell>, Option<&Cell>)) {
    let none = Rc::new(Col::new());
    for c in 0..a.cols.len().max(b.cols.len()) {
        let (x, y) = (a.cols.get(c).unwrap_or(&none), b.cols.get(c).unwrap_or(&none));
        if Rc::ptr_eq(x, y) {
            continue;
        }
        let keys: BTreeSet<u32> = x.keys().chain(y.keys()).copied().collect();
        for k in keys {
            if let (Some(p), Some(q)) = (x.get(&k), y.get(&k)) {
                if Rc::ptr_eq(p, q) {
                    continue;
                }
            }
            let (lo, hi) = (k << 8, (k << 8) | 255);
            let mut i = a.col_iter(c as u16, lo, hi).peekable();
            let mut j = b.col_iter(c as u16, lo, hi).peekable();
            loop {
                match (i.peek().map(|x| x.0), j.peek().map(|x| x.0)) {
                    (None, None) => break,
                    (Some(p), Some(q)) if p == q => {
                        let (_, x) = i.next().unwrap();
                        let (_, y) = j.next().unwrap();
                        f(p, c as u16, Some(x), Some(y));
                    }
                    (Some(p), q) if q.is_none_or(|q| p < q) => {
                        let (_, x) = i.next().unwrap();
                        f(p, c as u16, Some(x), None);
                    }
                    _ => {
                        let (q, y) = j.next().unwrap();
                        f(q, c as u16, None, Some(y));
                    }
                }
            }
        }
    }
}
