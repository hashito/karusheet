//! データ操作（並べ替え・フィルター・テーブル・ピボット・集計・検索・What-If 分析・フラッシュフィル）。
use crate::book::{Book, Key};
use crate::eval::{like, wild, Crit};
use crate::formula::*;
use crate::funcs;
use crate::i18n;
use crate::numfmt;
use crate::ops::*;
use crate::sheet::*;
use crate::style::*;
use crate::value::*;
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::rc::Rc;

#[derive(Clone, Copy, Debug)]
pub struct SortKey {
    /// 範囲の左（上）からの位置
    pub i: usize,
    pub desc: bool,
    /// 0値 1塗りつぶしの色 2文字の色
    pub by: u8,
    pub color: Rgb,
    /// LISTS の番号
    pub list: Option<usize>,
}
impl SortKey {
    pub fn new(i: usize, desc: bool) -> SortKey {
        SortKey { i, desc, by: 0, color: 0, list: None }
    }
}
#[derive(Clone, Default)]
pub struct FindOpt {
    pub what: String,
    pub case: bool,
    /// セル全体が一致
    pub whole: bool,
    /// 値で探す（false なら数式）
    pub values: bool,
    /// 列方向に探す
    pub by_col: bool,
    pub all_sheets: bool,
}
pub const SUBTOTAL_FN: [(&str, u8); 11] =
    [("合計", 9), ("個数", 3), ("平均", 1), ("最大", 4), ("最小", 5), ("積", 6), ("数値の個数", 2), ("標本標準偏差", 7), ("標準偏差", 8), ("標本分散", 10), ("分散", 11)];

fn func(n: &str, a: Vec<Expr>) -> Expr {
    Expr::Func(funcs::lookup(n).expect("関数表にある名前"), a)
}
fn num(n: f64) -> Expr {
    Expr::Num(n.to_bits())
}
fn rref(g: Range, base: (u32, u16), abs: bool) -> Expr {
    let a = RefA::make(g.r1, g.c1, abs, abs, base);
    let b = RefA::make(g.r2, g.c2, abs, abs, base);
    if g.is_cell() {
        Expr::Cell(Sh::Own, a)
    } else {
        Expr::Range(Sh::Own, a, b)
    }
}
/// 置換（大文字小文字・ワイルドカード対応）。変化がなければ None
fn replace_in(t: &str, o: &FindOpt, to: &str) -> Option<String> {
    if o.whole {
        return hit(t, o).then(|| to.to_string());
    }
    let low = |c: char| if o.case { c } else { c.to_lowercase().next().unwrap_or(c) };
    let (s, p): (Vec<char>, Vec<char>) = (t.chars().collect(), o.what.chars().collect());
    if p.is_empty() {
        return None;
    }
    // パターンに合う最長でない最初の終わりを探す
    fn m(p: &[char], s: &[char], low: &dyn Fn(char) -> char) -> Option<usize> {
        match p.first() {
            None => Some(0),
            Some('*') => {
                if p.len() == 1 {
                    return Some(s.len());
                }
                (0..=s.len()).find_map(|k| m(&p[1..], &s[k..], low).map(|e| e + k))
            }
            Some('?') if !s.is_empty() => m(&p[1..], &s[1..], low).map(|e| e + 1),
            Some('~') if p.len() > 1 && matches!(p[1], '*' | '?' | '~') => (s.first() == Some(&p[1])).then(|| m(&p[2..], &s[1..], low).map(|e| e + 1)).flatten(),
            Some(c) => (!s.is_empty() && low(s[0]) == low(*c)).then(|| m(&p[1..], &s[1..], low).map(|e| e + 1)).flatten(),
        }
    }
    let mut out = String::new();
    let (mut i, mut any) = (0, false);
    while i < s.len() {
        match m(&p, &s[i..], &low) {
            Some(e) if e > 0 => {
                out.push_str(to);
                any = true;
                i += e;
            }
            _ => {
                out.push(s[i]);
                i += 1;
            }
        }
    }
    any.then_some(out)
}
fn hit(t: &str, o: &FindOpt) -> bool {
    if o.what.is_empty() {
        return false;
    }
    if wild(&o.what) {
        let p = if o.whole { o.what.clone() } else { format!("*{}*", o.what) };
        return like(&p, t);
    }
    match (o.whole, o.case) {
        (true, true) => t == o.what,
        (true, false) => t.to_lowercase() == o.what.to_lowercase(),
        (false, true) => t.contains(&o.what),
        (false, false) => t.to_lowercase().contains(&o.what.to_lowercase()),
    }
}

impl Book {
    // ───── 並べ替え ─────
    /// g は見出しを含まない範囲。by_col なら列を入れ替える
    pub fn sort(&mut self, si: usize, g: Range, keys: &[SortKey], by_col: bool, case: bool) -> Res {
        self.check_locked(si, g)?;
        self.check_array(si, g)?;
        let s = self.sheets[si].clone();
        if s.merges.iter().any(|m| m.intersect(&g).is_some()) {
            return Err(i18n::t("結合したセルを含む範囲は並べ替えできません。").into());
        }
        let g = self.clip_used(si, g);
        let lanes: Vec<u32> = if by_col { (g.c1 as u32..=g.c2 as u32).filter(|c| !s.col_hidden(*c as u16)).collect() } else { (g.r1..=g.r2).filter(|r| !s.row_hidden(*r)).collect() };
        type K = (u8, Value, i64);
        let mut v: Vec<(u32, Vec<K>)> = lanes
            .iter()
            .map(|l| {
                let k = keys
                    .iter()
                    .map(|k| {
                        let (r, c) = if by_col { (g.r1 + k.i as u32, *l as u16) } else { (*l, g.c1 + k.i as u16) };
                        let x = s.val(r, c);
                        if k.by > 0 {
                            let st = self.styles.get(s.style_at(r, c));
                            let col = if k.by == 1 { st.fill } else { st.color };
                            return ((col != k.color) as u8, Value::Empty, 0);
                        }
                        let li = k.list.and_then(|i| LISTS.get(i)).and_then(|l| if let Value::Str(s) = &x { l.iter().position(|y| *y == &**s) } else { None });
                        let rank = if k.list.is_some() && li.is_none() { 1 } else { 0 };
                        let blank = x.is_empty();
                        (if blank { 9 } else { rank }, x, li.map_or(-1, |i| i as i64))
                    })
                    .collect();
                (*l, k)
            })
            .collect();
        let exact = |a: &Value, b: &Value| match (a, b) {
            // 小文字 → 大文字の順
            (Value::Str(x), Value::Str(y)) if case && cmp_text(x, y).is_eq() => y.cmp(x),
            _ => a.cmp(b),
        };
        v.sort_by(|a, b| {
            for (i, k) in keys.iter().enumerate() {
                let (x, y) = (&a.1[i], &b.1[i]);
                if x.0 == 9 || y.0 == 9 || k.by > 0 {
                    // 空白はいつも最後
                    let o = x.0.cmp(&y.0);
                    if o != Ordering::Equal {
                        return if k.by > 0 && k.desc { o.reverse() } else { o };
                    }
                    continue;
                }
                let o = x.0.cmp(&y.0).then(x.2.cmp(&y.2)).then_with(|| exact(&x.1, &y.1));
                let o = if k.desc { o.reverse() } else { o };
                if o != Ordering::Equal {
                    return o;
                }
            }
            Ordering::Equal
        });
        let order: Vec<u32> = v.into_iter().map(|x| x.0).collect();
        self.reorder(si, g, &lanes, &order, by_col);
        Ok(())
    }
    /// lanes の位置に order の行（列）を順に入れる
    fn reorder(&mut self, si: usize, g: Range, lanes: &[u32], order: &[u32], by_col: bool) {
        let s = self.sheets[si].clone();
        let d = self.sheet_mut(si);
        let to: HashMap<u32, u32> = order.iter().copied().zip(lanes.iter().copied()).filter(|(a, b)| a != b).collect();
        if to.is_empty() {
            return;
        }
        if by_col {
            for (a, b) in &to {
                let (a, b) = (*a as u16, *b as u16);
                for r in g.r1..=g.r2 {
                    match s.get(r, a) {
                        Some(x) => d.put(r, b, x.clone()),
                        None => {
                            d.remove(r, b);
                        }
                    }
                }
            }
        } else {
            for c in g.c1..=g.c2 {
                let mut m: Vec<(u32, Cell)> = s.col_iter(c, 0, MAX_ROW).map(|(r, x)| (if r >= g.r1 && r <= g.r2 { to.get(&r).copied().unwrap_or(r) } else { r }, x.clone())).collect();
                if m.is_empty() {
                    continue;
                }
                m.sort_by_key(|x| x.0);
                d.cols[c as usize] = build_col(m.into_iter());
            }
        }
        let mv = |r: u32, c: u16| -> (u32, u16) {
            if !g.has(r, c) {
                (r, c)
            } else if by_col {
                (r, to.get(&(c as u32)).map_or(c, |x| *x as u16))
            } else {
                (to.get(&r).copied().unwrap_or(r), c)
            }
        };
        if !d.links.is_empty() {
            d.links = Rc::new(d.links.iter().map(|(k, v)| (mv(k.0, k.1), v.clone())).collect());
        }
        if !d.notes.is_empty() {
            d.notes = Rc::new(d.notes.iter().map(|(k, v)| (mv(k.0, k.1), v.clone())).collect());
        }
    }
    /// 見出し行がありそうか（1行目が文字で、2行目と型や書式が違う）
    pub fn has_header(&self, si: usize, g: Range) -> bool {
        let s = &self.sheets[si];
        if g.rows() < 2 {
            return false;
        }
        if let Some(t) = s.table_at(g.r1, g.c1) {
            return t.header && t.range.r1 == g.r1;
        }
        let mut text = true;
        let mut differ = false;
        for c in g.c1..=g.c2 {
            let (a, b) = (s.val(g.r1, c), s.val(g.r1 + 1, c));
            text &= matches!(a, Value::Str(_) | Value::Empty);
            differ |= matches!(a, Value::Str(_)) && matches!(b, Value::Num(_) | Value::Bool(_));
            differ |= s.style_at(g.r1, c) != s.style_at(g.r1 + 1, c) && matches!(a, Value::Str(_));
        }
        text && differ
    }

    // ───── フィルター ─────
    pub fn filter_hit(&self, s: &Sheet, r: u32, c: u16, f: &FilterCol, stat: &FilterStat) -> bool {
        let v = s.val(r, c);
        match f {
            FilterCol::Values(l, blank) => {
                let t = self.shown(s, r, c);
                if t.is_empty() {
                    *blank
                } else {
                    stat.set.contains(&t) || (stat.set.is_empty() && l.contains(&t))
                }
            }
            FilterCol::Custom(l, and) => {
                let one = |i: usize| stat.crit.get(i).is_some_and(|c| c.test(&v) || (matches!(c, Crit::Text(0, ..)) && c.test(&self.shown(s, r, c_of(c, stat)).as_str().into())));
                // 表示文字列でも試すのは等号の文字条件だけ
                fn c_of(_: &Crit, st: &FilterStat) -> u16 {
                    st.col
                }
                if *and {
                    (0..l.len()).all(one)
                } else {
                    (0..l.len()).any(one)
                }
            }
            FilterCol::Top(..) => matches!(v, Value::Num(n) if n >= stat.lo && n <= stat.hi),
            FilterCol::Avg(above) => matches!(v, Value::Num(n) if if *above { n > stat.lo } else { n < stat.lo }),
            FilterCol::Color(c, fill) => {
                let st = self.styles.get(s.style_at(r, c_abs(stat)));
                (if *fill { st.fill } else { st.color }) == *c
            }
        }
    }
    pub fn filter_stat(&self, s: &Sheet, g: Range, c: u16, f: &FilterCol) -> FilterStat {
        let mut st = FilterStat { col: c, ..Default::default() };
        let nums = || -> Vec<f64> { s.col_iter(c, g.r1, g.r2).filter_map(|x| if let Value::Num(n) = x.1.v { Some(n) } else { None }).collect() };
        match f {
            FilterCol::Values(l, _) => st.set = l.iter().cloned().collect(),
            FilterCol::Custom(l, _) => {
                const O: [&str; 8] = ["=", "<>", "=", "<>", ">", "<", ">=", "<="];
                st.crit = l.iter().map(|(o, t)| Crit::parse(&format!("{}{}", O[*o as usize & 7], t).into())).collect();
            }
            FilterCol::Top(n, pct, bottom) => {
                let mut v = nums();
                v.sort_by(f64::total_cmp);
                if !*bottom {
                    v.reverse();
                }
                let k = if *pct { (v.len() as f64 * n / 100.0).floor().max(1.0) as usize } else { *n as usize };
                (st.lo, st.hi) = match v.get(k.clamp(1, v.len().max(1)) - 1) {
                    Some(x) if *bottom => (f64::NEG_INFINITY, *x),
                    Some(x) => (*x, f64::INFINITY),
                    None => (f64::INFINITY, f64::NEG_INFINITY),
                };
            }
            FilterCol::Avg(_) => {
                let v = nums();
                st.lo = v.iter().sum::<f64>() / v.len().max(1) as f64;
            }
            _ => {}
        }
        st
    }
    /// 条件を行の表示に反映する。tbl はテーブル番号、None はシートのフィルター
    pub fn apply_filter(&mut self, si: usize, tbl: Option<usize>) {
        let s = self.sheets[si].clone();
        let (f, end) = match tbl {
            Some(i) => (s.tables[i].filter.clone(), s.tables[i].data().r2),
            None => (s.filter.clone(), s.filter.as_ref().map_or(0, |f| f.range.r2)),
        };
        let Some(f) = f else { return };
        let g = Range { r1: f.range.r1 + 1, r2: end, ..f.range };
        if g.r1 > g.r2 {
            return;
        }
        let stats: Vec<(u16, &FilterCol, FilterStat)> = f.cols.iter().map(|(k, x)| (g.c1 + k, x, self.filter_stat(&s, g, g.c1 + k, x))).collect();
        let used = self.clip_used(si, g);
        let mut ch = vec![];
        for r in g.r1..=used.r2 {
            let hide = !stats.iter().all(|(c, x, st)| self.filter_hit(&s, r, *c, x, st));
            if hide != s.rows.get(&r).is_some_and(|i| i.filtered) {
                ch.push((r, hide));
            }
        }
        let d = self.sheet_mut(si);
        for (r, h) in ch {
            d.row_mut(r).filtered = h;
        }
    }
    /// フィルターの付け外し
    pub fn toggle_filter(&mut self, si: usize, g: Range) -> Res {
        if self.sheets[si].protect.on {
            return Err(i18n::t("保護されているシートではフィルターを変更できません。").into());
        }
        let s = &self.sheets[si];
        if let Some(i) = s.tables.iter().position(|t| t.range.has(g.r1, g.c1)) {
            let has = s.tables[i].filter.is_some();
            let range = Range { r2: s.tables[i].data().r2, ..s.tables[i].range };
            if has {
                self.clear_filter(si, Some(i));
            }
            Rc::make_mut(&mut self.sheet_mut(si).tables[i]).filter = (!has).then(|| AutoFilter { range, cols: BTreeMap::new() });
            return Ok(());
        }
        if s.filter.is_some() {
            self.clear_filter(si, None);
            self.sheet_mut(si).filter = None;
            return Ok(());
        }
        let g = if g.is_cell() { s.region(g.r1, g.c1) } else { self.clip_used(si, g) };
        if g.is_cell() && s.val(g.r1, g.c1).is_empty() {
            return Err(i18n::t("データのある範囲を選んでからフィルターを設定してください。").into());
        }
        self.sheet_mut(si).filter = Some(AutoFilter { range: g, cols: BTreeMap::new() });
        Ok(())
    }
    pub fn clear_filter(&mut self, si: usize, tbl: Option<usize>) {
        let d = self.sheet_mut(si);
        let g = match tbl {
            Some(i) => {
                let t = Rc::make_mut(&mut d.tables[i]);
                t.filter.as_mut().map(|f| {
                    f.cols.clear();
                    f.range
                })
            }
            None => d.filter.as_mut().map(|f| {
                f.cols.clear();
                f.range
            }),
        };
        if let Some(g) = g {
            let v: Vec<u32> = d.rows.range(g.r1..=g.r2).filter(|x| x.1.filtered).map(|x| *x.0).collect();
            v.into_iter().for_each(|r| d.row_mut(r).filtered = false);
        }
    }
    /// 詳細設定のフィルター。条件範囲は見出し＋条件（行どうしは OR、列どうしは AND）
    pub fn advanced_filter(&mut self, si: usize, list: Range, crit: Range, to: Option<(u32, u16)>, unique: bool) -> Res<usize> {
        let s = self.sheets[si].clone();
        let cs = self.sheet(crit.sheet).ok_or(i18n::t("条件範囲が正しくありません。"))?;
        let mut conds: Vec<Vec<(u16, Crit)>> = vec![];
        for r in crit.r1 + 1..=crit.r2 {
            let mut row = vec![];
            for c in crit.c1..=crit.c2 {
                let v = cs.val(r, c);
                if v.is_empty() {
                    continue;
                }
                let h = cs.val(crit.r1, c).show();
                let k = (list.c1..=list.c2).find(|k| cmp_text(&s.val(list.r1, *k).show(), &h).is_eq()).ok_or_else(|| crate::tf!("条件範囲の見出し「{0}」がリストにありません。", h))?;
                // 文字だけの条件は前方一致
                let v = match &v {
                    Value::Str(t) if !t.starts_with(['=', '<', '>']) && numfmt::parse_number(t).is_none() => format!("{t}*").into(),
                    v => v.clone(),
                };
                row.push((k, Crit::parse(&v)));
            }
            conds.push(row);
        }
        let mut seen = HashSet::new();
        let mut keep = vec![];
        for r in list.r1 + 1..=self.clip_used(si, list).r2 {
            let mut ok = conds.is_empty() || conds.iter().any(|row| row.iter().all(|(c, k)| k.test(&s.val(r, *c))));
            if ok && unique {
                ok = seen.insert((list.c1..=list.c2).map(|c| s.val(r, c).show().to_lowercase()).collect::<Vec<_>>());
            }
            if ok {
                keep.push(r);
            }
        }
        match to {
            None => {
                let k: HashSet<u32> = keep.iter().copied().collect();
                let d = self.sheet_mut(si);
                for r in list.r1 + 1..=list.r2 {
                    if k.contains(&r) == d.rows.get(&r).is_some_and(|i| i.filtered) {
                        d.row_mut(r).filtered = !k.contains(&r);
                    }
                }
            }
            Some((tr, tc)) => {
                let d = self.sheet_mut(si);
                for (i, r) in std::iter::once(list.r1).chain(keep.iter().copied()).enumerate() {
                    for c in list.c1..=list.c2 {
                        let mut x = s.get(r, c).cloned().unwrap_or_default();
                        x.f = None;
                        d.put(tr + i as u32, tc + (c - list.c1), x);
                    }
                }
            }
        }
        Ok(keep.len())
    }

    // ───── データの整理 ─────
    /// 重複の削除。(消した数, 残った数)
    pub fn dedupe(&mut self, si: usize, g: Range, cols: &[u16]) -> Res<(usize, usize)> {
        self.check_locked(si, g)?;
        self.check_array(si, g)?;
        let s = self.sheets[si].clone();
        if s.merges.iter().any(|m| m.intersect(&g).is_some()) {
            return Err(i18n::t("結合したセルを含む範囲では重複を削除できません。").into());
        }
        let g = self.clip_used(si, g);
        let mut seen = HashSet::new();
        let (mut keep, mut gone) = (vec![], vec![]);
        for r in g.r1..=g.r2 {
            let k: Vec<String> = cols.iter().map(|c| self.shown(&s, r, *c).to_lowercase()).collect();
            if seen.insert(k) {
                keep.push(r)
            } else {
                gone.push(r)
            }
        }
        let n = (gone.len(), keep.len());
        if n.0 > 0 {
            let order: Vec<u32> = keep.iter().chain(&gone).copied().collect();
            let lanes: Vec<u32> = (g.r1..=g.r2).collect();
            self.reorder(si, g, &lanes, &order, false);
            let tail = Range { r1: g.r1 + n.1 as u32, ..g };
            let v: Vec<(u32, u16)> = self.sheets[si].iter(tail).map(|x| (x.0, x.1)).collect();
            let d = self.sheet_mut(si);
            for (r, c) in v {
                d.remove(r, c);
            }
            if let Some(t) = d.tables.iter_mut().find(|t| t.data() == g) {
                let t = Rc::make_mut(t);
                if !t.totals {
                    t.range.r2 = g.r1 + n.1.max(1) as u32 - 1;
                }
            }
        }
        Ok(n)
    }
    /// 区切り位置。widths があれば固定長
    pub fn split_text(&mut self, si: usize, g: Range, delims: &str, merge: bool, quote: bool, widths: &[usize], as_text: &[usize]) -> Res {
        let s = self.sheets[si].clone();
        for r in g.r1..=self.clip_used(si, g).r2 {
            let t = s.val(r, g.c1).show();
            if t.is_empty() {
                continue;
            }
            let mut parts: Vec<String> = vec![];
            if widths.is_empty() {
                let mut cur = String::new();
                let mut q = false;
                let mut last = false;
                for ch in t.chars() {
                    if quote && ch == '"' {
                        q = !q;
                    } else if !q && delims.contains(ch) {
                        if !(merge && last) {
                            parts.push(std::mem::take(&mut cur));
                        }
                        last = true;
                        continue;
                    } else {
                        cur.push(ch);
                    }
                    last = false;
                }
                parts.push(cur);
            } else {
                let c: Vec<char> = t.chars().collect();
                let mut a = 0;
                for b in widths.iter().copied().chain([c.len()]) {
                    let b = b.clamp(a, c.len());
                    parts.push(c[a..b].iter().collect::<String>().trim().into());
                    a = b;
                }
            }
            for (i, p) in parts.iter().enumerate() {
                let c = g.c1 as usize + i;
                if c > MAX_COL as usize {
                    break;
                }
                let t = if as_text.contains(&i) && !p.is_empty() { format!("'{p}") } else { p.clone() };
                if self.set_input(si, r, c as u16, &t).is_err() {
                    self.set_input(si, r, c as u16, &format!("'{p}"))?;
                }
            }
        }
        Ok(())
    }
    /// 小計。g は見出しを含む。by と cols は左からの位置
    pub fn subtotal(&mut self, si: usize, g: Range, by: u16, fun: usize, cols: &[u16], replace: bool, brk: bool) -> Res<Range> {
        let mut g = g;
        if replace {
            g = self.remove_subtotals(si, g)?;
        }
        let s = self.sheets[si].clone();
        if s.tables.iter().any(|t| t.range.intersect(&g).is_some()) {
            return Err(i18n::t("テーブルには小計を挿入できません。先に範囲に変換してください。").into());
        }
        let kc = g.c1 + by;
        let mut groups: Vec<(u32, u32, String)> = vec![];
        for r in g.r1 + 1..=g.r2 {
            let t = self.shown(&s, r, kc);
            match groups.last_mut() {
                Some(x) if cmp_text(&x.2, &t).is_eq() => x.1 = r,
                _ => groups.push((r, r, t)),
            }
        }
        let (name, code) = SUBTOTAL_FN[fun];
        let name = crate::i18n::t(name);
        let whole = |r: u32| Range::new(s.id, r, 0, r, MAX_COL);
        let mut add = 0;
        let first = g.r1 + 1;
        let mut lines = vec![];
        for (a, b, t) in &groups {
            let at = b + add + 1;
            self.shift(si, whole(at), true, true)?;
            lines.push((at, a + add, b + add, format!("{t} {name}")));
            add += 1;
        }
        let last = g.r2 + add;
        self.shift(si, whole(last + 1), true, true)?;
        lines.push((last + 1, first, last, crate::tf!("総{0}", name)));
        for (at, a, b, label) in lines {
            for (c, v, f) in std::iter::once((kc, Value::from(label), None)).chain(cols.iter().map(|c| {
                let c = g.c1 + c;
                (c, Value::Empty, Some(plain(func("SUBTOTAL", vec![num(code as f64), rref(Range::new(s.id, a, c, b, c), (at, c), false)]))))
            })) {
                let st = (**self.styles.get(self.sheets[si].style_at(b, c))).clone();
                let st = self.styles.add(Style { bold: true, ..st });
                self.sheet_mut(si).put(at, c, Cell { v, f, s: st, ..Default::default() });
            }
            if at != last + 1 {
                self.sheet_mut(si).row_mut(at).level = 1;
                if brk {
                    Rc::make_mut(&mut self.sheet_mut(si).page).row_breaks.push(at + 1);
                }
                for r in a..=b {
                    self.sheet_mut(si).row_mut(r).level = 2;
                }
            }
        }
        Ok(Range { r2: last + 1, ..g })
    }
    pub fn remove_subtotals(&mut self, si: usize, g: Range) -> Res<Range> {
        let s = self.sheets[si].clone();
        let sub = funcs::lookup("SUBTOTAL");
        let mut v: Vec<u32> = s.iter(g).filter(|x| x.2.f.as_ref().is_some_and(|f| matches!(&f.ast, Expr::Func(i, _) if Some(*i) == sub))).map(|x| x.0).collect();
        v.sort();
        v.dedup();
        for r in v.iter().rev() {
            self.shift(si, Range::new(s.id, *r, 0, *r, MAX_COL), true, false)?;
        }
        let g = Range { r2: g.r2 - v.len() as u32, ..g };
        if !v.is_empty() {
            let d = self.sheet_mut(si);
            let k: Vec<u32> = d.rows.range(g.r1..=g.r2 + 1).map(|x| *x.0).collect();
            for r in k {
                let i = d.row_mut(r);
                i.level = 0;
                i.hidden = false;
                i.collapsed = false;
            }
        }
        Ok(g)
    }

    // ───── アウトライン ─────
    pub fn group(&mut self, si: usize, g: Range, rows: bool, add: bool) -> Res {
        let d = self.sheet_mut(si);
        let f = |l: u8| if add { (l + 1).min(7) } else { l.saturating_sub(1) };
        if rows {
            if g.rows() > 100_000 {
                return Err(i18n::t("グループ化する行を選んでください。").into());
            }
            for r in g.r1..=g.r2 {
                let i = d.row_mut(r);
                i.level = f(i.level);
                if i.level == 0 {
                    i.hidden = false;
                }
            }
        } else {
            for c in g.c1..=g.c2 {
                let i = d.col_mut(c);
                i.level = f(i.level);
                if i.level == 0 {
                    i.hidden = false;
                }
            }
        }
        Ok(())
    }
    /// 位置 at の行（列）が属する level の塊を開閉する
    pub fn toggle_group(&mut self, si: usize, at: u32, level: u8, rows: bool) {
        let d = self.sheet_mut(si);
        let lv = |d: &Sheet, i: u32| if rows { d.rows.get(&i).map_or(0, |x| x.level) } else { d.colinfo.get(&(i as u16)).map_or(0, |x| x.level) };
        let (mut a, mut b) = (at, at);
        while a > 0 && lv(d, a - 1) >= level {
            a -= 1;
        }
        while lv(d, b + 1) >= level {
            b += 1;
        }
        let hid = |d: &Sheet, i: u32| if rows { d.rows.get(&i).is_some_and(|x| x.hidden) } else { d.col_hidden(i as u16) };
        let hide = (a..=b).any(|i| !hid(d, i));
        let mut inner: Option<u8> = None;
        for i in a..=b {
            let l = lv(d, i);
            // 内側で閉じている塊は閉じたまま開く
            if inner.is_some_and(|x| l < x) {
                inner = None;
            }
            let off = hide || (inner.is_some_and(|x| l >= x));
            if rows {
                let x = d.row_mut(i);
                x.hidden = off;
                if !hide && x.collapsed && inner.is_none() {
                    x.collapsed = false;
                }
            } else {
                d.col_mut(i as u16).hidden = off;
            }
        }
        let mark = if rows && d.sum_below || !rows && d.sum_right { b + 1 } else { a.saturating_sub(1) };
        if rows {
            d.row_mut(mark).collapsed = hide;
        } else {
            d.col_mut(mark.min(MAX_COL as u32) as u16).collapsed = hide;
        }
    }
    /// 見出し番号ボタン: level 以下だけ表示する
    pub fn show_level(&mut self, si: usize, level: u8, rows: bool) {
        let d = self.sheet_mut(si);
        if rows {
            for x in Rc::make_mut(&mut d.rows).values_mut().filter(|x| x.level > 0) {
                x.hidden = x.level >= level;
            }
        } else {
            for x in Rc::make_mut(&mut d.colinfo).values_mut().filter(|x| x.level > 0) {
                x.hidden = x.level >= level;
            }
        }
    }
    /// 数式の参照の向きからアウトラインを作る
    pub fn auto_outline(&mut self, si: usize) -> Res {
        let s = self.sheets[si].clone();
        let mut rg = BTreeSet::new();
        let mut cg = BTreeSet::new();
        for (r, c, x) in s.iter(s.all()) {
            let Some(f) = &x.f else { continue };
            f.ast.walk(&mut |e| {
                if let Expr::Range(Sh::Own, a, b) = e {
                    if let (Some(a), Some(b)) = (a.at((r, c)), b.at((r, c))) {
                        if a.1 == c && b.1 == c && b.0 + 1 == r {
                            rg.insert((a.0, b.0));
                        }
                        if a.0 == r && b.0 == r && b.1 + 1 == c {
                            cg.insert((a.1, b.1));
                        }
                    }
                }
            });
        }
        if rg.is_empty() && cg.is_empty() {
            return Err(i18n::t("アウトラインを作成できません。明細のすぐ下か右に集計の数式が必要です。").into());
        }
        for (a, b) in rg {
            self.group(si, Range::new(s.id, a, 0, b, 0), true, true)?;
        }
        for (a, b) in cg {
            self.group(si, Range::new(s.id, 0, a, 0, b), false, true)?;
        }
        Ok(())
    }

    /// 統合。top/left は見出しで突き合わせるか
    pub fn consolidate(&mut self, si: usize, at: (u32, u16), srcs: &[Range], fun: usize, top: bool, left: bool) -> Res {
        let (mut rk, mut ck): (Vec<String>, Vec<String>) = (vec![], vec![]);
        let mut acc: HashMap<(usize, usize), Acc> = HashMap::new();
        let key = |v: &mut Vec<String>, k: String| {
            v.iter().position(|x| *x == k).unwrap_or_else(|| {
                v.push(k);
                v.len() - 1
            })
        };
        for g in srcs {
            let s = self.sheet(g.sheet).ok_or(i18n::t("参照範囲が正しくありません。"))?;
            for r in g.r1 + top as u32..=g.r2 {
                for c in g.c1 + left as u16..=g.c2 {
                    let v = s.val(r, c);
                    if v.is_empty() {
                        continue;
                    }
                    let i = key(&mut rk, if left { s.val(r, g.c1).show() } else { format!("{:08}", r - g.r1) });
                    let j = key(&mut ck, if top { s.val(g.r1, c).show() } else { format!("{:08}", c - g.c1) });
                    acc.entry((i, j)).or_default().add(&v);
                }
            }
        }
        let d = self.sheet_mut(si);
        let (r0, c0) = (at.0 + top as u32, at.1 + left as u16);
        if left {
            for (i, k) in rk.iter().enumerate() {
                d.cell_mut(r0 + i as u32, at.1).v = k.as_str().into();
            }
        }
        if top {
            for (j, k) in ck.iter().enumerate() {
                d.cell_mut(at.0, c0 + j as u16).v = k.as_str().into();
            }
        }
        for ((i, j), a) in acc {
            let (i, j) = (if left { i } else { rk[i].parse().unwrap_or(i) }, if top { j } else { ck[j].parse().unwrap_or(j) });
            let x = d.cell_mut(r0 + i as u32, c0 + j as u16);
            x.f = None;
            x.v = a.get(fun as u8);
        }
        Ok(())
    }

    // ───── 検索と置換 ─────
    pub fn find_all(&self, o: &FindOpt, within: Option<&[Range]>) -> Vec<Key> {
        let mut v = vec![];
        for (i, s) in self.sheets.iter().enumerate() {
            if (!o.all_sheets && i != self.active) || s.state != 0 {
                continue;
            }
            let mut l: Vec<(u32, u16)> = s
                .iter(s.all())
                .filter(|(r, c, x)| {
                    if within.is_some_and(|w| !w.iter().any(|g| g.has(*r, *c))) || (x.v.is_empty() && x.f.is_none()) {
                        return false;
                    }
                    let t = if o.values { self.shown(s, *r, *c) } else { self.input_text(s.id, *r, *c) };
                    hit(&t, o)
                })
                .map(|x| (x.0, x.1))
                .collect();
            if !o.by_col {
                l.sort();
            }
            v.extend(l.into_iter().map(|(r, c)| (s.id, r, c)));
        }
        v
    }
    pub fn replace_at(&mut self, k: Key, o: &FindOpt, to: &str) -> Res<bool> {
        let Some(si) = self.pos(k.0) else { return Ok(false) };
        if self.sheets[si].get(k.1, k.2).is_some_and(|x| x.spill) {
            return Ok(false);
        }
        let t = self.input_text(k.0, k.1, k.2);
        let Some(n) = replace_in(&t, o, to) else { return Ok(false) };
        self.check_locked(si, Range::cell(k.0, k.1, k.2))?;
        self.check_array(si, Range::cell(k.0, k.1, k.2))?;
        self.set_input(si, k.1, k.2, &n)?;
        Ok(true)
    }

    // ───── テーブル ─────
    pub fn make_table(&mut self, si: usize, g: Range, header: bool, style: &str) -> Res {
        let s = &self.sheets[si];
        if s.tables.iter().any(|t| t.range.intersect(&g).is_some()) {
            return Err(i18n::t("テーブルどうしを重ねることはできません。").into());
        }
        if s.merges.iter().any(|m| m.intersect(&g).is_some()) {
            return Err(i18n::t("結合したセルを含む範囲はテーブルにできません。").into());
        }
        let mut g = g;
        if !header {
            self.shift(si, Range { r1: g.r1, r2: g.r1, ..g }, true, true)?;
            g.r2 += 1;
            g.r1 = g.r1.min(g.r2);
        } else if g.rows() == 1 {
            g.r2 += 1;
        }
        let mut cols: Vec<TCol> = vec![];
        for c in g.c1..=g.c2 {
            let t = if header { self.shown(&self.sheets[si], g.r1, c) } else { String::new() };
            let base = if t.is_empty() { crate::tf!("列{0}", c - g.c1 + 1) } else { t };
            let mut n = base.clone();
            let mut k = 2;
            while cols.iter().any(|x| cmp_text(&x.name, &n).is_eq()) {
                n = format!("{base}{k}");
                k += 1;
            }
            let x = self.sheet_mut(si).cell_mut(g.r1, c);
            x.f = None;
            x.v = n.as_str().into();
            cols.push(TCol { name: n.into(), ..Default::default() });
        }
        let name = (1..).map(|i| crate::tf!("テーブル{0}", i)).find(|n| self.table(n).is_none() && self.find_name(n, 0).is_none()).unwrap();
        let id = self.next_table_id();
        let d = self.sheet_mut(si);
        if d.filter.as_ref().is_some_and(|f| f.range.intersect(&g).is_some()) {
            d.filter = None;
        }
        d.tables.push(Rc::new(Table {
            id,
            name: name.into(),
            range: g,
            header: true,
            totals: false,
            cols,
            style: style.into(),
            banded: true,
            first_col: false,
            last_col: false,
            filter: Some(AutoFilter { range: g, cols: BTreeMap::new() }),
        }));
        Ok(())
    }
    /// 範囲に変換。見た目はセルの書式として残す
    pub fn unmake_table(&mut self, si: usize, i: usize) -> Res {
        let t = self.sheets[si].tables[i].clone();
        self.clear_filter(si, Some(i));
        let base = t.color();
        let thin = Line { kind: 1, color: base };
        self.restyle(si, t.range, &mut |s, r, _| {
            if t.header && r == t.range.r1 {
                (s.pattern, s.fill, s.color, s.bold) = (1, base, 0xFFFFFF, true);
            } else if t.totals && r == t.range.r2 {
                s.bold = true;
                s.border[1] = Line { kind: 6, color: base };
            } else if s.pattern == 0 && t.banded && (r - t.data().r1).is_multiple_of(2) {
                (s.pattern, s.fill) = (1, tint(base, 0.8));
            }
            s.border[3] = thin;
        })?;
        // 構造化参照を普通の参照に直す
        let b = &*self;
        fn go(e: &Expr, b: &Book, t: &Table, k: Key) -> Expr {
            match e {
                Expr::Table { name, part, c1, c2 } if cmp_text(name, &t.name).is_eq() || (name.is_empty() && t.range.sheet == k.0 && t.range.has(k.1, k.2)) => {
                    match b.table_ref(k.0, k.1, k.2, name, *part, c1.as_deref(), c2.as_deref()) {
                        Ok(g) => {
                            let this = part & T_THIS != 0;
                            let (p, q) = (RefA::make(g.r1, g.c1, !this, true, (k.1, k.2)), RefA::make(g.r2, g.c2, !this, true, (k.1, k.2)));
                            let sh = if g.sheet == k.0 { Sh::Own } else { Sh::One(g.sheet) };
                            if g.is_cell() {
                                Expr::Cell(sh, p)
                            } else {
                                Expr::Range(sh, p, q)
                            }
                        }
                        Err(_) => Expr::Err(Er::Ref),
                    }
                }
                Expr::Name(_, n) if cmp_text(n, &t.name).is_eq() => {
                    let d = t.data();
                    Expr::Range(if d.sheet == k.0 { Sh::Own } else { Sh::One(d.sheet) }, RefA::make(d.r1, d.c1, true, true, (k.1, k.2)), RefA::make(d.r2, d.c2, true, true, (k.1, k.2)))
                }
                e => e.map(&mut |x| go(x, b, t, k)),
            }
        }
        let mut ch = vec![];
        for (i, s) in b.sheets.iter().enumerate() {
            for (r, c, x) in s.iter(s.all()) {
                if let Some(f) = &x.f {
                    let ast = go(&f.ast, b, &t, (s.id, r, c));
                    if ast != f.ast {
                        ch.push((i, r, c, Rc::new(Formula { ast, ..(**f).clone() })));
                    }
                }
            }
        }
        for (i, r, c, f) in ch {
            self.sheet_mut(i).cell_mut(r, c).f = Some(f);
        }
        self.sheet_mut(si).tables.remove(i);
        Ok(())
    }
    pub fn toggle_totals(&mut self, si: usize, i: usize) -> Res {
        let t = self.sheets[si].tables[i].clone();
        let id = t.range.sheet;
        if t.totals {
            let g = Range { r1: t.range.r2, ..t.range };
            self.clear(si, g, true, false, false, false)?;
            let t = Rc::make_mut(&mut self.sheet_mut(si).tables[i]);
            t.totals = false;
            t.range.r2 -= 1;
            return Ok(());
        }
        let at = t.range.r2 + 1;
        if self.sheets[si].iter(Range::new(id, at, t.range.c1, at, t.range.c2)).any(|x| x.2.has_content()) {
            self.shift(si, Range::new(id, at, t.range.c1, at, t.range.c2), true, true)?;
        }
        let d = self.sheet_mut(si);
        let numeric = matches!(d.val(t.range.r2, t.range.c2), Value::Num(_));
        let x = Rc::make_mut(&mut d.tables[i]);
        x.totals = true;
        x.range.r2 = at;
        if x.cols.iter().all(|c| c.total == 0 && c.label.is_empty()) {
            if let Some(c) = x.cols.last_mut() {
                c.total = if numeric { 7 } else { 2 };
            }
            if x.cols.len() > 1 {
                x.cols[0].label = i18n::t("集計").into();
            }
        }
        self.write_totals(si, i);
        Ok(())
    }
    pub fn write_totals(&mut self, si: usize, i: usize) {
        let t = self.sheets[si].tables[i].clone();
        if !t.totals {
            return;
        }
        const CODE: [f64; 9] = [0.0, 101.0, 103.0, 102.0, 104.0, 105.0, 107.0, 109.0, 110.0];
        for (k, c) in t.cols.iter().enumerate() {
            let cc = t.range.c1 + k as u16;
            let st = self.sheets[si].style_at(t.data().r1, cc);
            let x = self.sheet_mut(si).cell_mut(t.range.r2, cc);
            x.s = st;
            if c.total > 0 {
                x.f = Some(plain(func("SUBTOTAL", vec![num(CODE[c.total as usize]), Expr::Table { name: t.name.clone(), part: 0, c1: Some(c.name.clone()), c2: None }])));
            } else if !c.label.is_empty() {
                x.f = None;
                x.v = c.label.as_str().into();
            }
        }
    }
    /// 入力後の追従: 表の端に打ったら広げ、見出しを変えたら列名を変え、数式なら列全体に入れる
    pub fn after_input(&mut self, si: usize, r: u32, c: u16) {
        let s = self.sheets[si].clone();
        if s.val(r, c).is_empty() && s.get(r, c).is_none_or(|x| x.f.is_none()) {
            return;
        }
        for (i, t) in s.tables.iter().enumerate() {
            let g = t.range;
            if g.has(r, c) {
                if t.header && r == g.r1 {
                    let k = (c - g.c1) as usize;
                    let old = t.cols[k].name.clone();
                    let mut n = self.shown(&s, r, c);
                    while t.cols.iter().enumerate().any(|(j, x)| j != k && cmp_text(&x.name, &n).is_eq()) {
                        n.push('2');
                    }
                    self.sheet_mut(si).cell_mut(r, c).f = None;
                    self.sheet_mut(si).cell_mut(r, c).v = n.as_str().into();
                    self.rename_table_col(si, i, k, &old, &n);
                } else if let Some(f) = s.get(r, c).and_then(|x| x.f.clone()) {
                    // 集計列: 列の他のセルがすべて空なら同じ式を入れる
                    let d = t.data();
                    if d.has(r, c) && d.rows() > 1 && s.col_iter(c, d.r1, d.r2).all(|(q, x)| q == r || !x.has_content()) {
                        let st = s.style_at(r, c);
                        for q in d.r1..=d.r2 {
                            self.sheet_mut(si).put(q, c, Cell { f: Some(f.clone()), s: st, ..Default::default() });
                        }
                        Rc::make_mut(&mut self.sheet_mut(si).tables[i]).cols[(c - d.c1) as usize].calc = Some(f);
                    }
                }
                return;
            }
            let free = |g: Range| !s.tables.iter().enumerate().any(|(j, u)| j != i && u.range.intersect(&g).is_some()) && !s.merges.iter().any(|m| m.intersect(&g).is_some());
            if !t.totals && r == g.r2 + 1 && c >= g.c1 && c <= g.c2 {
                let row = Range { r1: r, r2: r, ..g };
                if free(row) && s.iter(row).all(|x| x.1 == c || !x.2.has_content()) {
                    for k in g.c1..=g.c2 {
                        let up = s.get(r - 1, k);
                        let x = self.sheet_mut(si).cell_mut(r, k);
                        if x.s == 0 {
                            x.s = up.map_or(0, |u| u.s);
                        }
                        if let (Some(f), true, false) = (
                            t.cols[(k - g.c1) as usize]
                                .calc
                                .clone()
                                .or(up.and_then(|u| u.f.clone()).filter(|f| s.get(r.wrapping_sub(2), k).and_then(|y| y.f.as_ref()).is_some_and(|y| y.ast == f.ast))),
                            k != c,
                            x.has_content(),
                        ) {
                            x.f = Some(f);
                        }
                    }
                    let t = Rc::make_mut(&mut self.sheet_mut(si).tables[i]);
                    t.range.r2 = r;
                    if let Some(f) = &mut t.filter {
                        f.range.r2 = r;
                    }
                }
                return;
            }
            if c == g.c2 + 1 && r >= g.r1 && r <= g.r2 {
                let col = Range { c1: c, c2: c, ..g };
                if free(col) && s.iter(col).all(|x| x.0 == r || !x.2.has_content()) {
                    let n = if r == g.r1 && t.header { self.shown(&s, r, c) } else { (t.cols.len() + 1..).map(|k| crate::tf!("列{0}", k)).find(|n| !t.cols.iter().any(|x| *x.name == **n)).unwrap() };
                    let d = self.sheet_mut(si);
                    let x = Rc::make_mut(&mut d.tables[i]);
                    x.range.c2 = c;
                    x.cols.push(TCol { name: n.as_str().into(), ..Default::default() });
                    if let Some(f) = &mut x.filter {
                        f.range.c2 = c;
                    }
                    if t.header {
                        d.cell_mut(g.r1, c).v = n.into();
                    }
                    if r != g.r1 {
                        self.after_input(si, r, c);
                    }
                }
                return;
            }
        }
    }
    pub fn rename_table_col(&mut self, si: usize, i: usize, k: usize, old: &str, new: &str) {
        let x = Rc::make_mut(&mut self.sheet_mut(si).tables[i]);
        x.cols[k].name = new.into();
        let (name, range) = (x.name.clone(), x.range);
        fn go(e: &Expr, t: &str, g: Range, key: Key, old: &str, new: &str) -> Expr {
            match e {
                Expr::Table { name, part, c1, c2 } if cmp_text(name, t).is_eq() || (name.is_empty() && g.sheet == key.0 && g.has(key.1, key.2)) => {
                    let f = |c: &Option<Rc<str>>| c.as_ref().map(|c| if cmp_text(c, old).is_eq() { Rc::from(new) } else { c.clone() });
                    Expr::Table { name: name.clone(), part: *part, c1: f(c1), c2: f(c2) }
                }
                e => e.map(&mut |x| go(x, t, g, key, old, new)),
            }
        }
        self.map_formulas(&|e, key| go(e, &name, range, key, old, new));
    }
    pub fn rename_table(&mut self, si: usize, i: usize, n: &str) -> Res {
        if !Book::valid_name(n) || self.table(n).is_some_and(|t| t.id != self.sheets[si].tables[i].id) || self.find_name(n, 0).is_some() {
            return Err(i18n::t("その名前は使えません。").into());
        }
        let old = self.sheets[si].tables[i].name.clone();
        Rc::make_mut(&mut self.sheet_mut(si).tables[i]).name = n.into();
        self.rename_in_formulas(&old, n);
        Ok(())
    }

    // ───── ピボットテーブル ─────
    pub fn pivot_fields(&self, g: Range) -> Vec<String> {
        self.sheet(g.sheet).map_or(vec![], |s| (g.c1..=g.c2).map(|c| self.shown(s, g.r1, c)).collect())
    }
    fn pivot_key(&self, s: &Sheet, p: &Pivot, r: u32, f: usize) -> Value {
        let c = p.src.c1 + f as u16;
        let v = s.val(r, c);
        match (p.group.get(&f), &v) {
            (Some(u), Value::Num(n)) => {
                let (y, m, _) = numfmt::ymd(*n);
                match u {
                    1 => crate::tf!("{0}年", y).into(),
                    2 => crate::tf!("{0}年 第{1}四半期", y, (m - 1) / 3 + 1).into(),
                    _ => crate::tf!("{0}年{1}月", y, format!("{:02}", m)).into(),
                }
            }
            (_, Value::Empty) => i18n::t("(空白)").into(),
            (_, Value::Num(_)) if numfmt::is_date(&self.styles.get(s.style_at(r, c)).fmt) => v,
            _ => v,
        }
    }
    /// フィールドの項目一覧
    pub fn pivot_items(&self, p: &Pivot, f: usize) -> Vec<String> {
        let Some(s) = self.sheet(p.src.sheet) else { return vec![] };
        let mut v: Vec<Value> = (p.src.r1 + 1..=p.src.r2).map(|r| self.pivot_key(s, p, r, f)).collect();
        v.sort_by(|a, b| a.cmp(b));
        v.dedup_by(|a, b| a.cmp(b).is_eq());
        v.iter().map(|x| x.show()).collect()
    }
    fn pivot_rows(&self, p: &Pivot) -> Vec<u32> {
        let Some(s) = self.sheet(p.src.sheet) else { return vec![] };
        let end = p.src.r2.min(s.used().map_or(0, |u| u.0));
        (p.src.r1 + 1..=end).filter(|r| p.filters.iter().all(|(f, l)| l.as_ref().is_none_or(|l| l.contains(&self.pivot_key(s, p, *r, *f).show())))).collect()
    }
    pub fn pivot_val_name(&self, p: &Pivot, i: usize) -> String {
        let f = self.pivot_fields(p.src);
        let k = p.vals[i].0;
        match k.checked_sub(f.len()).and_then(|j| p.calc.get(j)) {
            Some(c) => crate::tf!("合計 / {0}", c.0),
            None => format!("{} / {}", crate::i18n::t(AGG[p.vals[i].1 as usize]), f.get(k).map_or("", |s| s)),
        }
    }
    /// 集計フィールドの式の中のフィールド名を、合計の値に置き換えて計算する
    pub fn pivot_calc(&self, fields: &[String], f: &str, sum: &dyn Fn(usize) -> f64) -> Value {
        let mut order: Vec<usize> = (0..fields.len()).filter(|i| !fields[*i].is_empty()).collect();
        order.sort_by_key(|i| std::cmp::Reverse(fields[*i].chars().count()));
        let ident = |c: char| c.is_alphanumeric() || c == '_' || c == '.';
        let cs: Vec<char> = f.trim_start_matches('=').chars().collect();
        let mut o = String::new();
        let mut i = 0;
        let num = |v: f64| if v < 0.0 { format!("({v})") } else { format!("{v}") };
        'next: while i < cs.len() {
            let c = cs[i];
            if c == '"' {
                // 文字列はそのまま
                o.push(c);
                i += 1;
                while i < cs.len() {
                    o.push(cs[i]);
                    i += 1;
                    if cs[i - 1] == '"' {
                        break;
                    }
                }
                continue;
            }
            let rest: String = cs[i..].iter().collect();
            for k in &order {
                let n = &fields[*k];
                let q = format!("'{n}'");
                if rest.starts_with(&q) {
                    o += &num(sum(*k));
                    i += q.chars().count();
                    continue 'next;
                }
                let len = n.chars().count();
                if (i == 0 || !ident(cs[i - 1])) && rest.starts_with(n.as_str()) && cs.get(i + len).is_none_or(|c| !ident(*c) && *c != '(') {
                    o += &num(sum(*k));
                    i += len;
                    continue 'next;
                }
            }
            o.push(c);
            i += 1;
        }
        match crate::formula::parse(&o, (0, 0), &|_| None) {
            Ok(ast) => {
                let fm = crate::formula::Formula { ast, opaque: None, legacy: false, cse: None };
                match self.eval_at(&fm, self.sheets[0].id, 0, 0) {
                    Value::Err(e) => Value::Err(e),
                    v => v,
                }
            }
            Err(_) => Value::Err(Er::Name),
        }
    }
    pub fn refresh_pivot(&mut self, si: usize, i: usize) -> Res {
        let p = self.sheets[si].pivots[i].clone();
        let src = self.sheet(p.src.sheet).ok_or(i18n::t("ピボットテーブルの元データがありません。"))?;
        let fields = self.pivot_fields(p.src);
        if let Some(n) = p.rows.iter().chain(&p.cols).chain(p.filters.iter().map(|f| &f.0)).find(|f| **f >= fields.len()) {
            return Err(crate::tf!("元データに {0} 番目の列がありません。", n + 1));
        }
        if p.vals.iter().any(|v| v.0 >= fields.len() + p.calc.len()) {
            return Err(i18n::t("値のフィールドが見つかりません。").into());
        }
        // 集計フィールドがあれば、元の列ごとの合計も数える（値の後ろに並べる）
        let nf = fields.len();
        let extra = if p.vals.iter().any(|v| v.0 >= nf) { nf } else { 0 };
        // 項目に番号を振り、並び順を決める
        type Path = Vec<u32>;
        let used: Vec<usize> = p.rows.iter().chain(&p.cols).copied().collect();
        let mut items: Vec<Vec<Value>> = vec![];
        let recs = self.pivot_rows(&p);
        let mut codes: Vec<Vec<u32>> = vec![];
        for f in &used {
            let vals: Vec<Value> = recs.iter().map(|r| self.pivot_key(src, &p, *r, *f)).collect();
            let mut u = vals.clone();
            u.sort_by(|a, b| a.cmp(b));
            u.dedup_by(|a, b| a.cmp(b).is_eq());
            // 曜日や月名はリスト順
            if let Some(l) = LISTS.iter().find(|l| u.iter().all(|x| matches!(x, Value::Str(s) if l.contains(&&**s)))) {
                u.sort_by_key(|x| l.iter().position(|y| **y == *x.show()));
                codes.push(vals.iter().map(|v| u.iter().position(|x| x.cmp(v).is_eq()).unwrap_or(0) as u32).collect());
            } else {
                codes.push(vals.iter().map(|v| u.binary_search_by(|x| x.cmp(v)).unwrap_or(0) as u32).collect());
            }
            items.push(u);
        }
        let nr = p.rows.len();
        let nv = p.vals.len();
        let mut acc: HashMap<(Path, Path), Vec<Acc>> = HashMap::new();
        let (mut rp, mut cp): (BTreeSet<Path>, BTreeSet<Path>) = Default::default();
        for (k, r) in recs.iter().enumerate() {
            let row: Path = (0..nr).map(|f| codes[f][k]).collect();
            let col: Path = (nr..used.len()).map(|f| codes[f][k]).collect();
            for a in 0..=row.len() {
                for b in 0..=col.len() {
                    let e = acc.entry((row[..a].to_vec(), col[..b].to_vec())).or_insert_with(|| vec![Acc::default(); nv + extra]);
                    for (x, v) in e.iter_mut().zip(&p.vals) {
                        if v.0 < nf {
                            x.add(&src.val(*r, p.src.c1 + v.0 as u16));
                        }
                    }
                    for f in 0..extra {
                        e[nv + f].add(&src.val(*r, p.src.c1 + f as u16));
                    }
                }
                rp.insert(row[..a].to_vec());
            }
            (0..=col.len()).for_each(|b| {
                cp.insert(col[..b].to_vec());
            });
        }
        // 行: 親 → 子の順、最後に総計
        let mut rows: Vec<Path> = rp.into_iter().filter(|x| !x.is_empty()).collect();
        if nr == 0 || !rows.is_empty() {
            rows.push(vec![]);
        }
        // 列: 子 → 親（集計）の順、最後に総計
        let nc = p.cols.len();
        let mut cols: Vec<Path> = cp.into_iter().filter(|x| !x.is_empty()).collect();
        cols.sort_by(|a, b| {
            let n = a.len().min(b.len());
            a[..n].cmp(&b[..n]).then(b.len().cmp(&a.len()))
        });
        cols.push(vec![]);
        let id = self.sheets[si].id;
        let (r0, c0) = p.at;
        let mut out: Vec<(u32, u16, Value, Style)> = vec![];
        let fmts: Vec<Rc<str>> = p
            .vals
            .iter()
            .map(|v| {
                let f = self.styles.get(src.style_at(p.src.r1 + 1, p.src.c1 + v.0.min(nf.saturating_sub(1)) as u16)).fmt.clone();
                match (v.2, v.1) {
                    (1.., _) => "0.00%".into(),
                    _ if v.0 >= nf => "General".into(),
                    (_, 1 | 6) => "General".into(),
                    _ => f,
                }
            })
            .collect();
        let base = Style::default();
        let head = Style { bold: true, pattern: 1, fill: 0xDDEBF7, border: [Line::default(), Line::default(), Line::default(), Line { kind: 1, color: 0x9BC2E6 }], ..base.clone() };
        let mut r = r0;
        for (f, l) in &p.filters {
            out.push((r, c0, fields[*f].as_str().into(), base.clone()));
            let t = match l {
                None => i18n::t("(すべて)").to_string(),
                Some(l) if l.len() == 1 => l[0].clone(),
                Some(_) => i18n::t("(複数のアイテム)").into(),
            };
            out.push((r, c0 + 1, t.into(), base.clone()));
            r += 1;
        }
        if !p.filters.is_empty() {
            r += 1;
        }
        let vname = |i: usize| self.pivot_val_name(&p, i);
        let width = (cols.len() * nv.max(1)) as u16 + 1;
        let top = r;
        let label = if nr > 0 { i18n::t("行ラベル") } else { "" };
        if nc > 0 {
            for c in 0..width {
                for k in 0..=nc as u32 + (nv > 1) as u32 {
                    out.push((top + k, c0 + c, Value::Empty, head.clone()));
                }
            }
            if nv == 1 {
                out.push((r, c0, vname(0).into(), head.clone()));
            }
            out.push((r, c0 + 1, i18n::t("列ラベル").into(), head.clone()));
            r += 1;
            for lv in 0..nc {
                for (k, c) in cols.iter().enumerate() {
                    let at = c0 + 1 + (k * nv.max(1)) as u16;
                    let v = if c.is_empty() && lv == 0 {
                        i18n::t("総計").into()
                    } else if c.len() == lv + 1 && c.len() < nc {
                        crate::tf!("{0} 集計", self.item_text(src, &p, used[nr + lv], &items[nr + lv][c[lv] as usize])).into()
                    } else if c.len() == nc && (k == 0 || cols[k - 1].len() != nc || cols[k - 1][..=lv] != c[..=lv]) {
                        Value::from(self.item_text(src, &p, used[nr + lv], &items[nr + lv][c[lv] as usize]))
                    } else {
                        continue;
                    };
                    out.push((r, at, v, head.clone()));
                }
                r += 1;
            }
            if nv > 1 {
                for k in 0..cols.len() {
                    for v in 0..nv {
                        out.push((r, c0 + 1 + (k * nv + v) as u16, vname(v).into(), head.clone()));
                    }
                }
                r += 1;
            }
            out.push((r - 1, c0, label.into(), head.clone()));
        } else {
            out.push((r, c0, label.into(), head.clone()));
            for v in 0..nv {
                out.push((r, c0 + 1 + v as u16, vname(v).into(), head.clone()));
            }
            r += 1;
        }
        let total = |a: &[u32], b: &[u32], v: usize| {
            acc.get(&(a.to_vec(), b.to_vec())).map(|x| match p.vals[v].0.checked_sub(nf).and_then(|j| p.calc.get(j)) {
                // 集計フィールドは、各列の合計を式に入れて計算する
                Some(c) => self.pivot_calc(&fields, &c.1, &|f| match x[nv + f].get(0) {
                    Value::Num(n) => n,
                    _ => 0.0,
                }),
                None => x[v].get(p.vals[v].1),
            })
        };
        for (k, row) in rows.iter().enumerate() {
            let last = row.is_empty();
            let mut st = Style { bold: last || (nr > 1 && row.len() < nr), ..base.clone() };
            if last {
                (st.pattern, st.fill) = (1, 0xDDEBF7);
                st.border[1] = Line { kind: 1, color: 0x9BC2E6 };
            }
            let y = r + k as u32;
            let t = if last {
                if nr > 0 {
                    i18n::t("総計").to_string()
                } else {
                    i18n::t("合計").into()
                }
            } else {
                self.item_text(src, &p, used[row.len() - 1], &items[row.len() - 1][*row.last().unwrap() as usize])
            };
            out.push((y, c0, t.into(), Style { indent: row.len().saturating_sub(1) as u8, ha: HA::Left, ..st.clone() }));
            for (j, col) in cols.iter().enumerate() {
                for v in 0..nv {
                    let mut x = total(row, col, v).unwrap_or(Value::Empty);
                    if let (Value::Num(n), 1..) = (&x, p.vals[v].2) {
                        let d = match p.vals[v].2 {
                            1 => total(&[], &[], v),
                            2 => total(row, &[], v),
                            _ => total(&[], col, v),
                        };
                        x = match d {
                            Some(Value::Num(d)) if d != 0.0 => Value::Num(n / d),
                            _ => Value::Err(Er::Div0),
                        };
                    }
                    out.push((y, c0 + 1 + (j * nv + v) as u16, x, Style { fmt: fmts[v].clone(), ..st.clone() }));
                }
            }
        }
        let end = r + rows.len() as u32 - 1;
        if end > MAX_ROW || c0 as usize + width as usize > MAX_COL as usize {
            return Err(i18n::t("ピボットテーブルがシートに収まりません。").into());
        }
        let g = Range::new(id, r0, c0, end, c0 + width.max(if p.filters.is_empty() { 1 } else { 2 }) - 1);
        // 前回の出力を消してから書く。前回の外側に別のデータがあれば中止
        if self.sheets[si].iter(g).any(|x| x.2.has_content() && !p.out.is_some_and(|o| o.has(x.0, x.1))) {
            return Err(i18n::t("ピボットテーブルを広げる先に別のデータがあります。").into());
        }
        if let Some(o) = p.out {
            let v: Vec<(u32, u16)> = self.sheets[si].iter(o).map(|x| (x.0, x.1)).collect();
            let d = self.sheet_mut(si);
            v.into_iter().for_each(|(r, c)| {
                d.remove(r, c);
            });
        }
        for (r, c, v, st) in out {
            let s = self.styles.add(st);
            self.sheet_mut(si).put(r, c, Cell { v, s, ..Default::default() });
        }
        Rc::make_mut(&mut self.sheet_mut(si).pivots[i]).out = Some(g);
        Ok(())
    }
    fn item_text(&self, src: &Sheet, p: &Pivot, f: usize, v: &Value) -> String {
        match v {
            Value::Num(_) => numfmt::format(v, &self.styles.get(src.style_at(p.src.r1 + 1, p.src.c1 + f as u16)).fmt).text,
            v => v.show(),
        }
    }
    pub fn pivot_data(&self, g: Range, data: &str, pairs: &[(String, Value)]) -> Option<Value> {
        let s = self.sheet(g.sheet)?;
        let p = s.pivots.iter().find(|p| p.out.is_some_and(|o| o.has(g.r1, g.c1)))?;
        let fields = self.pivot_fields(p.src);
        let src = self.sheet(p.src.sheet)?;
        let v = p.vals.iter().enumerate().find(|(i, v)| cmp_text(&self.pivot_val_name(p, *i), data).is_eq() || cmp_text(&fields[v.0], data).is_eq())?.1;
        let want: Vec<(usize, &Value)> = pairs.iter().map(|(n, x)| fields.iter().position(|f| cmp_text(f, n).is_eq()).map(|i| (i, x))).collect::<Option<_>>()?;
        let mut a = Acc::default();
        let mut any = false;
        for r in self.pivot_rows(p) {
            if want.iter().all(|(f, x)| {
                let k = self.pivot_key(src, p, r, *f);
                k.cmp(x).is_eq() || cmp_text(&self.item_text(src, p, *f, &k), &x.show()).is_eq()
            }) {
                any = true;
                a.add(&src.val(r, p.src.c1 + v.0 as u16));
            }
        }
        any.then(|| a.get(v.1))
    }
    /// 値のセルに含まれる明細を新しいシートに出す
    pub fn pivot_detail(&mut self, si: usize, i: usize, r: u32, c: u16) -> Res {
        let p = self.sheets[si].pivots[i].clone();
        let o = p.out.ok_or(i18n::t("ピボットテーブルを更新してください。"))?;
        let src = Rc::new(self.sheet(p.src.sheet).ok_or(i18n::t("元データがありません。"))?.clone());
        if c == o.c1 || !o.has(r, c) {
            return Err(i18n::t("値のセルを選んでください。").into());
        }
        // 行見出しを上にたどって条件を作る
        let s = self.sheets[si].clone();
        let mut want: Vec<(usize, String)> = vec![];
        let ind = |q: u32| self.styles.get(s.style_at(q, o.c1)).indent as usize;
        let top = o.r1 + if p.filters.is_empty() { 0 } else { p.filters.len() as u32 + 1 } + if p.cols.is_empty() { 1 } else { 1 + p.cols.len() as u32 + (p.vals.len() > 1) as u32 };
        if r < top {
            return Err(i18n::t("値のセルを選んでください。").into());
        }
        if r != o.r2 && !p.rows.is_empty() {
            let mut lv = ind(r);
            want.push((p.rows[lv], self.shown(&s, r, o.c1)));
            let mut q = r;
            while lv > 0 && q > top {
                q -= 1;
                if ind(q) < lv {
                    lv = ind(q);
                    want.push((p.rows[lv], self.shown(&s, q, o.c1)));
                }
            }
        }
        if !p.cols.is_empty() {
            let h = top - p.cols.len() as u32 - (p.vals.len() > 1) as u32;
            for (k, f) in p.cols.iter().enumerate() {
                let mut q = c;
                while q > o.c1 + 1 && self.shown(&s, h + k as u32, q).is_empty() {
                    q -= 1;
                }
                let t = self.shown(&s, h + k as u32, q);
                let first = self.shown(&s, h, c - (c - o.c1 - 1) % p.vals.len() as u16);
                if first == i18n::t("総計") {
                    break;
                }
                if let Some(x) = t.strip_suffix(i18n::t(" 集計")) {
                    want.push((*f, x.into()));
                    break;
                }
                want.push((*f, t));
            }
        }
        let rows: Vec<u32> = self.pivot_rows(&p).into_iter().filter(|r| want.iter().all(|(f, t)| self.item_text(&src, &p, *f, &self.pivot_key(&src, &p, *r, *f)) == *t)).collect();
        self.insert_sheet(si)?;
        let d = self.sheet_mut(si);
        for (i, r) in std::iter::once(p.src.r1).chain(rows).enumerate() {
            for c in p.src.c1..=p.src.c2 {
                let mut x = src.get(r, c).cloned().unwrap_or_default();
                x.f = None;
                d.put(i as u32, c - p.src.c1, x);
            }
        }
        let (h, w) = (d.used().unwrap_or((0, 0)).0, p.src.c2 - p.src.c1);
        let g = Range::new(d.id, 0, 0, h, w);
        self.make_table(si, g, true, "TableStyleMedium2")
    }

    // ───── What-If 分析 ─────
    /// 変化させるセル x を動かして、y の値を goal に近づける
    pub fn goal_seek(&mut self, y: Key, goal: f64, x: Key) -> Res<(bool, f64)> {
        let cell = |b: &Book, k: Key| b.sheet(k.0).map_or(Value::Empty, |s| s.val(k.1, k.2));
        let has_f = |b: &Book, k: Key| b.sheet(k.0).and_then(|s| s.get(k.1, k.2)).is_some_and(|c| c.f.is_some());
        if !has_f(self, y) {
            return Err(i18n::t("数式入力セルには数式の入ったセルを指定してください。").into());
        }
        if has_f(self, x) {
            return Err(i18n::t("変化させるセルには数値のセルを指定してください。").into());
        }
        let start = match cell(self, x) {
            Value::Num(n) => n,
            Value::Empty => 0.0,
            _ => return Err(i18n::t("変化させるセルには数値のセルを指定してください。").into()),
        };
        let mut f = |v: f64| -> Option<f64> {
            self.poke(x, Value::Num(v));
            cell(self, y).num().ok().filter(|n| n.is_finite()).map(|n| n - goal)
        };
        let tol = 1e-9 * goal.abs().max(1.0);
        let mut best = (f64::INFINITY, start);
        let h = if start == 0.0 { 1.0 } else { start.abs() * 0.1 };
        let (mut a, mut b) = (start, start + h);
        let (mut fa, mut fb) = (f(a), f(b));
        let mut bracket: Option<(f64, f64, f64)> = None;
        for i in 0..200 {
            for (p, q) in [(fa, a), (fb, b)] {
                if let Some(p) = p {
                    if p.abs() < best.0 {
                        best = (p.abs(), q);
                    }
                }
            }
            if best.0 <= tol {
                break;
            }
            if let (Some(p), Some(q)) = (fa, fb) {
                if p.signum() != q.signum() {
                    bracket = Some((a, p, b));
                    break;
                }
            }
            // 割線法、だめなら幅を広げる
            let n = match (fa, fb) {
                (Some(p), Some(q)) if p != q => b - q * (b - a) / (q - p),
                _ => start + h * 1.6f64.powi(i) * if i % 2 == 0 { 1.0 } else { -1.0 },
            };
            let n = if n.is_finite() && n.abs() < 1e15 { n } else { start - h * 1.6f64.powi(i) };
            (a, fa) = (b, fb);
            b = n;
            fb = f(b);
        }
        if let Some((mut lo, mut fl, mut hi)) = bracket {
            for _ in 0..200 {
                let m = (lo + hi) / 2.0;
                let Some(v) = f(m) else { break };
                if v.abs() < best.0 {
                    best = (v.abs(), m);
                }
                if v == 0.0 || m == lo || m == hi {
                    break;
                }
                if v.signum() == fl.signum() {
                    (lo, fl) = (m, v);
                } else {
                    hi = m;
                }
            }
        }
        // きりのよい値で同じ精度が出るならそちらを採る
        let nice = format!("{:.10e}", best.1).parse::<f64>().unwrap_or(best.1);
        if f(nice).is_some_and(|v| v.abs() <= best.0.max(tol)) {
            best.1 = nice;
        }
        self.poke(x, Value::Num(best.1));
        Ok((best.0 <= 1e-3 * goal.abs().max(1.0), best.1))
    }
    /// データテーブル。g の左端と上端が入力値、左上（1変数では上端の行）が式
    pub fn data_table(&mut self, si: usize, g: Range, row_in: Option<Key>, col_in: Option<Key>) -> Res {
        let id = self.sheets[si].id;
        if [row_in, col_in].iter().flatten().any(|k| k.0 != id) {
            return Err(i18n::t("入力セルは、データ テーブルと同じシートのセルを指定してください。").into());
        }
        if row_in.is_none() && col_in.is_none() {
            return Err(i18n::t("代入するセルを指定してください。").into());
        }
        if g.rows() < 2 || g.cols() < 2 {
            return Err(i18n::t("式と入力値を含めて、2 行 2 列以上を選んでください。").into());
        }
        let t = DataTable { g, row_in: row_in.map(|k| (k.1, k.2)), col_in: col_in.map(|k| (k.1, k.2)) };
        self.fill_table(si, &t)?;
        // 重なる古いものは置き換える
        let v = Rc::make_mut(&mut self.sheet_mut(si).dtables);
        v.retain(|x| x.g.intersect(&g).is_none());
        v.push(t);
        Ok(())
    }
    /// すべてのデータ テーブルを計算し直す（入力が変わったあと）
    pub fn refresh_tables(&mut self) {
        for si in 0..self.sheets.len() {
            if self.sheets[si].dtables.is_empty() {
                continue;
            }
            let v = self.sheets[si].dtables.clone();
            for t in v.iter() {
                let _ = self.fill_table(si, t);
            }
        }
    }
    fn fill_table(&mut self, si: usize, t: &DataTable) -> Res {
        let (g, id) = (t.g, self.sheets[si].id);
        let row_in = t.row_in.map(|k| (id, k.0, k.1));
        let col_in = t.col_in.map(|k| (id, k.0, k.1));
        let s = self.sheets[si].clone();
        let at = |b: &Book, r: u32, c: u16| b.sheets[si].val(r, c);
        let old: Vec<(Key, Value)> = [row_in, col_in].into_iter().flatten().map(|k| (k, self.sheet(k.0).map_or(Value::Empty, |s| s.val(k.1, k.2)))).collect();
        let mut out = vec![];
        for r in g.r1 + 1..=g.r2 {
            for c in g.c1 + 1..=g.c2 {
                let v = match (row_in, col_in) {
                    (Some(a), Some(b)) => {
                        self.poke(a, s.val(g.r1, c));
                        self.poke(b, s.val(r, g.c1));
                        at(self, g.r1, g.c1)
                    }
                    (None, Some(b)) => {
                        self.poke(b, s.val(r, g.c1));
                        at(self, g.r1, c)
                    }
                    (Some(a), None) => {
                        self.poke(a, s.val(g.r1, c));
                        at(self, r, g.c1)
                    }
                    _ => return Err(i18n::t("代入するセルを指定してください。").into()),
                };
                out.push((r, c, v));
            }
        }
        for (k, v) in old {
            self.poke(k, v);
        }
        // 変わったセルだけ書き、変わったものを計算し直す
        let changed: Vec<Key> =
            out.iter().filter(|(r, c, v)| !self.sheets[si].val(*r, *c).same(v) || self.sheets[si].get(*r, *c).is_some_and(|x| x.f.is_some())).map(|(r, c, _)| (id, *r, *c)).collect();
        if changed.is_empty() {
            return Ok(());
        }
        let d = self.sheet_mut(si);
        for (r, c, v) in out {
            let x = d.cell_mut(r, c);
            x.f = None;
            x.v = v;
        }
        self.recalc_from(changed);
        Ok(())
    }
    pub fn scenario_show(&mut self, si: usize, i: usize) -> Res {
        let sc = self.sheets[si].scenarios[i].clone();
        for (r, c, t) in sc.cells {
            self.set_input(si, r, c, &t)?;
        }
        Ok(())
    }
    /// シナリオの情報（結果セルを並べたシートを作る）
    pub fn scenario_summary(&mut self, si: usize, results: &[(u32, u16)]) -> Res {
        let s = self.sheets[si].clone();
        let mut rows: Vec<Vec<Value>> = vec![vec![i18n::t("シナリオ情報レポート").into(), i18n::t("現在の値").into()]];
        let mut cells: Vec<(u32, u16)> = vec![];
        for x in s.scenarios.iter() {
            rows[0].push(x.name.as_str().into());
            for k in &x.cells {
                if !cells.contains(&(k.0, k.1)) {
                    cells.push((k.0, k.1));
                }
            }
        }
        rows.extend(cells.iter().chain(results).map(|k| vec![cell_name(k.0, k.1).into(), s.val(k.0, k.1)]));
        for x in s.scenarios.iter() {
            for (r, c, t) in &x.cells {
                let v = numfmt::parse_number(t).map_or(Value::from(t.as_str()), |n| Value::Num(n.0));
                self.poke((s.id, *r, *c), v);
            }
            for (i, k) in cells.iter().chain(results).enumerate() {
                rows[i + 1].push(self.sheets[si].val(k.0, k.1));
            }
            for (r, c) in &cells {
                self.poke((s.id, *r, *c), s.val(*r, *c));
            }
        }
        self.insert_sheet(si)?;
        for (i, row) in rows.into_iter().enumerate() {
            for (j, v) in row.into_iter().enumerate() {
                self.sheet_mut(si).cell_mut(i as u32, j as u16).v = v;
            }
        }
        let g = Range::new(self.sheets[si].id, 0, 0, 0, s.scenarios.len() as u16 + 1);
        self.restyle(si, g, &mut |s, _, _| (s.bold, s.pattern, s.fill) = (true, 1, 0xDDEBF7))
    }
    /// 予測シート: 元データの続きを FORECAST.LINEAR / ETS で計算した新しいシートとグラフを作る
    pub fn forecast_sheet(&mut self, si: usize, g: Range, n: u32) -> Res {
        if g.cols() != 2 || g.rows() < 4 {
            return Err(i18n::t("日付（または番号）と値の 2 列を、見出しを含めて選んでください。").into());
        }
        let s = self.sheets[si].clone();
        let head = !matches!(s.val(g.r1, g.c2), Value::Num(_));
        let a = g.r1 + head as u32;
        let (Value::Num(x1), Value::Num(x2)) = (s.val(g.r2 - 1, g.c1), s.val(g.r2, g.c1)) else { return Err(i18n::t("左の列は日付か数値にしてください。").into()) };
        self.insert_sheet(si)?;
        let id = self.sheets[si].id;
        for (j, t) in [self.shown(&s, g.r1, g.c1), self.shown(&s, g.r1, g.c2), i18n::t("予測").into(), i18n::t("下限 (95%)").into(), i18n::t("上限 (95%)").into()].iter().enumerate() {
            let t = if head || j > 1 { t.clone() } else { [i18n::t("時系列"), i18n::t("値")][j].into() };
            self.sheet_mut(si).cell_mut(0, j as u16).v = t.into();
        }
        let m = g.r2 - a + 1;
        for i in 0..m {
            for j in 0..2u16 {
                let mut x = s.get(a + i, g.c1 + j).cloned().unwrap_or_default();
                x.f = None;
                self.sheet_mut(si).put(i + 1, j, x);
            }
        }
        let monthly = add_months(x1, 1) == x2 && x2 - x1 > 27.0;
        let (st, sv) = (s.style_at(g.r2, g.c1), s.style_at(g.r2, g.c2));
        for k in 1..=n {
            let r = m + k;
            let x = if monthly { add_months(x2, k as i64) } else { x2 + (x2 - x1) * k as f64 };
            self.sheet_mut(si).put(r, 0, Cell { v: Value::Num(x), s: st, ..Default::default() });
            let hist = format!("$B$2:$B${0},$A$2:$A${0}", m + 1);
            let fc = format!("FORECAST.ETS(A{},{hist},1)", r + 1);
            let ci = format!("FORECAST.ETS.CONFINT(A{},{hist},0.95,1)", r + 1);
            for (c, f) in [(2, format!("={fc}")), (3, format!("=C{}-{ci}", r + 1)), (4, format!("=C{}+{ci}", r + 1))] {
                let f = self.parse(&f, r, c)?;
                self.sheet_mut(si).put(r, c, Cell { f: Some(f), s: sv, ..Default::default() });
            }
        }
        let last = m + n;
        let ser = |c: u16| Series { name: Src::Ref(Range::cell(id, 0, c)), cats: Src::Ref(Range::new(id, 1, 0, last, 0)), vals: Src::Ref(Range::new(id, 1, c, last, c)), ..Default::default() };
        let ch = Chart { kind: CK::Line, title: i18n::t("予測").into(), series: (1..5).map(ser).collect(), ..Default::default() };
        self.sheet_mut(si).objs.push(Rc::new(Obj { r: 1, c: 6, dx: 0.0, dy: 0.0, w: 560.0, h: 320.0, kind: ObjKind::Chart(ch), alt: String::new(), rot: 0.0 }));
        Ok(())
    }

    // ───── フラッシュフィル ─────
    /// 左右の列と入力済みの例から規則を見つけ、空いているセルに入れる。入れた数を返す
    pub fn flash_fill(&mut self, si: usize, r: u32, c: u16) -> Res<usize> {
        let s = self.sheets[si].clone();
        let g = s.region(r, c);
        let cols: Vec<u16> = (g.c1..=g.c2).filter(|k| *k != c).collect();
        if cols.is_empty() {
            return Err(i18n::t("隣の列にデータがありません。").into());
        }
        let row = |r: u32| -> Vec<String> { cols.iter().map(|k| self.shown(&s, r, *k)).collect() };
        let head = self.has_header(si, g) || (g.r1 < r && (g.c1..=g.c2).all(|k| matches!(s.val(g.r1, k), Value::Str(_))) && s.col_iter(c, g.r1, g.r2).filter(|x| x.1.has_content()).count() > 1);
        let first = g.r1 + head as u32;
        let (mut ex, mut todo) = (vec![], vec![]);
        for q in first..=g.r2 {
            let t = self.shown(&s, q, c);
            if !t.is_empty() {
                ex.push((row(q), t));
            } else if row(q).iter().any(|x| !x.is_empty()) {
                todo.push((q, row(q)));
            }
        }
        if ex.is_empty() {
            return Err(i18n::t("お手本になる値を、先頭の行に 1 つ以上入力してください。").into());
        }
        let p = synth(&ex).ok_or(i18n::t("入力例から規則を見つけられませんでした。例をもう 1 つ入力してみてください。"))?;
        let mut n = 0;
        for (q, x) in todo {
            let Some(t) = run_prog(&p, &x) else { continue };
            if !t.is_empty() {
                if self.set_input(si, q, c, &t).is_err() {
                    self.set_input(si, q, c, &format!("'{t}"))?;
                }
                n += 1;
            }
        }
        Ok(n)
    }
}
fn c_abs(s: &FilterStat) -> u16 {
    s.col
}
#[derive(Default)]
pub struct FilterStat {
    set: HashSet<String>,
    crit: Vec<Crit>,
    lo: f64,
    hi: f64,
    col: u16,
}
pub fn tint(c: Rgb, t: f64) -> Rgb {
    let f = |s: u32| {
        let x = (c >> s & 255) as f64;
        (if t >= 0.0 { x + (255.0 - x) * t } else { x * (1.0 + t) }).round() as u32
    };
    f(16) << 16 | f(8) << 8 | f(0)
}

#[derive(Clone, Default, Debug)]
pub struct Acc {
    n: f64,
    cnt: f64,
    sum: f64,
    sq: f64,
    mean: f64,
    min: Option<f64>,
    max: Option<f64>,
    prod: Option<f64>,
    err: Option<Er>,
}
impl Acc {
    pub fn add(&mut self, v: &Value) {
        match v {
            Value::Empty => return,
            Value::Num(x) => {
                self.n += 1.0;
                self.sum += x;
                let d = x - self.mean;
                self.mean += d / self.n;
                self.sq += d * (x - self.mean);
                self.min = Some(self.min.map_or(*x, |m| m.min(*x)));
                self.max = Some(self.max.map_or(*x, |m| m.max(*x)));
                self.prod = Some(self.prod.unwrap_or(1.0) * x);
            }
            Value::Err(e) => self.err = Some(*e),
            _ => {}
        }
        self.cnt += 1.0;
    }
    /// AGG の番号
    pub fn get(&self, k: u8) -> Value {
        if let (Some(e), false) = (self.err, matches!(k, 1 | 6)) {
            return e.into();
        }
        let div = |a: f64, b: f64| if b > 0.0 { Value::Num(a / b) } else { Er::Div0.into() };
        let root = |v: Value| if let Value::Num(n) = v { Value::Num(n.sqrt()) } else { v };
        match k {
            0 => self.sum.into(),
            1 => self.cnt.into(),
            2 => div(self.sum, self.n),
            3 => self.max.unwrap_or(0.0).into(),
            4 => self.min.unwrap_or(0.0).into(),
            5 => self.prod.unwrap_or(0.0).into(),
            6 => self.n.into(),
            7 => root(div(self.sq, self.n - 1.0)),
            8 => root(div(self.sq, self.n)),
            9 => div(self.sq, self.n - 1.0),
            _ => div(self.sq, self.n),
        }
    }
}

// ───────── フラッシュフィルの規則 ─────────
#[derive(Clone, Debug, PartialEq)]
enum Atom {
    Lit(String),
    /// 列, 取り出し方, 何番目（負は後ろから）, 先頭からの文字数（0は全部、負は末尾から）, 変換
    Get(usize, u8, i32, i32, u8),
}
/// 0列全体 1空白区切り 2記号区切り 3数字の並び 4英字の並び
fn pieces(s: &str, how: u8) -> Vec<&str> {
    match how {
        0 => vec![s],
        1 => s.split([' ', '\u{3000}']).filter(|x| !x.is_empty()).collect(),
        2 => s.split(|c: char| !c.is_alphanumeric() && !matches!(c, 'ー' | '々')).filter(|x| !x.is_empty()).collect(),
        3 => s.split(|c: char| !c.is_numeric()).filter(|x| !x.is_empty()).collect(),
        4 => s.split(|c: char| !c.is_ascii_alphabetic()).filter(|x| !x.is_empty()).collect(),
        _ => s.split(['@', '/', '-', '(', ')', '（', '）', ',', '、', ':', '_']).map(str::trim).filter(|x| !x.is_empty()).collect(),
    }
}
fn get_atom(a: &Atom, row: &[String]) -> Option<String> {
    match a {
        Atom::Lit(s) => Some(s.clone()),
        Atom::Get(c, how, i, n, conv) => {
            let v = pieces(row.get(*c)?, *how);
            let k = if *i < 0 { v.len().checked_sub(i.unsigned_abs() as usize)? } else { *i as usize };
            let t: Vec<char> = v.get(k)?.chars().collect();
            let t: String = match *n {
                0 => t.iter().collect(),
                n if n > 0 => t.iter().take(n as usize).collect(),
                n => t[t.len().saturating_sub(n.unsigned_abs() as usize)..].iter().collect(),
            };
            Some(match conv {
                1 => t.to_uppercase(),
                2 => t.to_lowercase(),
                3 => {
                    let mut c = t.chars();
                    c.next().map_or(String::new(), |f| f.to_uppercase().chain(c.flat_map(char::to_lowercase)).collect())
                }
                _ => t,
            })
        }
    }
}
fn run_prog(p: &[Atom], row: &[String]) -> Option<String> {
    p.iter().map(|a| get_atom(a, row)).collect()
}
fn synth(ex: &[(Vec<String>, String)]) -> Option<Vec<Atom>> {
    // 1つ目の例で使える部品を並べ、つなぎ方を探して残りの例で確かめる
    let (row, out) = &ex[0];
    let mut atoms: Vec<(Atom, String)> = vec![];
    for (c, t) in row.iter().enumerate() {
        for how in [0u8, 1, 5, 2, 3, 4] {
            let v = pieces(t, how);
            if how > 0 && v.len() < 2 && v.first() == Some(&t.as_str()) {
                continue;
            }
            for k in 0..v.len().min(8) as i32 {
                for i in [k, k - v.len() as i32] {
                    for conv in 0..4 {
                        for n in [0, 1, -4, 2, 3, 4, 5, 6, -1, -2, -3] {
                            let a = Atom::Get(c, how, i, n, conv);
                            if let Some(s) = get_atom(&a, row).filter(|s| !s.is_empty() && out.contains(s.as_str())) {
                                if n != 0 && v[k as usize].chars().count() as i32 <= n.abs() {
                                    continue;
                                }
                                atoms.push((a, s));
                            }
                        }
                    }
                }
            }
        }
    }
    // 長く取れるもの、変換の少ないものを優先
    atoms.sort_by_key(|(a, s)| {
        let cost = if let Atom::Get(_, h, i, n, v) = a { *h as i32 + (*i < 0) as i32 + (*n != 0) as i32 * 4 + (*v != 0) as i32 * 2 } else { 0 };
        (-(s.chars().count() as i32), cost)
    });
    struct S<'a> {
        atoms: &'a [(Atom, String)],
        ex: &'a [(Vec<String>, String)],
        steps: usize,
    }
    impl S<'_> {
        fn go(&mut self, rest: &str, p: &mut Vec<Atom>) -> Option<Vec<Atom>> {
            self.steps += 1;
            if self.steps > 200_000 {
                return None;
            }
            if rest.is_empty() {
                return (p.iter().any(|a| matches!(a, Atom::Get(..))) && self.ex[1..].iter().all(|(r, o)| run_prog(p, r).as_deref() == Some(o))).then(|| p.clone());
            }
            // ここまでが他の例とも食い違っていないか
            if self.ex[1..].iter().any(|(r, o)| !run_prog(p, r).is_some_and(|x| o.starts_with(&x))) {
                return None;
            }
            for i in 0..self.atoms.len() {
                let (a, s) = &self.atoms[i];
                if rest.starts_with(s.as_str()) && !s.is_empty() {
                    p.push(a.clone());
                    let n = s.len();
                    let r = self.go(&rest[n..], p);
                    p.pop();
                    if r.is_some() {
                        return r;
                    }
                }
            }
            // 1文字ずつ定数として読む
            let ch = rest.chars().next()?;
            let joined = matches!(p.last(), Some(Atom::Lit(_)));
            if joined {
                if let Some(Atom::Lit(l)) = p.last_mut() {
                    l.push(ch);
                }
            } else {
                p.push(Atom::Lit(ch.into()));
            }
            let r = self.go(&rest[ch.len_utf8()..], p);
            if joined {
                if let Some(Atom::Lit(l)) = p.last_mut() {
                    l.pop();
                }
            } else {
                p.pop();
            }
            r
        }
    }
    S { atoms: &atoms, ex, steps: 0 }.go(out, &mut vec![])
}
