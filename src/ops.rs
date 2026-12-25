//! 編集操作（挿入・削除・コピー・貼り付け・フィル・書式・シート操作）。
//! ここの関数はシートを書き換えるだけで、履歴と再計算は呼び出し側の `Book::edit` が受け持つ。
use crate::book::{Book, Key};
use crate::formula::*;
use crate::i18n;
use crate::numfmt;
use crate::sheet::*;
use crate::style::*;
use crate::value::*;
use std::collections::BTreeMap;
use std::rc::Rc;

pub type Res<T = ()> = Result<T, String>;
type RefMap<'a> = dyn Fn(Range) -> Option<Range> + 'a;

/// 区間 [a,b] に、p から n 個の挿入・削除をしたときの新しい区間
fn interval(a: u32, b: u32, p: u32, n: u32, insert: bool, max: u32) -> Option<(u32, u32)> {
    if a == 0 && b == max {
        return Some((a, b));
    }
    if insert {
        let a2 = if a >= p { a + n } else { a };
        let b2 = if b >= p { b + n } else { b };
        return (a2 <= max).then_some((a2, b2.min(max)));
    }
    let q = p + n - 1;
    let a2 = if a < p {
        a
    } else if a <= q {
        p
    } else {
        a - n
    };
    let b2 = if b < p {
        b as i64
    } else if b <= q {
        p as i64 - 1
    } else {
        (b - n) as i64
    };
    (a2 as i64 <= b2).then_some((a2, b2 as u32))
}

#[derive(Clone)]
pub struct Clip {
    pub src: Rc<Sheet>,
    pub g: Range,
    /// フィルターで隠れた行を除いた行
    pub rows: Vec<u32>,
    pub cut: bool,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum What {
    All,
    Formulas,
    Values,
    Formats,
    Notes,
    Validation,
    NoBorder,
    Widths,
    FormulasFmt,
    ValuesFmt,
}
#[derive(Clone, Copy)]
pub struct PasteOpt {
    pub what: What,
    /// 0なし 1加算 2減算 3乗算 4除算
    pub op: u8,
    pub skip_blank: bool,
    pub transpose: bool,
    pub link: bool,
}
impl Default for PasteOpt {
    fn default() -> Self {
        PasteOpt { what: What::All, op: 0, skip_blank: false, transpose: false, link: false }
    }
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Fill {
    Auto,
    Copy,
    Series,
    Formats,
    NoFormats,
    Weekdays,
    Months,
    Years,
}

/// 連続データの元になるリスト
pub const LISTS: &[&[&str]] = &[
    &["日", "月", "火", "水", "木", "金", "土"],
    &["日曜日", "月曜日", "火曜日", "水曜日", "木曜日", "金曜日", "土曜日"],
    &["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"],
    &["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"],
    &["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"],
    &["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"],
    &["1月", "2月", "3月", "4月", "5月", "6月", "7月", "8月", "9月", "10月", "11月", "12月"],
    &["睦月", "如月", "弥生", "卯月", "皐月", "水無月", "文月", "葉月", "長月", "神無月", "霜月", "師走"],
    &["第1四半期", "第2四半期", "第3四半期", "第4四半期"],
    &["Q1", "Q2", "Q3", "Q4"],
    &["子", "丑", "寅", "卯", "辰", "巳", "午", "未", "申", "酉", "戌", "亥"],
    &["甲", "乙", "丙", "丁", "戊", "己", "庚", "辛", "壬", "癸"],
];

pub fn swap_axes(e: &Expr) -> Expr {
    let sw = |a: &RefA| if a.ra || a.ca { *a } else { RefA { row: a.col, col: a.row, ra: false, ca: false } };
    match e {
        Expr::Cell(s, a) => Expr::Cell(*s, sw(a)),
        Expr::Range(s, a, b) => Expr::Range(*s, sw(a), sw(b)),
        e => e.map(&mut |x| swap_axes(x)),
    }
}

impl Book {
    pub fn clip_used(&self, si: usize, g: Range) -> Range {
        let (r, c) = self.sheets[si].used().unwrap_or((0, 0));
        Range { r2: g.r2.min(r.max(g.r1)), c2: g.c2.min(c.max(g.c1)), ..g }
    }
    /// 配列数式の一部だけを変えようとしていないか
    pub fn check_array(&self, si: usize, g: Range) -> Res {
        let s = &self.sheets[si];
        for ((r, c), (h, w)) in &s.spills {
            let a = Range::new(s.id, *r, *c, r + h - 1, c + w - 1);
            let cse = s.get(*r, *c).and_then(|x| x.f.as_ref()).is_some_and(|f| f.cse.is_some());
            if cse && a.intersect(&g).is_some_and(|i| i != a) {
                return Err(i18n::t("配列の一部を変更することはできません。").into());
            }
        }
        Ok(())
    }
    /// 保護されたシートで、ロックされたセルが含まれていないか
    pub fn check_locked(&self, si: usize, g: Range) -> Res {
        let s = &self.sheets[si];
        if !s.protect.on {
            return Ok(());
        }
        let no = || Err(i18n::t("変更しようとしているセルは保護されているシート上にあります。変更するには［校閲］でシートの保護を解除してください。").into());
        if g.rows() * g.cols() > 200_000 {
            return no();
        }
        for r in g.r1..=g.r2 {
            for c in g.c1..=g.c2 {
                if self.styles.get(s.style_at(r, c)).locked {
                    return no();
                }
            }
        }
        Ok(())
    }
    /// 動的配列のあふれ先をいったん消し、次の計算で作り直させる
    fn reset_spills(&mut self, si: usize) {
        let v: Vec<_> = self.sheets[si].spills.iter().map(|(a, b)| (*a, *b)).collect();
        if v.is_empty() {
            return;
        }
        let s = self.sheet_mut(si);
        for ((r, c), (h, w)) in v {
            for i in r..r + h {
                for j in c..c + w {
                    if s.get(i, j).is_some_and(|x| x.spill) {
                        if s.get(i, j).is_some_and(|x| x.s == 0) {
                            s.remove(i, j);
                        } else {
                            let x = s.cell_mut(i, j);
                            x.spill = false;
                            x.v = Value::Empty;
                        }
                    }
                }
            }
            if let Some(f) = s.get(r, c).and_then(|x| x.f.clone()) {
                s.cell_mut(r, c).f = Some(Rc::new((*f).clone()));
            }
        }
        s.spills.clear();
    }

    // ───── 参照の付け替え ─────
    /// 全シートの数式・名前・グラフなどの参照を f で写す。loc はセル自身の移動先（None は消える）
    fn fix_refs(&mut self, f: &RefMap, loc: &dyn Fn(Key) -> Option<Key>) {
        let mut cache: Map<(usize, u16), Rc<Formula>> = Map::default();
        let mut redo = |x: &Rc<Formula>, k: Key, n: Key| -> Option<Rc<Formula>> {
            if x.opaque.is_some() {
                return None;
            }
            let ast = x.ast.adjust(k.0, n.0, (k.1, k.2), (n.1, n.2), f);
            if ast == x.ast {
                return None;
            }
            let id = (Rc::as_ptr(x) as usize, k.0);
            if let Some(c) = cache.get(&id) {
                if c.ast == ast {
                    return Some(c.clone());
                }
            }
            let y = Rc::new(Formula { ast, ..(**x).clone() });
            cache.insert(id, y.clone());
            Some(y)
        };
        let src = |s: &mut Src| {
            if let Src::Ref(g) = s {
                match f(*g) {
                    Some(n) => *g = n,
                    None => *s = Src::None,
                }
            }
        };
        for si in 0..self.sheets.len() {
            let id = self.sheets[si].id;
            let mut ch = vec![];
            for (r, c, x) in self.sheets[si].iter(self.sheets[si].all()) {
                if let Some(y) = &x.f {
                    if let Some(n) = loc((id, r, c)).and_then(|n| redo(y, (id, r, c), n)) {
                        ch.push((r, c, n));
                    }
                }
            }
            if !ch.is_empty() {
                let s = self.sheet_mut(si);
                for (r, c, n) in ch {
                    s.cell_mut(r, c).f = Some(n);
                }
            }
            // グラフ・スパークライン・ピボット
            let hit = |g: &Range| f(*g) != Some(*g);
            let any_chart = self.sheets[si]
                .objs
                .iter()
                .any(|o| matches!(&o.kind, ObjKind::Chart(c) if c.series.iter().any(|s| [&s.name, &s.cats, &s.vals, &s.sizes].iter().any(|x| matches!(x, Src::Ref(g) if hit(g))))));
            if any_chart {
                for o in self.sheet_mut(si).objs.iter_mut() {
                    if matches!(o.kind, ObjKind::Chart(_)) {
                        if let ObjKind::Chart(c) = &mut Rc::make_mut(o).kind {
                            for s in &mut c.series {
                                [&mut s.name, &mut s.cats, &mut s.vals, &mut s.sizes].into_iter().for_each(&src);
                            }
                        }
                    }
                }
            }
            if self.sheets[si].sparks.iter().any(|s| hit(&s.src)) {
                Rc::make_mut(&mut self.sheet_mut(si).sparks).retain_mut(|s| f(s.src).map(|n| s.src = n).is_some());
            }
            if self.sheets[si].pivots.iter().any(|p| hit(&p.src)) {
                for p in self.sheet_mut(si).pivots.iter_mut() {
                    if let Some(n) = f(p.src) {
                        Rc::make_mut(p).src = n;
                    }
                }
            }
            // 条件付き書式と入力規則の式は、範囲の左上を基準にしている
            let base = |v: &[Range]| v.first().map(|g| (g.r1, g.c1));
            let fix = |x: &mut Rc<Formula>, b: (u32, u16), redo: &mut dyn FnMut(&Rc<Formula>, Key, Key) -> Option<Rc<Formula>>| {
                let k = (id, b.0, b.1);
                if let Some(n) = loc(k).and_then(|n| redo(x, k, n)) {
                    *x = n;
                }
            };
            if !self.sheets[si].cf.is_empty() {
                let mut v = (*self.sheets[si].cf).clone();
                for c in &mut v {
                    let Some(b) = base(&c.ranges) else { continue };
                    match &mut c.rule {
                        Rule::CellIs(_, x, y) => {
                            fix(x, b, &mut redo);
                            if let Some(y) = y {
                                fix(y, b, &mut redo);
                            }
                        }
                        Rule::Expr(x) => fix(x, b, &mut redo),
                        _ => {}
                    }
                }
                if v != *self.sheets[si].cf {
                    self.sheet_mut(si).cf = Rc::new(v);
                }
            }
            if !self.sheets[si].dv.is_empty() {
                let mut v = (*self.sheets[si].dv).clone();
                for d in &mut v {
                    let Some(b) = base(&d.ranges) else { continue };
                    for x in [&mut d.f1, &mut d.f2].into_iter().flatten() {
                        fix(x, b, &mut redo);
                    }
                }
                self.sheet_mut(si).dv = Rc::new(v);
            }
        }
        let mut names = (*self.names).clone();
        let mut any = false;
        for d in &mut names {
            let k = (d.scope.unwrap_or(0), 0, 0);
            if let Some(n) = redo(&d.f, k, k) {
                d.f = n;
                any = true;
            }
        }
        if any {
            self.names = Rc::new(names);
        }
    }

    // ───── 挿入・削除 ─────
    /// 行方向（rows=true なら下／上へ）または列方向にセルをずらす
    pub fn shift(&mut self, si: usize, g: Range, rows: bool, insert: bool) -> Res {
        let s = &self.sheets[si];
        let id = s.id;
        let whole = if rows { g.c1 == 0 && g.c2 == MAX_COL } else { g.r1 == 0 && g.r2 == MAX_ROW };
        if s.protect.on {
            return Err(i18n::t("保護されているシートでは挿入・削除できません。").into());
        }
        let (p, n) = if rows { (g.r1, g.rows() as u32) } else { (g.c1 as u32, g.cols() as u32) };
        let max = if rows { MAX_ROW } else { MAX_COL as u32 };
        // 影響を受ける帯
        let band = if rows { Range { r2: MAX_ROW, ..g } } else { Range { c2: MAX_COL, ..g } };
        let inside = |m: &Range| if rows { m.c1 >= g.c1 && m.c2 <= g.c2 } else { m.r1 >= g.r1 && m.r2 <= g.r2 };
        if !whole {
            if s.merges.iter().any(|m| m.intersect(&band).is_some() && !inside(m)) {
                return Err(i18n::t("この操作は結合したセルには行えません。").into());
            }
            if s.tables.iter().any(|t| t.range.intersect(&band).is_some() && !inside(&t.range)) {
                return Err(i18n::t("テーブルのセルがずれるため、この操作は行えません。").into());
            }
        }
        for ((r, c), (h, w)) in &s.spills {
            let a = Range::new(id, *r, *c, r + h - 1, c + w - 1);
            let cut = if insert { a.intersect(&band).is_some_and(|i| i != a) } else { a.intersect(&g).is_some_and(|i| i != a) || (!whole && a.intersect(&band).is_some() && !inside(&a)) };
            if cut && s.get(*r, *c).and_then(|x| x.f.as_ref()).is_some_and(|f| f.cse.is_some()) {
                return Err(i18n::t("配列の一部を変更することはできません。").into());
            }
        }
        if insert {
            let tail = if rows { Range { r1: MAX_ROW + 1 - n, r2: MAX_ROW, ..g } } else { Range { c1: MAX_COL + 1 - n as u16, c2: MAX_COL, ..g } };
            if s.iter(tail).any(|x| x.2.has_content()) {
                return Err(i18n::t("ワークシートの端にあるデータが失われるため、挿入できません。").into());
            }
        }
        self.reset_spills(si);
        let map = move |m: Range| -> Option<Range> {
            if m.sheet != id || !inside(&m) {
                return Some(m);
            }
            if rows {
                interval(m.r1, m.r2, p, n, insert, max).map(|(r1, r2)| Range { r1, r2, ..m })
            } else {
                interval(m.c1 as u32, m.c2 as u32, p, n, insert, max).map(|(a, b)| Range { c1: a as u16, c2: b as u16, ..m })
            }
        };
        let pos = move |r: u32, c: u16| -> Option<(u32, u16)> { map(Range::cell(id, r, c)).map(|m| (m.r1, m.c1)) };
        self.fix_refs(&map, &|k| if k.0 == id { pos(k.1, k.2).map(|(r, c)| (id, r, c)) } else { Some(k) });

        // セル本体
        let styles_from = if insert && p > 0 { Some(p - 1) } else { None };
        let s = self.sheet_mut(si);
        if !rows && whole {
            let (a, n) = (p as usize, n as usize);
            if a < s.cols.len() {
                if insert {
                    s.cols.splice(a..a, (0..n).map(|_| Rc::default()));
                } else {
                    s.cols.drain(a..(a + n).min(s.cols.len()));
                }
            }
        } else if rows {
            for c in g.c1..=g.c2.min(s.cols.len().saturating_sub(1) as u16) {
                if s.cols.is_empty() || s.col_iter(c, p, MAX_ROW).next().is_none() {
                    continue;
                }
                let v: Vec<(u32, Cell)> = s.col_iter(c, 0, MAX_ROW).filter_map(|(r, x)| pos(r, c).map(|q| (q.0, x.clone()))).collect();
                s.cols[c as usize] = build_col(v.into_iter());
            }
        } else {
            let v: Vec<(u32, u16, Cell)> = s.iter(band).map(|(r, c, x)| (r, c, x.clone())).collect();
            v.iter().for_each(|(r, c, _)| {
                s.remove(*r, *c);
            });
            for (r, c, x) in v {
                if let Some((r, c)) = pos(r, c) {
                    s.put(r, c, x);
                }
            }
        }
        // 行・列の情報
        if whole && rows && s.rows.range(p..).next().is_some() {
            s.rows = Rc::new(s.rows.iter().filter_map(|(r, i)| pos(*r, 0).map(|q| (q.0, *i))).collect());
        }
        if whole && !rows && s.colinfo.range(p as u16..).next().is_some() {
            s.colinfo = Rc::new(s.colinfo.iter().filter_map(|(c, i)| pos(0, *c).map(|q| (q.1, *i))).collect());
        }
        if !s.merges.is_empty() {
            s.merges = Rc::new(s.merges.iter().filter_map(|m| map(*m)).filter(|m| !m.is_cell()).collect());
        }
        let many = |v: &[Range]| v.iter().filter_map(|m| map(*m)).collect::<Vec<_>>();
        if !s.cf.is_empty() {
            Rc::make_mut(&mut s.cf).retain_mut(|c| {
                c.ranges = many(&c.ranges);
                !c.ranges.is_empty()
            });
        }
        if !s.dv.is_empty() {
            Rc::make_mut(&mut s.dv).retain_mut(|c| {
                c.ranges = many(&c.ranges);
                !c.ranges.is_empty()
            });
        }
        if !s.links.is_empty() {
            s.links = Rc::new(s.links.iter().filter_map(|((r, c), v)| pos(*r, *c).map(|k| (k, v.clone()))).collect());
        }
        if !s.notes.is_empty() {
            s.notes = Rc::new(s.notes.iter().filter_map(|((r, c), v)| pos(*r, *c).map(|k| (k, v.clone()))).collect());
        }
        for o in &mut s.objs {
            let q = pos(o.r, o.c).unwrap_or((g.r1, g.c1));
            if q != (o.r, o.c) {
                let o = Rc::make_mut(o);
                (o.r, o.c) = q;
            }
        }
        if !s.sparks.is_empty() {
            Rc::make_mut(&mut s.sparks).retain_mut(|k| pos(k.r, k.c).map(|q| (k.r, k.c) = q).is_some());
        }
        if !s.dtables.is_empty() {
            let one = |k: Option<(u32, u16)>| -> Option<Option<(u32, u16)>> {
                match k {
                    Some(k) => pos(k.0, k.1).map(Some),
                    None => Some(None),
                }
            };
            Rc::make_mut(&mut s.dtables).retain_mut(|t| {
                let (Some(g), Some(a), Some(b)) = (map(t.g), one(t.row_in), one(t.col_in)) else { return false };
                (t.g, t.row_in, t.col_in) = (g, a, b);
                g.rows() == t.g.rows() && g.cols() == t.g.cols()
            });
        }
        if !s.scenarios.is_empty() {
            for x in Rc::make_mut(&mut s.scenarios) {
                x.cells.retain_mut(|k| pos(k.0, k.1).map(|q| (k.0, k.1) = q).is_some());
            }
        }
        let fix_filter = |f: &AutoFilter| -> Option<AutoFilter> {
            let range = map(f.range)?;
            Some(AutoFilter { range, cols: f.cols.iter().filter_map(|(k, v)| pos(f.range.r1, f.range.c1 + k).map(|q| (q.1 - range.c1, v.clone()))).collect() })
        };
        if let Some(f) = &s.filter {
            s.filter = fix_filter(f);
        }
        let mut heads = vec![];
        s.tables.retain_mut(|t| {
            let Some(range) = map(t.range) else { return false };
            if range == t.range {
                return true;
            }
            let t = Rc::make_mut(t);
            let old = t.range;
            t.filter = t.filter.as_ref().and_then(&fix_filter);
            if !rows && insert && p > old.c1 as u32 && p <= old.c2 as u32 {
                for i in 0..n as u16 {
                    let mut k = t.cols.len() + 1;
                    while t.cols.iter().any(|c| *c.name == crate::tf!("列{0}", k)) {
                        k += 1;
                    }
                    let name: Rc<str> = crate::tf!("列{0}", k).into();
                    if t.header {
                        heads.push((old.r1, p as u16 + i, name.clone()));
                    }
                    t.cols.insert((p as u16 - old.c1 + i) as usize, TCol { name, ..Default::default() });
                }
            } else if !rows && !insert {
                let mut c = old.c1;
                t.cols.retain(|_| {
                    c += 1;
                    map(Range::cell(id, old.r1, c - 1)).is_some()
                });
            }
            if rows && !insert {
                if t.header && map(Range { r2: old.r1, ..old }).is_none() {
                    t.header = false;
                }
                if t.totals && map(Range { r1: old.r2, ..old }).is_none() {
                    t.totals = false;
                }
            }
            t.range = range;
            true
        });
        s.pivots.retain_mut(|t| {
            let at = pos(t.at.0, t.at.1);
            let Some(at) = at else { return false };
            if at != t.at {
                let t = Rc::make_mut(t);
                t.at = at;
                t.out = t.out.and_then(map);
            }
            true
        });
        if whole {
            let mut pg = (*s.page).clone();
            pg.area = pg.area.and_then(map);
            if rows {
                pg.title_rows = pg.title_rows.and_then(|(a, b)| interval(a, b, p, n, insert, max));
                pg.row_breaks = pg.row_breaks.iter().filter_map(|r| pos(*r, 0).map(|q| q.0)).collect();
            } else {
                pg.title_cols = pg.title_cols.and_then(|(a, b)| interval(a as u32, b as u32, p, n, insert, max)).map(|(a, b)| (a as u16, b as u16));
                pg.col_breaks = pg.col_breaks.iter().filter_map(|c| pos(0, *c).map(|q| q.1)).collect();
            }
            s.page = Rc::new(pg);
        }
        // 挿入した所は手前の書式を引き継ぐ
        if let Some(q) = styles_from {
            if rows {
                let v: Vec<(u16, u32)> = s.iter(Range { r1: q, r2: q, ..g }).filter(|x| x.2.s != 0).map(|x| (x.1, x.2.s)).collect();
                for (c, st) in v {
                    for r in g.r1..=g.r2 {
                        s.cell_mut(r, c).s = st;
                    }
                }
                if whole {
                    if let Some(i) = s.rows.get(&q).copied().filter(|i| i.level > 0 || i.style > 0 || i.custom) {
                        for r in g.r1..=g.r2 {
                            *s.row_mut(r) = RowInfo { hidden: false, filtered: false, collapsed: false, ..i };
                        }
                    }
                }
            } else {
                let q = q as u16;
                let v: Vec<(u32, u32)> = s.iter(Range { c1: q, c2: q, ..g }).filter(|x| x.2.s != 0).map(|x| (x.0, x.2.s)).collect();
                for (r, st) in v {
                    for c in g.c1..=g.c2 {
                        s.cell_mut(r, c).s = st;
                    }
                }
                if whole {
                    if let Some(i) = s.colinfo.get(&q).copied() {
                        for c in g.c1..=g.c2 {
                            *s.col_mut(c) = ColInfo { hidden: false, collapsed: false, ..i };
                        }
                    }
                }
            }
        }
        for (r, c, n) in heads {
            s.cell_mut(r, c).v = Value::Str(n);
        }
        Ok(())
    }

    // ───── 消去 ─────
    pub fn clear(&mut self, si: usize, g: Range, contents: bool, formats: bool, notes: bool, links: bool) -> Res {
        self.check_locked(si, g)?;
        if contents {
            self.check_array(si, g)?;
        }
        let v: Vec<(u32, u16, bool, u32)> = self.sheets[si].iter(g).map(|(r, c, x)| (r, c, x.spill, x.s)).collect();
        let s = self.sheet_mut(si);
        for (r, c, spill, st) in v {
            if (contents && !spill && (formats || st == 0)) || (formats && !contents && s.get(r, c).is_some_and(|x| !x.has_content() && !x.spill)) {
                s.remove(r, c);
                continue;
            }
            let x = s.cell_mut(r, c);
            if contents && !spill {
                x.v = Value::Empty;
                x.f = None;
            }
            if formats {
                x.s = 0;
            }
        }
        if formats {
            s.cf = Rc::new(s.cf.iter().filter_map(|c| cut_ranges(&c.ranges, g).map(|ranges| CondFmt { ranges, ..c.clone() })).collect());
            if g.c1 == 0 && g.c2 == MAX_COL {
                let k: Vec<u32> = s.rows.range(g.r1..=g.r2).filter(|x| x.1.style != 0).map(|x| *x.0).collect();
                k.into_iter().for_each(|r| s.row_mut(r).style = 0);
            }
            if g.r1 == 0 && g.r2 == MAX_ROW {
                let k: Vec<u16> = s.colinfo.range(g.c1..=g.c2).map(|x| *x.0).collect();
                k.into_iter().for_each(|c| s.col_mut(c).style = 0);
            }
            if s.merges.iter().any(|m| m.intersect(&g).is_some()) {
                Rc::make_mut(&mut s.merges).retain(|m| m.intersect(&g).is_none());
            }
        }
        if notes && !s.notes.is_empty() {
            Rc::make_mut(&mut s.notes).retain(|k, _| !g.has(k.0, k.1));
        }
        if links && !s.links.is_empty() {
            Rc::make_mut(&mut s.links).retain(|k, _| !g.has(k.0, k.1));
        }
        if contents && formats && !s.sparks.is_empty() {
            Rc::make_mut(&mut s.sparks).retain(|k| !g.has(k.r, k.c));
        }
        Ok(())
    }

    // ───── 書式 ─────
    /// 範囲のすべてのセルの書式を f で変える
    pub fn restyle(&mut self, si: usize, g: Range, f: &mut dyn FnMut(&mut Style, u32, u16)) -> Res {
        if self.sheets[si].protect.on {
            return Err(i18n::t("保護されているシートの書式は変更できません。").into());
        }
        let mut memo: Map<u32, u32> = Map::default();
        let sh = self.sheets[si].clone();
        // 位置で結果が変わらない場合が大半なので、元の番号 → 新しい番号を覚えておく
        let fixed = Style::default();
        let mut uniform = true;
        {
            let mut a = fixed.clone();
            let mut probe = |r, c| {
                let mut b = fixed.clone();
                f(&mut b, r, c);
                b
            };
            f_assign(&mut a, probe(g.r1, g.c1));
            for (r, c) in [(g.r2, g.c2), (g.r1, g.c2), (g.r2, g.c1), ((g.r1 + g.r2) / 2, (g.c1 + g.c2) / 2)] {
                uniform &= probe(r, c) == a;
            }
        }
        let Book { sheets, styles, .. } = self;
        let s = Rc::make_mut(&mut sheets[si]);
        let mut conv = |old: u32, r: u32, c: u16| -> u32 {
            if uniform {
                if let Some(n) = memo.get(&old) {
                    return *n;
                }
            }
            let mut st = (**styles.get(old)).clone();
            f(&mut st, r, c);
            let n = styles.add(st);
            memo.insert(old, n);
            n
        };
        if g.r1 == 0 && g.r2 == MAX_ROW {
            for c in g.c1..=g.c2 {
                let o = s.colinfo.get(&c).map_or(0, |i| i.style);
                s.col_mut(c).style = conv(o, 1, c);
            }
            let v: Vec<u32> = sh.rows.iter().filter(|x| x.1.style != 0).map(|x| *x.0).collect();
            for r in v {
                for c in g.c1..=g.c2.min(g.c1 + 300) {
                    let x = sh.style_at(r, c);
                    s.cell_mut(r, c).s = conv(x, r, c);
                }
            }
            for (r, c, x) in sh.iter(g) {
                s.cell_mut(r, c).s = conv(x.s, r, c);
            }
        } else if g.c1 == 0 && g.c2 == MAX_COL {
            for r in g.r1..=g.r2 {
                let o = sh.rows.get(&r).map_or(0, |i| i.style);
                s.row_mut(r).style = conv(o, r, 1);
                for (c, i) in sh.colinfo.iter().filter(|x| x.1.style != 0) {
                    if sh.get(r, *c).is_none() {
                        s.cell_mut(r, *c).s = conv(if o != 0 { o } else { i.style }, r, *c);
                    }
                }
            }
            for (r, c, x) in sh.iter(g) {
                s.cell_mut(r, c).s = conv(x.s, r, c);
            }
        } else {
            for c in g.c1..=g.c2 {
                for r in g.r1..=g.r2 {
                    let o = sh.style_at(r, c);
                    let n = conv(o, r, c);
                    if n != o || sh.get(r, c).is_some() {
                        s.cell_mut(r, c).s = n;
                    }
                }
            }
        }
        Ok(())
    }
    /// 罫線。which: 0格子 1外枠 2なし 3左 4上 5右 6下 7内側横 8内側縦 9右下がり 10右上がり 11上と下
    pub fn borders(&mut self, si: usize, g: Range, which: u8, l: Line) -> Res {
        self.restyle(si, g, &mut |s, r, c| {
            let e = [c == g.c1, r == g.r1, c == g.c2, r == g.r2];
            match which {
                0 => s.border = [l; 4],
                1 => (0..4).filter(|i| e[*i]).for_each(|i| s.border[i] = l),
                2 => {
                    s.border = Default::default();
                    s.diag = Default::default();
                    s.diag_dir = 0;
                }
                3..=6 => {
                    let i = which as usize - 3;
                    if e[i] {
                        s.border[i] = l;
                    }
                }
                7 => {
                    if !e[1] {
                        s.border[1] = l;
                    }
                    if !e[3] {
                        s.border[3] = l;
                    }
                }
                8 => {
                    if !e[0] {
                        s.border[0] = l;
                    }
                    if !e[2] {
                        s.border[2] = l;
                    }
                }
                9 | 10 => {
                    s.diag = l;
                    s.diag_dir = if l.kind == 0 { 0 } else { s.diag_dir | if which == 9 { 2 } else { 1 } };
                }
                _ => {
                    if e[1] {
                        s.border[1] = l;
                    }
                    if e[3] {
                        s.border[3] = l;
                    }
                }
            }
        })?;
        // 隣のセルが持つ同じ辺の線も消しておく（残ると消えたように見えない）
        if l.kind == 0 || which == 2 {
            let mut edge = |cond: bool, n: Range, i: usize| {
                if cond && n.rows() * n.cols() < 100_000 && self.sheets[si].iter(n).any(|x| self.styles.get(x.2.s).border[i].kind != 0) {
                    let _ = self.restyle(si, n, &mut |s, _, _| s.border[i] = Line::default());
                }
            };
            edge(g.c1 > 0 && matches!(which, 0..=3), Range { c1: g.c1.saturating_sub(1), c2: g.c1.saturating_sub(1), ..g }, 2);
            edge(g.r1 > 0 && matches!(which, 0..=2 | 4), Range { r1: g.r1.saturating_sub(1), r2: g.r1.saturating_sub(1), ..g }, 3);
            edge(g.c2 < MAX_COL && matches!(which, 0..=2 | 5), Range { c1: (g.c2 + 1).min(MAX_COL), c2: (g.c2 + 1).min(MAX_COL), ..g }, 0);
            edge(g.r2 < MAX_ROW && matches!(which, 0..=2 | 6), Range { r1: (g.r2 + 1).min(MAX_ROW), r2: (g.r2 + 1).min(MAX_ROW), ..g }, 1);
        }
        Ok(())
    }
    /// 結合。across なら行ごと
    pub fn merge(&mut self, si: usize, g: Range, across: bool, center: bool) -> Res {
        if self.sheets[si].protect.on {
            return Err(i18n::t("保護されているシートではセルを結合できません。").into());
        }
        if self.sheets[si].tables.iter().any(|t| t.range.intersect(&g).is_some()) {
            return Err(i18n::t("テーブルの中のセルは結合できません。").into());
        }
        self.unmerge(si, g);
        let g = if g.rows() * g.cols() > 1_000_000 { self.clip_used(si, g) } else { g };
        let parts: Vec<Range> = if across { (g.r1..=g.r2).map(|r| Range { r1: r, r2: r, ..g }).collect() } else { vec![g] };
        for m in parts.into_iter().filter(|m| !m.is_cell()) {
            // 左上以外の値は消える。左上が空なら最初に見つかった値を使う
            let s = self.sheet_mut(si);
            let mut v: Vec<(u32, u16)> = s.iter(m).filter(|x| x.2.has_content()).map(|x| (x.0, x.1)).collect();
            v.sort();
            if let Some(&(r, c)) = v.first() {
                if (r, c) != (m.r1, m.c1) {
                    let x = s.get(r, c).cloned().unwrap_or_default();
                    s.put(m.r1, m.c1, x);
                }
            }
            for (r, c) in v {
                if (r, c) != (m.r1, m.c1) {
                    let x = s.cell_mut(r, c);
                    x.v = Value::Empty;
                    x.f = None;
                }
            }
            Rc::make_mut(&mut s.merges).push(m);
            if center {
                self.restyle(si, m, &mut |s, _, _| {
                    s.ha = HA::Center;
                })?;
            }
        }
        Ok(())
    }
    pub fn unmerge(&mut self, si: usize, g: Range) {
        if self.sheets[si].merges.iter().any(|m| m.intersect(&g).is_some()) {
            Rc::make_mut(&mut self.sheet_mut(si).merges).retain(|m| m.intersect(&g).is_none());
        }
    }

    // ───── コピーと貼り付け ─────
    pub fn copy(&self, si: usize, g: Range, cut: bool) -> Clip {
        let s = &self.sheets[si];
        let used = self.clip_used(si, g);
        let filtered = !cut && s.rows.range(g.r1..=g.r2).any(|x| x.1.filtered);
        let rows = if filtered { (used.r1..=used.r2).filter(|r| !s.row_hidden(*r)).collect() } else { vec![] };
        Clip { src: s.clone(), g, rows, cut }
    }
    /// 貼り付け先として塗られる範囲を返す
    pub fn paste(&mut self, si: usize, sel: Range, clip: &Clip, o: PasteOpt) -> Res<Range> {
        let (sg, id) = (clip.g, self.sheets[si].id);
        let mut rows = clip.rows.clone();
        let whole_c = sg.r1 == 0 && sg.r2 == MAX_ROW;
        let whole_r = sg.c1 == 0 && sg.c2 == MAX_COL;
        let (ur, uc) = clip.src.used().unwrap_or((0, 0));
        if rows.is_empty() {
            rows = (sg.r1..=if whole_c { sg.r2.min(ur.max(sg.r1)) } else { sg.r2 }).collect();
        }
        let sc2 = if whole_r { sg.c2.min(uc.max(sg.c1)) } else { sg.c2 };
        let (mut h, mut w) = (rows.len(), (sc2 - sg.c1 + 1) as usize);
        if o.transpose {
            std::mem::swap(&mut h, &mut w);
        }
        if clip.cut {
            return self.move_cells(si, sel, clip);
        }
        let times = |have: usize, unit: usize| if have > unit && have.is_multiple_of(unit) { have / unit } else { 1 };
        let (mut th, mut tw) = (times(sel.rows(), h), times(sel.cols(), w));
        if whole_c {
            th = 1;
        }
        if whole_r {
            tw = 1;
        }
        if h * w * th * tw > 20_000_000 {
            return Err(i18n::t("貼り付ける範囲が大きすぎます。").into());
        }
        let (r2, c2) = (sel.r1 as usize + h * th - 1, sel.c1 as usize + w * tw - 1);
        if r2 > MAX_ROW as usize || c2 > MAX_COL as usize {
            return Err(i18n::t("貼り付ける範囲がワークシートの端を超えます。").into());
        }
        let dst = Range::new(id, sel.r1, sel.c1, r2 as u32, c2 as u16);
        self.check_locked(si, dst)?;
        let content = !matches!(o.what, What::Formats | What::Notes | What::Validation | What::Widths);
        let formats = matches!(o.what, What::All | What::Formats | What::NoBorder);
        if content {
            self.check_array(si, dst)?;
        }
        let same_book_sheet = |b: &Book, i: u16| b.pos(i).is_some();
        let src = &clip.src;
        if o.what == What::Widths || (whole_c && formats) {
            for i in 0..w as u16 {
                let inf = src.colinfo.get(&(sg.c1 + i)).copied().unwrap_or_default();
                let d = self.sheet_mut(si).col_mut(dst.c1 + i);
                if whole_c && formats {
                    *d = inf;
                } else {
                    d.width = inf.width;
                }
            }
            if o.what == What::Widths {
                return Ok(dst);
            }
        }
        if whole_r && formats {
            for (i, r) in rows.iter().enumerate() {
                if let Some(x) = src.rows.get(r) {
                    *self.sheet_mut(si).row_mut(dst.r1 + i as u32) = RowInfo { filtered: false, ..*x };
                }
            }
        }
        if formats && !o.transpose {
            self.unmerge(si, dst);
        }
        let mut puts: Vec<(u32, u16, Option<&Cell>, u32)> = Vec::with_capacity(h * w);
        for i in 0..h * th {
            for j in 0..w * tw {
                let (a, b) = if o.transpose { (j % w, i % h) } else { (i % h, j % w) };
                let (r, c) = (rows[a], sg.c1 + b as u16);
                let x = src.get(r, c);
                let st = src.style_at(r, c);
                puts.push((dst.r1 + i as u32, dst.c1 + j as u16, x, st));
            }
        }
        let mut k = 0;
        let mut swapped: Map<usize, Rc<Formula>> = Map::default();
        for (r, c, x, st) in puts {
            let (a, b) = {
                let (i, j) = (k / (w * tw), k % (w * tw));
                k += 1;
                if o.transpose {
                    (j % w, i % h)
                } else {
                    (i % h, j % w)
                }
            };
            let (sr, scl) = (rows[a], sg.c1 + b as u16);
            let has = x.is_some_and(|x| x.has_content() || x.spill);
            if o.skip_blank && !has {
                continue;
            }
            let dst_style = self.sheets[si].style_at(r, c);
            let nst = match o.what {
                What::All | What::Formats => st,
                What::NoBorder => {
                    let mut n = (**self.styles.get(st)).clone();
                    n.border = self.styles.get(dst_style).border;
                    self.styles.add(n)
                }
                What::FormulasFmt | What::ValuesFmt => {
                    let mut n = (**self.styles.get(dst_style)).clone();
                    n.fmt = self.styles.get(st).fmt.clone();
                    self.styles.add(n)
                }
                _ => dst_style,
            };
            if o.link {
                let sh = if src.id == id { Sh::Own } else { Sh::One(src.id) };
                let f = plain(Expr::Cell(sh, RefA::make(sr, scl, false, false, (r, c))));
                let cell = self.sheet_mut(si).cell_mut(r, c);
                *cell = Cell::default();
                self.sheet_mut(si).put(r, c, Cell { f: Some(f), s: dst_style, ..Default::default() });
                continue;
            }
            if !content {
                if o.what == What::Formats && (x.is_some() || self.sheets[si].get(r, c).is_some() || nst != dst_style) {
                    self.sheet_mut(si).cell_mut(r, c).s = nst;
                }
                continue;
            }
            let mut n = Cell { s: nst, ..Default::default() };
            if let Some(x) = x {
                let values = matches!(o.what, What::Values | What::ValuesFmt) || x.spill;
                n.v = x.v.clone();
                if let (Some(f), false) = (&x.f, values) {
                    let mut f = f.clone();
                    if let Some((1, 1)) = f.cse {
                    } else if f.cse.is_some() && (th, tw) == (1, 1) {
                    } else if f.cse.is_some() {
                        f = Rc::new(Formula { cse: None, ..(*f).clone() });
                    }
                    if o.transpose {
                        f = swapped.entry(Rc::as_ptr(&f) as usize).or_insert_with(|| Rc::new(Formula { ast: swap_axes(&f.ast), ..(*f).clone() })).clone();
                    }
                    n.f = Some(f);
                }
                // 元のシートが残っていれば配列のあふれ先は計算に任せる
                if x.spill && !matches!(o.what, What::Values | What::ValuesFmt) && same_book_sheet(self, src.id) {
                    if let Some(a) = src.spill_anchor(sr, scl) {
                        if sg.has(a.r1, a.c1) && !o.transpose {
                            n.v = Value::Empty;
                        }
                    }
                }
            }
            if o.op > 0 {
                let d = self.sheets[si].get(r, c).cloned().unwrap_or_default();
                let op = [Op::Add, Op::Sub, Op::Mul, Op::Div][o.op as usize - 1];
                if d.f.is_some() || n.f.is_some() {
                    let ex = |x: &Cell| match (&x.f, &x.v) {
                        (Some(f), _) => Expr::Paren(Box::new(f.ast.clone())),
                        (None, Value::Num(v)) => Expr::Num(v.to_bits()),
                        _ => Expr::Num(0),
                    };
                    let f = Expr::Bin(op, Box::new(ex(&d)), Box::new(ex(&n)));
                    n = Cell { f: Some(plain(f)), s: dst_style, ..Default::default() };
                } else {
                    if matches!(d.v, Value::Str(_)) || matches!(n.v, Value::Str(_)) {
                        continue;
                    }
                    n.v = crate::eval::bin1(op, &d.v, &n.v);
                    n.s = dst_style;
                }
            }
            if n.f.is_none() && n.v.is_empty() && n.s == 0 {
                self.sheet_mut(si).remove(r, c);
            } else {
                self.sheet_mut(si).put(r, c, n);
            }
        }
        // 結合・メモ・リンク・規則・条件付き書式
        let row_at: BTreeMap<u32, usize> = rows.iter().enumerate().map(|(i, r)| (*r, i)).collect();
        let place = |r: u32, c: u16| -> Vec<(u32, u16)> {
            let Some(&a) = row_at.get(&r) else { return vec![] };
            let b = (c - sg.c1) as usize;
            let (i, j) = if o.transpose { (b, a) } else { (a, b) };
            (0..th).flat_map(|p| (0..tw).map(move |q| (dst.r1 + (i + p * h) as u32, dst.c1 + (j + q * w) as u16))).collect()
        };
        let area = |g: &Range| -> Vec<Range> {
            let Some(m) = g.intersect(&Range { sheet: g.sheet, ..sg }) else { return vec![] };
            let lo = row_at.range(m.r1..).next().map(|x| *x.0);
            let hi = row_at.range(..=m.r2).next_back().map(|x| *x.0);
            match (lo, hi) {
                (Some(a), Some(b)) if a <= b => place(a, m.c1).into_iter().zip(place(b, m.c2.min(sc2))).map(|(p, q)| Range::new(id, p.0, p.1, q.0, q.1)).collect(),
                _ => vec![],
            }
        };
        let s = Rc::make_mut(&mut self.sheets[si]);
        if formats {
            let v: Vec<Range> = src.merges.iter().filter(|m| m.intersect(&sg) == Some(**m)).flat_map(&area).collect();
            if !v.is_empty() {
                Rc::make_mut(&mut s.merges).extend(v);
            }
            if !src.cf.is_empty() || !s.cf.is_empty() {
                let mut list: Vec<CondFmt> = s.cf.iter().filter_map(|c| cut_ranges(&c.ranges, dst).map(|ranges| CondFmt { ranges, ..c.clone() })).collect();
                for c in src.cf.iter() {
                    let ranges: Vec<Range> = c.ranges.iter().flat_map(&area).collect();
                    if ranges.is_empty() {
                        continue;
                    }
                    match list.iter_mut().find(|x| src.id == id && x.rule == c.rule && x.dxf == c.dxf) {
                        Some(x) => x.ranges.extend(ranges),
                        _ => list.push(CondFmt { ranges, ..c.clone() }),
                    }
                }
                s.cf = Rc::new(list);
            }
        }
        if matches!(o.what, What::All | What::NoBorder | What::Validation) && (!src.dv.is_empty() || !s.dv.is_empty()) {
            let mut list: Vec<Validation> = s.dv.iter().filter_map(|c| cut_ranges(&c.ranges, dst).map(|ranges| Validation { ranges, ..c.clone() })).collect();
            for d in src.dv.iter() {
                let ranges: Vec<Range> = d.ranges.iter().flat_map(&area).collect();
                if !ranges.is_empty() {
                    list.push(Validation { ranges, ..d.clone() });
                }
            }
            s.dv = Rc::new(list);
        }
        if matches!(o.what, What::All | What::NoBorder | What::Notes) {
            for ((r, c), n) in src.notes.iter().filter(|x| sg.has(x.0 .0, x.0 .1)) {
                for k in place(*r, *c) {
                    Rc::make_mut(&mut s.notes).insert(k, n.clone());
                }
            }
        }
        if matches!(o.what, What::All | What::NoBorder) {
            for ((r, c), n) in src.links.iter().filter(|x| sg.has(x.0 .0, x.0 .1)) {
                for k in place(*r, *c) {
                    Rc::make_mut(&mut s.links).insert(k, n.clone());
                }
            }
            for p in src.sparks.iter().filter(|p| sg.has(p.r, p.c)) {
                for (r, c) in place(p.r, p.c) {
                    let (dr, dc) = (r as i64 - p.r as i64, c as i32 - p.c as i32);
                    let g = p.src;
                    let mv = |a: u32| (a as i64 + dr).clamp(0, MAX_ROW as i64) as u32;
                    let mc = |a: u16| (a as i32 + dc).clamp(0, MAX_COL as i32) as u16;
                    let v = Rc::make_mut(&mut s.sparks);
                    v.retain(|x| (x.r, x.c) != (r, c));
                    v.push(Spark { r, c, src: Range { r1: mv(g.r1), r2: mv(g.r2), c1: mc(g.c1), c2: mc(g.c2), ..g }, ..p.clone() });
                }
            }
        }
        Ok(dst)
    }
    /// 切り取り → 貼り付け。参照は移動先を追いかける
    fn move_cells(&mut self, si: usize, sel: Range, clip: &Clip) -> Res<Range> {
        let sg = clip.g;
        let from = self.pos(clip.src.id).ok_or(i18n::t("元のシートがありません。"))?;
        let to = self.sheets[si].id;
        let (r2, c2) = (sel.r1 as usize + sg.rows() - 1, sel.c1 as usize + sg.cols() - 1);
        if r2 > MAX_ROW as usize || c2 > MAX_COL as usize {
            return Err(i18n::t("貼り付ける範囲がワークシートの端を超えます。").into());
        }
        let dst = Range::new(to, sel.r1, sel.c1, r2 as u32, c2 as u16);
        if dst == sg {
            return Ok(dst);
        }
        self.check_locked(si, self.clip_used(si, dst))?;
        self.check_locked(from, self.clip_used(from, sg))?;
        self.check_array(si, dst)?;
        self.check_array(from, sg)?;
        self.reset_spills(from);
        if si != from {
            self.reset_spills(si);
        }
        let (dr, dc) = (dst.r1 as i64 - sg.r1 as i64, dst.c1 as i32 - sg.c1 as i32);
        let mv = move |r: u32, c: u16| ((r as i64 + dr) as u32, (c as i32 + dc) as u16);
        let within = |g: &Range, o: &Range| g.sheet == o.sheet && g.intersect(o).is_some_and(|i| i == *g);
        let map = move |g: Range| -> Option<Range> {
            if within(&g, &sg) {
                let (a, b) = (mv(g.r1, g.c1), mv(g.r2, g.c2));
                return Some(Range::new(to, a.0, a.1, b.0, b.1));
            }
            // 上書きされる側を指していた参照は無効になる
            (!within(&g, &dst)).then_some(g)
        };
        self.fix_refs(&map, &|k| if k.0 == sg.sheet && sg.has(k.1, k.2) { Some((to, mv(k.1, k.2).0, mv(k.1, k.2).1)) } else { Some(k) });
        let src = self.sheets[from].clone();
        let cells: Vec<(u32, u16, Cell)> = src.iter(sg).map(|(r, c, x)| (r, c, x.clone())).collect();
        let s = self.sheet_mut(from);
        for (r, c, _) in &cells {
            s.remove(*r, *c);
        }
        let inner = |m: &Range| m.intersect(&Range { sheet: m.sheet, ..sg }) == Some(*m);
        Rc::make_mut(&mut s.merges).retain(|m| !inner(m));
        Rc::make_mut(&mut s.notes).retain(|k, _| !sg.has(k.0, k.1));
        Rc::make_mut(&mut s.links).retain(|k, _| !sg.has(k.0, k.1));
        Rc::make_mut(&mut s.sparks).retain(|k| !sg.has(k.r, k.c));
        s.cf = Rc::new(src.cf.iter().filter_map(|c| cut_ranges(&c.ranges, sg).map(|ranges| CondFmt { ranges, ..c.clone() })).collect());
        s.dv = Rc::new(src.dv.iter().filter_map(|c| cut_ranges(&c.ranges, sg).map(|ranges| Validation { ranges, ..c.clone() })).collect());
        let tabs: Vec<Rc<Table>> = s.tables.iter().filter(|t| inner(&t.range)).cloned().collect();
        s.tables.retain(|t| !inner(&t.range));
        let d = self.sheet_mut(si);
        let old: Vec<(u32, u16)> = d.iter(dst).map(|x| (x.0, x.1)).collect();
        for (r, c) in old {
            d.remove(r, c);
        }
        for (r, c, x) in cells {
            let (r, c) = mv(r, c);
            d.put(r, c, x);
        }
        let m2 = |g: &Range| g.intersect(&Range { sheet: g.sheet, ..sg }).and_then(|g| map(Range { sheet: sg.sheet, ..g }));
        Rc::make_mut(&mut d.merges).extend(src.merges.iter().filter(|m| inner(m)).filter_map(&m2));
        let nm: Vec<_> = src.notes.iter().filter(|x| sg.has(x.0 .0, x.0 .1)).map(|(k, v)| (mv(k.0, k.1), v.clone())).collect();
        Rc::make_mut(&mut d.notes).extend(nm);
        let nl: Vec<_> = src.links.iter().filter(|x| sg.has(x.0 .0, x.0 .1)).map(|(k, v)| (mv(k.0, k.1), v.clone())).collect();
        Rc::make_mut(&mut d.links).extend(nl);
        for p in src.sparks.iter().filter(|p| sg.has(p.r, p.c)) {
            let (r, c) = mv(p.r, p.c);
            Rc::make_mut(&mut d.sparks).push(Spark { r, c, ..p.clone() });
        }
        for c in src.cf.iter() {
            let ranges: Vec<Range> = c.ranges.iter().filter_map(&m2).collect();
            if !ranges.is_empty() {
                Rc::make_mut(&mut d.cf).push(CondFmt { ranges, ..c.clone() });
            }
        }
        for c in src.dv.iter() {
            let ranges: Vec<Range> = c.ranges.iter().filter_map(&m2).collect();
            if !ranges.is_empty() {
                Rc::make_mut(&mut d.dv).push(Validation { ranges, ..c.clone() });
            }
        }
        for mut t in tabs {
            let x = Rc::make_mut(&mut t);
            x.range = map(x.range).unwrap_or(x.range);
            if let Some(f) = &mut x.filter {
                f.range = map(f.range).unwrap_or(f.range);
            }
            d.tables.push(t);
        }
        Ok(dst)
    }
    /// 表形式の文字列（クリップボードや CSV）を貼る
    pub fn paste_text(&mut self, si: usize, r: u32, c: u16, rows: &[Vec<String>]) -> Res<Range> {
        let w = rows.iter().map(|x| x.len()).max().unwrap_or(1).max(1);
        let (r2, c2) = (r as usize + rows.len().max(1) - 1, c as usize + w - 1);
        if r2 > MAX_ROW as usize || c2 > MAX_COL as usize {
            return Err(i18n::t("貼り付ける範囲がワークシートの端を超えます。").into());
        }
        let g = Range::new(self.sheets[si].id, r, c, r2 as u32, c2 as u16);
        self.check_locked(si, g)?;
        self.check_array(si, g)?;
        for (i, row) in rows.iter().enumerate() {
            for (j, t) in row.iter().enumerate() {
                let (r, c) = (r + i as u32, c + j as u16);
                if self.set_input(si, r, c, t).is_err() {
                    self.set_input(si, r, c, &format!("'{t}"))?;
                }
            }
        }
        Ok(g)
    }

    // ───── フィル ─────
    /// src を dst（src を含む範囲）まで延ばす
    pub fn fill(&mut self, si: usize, src: Range, dst: Range, mode: Fill) -> Res {
        self.check_locked(si, dst)?;
        self.check_array(si, dst)?;
        let vert = dst.r1 != src.r1 || dst.r2 != src.r2;
        if vert && (dst.c1 != src.c1 || dst.c2 != src.c2) {
            self.fill(si, src, Range { c1: src.c1, c2: src.c2, ..dst }, mode)?;
            return self.fill(si, Range { c1: src.c1, c2: src.c2, ..dst }, dst, mode);
        }
        let sh = self.sheets[si].clone();
        let n = if vert { src.rows() } else { src.cols() };
        let back = if vert { dst.r1 < src.r1 } else { dst.c1 < src.c1 };
        let total = if vert { dst.rows() - src.rows() } else { dst.cols() - src.cols() };
        let lanes: Vec<u32> = if vert { (src.c1 as u32..=src.c2 as u32).collect() } else { (src.r1..=src.r2).collect() };
        let at = |lane: u32, i: i64| -> (u32, u16) {
            if vert {
                ((src.r1 as i64 + i) as u32, lane as u16)
            } else {
                (lane, (src.c1 as i64 + i) as u16)
            }
        };
        for lane in lanes {
            let cells: Vec<Cell> = (0..n)
                .map(|i| {
                    let (r, c) = at(lane, i as i64);
                    let mut x = sh.get(r, c).cloned().unwrap_or_default();
                    x.s = sh.style_at(r, c);
                    x
                })
                .collect();
            let gens = series_of(&cells, mode, &|s| self.styles.get(s).fmt.clone());
            for k in 1..=total as i64 {
                // src の先頭を 0 とした位置
                let i = if back { -k } else { n as i64 - 1 + k };
                let (r, c) = at(lane, i);
                if !back && sh.rows.get(&r).is_some_and(|x| x.filtered) {
                    continue;
                }
                let o = i.rem_euclid(n as i64) as usize;
                let p = &cells[o];
                let mut x = Cell { s: if mode == Fill::NoFormats { sh.style_at(r, c) } else { p.s }, ..Default::default() };
                if mode == Fill::Formats {
                    self.sheet_mut(si).cell_mut(r, c).s = p.s;
                    continue;
                }
                x.f = p.f.clone().map(|f| if f.cse.is_some_and(|c| c != (1, 1)) { Rc::new(Formula { cse: None, ..(*f).clone() }) } else { f });
                if x.f.is_none() && !p.spill {
                    x.v = gens[o].at(i, n as i64, &p.v);
                }
                if x.f.is_none() && x.v.is_empty() && x.s == 0 {
                    self.sheet_mut(si).remove(r, c);
                } else {
                    self.sheet_mut(si).put(r, c, x);
                }
            }
        }
        // 結合も同じ間隔で写す
        if mode != Fill::NoFormats {
            let v: Vec<Range> = sh.merges.iter().filter(|m| m.intersect(&src) == Some(**m)).copied().collect();
            for m in v {
                for k in 1..=(total / n) as u32 {
                    let t = if vert { Range { r1: m.r1 + k * n as u32, r2: m.r2 + k * n as u32, ..m } } else { Range { c1: m.c1 + k as u16 * n as u16, c2: m.c2 + k as u16 * n as u16, ..m } };
                    if !back && t.intersect(&dst) == Some(t) {
                        self.unmerge(si, t);
                        Rc::make_mut(&mut self.sheet_mut(si).merges).push(t);
                    }
                }
            }
        }
        Ok(())
    }
    /// 連続データの作成ダイアログ。kind: 0加算 1乗算 2日 3週日 4月 5年
    pub fn series(&mut self, si: usize, g: Range, vert: bool, kind: u8, step: f64, stop: Option<f64>) -> Res {
        self.check_locked(si, g)?;
        let g = if g.rows() > 100_000 && stop.is_none() { return Err(i18n::t("停止値を指定するか、範囲を小さくしてください。").into()) } else { g };
        let (lanes, len) = if vert { (g.cols(), g.rows()) } else { (g.rows(), g.cols()) };
        let one = len == 1;
        for l in 0..lanes {
            let p = |i: usize| if vert { (g.r1 + i as u32, g.c1 + l as u16) } else { (g.r1 + l as u32, g.c1 + i as u16) };
            let (r, c) = p(0);
            let Value::Num(a) = self.sheets[si].val(r, c) else { continue };
            let st = self.sheets[si].style_at(r, c);
            let max = if !one {
                len
            } else if stop.is_some() {
                (if vert { MAX_ROW - r } else { (MAX_COL - c) as u32 } as usize).min(200_000)
            } else {
                1
            };
            for i in 1..max {
                let v = match kind {
                    0 | 2 => a + step * i as f64,
                    1 => a * step.powi(i as i32),
                    3 => weekday_add(a, step as i64 * i as i64),
                    4 => add_months(a, step as i64 * i as i64),
                    _ => add_months(a, step as i64 * 12 * i as i64),
                };
                let up = match kind {
                    1 => (v >= a) == (a >= 0.0),
                    _ => step >= 0.0,
                };
                if stop.is_some_and(|s| if up { v > s + 1e-9 } else { v < s - 1e-9 }) {
                    break;
                }
                let (r, c) = p(i);
                self.sheet_mut(si).put(r, c, Cell { v: Value::Num(v), s: st, ..Default::default() });
            }
        }
        Ok(())
    }

    // ───── シート ─────
    pub fn check_name(&self, n: &str, except: Option<u16>) -> Res {
        let t = n.trim();
        if t.is_empty() || t.chars().count() > 31 {
            return Err(i18n::t("シート名は 1 ～ 31 文字にしてください。").into());
        }
        if t.contains([':', '\\', '/', '?', '*', '[', ']']) || t.starts_with('\'') || t.ends_with('\'') {
            return Err(i18n::t("シート名に : \\ / ? * [ ] は使えません。").into());
        }
        if self.sheet_by_name(t).is_some_and(|s| Some(s.id) != except) {
            return Err(i18n::t("同じ名前のシートがすでにあります。").into());
        }
        Ok(())
    }
    pub fn fresh_name(&self, base: &str, sep: bool) -> String {
        (1..).map(|i| if sep { format!("{} ({})", base.chars().take(26).collect::<String>(), i + 1) } else { format!("{base}{i}") }).find(|n| self.sheet_by_name(n).is_none()).unwrap()
    }
    pub fn rename_sheet(&mut self, si: usize, n: &str) -> Res {
        self.check_structure()?;
        self.check_name(n, Some(self.sheets[si].id))?;
        self.sheet_mut(si).name = n.trim().into();
        Ok(())
    }
    fn check_structure(&self) -> Res {
        if self.locked {
            return Err(i18n::t("ブックの構成が保護されています。［校閲］で保護を解除してください。").into());
        }
        Ok(())
    }
    pub fn insert_sheet(&mut self, at: usize) -> Res {
        self.check_structure()?;
        let n = self.fresh_name("Sheet", false);
        self.add_sheet(&n, at);
        self.active = at.min(self.sheets.len() - 1);
        Ok(())
    }
    pub fn delete_sheet(&mut self, si: usize) -> Res {
        self.check_structure()?;
        if self.sheets.iter().enumerate().filter(|(i, s)| *i != si && s.state == 0).count() == 0 {
            return Err(i18n::t("ブックには表示されているシートが 1 枚以上必要です。").into());
        }
        let id = self.sheets[si].id;
        // 串刺し参照の端が消えるときは隣のシートに縮める
        let (prev, next) = (si.checked_sub(1).map(|i| self.sheets[i].id), self.sheets.get(si + 1).map(|s| s.id));
        fn span(e: &Expr, id: u16, prev: Option<u16>, next: Option<u16>) -> Expr {
            let f = |s: &Sh| match s {
                Sh::Span(a, b) if a != b && (*a == id || *b == id) => {
                    let (a, b) = (if *a == id { next } else { Some(*a) }, if *b == id { prev } else { Some(*b) });
                    a.zip(b).map_or(*s, |(a, b)| Sh::Span(a, b))
                }
                s => *s,
            };
            match e {
                Expr::Cell(s, a) => Expr::Cell(f(s), *a),
                Expr::Range(s, a, b) => Expr::Range(f(s), *a, *b),
                e => e.map(&mut |x| span(x, id, prev, next)),
            }
        }
        for i in 0..self.sheets.len() {
            let v: Vec<(u32, u16, Rc<Formula>)> = self.sheets[i]
                .iter(self.sheets[i].all())
                .filter_map(|(r, c, x)| {
                    let f = x.f.as_ref()?;
                    let mut has = false;
                    f.ast.walk(&mut |e| has |= matches!(e, Expr::Cell(Sh::Span(a, b), _) | Expr::Range(Sh::Span(a, b), ..) if *a == id || *b == id));
                    has.then(|| (r, c, Rc::new(Formula { ast: span(&f.ast, id, prev, next), ..(**f).clone() })))
                })
                .collect();
            for (r, c, f) in v {
                self.sheet_mut(i).cell_mut(r, c).f = Some(f);
            }
        }
        self.sheets.remove(si);
        if self.names.iter().any(|d| d.scope == Some(id)) {
            Rc::make_mut(&mut self.names).retain(|d| d.scope != Some(id));
        }
        if self.active > si || self.active >= self.sheets.len() {
            self.active = self.active.saturating_sub(1);
        }
        while self.sheets[self.active].state != 0 {
            self.active = (self.active + 1) % self.sheets.len();
        }
        Ok(())
    }
    pub fn move_sheet(&mut self, from: usize, to: usize) -> Res {
        self.check_structure()?;
        let s = self.sheets.remove(from);
        let to = to.min(self.sheets.len());
        self.sheets.insert(to, s);
        self.active = to;
        Ok(())
    }
    pub fn copy_sheet(&mut self, si: usize, at: usize) -> Res {
        self.check_structure()?;
        let old = self.sheets[si].id;
        let id = self.new_id();
        let base = self.sheets[si].name.clone();
        let mut s = (*self.sheets[si]).clone();
        s.name = self.fresh_name(&base, true);
        s.set_id(id);
        for t in &mut s.tables {
            let n = (1..).map(|i| format!("{}{}", t.name, i + 1)).find(|n| self.table(n).is_none() && self.find_name(n, id).is_none()).unwrap();
            let tid = self.next_table_id();
            let t = Rc::make_mut(t);
            t.name = n.into();
            t.id = tid;
        }
        let local: Vec<DefName> =
            self.names.iter().filter(|d| d.scope == Some(old)).map(|d| DefName { scope: Some(id), f: Rc::new(Formula { ast: resheet(&d.f.ast, old, id), ..(*d.f).clone() }), ..d.clone() }).collect();
        if !local.is_empty() {
            Rc::make_mut(&mut self.names).extend(local);
        }
        let at = at.min(self.sheets.len());
        self.sheets.insert(at, Rc::new(s));
        self.active = at;
        Ok(())
    }
    pub fn next_table_id(&self) -> u32 {
        self.sheets.iter().flat_map(|s| &s.tables).map(|t| t.id).max().unwrap_or(0) + 1
    }

    // ───── 名前 ─────
    pub fn valid_name(n: &str) -> bool {
        let mut c = n.chars();
        let ok = c.next().is_some_and(|c| c.is_alphabetic() || matches!(c, '_' | '\\')) && c.all(|c| c.is_alphanumeric() || matches!(c, '_' | '.' | '\\' | '?' | 'ー' | '々' | '・'));
        ok && n.chars().count() <= 255 && parse_cell(n).is_none() && !matches!(n, "R" | "r" | "C" | "c") && !n.eq_ignore_ascii_case("true") && !n.eq_ignore_ascii_case("false")
    }
    pub fn define(&mut self, old: Option<usize>, name: &str, scope: Option<u16>, src: &str, comment: &str) -> Res {
        if !Book::valid_name(name) {
            return Err(i18n::t("その名前は使えません。文字か _ で始め、セル番地と紛らわしくない名前にしてください。").into());
        }
        if self.names.iter().enumerate().any(|(i, d)| Some(i) != old && d.scope == scope && cmp_text(&d.name, name).is_eq()) || self.table(name).is_some() {
            return Err(i18n::t("その名前はすでに使われています。").into());
        }
        let f = self.parse(src, 0, 0)?;
        // シート名のない参照は今のシートを指すようにする
        let f = Rc::new(Formula { ast: pin(&f.ast, self.cur().id), ..(*f).clone() });
        let d = DefName { name: name.into(), scope, f, comment: comment.into(), hidden: false };
        let v = Rc::make_mut(&mut self.names);
        match old {
            Some(i) => {
                let before = std::mem::replace(&mut v[i], d).name;
                if !cmp_text(&before, name).is_eq() {
                    self.rename_in_formulas(&before, name);
                }
            }
            None => v.push(d),
        }
        Rc::make_mut(&mut self.names).sort_by(|a, b| cmp_text(&a.name, &b.name));
        Ok(())
    }
    /// 数式の中の名前・テーブル名を変える
    pub fn rename_in_formulas(&mut self, old: &str, new: &str) {
        fn go(e: &Expr, old: &str, new: &str) -> Expr {
            match e {
                Expr::Name(s, n) if cmp_text(n, old).is_eq() => Expr::Name(*s, new.into()),
                Expr::Table { name, part, c1, c2 } if cmp_text(name, old).is_eq() => Expr::Table { name: new.into(), part: *part, c1: c1.clone(), c2: c2.clone() },
                e => e.map(&mut |x| go(x, old, new)),
            }
        }
        self.map_formulas(&|e, _| go(e, old, new));
    }
    /// すべての数式を書き換える。f は変わらないとき同じ木を返す
    pub fn map_formulas(&mut self, f: &dyn Fn(&Expr, Key) -> Expr) {
        for i in 0..self.sheets.len() {
            let id = self.sheets[i].id;
            let v: Vec<(u32, u16, Rc<Formula>)> = self.sheets[i]
                .iter(self.sheets[i].all())
                .filter_map(|(r, c, x)| {
                    let o = x.f.as_ref()?;
                    let ast = f(&o.ast, (id, r, c));
                    (ast != o.ast).then(|| (r, c, Rc::new(Formula { ast, ..(**o).clone() })))
                })
                .collect();
            for (r, c, n) in v {
                self.sheet_mut(i).cell_mut(r, c).f = Some(n);
            }
        }
        let mut v = (*self.names).clone();
        let mut any = false;
        for d in &mut v {
            let ast = f(&d.f.ast, (d.scope.unwrap_or(0), 0, 0));
            if ast != d.f.ast {
                d.f = Rc::new(Formula { ast, ..(*d.f).clone() });
                any = true;
            }
        }
        if any {
            self.names = Rc::new(v);
        }
    }

    // ───── オート SUM ─────
    /// 選択セルに入れる合計範囲を推測する
    pub fn guess_sum(&self, si: usize, r: u32, c: u16) -> Option<Range> {
        let s = &self.sheets[si];
        let num = |r: u32, c: u16| matches!(s.val(r, c), Value::Num(_));
        let run_up = |mut k: u32| {
            while k > 0 && num(k - 1, c) {
                k -= 1;
            }
            k
        };
        if r > 0 && num(r - 1, c) {
            return Some(Range::new(s.id, run_up(r - 1), c, r - 1, c));
        }
        if c > 0 && num(r, c - 1) {
            let mut k = c - 1;
            while k > 0 && num(r, k - 1) {
                k -= 1;
            }
            return Some(Range::new(s.id, r, k, r, c - 1));
        }
        // 空白をはさんだ上の列
        let last = s.col_iter(c, 0, r.saturating_sub(1)).rev().find(|x| matches!(x.1.v, Value::Num(_)))?.0;
        (r > 0).then(|| Range::new(s.id, run_up(last), c, r - 1, c))
    }
}

fn f_assign(a: &mut Style, b: Style) {
    *a = b;
}
/// 範囲の一覧から g を切り取る。何も残らなければ None
pub fn cut_ranges(v: &[Range], g: Range) -> Option<Vec<Range>> {
    let mut o = vec![];
    for x in v {
        let Some(i) = x.intersect(&Range { sheet: x.sheet, ..g }) else {
            o.push(*x);
            continue;
        };
        if i.r1 > x.r1 {
            o.push(Range { r2: i.r1 - 1, ..*x });
        }
        if i.r2 < x.r2 {
            o.push(Range { r1: i.r2 + 1, ..*x });
        }
        if i.c1 > x.c1 {
            o.push(Range { r1: i.r1, r2: i.r2, c2: i.c1 - 1, ..*x });
        }
        if i.c2 < x.c2 {
            o.push(Range { r1: i.r1, r2: i.r2, c1: i.c2 + 1, ..*x });
        }
    }
    (!o.is_empty()).then_some(o)
}
pub fn resheet(e: &Expr, old: u16, new: u16) -> Expr {
    let f = |s: &Sh| if *s == Sh::One(old) { Sh::One(new) } else { *s };
    match e {
        Expr::Cell(s, a) => Expr::Cell(f(s), *a),
        Expr::Range(s, a, b) => Expr::Range(f(s), *a, *b),
        e => e.map(&mut |x| resheet(x, old, new)),
    }
}
pub fn pin(e: &Expr, id: u16) -> Expr {
    match e {
        Expr::Cell(Sh::Own, a) => Expr::Cell(Sh::One(id), *a),
        Expr::Range(Sh::Own, a, b) => Expr::Range(Sh::One(id), *a, *b),
        e => e.map(&mut |x| pin(x, id)),
    }
}
impl Sheet {
    /// シート番号と、中に持つ範囲の番号を付け替える
    pub fn set_id(&mut self, id: u16) {
        let old = self.id;
        self.id = id;
        let f = |g: &mut Range| {
            if g.sheet == old {
                g.sheet = id;
            }
        };
        Rc::make_mut(&mut self.merges).iter_mut().for_each(f);
        Rc::make_mut(&mut self.cf).iter_mut().for_each(|c| c.ranges.iter_mut().for_each(f));
        Rc::make_mut(&mut self.dv).iter_mut().for_each(|c| c.ranges.iter_mut().for_each(f));
        Rc::make_mut(&mut self.sparks).iter_mut().for_each(|c| f(&mut c.src));
        for t in &mut self.tables {
            let t = Rc::make_mut(t);
            f(&mut t.range);
            if let Some(a) = &mut t.filter {
                f(&mut a.range);
            }
        }
        if let Some(a) = &mut self.filter {
            f(&mut a.range);
        }
        for p in &mut self.pivots {
            let p = Rc::make_mut(p);
            f(&mut p.src);
            if let Some(o) = &mut p.out {
                f(o);
            }
        }
        for o in &mut self.objs {
            if let ObjKind::Chart(c) = &mut Rc::make_mut(o).kind {
                for s in &mut c.series {
                    for x in [&mut s.name, &mut s.cats, &mut s.vals, &mut s.sizes] {
                        if let Src::Ref(g) = x {
                            f(g);
                        }
                    }
                }
            }
        }
        if let Some(a) = &mut Rc::make_mut(&mut self.page).area {
            f(a);
        }
        f(&mut self.cur);
    }
}

// ───────── 連続データの推測 ─────────
#[derive(Clone)]
enum Gen {
    Copy,
    /// a + b*位置（日付の単位: 0日 1月 2年 3週日）
    Line(f64, f64),
    Unit(f64, u8, i64),
    /// リスト番号, 先頭の位置, 刻み
    List(usize, i64, i64),
    /// 前, 数字の初期値, 刻み, 桁数, 後ろ
    Text(String, i64, i64, usize, String),
}
impl Gen {
    fn at(&self, i: i64, n: i64, orig: &Value) -> Value {
        match self {
            Gen::Copy => orig.clone(),
            Gen::Line(a, b) => Value::Num(round15(a + b * i as f64)),
            Gen::Unit(a, u, st) => Value::Num(match u {
                1 => add_months(*a, i * st),
                2 => add_months(*a, i * 12 * st),
                3 => weekday_add(*a, i * st),
                _ => a + (i * st) as f64,
            }),
            Gen::List(l, a, st) => LISTS[*l][(a + i * st).rem_euclid(LISTS[*l].len() as i64) as usize].into(),
            Gen::Text(p, a, st, w, q) => {
                let k = if *st == 0 { a + i.div_euclid(n) } else { a + i * st };
                format!("{p}{:0w$}{q}", k.abs(), w = *w).into()
            }
        }
    }
}
fn round15(x: f64) -> f64 {
    format!("{x:.14e}").parse().unwrap_or(x)
}
pub fn add_months(d: f64, n: i64) -> f64 {
    let (y, m, day) = numfmt::ymd(d);
    let t = y * 12 + m - 1 + n;
    let (y, m) = (t.div_euclid(12), t.rem_euclid(12) + 1);
    numfmt::serial(y, m, day.min(numfmt::month_days(y, m))) + d.fract()
}
pub fn weekday_add(d: f64, n: i64) -> f64 {
    let mut d = d;
    let s = n.signum() as f64;
    let mut k = n.abs();
    while k > 0 {
        d += s;
        // シリアル値 1 = 日曜（1900/1/1 は Excel の暦で日曜扱い）なので余り 0,1 が土日
        if d.floor() as i64 % 7 > 1 {
            k -= 1;
        }
    }
    d
}
/// 文字列を 前・数字・後ろ に分ける（末尾の数字を優先、なければ先頭の数字）
fn split_num(s: &str) -> Option<(String, i64, usize, String)> {
    let c: Vec<char> = s.chars().collect();
    let mut e = c.len();
    while e > 0 && !c[e - 1].is_ascii_digit() {
        e -= 1;
    }
    if e == 0 {
        return None;
    }
    let mut b = e;
    while b > 0 && c[b - 1].is_ascii_digit() && e - b < 15 {
        b -= 1;
    }
    let d: String = c[b..e].iter().collect();
    let w = if d.starts_with('0') { d.len() } else { 1 };
    Some((c[..b].iter().collect(), d.parse().ok()?, w, c[e..].iter().collect()))
}
/// 元のセルごとに、どう延ばすかを決める
fn series_of(cells: &[Cell], mode: Fill, fmt: &dyn Fn(u32) -> Rc<str>) -> Vec<Gen> {
    let n = cells.len();
    let mut out = vec![Gen::Copy; n];
    if matches!(mode, Fill::Copy | Fill::Formats) {
        return out;
    }
    let is_num = |x: &Cell| x.f.is_none() && matches!(x.v, Value::Num(_));
    let mut i = 0;
    while i < n {
        if is_num(&cells[i]) {
            let mut j = i;
            while j < n && is_num(&cells[j]) {
                j += 1;
            }
            let v: Vec<f64> = cells[i..j].iter().map(|x| x.v.num().unwrap_or(0.0)).collect();
            let f = fmt(cells[i].s);
            let date = numfmt::is_date(&f);
            let k = v.len();
            let whole = k == n;
            // 全体が1つの数列なら位置そのまま、混在なら「周回」単位で進める
            let g = if date && (matches!(mode, Fill::Weekdays | Fill::Months | Fill::Years)) {
                Gen::Unit(
                    v[0],
                    if mode == Fill::Weekdays {
                        3
                    } else if mode == Fill::Months {
                        1
                    } else {
                        2
                    },
                    1,
                )
            } else if k == 1 {
                let time = date && v[0] < 1.0 && v[0] > 0.0;
                let step = if time { 1.0 / 24.0 } else { 1.0 };
                if (mode == Fill::Auto || mode == Fill::NoFormats) && !date {
                    Gen::Copy
                } else {
                    Gen::Line(v[0] - if whole { 0.0 } else { step * (i as f64) / n as f64 }, if whole { step } else { step / n as f64 })
                }
            } else if date && v.windows(2).all(|w| add_months(w[0], 1) == w[1]) {
                Gen::Unit(v[0], 1, 1)
            } else if date && v.windows(2).all(|w| add_months(w[0], 12) == w[1]) {
                Gen::Unit(v[0], 2, 1)
            } else {
                let m = (k as f64 - 1.0) / 2.0;
                let avg = v.iter().sum::<f64>() / k as f64;
                let sxy: f64 = v.iter().enumerate().map(|(i, y)| (i as f64 - m) * (y - avg)).sum();
                let sxx: f64 = (0..k).map(|i| (i as f64 - m).powi(2)).sum();
                let b = sxy / sxx;
                Gen::Line(avg - b * m, b)
            };
            if whole || k == 1 || matches!(g, Gen::Unit(..)) {
                out[i..j].iter_mut().for_each(|x| *x = g.clone());
            } else if let Gen::Line(a, b) = g {
                // 塊ごとに続きを数える: 位置 p の値は a + b*(周回*k + 塊内の位置)
                for q in i..j {
                    let inner = (q - i) as f64;
                    let per = b * k as f64 / n as f64;
                    out[q] = Gen::Line(a + b * inner - per * q as f64, per);
                }
            }
            i = j;
            continue;
        }
        if let (None, Value::Str(s)) = (&cells[i].f, &cells[i].v) {
            let find = |s: &str| LISTS.iter().enumerate().find_map(|(l, v)| v.iter().position(|x| *x == s).map(|p| (l, p as i64)));
            let texts: Vec<&str> = cells.iter().filter_map(|x| if let Value::Str(s) = &x.v { Some(&**s) } else { None }).collect();
            if let Some((l, p)) = find(s) {
                if texts.len() == n {
                    let ps: Vec<i64> = texts.iter().filter_map(|t| LISTS[l].iter().position(|x| x == t)).map(|x| x as i64).collect();
                    if ps.len() == n {
                        let len = LISTS[l].len() as i64;
                        let st = if n == 1 { 1 } else { (ps[1] - ps[0]).rem_euclid(len) };
                        if ps.windows(2).all(|w| (w[1] - w[0]).rem_euclid(len) == st) {
                            return vec![Gen::List(l, ps[0], st); n];
                        }
                    }
                } else if n > 1 {
                    // 他の種類と交互に並ぶときは1周ごとに1つ進む
                    out[i] = Gen::Copy;
                }
                let _ = p;
            } else if let Some((a, x, w, b)) = split_num(s) {
                let all: Vec<_> = texts.iter().filter_map(|t| split_num(t)).collect();
                if n == 1 {
                    out[i] = Gen::Text(a, x, 1, w, b);
                } else if texts.len() == n && all.len() == n && all.iter().all(|t| t.0 == a && t.3 == b) {
                    let st = all[1].1 - all[0].1;
                    if all.windows(2).all(|w| w[1].1 - w[0].1 == st) {
                        return vec![Gen::Text(a, all[0].1, st, w, b); n];
                    }
                } else {
                    out[i] = Gen::Text(a, x, 0, w, b);
                }
            }
        }
        i += 1;
    }
    out
}
