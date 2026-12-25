//! セルの描画。画面と印刷で同じものを使う。
use super::gfx::*;
use karusheet::book::Book;
use karusheet::cond::{CfOut, Stat};
use karusheet::data::tint;
use karusheet::io::chart::points;
use karusheet::numfmt;
use karusheet::sheet::*;
use karusheet::style::*;
use karusheet::value::*;
use std::rc::Rc;

/// 行または列の位置。標準と違う大きさのところだけ持つ
pub struct Axis {
    def: i32,
    /// (番号, 大きさ, ここまでの標準との差の合計)
    sp: Vec<(u32, i32, i64)>,
    pub max: u32,
}
impl Axis {
    fn new(def: i32, max: u32, it: impl Iterator<Item = (u32, i32)>) -> Axis {
        let mut cum = 0;
        let sp = it
            .filter(|x| x.1 != def)
            .map(|(i, s)| {
                cum += (s - def) as i64;
                (i, s, cum)
            })
            .collect();
        Axis { def, sp, max }
    }
    pub fn size(&self, i: u32) -> i32 {
        self.sp.binary_search_by_key(&i, |x| x.0).map_or(self.def, |k| self.sp[k].1)
    }
    /// i の始まりの位置
    pub fn pos(&self, i: u32) -> i64 {
        let k = self.sp.partition_point(|x| x.0 < i);
        i as i64 * self.def as i64 + if k > 0 { self.sp[k - 1].2 } else { 0 }
    }
    /// 位置 p を含む番号
    pub fn at(&self, p: i64) -> u32 {
        let (mut lo, mut hi) = (0, self.max);
        while lo < hi {
            let m = (lo + hi).div_ceil(2);
            if self.pos(m) <= p {
                lo = m
            } else {
                hi = m - 1
            }
        }
        lo
    }
    /// 次（前）に見えるもの
    pub fn step(&self, i: u32, fwd: bool) -> u32 {
        let mut k = i;
        loop {
            if if fwd { k >= self.max } else { k == 0 } {
                return i;
            }
            k = if fwd { k + 1 } else { k - 1 };
            if self.size(k) > 0 {
                return k;
            }
        }
    }
    /// 隠れているなら次（なければ前）に見えるもの
    pub fn shown(&self, i: u32) -> u32 {
        if self.size(i) > 0 {
            return i;
        }
        let n = self.step(i, true);
        if n != i {
            n
        } else {
            self.step(i, false)
        }
    }
}
pub struct Geo {
    pub rows: Axis,
    pub cols: Axis,
    pub z: f32,
}
impl Geo {
    pub fn new(s: &Sheet, z: f32) -> Geo {
        let px = |v: f32| if v <= 0.0 { 0 } else { ((v * z).round() as i32).max(1) };
        let wide = if s.formulas { 2.0 } else { 1.0 };
        Geo {
            rows: Axis::new(px((s.def_h * 4.0 / 3.0).round()), MAX_ROW, s.rows.keys().map(|r| (*r, px(s.row_px(*r))))),
            cols: Axis::new(px(width_px(s.def_w) * wide), MAX_COL as u32, s.colinfo.keys().map(|c| (*c as u32, px(s.col_px(*c) * wide)))),
            z,
        }
    }
    /// シート全体の中での位置
    pub fn rect(&self, g: &Range) -> (i64, i64, i64, i64) {
        let (x, y) = (self.cols.pos(g.c1 as u32), self.rows.pos(g.r1));
        (x, y, self.cols.pos(g.c2 as u32 + 1) - x, self.rows.pos(g.r2 + 1) - y)
    }
}

pub struct Look {
    pub st: Rc<Style>,
    pub fill: Option<Rgb>,
    pub color: Rgb,
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    pub under: bool,
    pub cf: Option<CfOut>,
}

pub struct Painter<'a> {
    pub b: &'a Book,
    pub s: &'a Sheet,
    pub geo: &'a Geo,
    pub g: G,
    pub stats: &'a [Stat],
    /// 線の太さの基準（画面の拡大率）
    pub lw: f32,
    pub grid: bool,
}
pub const GRIDC: Rgb = 0xEDEEF1;
/// 印刷する枠線は少し濃く
pub const PRINT_GRID: Rgb = 0xD0D0D0;

pub fn cell_font(st: &Style, z: f32) -> Font {
    Font { name: st.font.clone(), px: (st.size as f32 / 100.0 * 4.0 / 3.0 * z).round() as i32, bold: st.bold, italic: st.italic, under: st.under > 0, strike: st.strike, esc: 0 }
}

impl Painter<'_> {
    pub fn look(&self, r: u32, c: u16) -> Look {
        let st = self.b.styles.get(self.s.style_at(r, c)).clone();
        let mut l = Look {
            fill: (st.pattern > 0).then_some(if st.fill == AUTO { 0xFFFFFF } else { st.fill }),
            color: st.color,
            bold: st.bold,
            italic: st.italic,
            strike: st.strike,
            under: st.under > 0,
            cf: None,
            st,
        };
        if let Some(t) = self.s.table_at(r, c).filter(|t| !t.style.is_empty()) {
            let (col, light) = (t.color(), t.style.contains("Light"));
            let head = t.header && r == t.range.r1;
            let foot = t.totals && r == t.range.r2;
            let edge = (t.first_col && c == t.range.c1) || (t.last_col && c == t.range.c2);
            if head {
                l.fill = l.fill.or(Some(if light { 0xFFFFFF } else { col }));
                if l.color == AUTO && !light {
                    l.color = 0xFFFFFF;
                }
            } else if t.banded && !foot && (r - t.data().r1).is_multiple_of(2) {
                l.fill = l.fill.or(Some(tint(col, 0.8)));
            }
            l.bold |= head || foot || edge;
        }
        if !self.s.cf.is_empty() {
            if let Some(o) = self.b.cf_at(self.s, self.stats, r, c) {
                let d = &o.dxf;
                l.fill = d.fill.or(l.fill);
                l.color = d.color.unwrap_or(l.color);
                l.bold = d.bold.unwrap_or(l.bold);
                l.italic = d.italic.unwrap_or(l.italic);
                l.strike = d.strike.unwrap_or(l.strike);
                l.under = d.under.unwrap_or(l.under);
                l.cf = Some(o);
            }
        }
        l
    }
    fn font(&self, l: &Look) -> Font {
        Font { bold: l.bold, italic: l.italic, strike: l.strike, under: l.under, ..cell_font(&l.st, self.geo.z) }
    }
    /// rg を、シートの原点が (ox, oy) に来るように描く
    pub fn area(&self, rg: Range, ox: i64, oy: i64, clip: R) {
        self.g.clip(clip, || self.area_in(rg, ox, oy, clip));
    }
    fn area_in(&self, rg: Range, ox: i64, oy: i64, clip: R) {
        let g = &self.g;
        let rows: Vec<(u32, i32, i32)> = (rg.r1..=rg.r2).map(|r| (r, self.geo.rows.size(r))).filter(|x| x.1 > 0).map(|(r, h)| (r, (oy + self.geo.rows.pos(r)) as i32, h)).collect();
        let cols: Vec<(u16, i32, i32)> = (rg.c1..=rg.c2).map(|c| (c, self.geo.cols.size(c as u32))).filter(|x| x.1 > 0).map(|(c, w)| (c, (ox + self.geo.cols.pos(c as u32)) as i32, w)).collect();
        let at = |m: &Range| {
            let (x, y, w, h) = self.geo.rect(m);
            r((ox + x) as i32, (oy + y) as i32, w as i32, h as i32)
        };
        let lw = (self.lw.round() as i32).max(1);
        if self.grid {
            let (x2, y2) = (cols.last().map_or(clip.x, |c| c.1 + c.2), rows.last().map_or(clip.y, |r| r.1 + r.2));
            for (_, y, h) in &rows {
                g.fill(r(clip.x, y + h - lw, x2 - clip.x, lw), GRIDC);
            }
            for (_, x, w) in &cols {
                g.fill(r(x + w - lw, clip.y, lw, y2 - clip.y), GRIDC);
            }
        }
        let merges: Vec<Range> = self.s.merges.iter().filter(|m| m.intersect(&rg).is_some()).copied().collect();
        // 塗りつぶし
        let mut looks: Vec<Vec<Look>> = Vec::with_capacity(rows.len());
        for (rw, y, h) in &rows {
            let mut v = Vec::with_capacity(cols.len());
            for (c, x, w) in &cols {
                let l = self.look(*rw, *c);
                if let Some(f) = l.fill {
                    if !merges.iter().any(|m| m.has(*rw, *c)) {
                        self.fill(r(x - lw, y - lw, w + lw, h + lw), &l, f, lw);
                    }
                }
                v.push(l);
            }
            looks.push(v);
        }
        for m in &merges {
            let q = at(m);
            let l = self.look(m.r1, m.c1);
            match l.fill {
                Some(f) => self.fill(r(q.x - lw, q.y - lw, q.w + lw, q.h + lw), &l, f, lw),
                None => g.fill(r(q.x, q.y, q.w - lw, q.h - lw), 0xFFFFFF),
            }
        }
        // 中身
        for (i, (rw, y, h)) in rows.iter().enumerate() {
            for (j, (c, x, w)) in cols.iter().enumerate() {
                if merges.iter().any(|m| m.has(*rw, *c)) {
                    continue;
                }
                if let Some(cell) = self.s.get(*rw, *c) {
                    self.cell(*rw, *c, cell, &looks[i][j], r(*x, *y, *w, *h), false);
                }
            }
            self.from_outside(*rw, &rg, *y, *h, ox);
        }
        for m in &merges {
            if let Some(cell) = self.s.get(m.r1, m.c1) {
                self.cell(m.r1, m.c1, cell, &self.look(m.r1, m.c1), at(m), true);
            }
        }
        for k in self.s.sparks.iter().filter(|k| rg.has(k.r, k.c)) {
            self.spark(k, at(&self.s.merge_at(k.r, k.c).unwrap_or(Range::cell(self.s.id, k.r, k.c))));
        }
        // 罫線
        for (i, (rw, y, h)) in rows.iter().enumerate() {
            for (j, (c, x, w)) in cols.iter().enumerate() {
                let l = &looks[i][j];
                let m = merges.iter().find(|m| m.has(*rw, *c));
                let cfb = l.cf.as_ref().and_then(|c| c.dxf.border).map(|c| Line { kind: 1, color: c });
                let pick = |k: usize| cfb.unwrap_or(l.st.border[k]);
                if m.is_none_or(|m| m.c1 == *c) {
                    self.edge(pick(0), *x, y - lw, h + lw, false, lw);
                }
                if m.is_none_or(|m| m.r1 == *rw) {
                    self.edge(pick(1), x - lw, *y, w + lw, true, lw);
                }
                if m.is_none_or(|m| m.c2 == *c) {
                    self.edge(pick(2), x + w, y - lw, h + lw, false, lw);
                }
                if m.is_none_or(|m| m.r2 == *rw) {
                    self.edge(pick(3), x - lw, y + h, w + lw, true, lw);
                }
                if l.st.diag.kind > 0 && m.is_none_or(|m| (m.r1, m.c1) == (*rw, *c)) {
                    let q = m.map_or(r(*x, *y, *w, *h), at);
                    let t = [1, 1, 2, 1, 1, 3][(l.st.diag.kind as usize).min(5)] * lw;
                    if l.st.diag_dir & 1 != 0 {
                        g.line((q.x, q.bottom() - 1), (q.right() - 1, q.y), l.st.diag.color, t);
                    }
                    if l.st.diag_dir & 2 != 0 {
                        g.line((q.x, q.y), (q.right() - 1, q.bottom() - 1), l.st.diag.color, t);
                    }
                }
            }
        }
        // テーブルの外枠
        for t in self.s.tables.iter().filter(|t| !t.style.is_empty() && t.range.intersect(&rg).is_some()) {
            let q = at(&t.range);
            let l = Line { kind: 1, color: tint(t.color(), 0.4) };
            self.edge(l, q.x, q.y, q.h, false, lw);
            self.edge(l, q.right(), q.y, q.h, false, lw);
            self.edge(l, q.x, q.y, q.w, true, lw);
            self.edge(l, q.x, q.bottom(), q.w, true, lw);
        }
    }
    fn fill(&self, q: R, l: &Look, f: Rgb, lw: i32) {
        let p = l.st.pattern;
        self.g.fill(q, f);
        if p < 2 || l.cf.as_ref().is_some_and(|c| c.dxf.fill.is_some()) {
            return;
        }
        // 網かけは、点の濃さか向きのある線で表す
        let c = if l.st.pat_color == AUTO { 0 } else { l.st.pat_color };
        let d = 4 * lw;
        self.g.clip(q, || match p {
            2..=6 => {
                let t = [0.75, 0.5, 0.25, 0.125, 0.0625][p as usize - 2];
                let mix = |s: u32| ((c >> s & 255) as f64 * t + (f >> s & 255) as f64 * (1.0 - t)).round() as u32;
                self.g.fill(q, mix(16) << 16 | mix(8) << 8 | mix(0));
            }
            _ => {
                let t = if p < 13 { 2 * lw } else { lw };
                let k = (p - 7) % 6;
                if k == 0 || k == 4 {
                    (q.y..q.bottom()).step_by(d as usize).for_each(|y| self.g.fill(r(q.x, y, q.w, t), c));
                }
                if k == 1 || k == 4 {
                    (q.x..q.right()).step_by(d as usize).for_each(|x| self.g.fill(r(x, q.y, t, q.h), c));
                }
                if matches!(k, 2 | 3 | 5) {
                    for x in (q.x - q.h..q.right()).step_by(d as usize * 2) {
                        if k != 3 {
                            self.g.line((x, q.y), (x + q.h, q.bottom()), c, t);
                        }
                        if k != 2 {
                            self.g.line((x, q.bottom()), (x + q.h, q.y), c, t);
                        }
                    }
                }
            }
        });
    }
    /// 罫線1本。(x, y) はセルの境目（その手前の px が目盛線）
    fn edge(&self, l: Line, x: i32, y: i32, len: i32, horz: bool, lw: i32) {
        if l.kind == 0 {
            return;
        }
        let bar = |o: i32, a: i32, n: i32, t: i32| self.g.fill(if horz { r(x + a, y - lw + o, n, t) } else { r(x - lw + o, y + a, t, n) }, l.color);
        let dash = |t: i32, pat: &[i32]| {
            let (mut a, mut i) = (0, 0);
            while a < len {
                let n = (pat[i % pat.len()] * lw).min(len - a);
                if i % 2 == 0 {
                    bar(if t > lw { -lw } else { 0 }, a, n, t);
                }
                a += n;
                i += 1;
            }
        };
        match l.kind {
            1 => bar(0, 0, len, lw),
            2 => bar(-lw, 0, len, 2 * lw),
            3 => dash(lw, &[3, 1]),
            4 => dash(lw, &[2, 2]),
            5 => bar(-lw, 0, len, 3 * lw),
            6 => {
                bar(-lw, 0, len, lw);
                bar(lw, 0, len, lw);
            }
            7 => dash(lw, &[1, 1]),
            8 => dash(2 * lw, &[9, 3]),
            9 => dash(lw, &[9, 3, 3, 3]),
            10 | 13 => dash(2 * lw, &[9, 3, 3, 3]),
            11 => dash(lw, &[9, 3, 3, 3, 3, 3]),
            _ => dash(2 * lw, &[9, 3, 3, 3, 3, 3]),
        }
    }
    /// 表示する文字列と、標準の寄せ方
    pub fn display(&self, rw: u32, c: u16, x: &Cell, l: &Look) -> (numfmt::Out, HA) {
        let auto = match &x.v {
            Value::Num(_) => HA::Right,
            Value::Bool(_) | Value::Err(_) => HA::Center,
            _ => HA::Left,
        };
        if self.s.formulas {
            if let Some(t) = self.b.formula_text(self.s.id, rw, c) {
                return (numfmt::Out { text: t, ..Default::default() }, HA::Left);
            }
        }
        if !self.s.zeros && matches!(x.v, Value::Num(n) if n == 0.0) {
            return Default::default();
        }
        let f = l.cf.as_ref().and_then(|c| c.dxf.fmt.clone()).unwrap_or(l.st.fmt.clone());
        (numfmt::format(&x.v, &f), auto)
    }
    fn empty(&self, rw: u32, c: u16) -> bool {
        self.s.get(rw, c).is_none_or(|x| x.f.is_none() && x.v.is_empty()) && !self.s.merges.iter().any(|m| m.has(rw, c))
    }
    /// 画面の左右の外にある文字列が、はみ出して見えている場合
    fn from_outside(&self, rw: u32, rg: &Range, y: i32, h: i32, ox: i64) {
        let draw = |c: u16| {
            if let Some(x) = self.s.get(rw, c).filter(|x| matches!(x.v, Value::Str(_)) || self.s.formulas) {
                if !self.s.merges.iter().any(|m| m.has(rw, c)) {
                    let q = r((ox + self.geo.cols.pos(c as u32)) as i32, y, self.geo.cols.size(c as u32), h);
                    if q.w > 0 {
                        self.cell(rw, c, x, &self.look(rw, c), q, false);
                    }
                }
            }
        };
        if rg.c1 > 0 && self.empty(rw, rg.c1) {
            if let Some(c) = (rg.c1.saturating_sub(40)..rg.c1).rev().find(|c| !self.empty(rw, *c)) {
                draw(c);
            }
        }
        if rg.c2 < MAX_COL && self.empty(rw, rg.c2) {
            if let Some(c) = (rg.c2 + 1..=rg.c2.saturating_add(20).min(MAX_COL)).find(|c| !self.empty(rw, *c)) {
                draw(c);
            }
        }
    }
    fn cell(&self, rw: u32, c: u16, x: &Cell, l: &Look, q: R, merged: bool) {
        let (g, z) = (&self.g, self.geo.z);
        let px = |v: f32| (v * z).round() as i32;
        let lw = (self.lw.round() as i32).max(1);
        let mut left = 0;
        if let Some(cf) = &l.cf {
            if let Some((a, b, col, solid, only, axis)) = cf.bar {
                let i = r(q.x + lw, q.y + lw, q.w - 3 * lw, q.h - 3 * lw);
                let (xa, xb) = (i.x + (i.w as f64 * a.min(b)) as i32, i.x + (i.w as f64 * a.max(b)) as i32);
                let bar = r(xa, i.y, xb - xa, i.h);
                if solid {
                    g.fill(bar, col);
                } else if bar.w > 0 {
                    let n = bar.w.min(24);
                    for k in 0..n {
                        let (p, e) = (bar.w * k / n, bar.w * (k + 1) / n);
                        let t = k as f64 / n as f64 * 0.8;
                        // 軸から離れるほど薄く
                        g.fill(if b >= a { r(bar.x + p, bar.y, e - p, bar.h) } else { r(bar.right() - e, bar.y, e - p, bar.h) }, tint(col, t));
                    }
                    g.frame(bar, col);
                }
                if axis > 0.0 && axis < 1.0 {
                    let ax = i.x + (i.w as f64 * axis) as i32;
                    (i.y..i.bottom()).step_by(4).for_each(|y| g.fill(r(ax, y, lw, 2), 0x808080));
                }
                if only {
                    return;
                }
            }
            if let Some((set, pos, only)) = cf.icon {
                let d = px(14.0).min(q.h - 2);
                let cx = if only { q.x + (q.w - d) / 2 } else { q.x + px(2.0) };
                icon(&Gp::new(g), set, pos, cx as f32, (q.y + (q.h - d) / 2) as f32, d as f32);
                if only {
                    return;
                }
                left = d + px(2.0);
            }
        }
        if x.v.is_empty() && x.f.is_none() {
            return;
        }
        let (out, auto) = self.display(rw, c, x, l);
        if out.text.is_empty() {
            return;
        }
        let st = &l.st;
        let ha = if st.ha == HA::General { auto } else { st.ha };
        let num = matches!(x.v, Value::Num(_)) && !self.s.formulas;
        let color = match out.color {
            Some(c) if l.cf.as_ref().is_none_or(|c| c.dxf.color.is_none()) => c,
            _ => l.color,
        };
        let mut f = self.font(l);
        if st.script > 0 {
            f.px = f.px * 2 / 3;
        }
        let pad = px(3.0).max(2);
        let ind = px(9.0) * st.indent as i32;
        let (il, ir) = match ha {
            HA::Right => (0, ind),
            HA::Distributed => (ind, ind),
            _ => (ind, 0),
        };
        let mut inner = r(q.x + pad + il + left, q.y, q.w - 2 * pad - il - ir - left, q.h - lw);
        if st.rot > 0 && st.rot != 255 {
            return self.rotated(&out.text, st, f, color, q, ha, pad);
        }
        if st.rot == 255 {
            return self.vertical(&out.text, st, f, color, q, ha);
        }
        // 複数行
        let wrap = (st.wrap || matches!(ha, HA::Justify | HA::Distributed) || matches!(st.va, VA::Justify | VA::Distributed)) && !num;
        if wrap {
            let lines = g.wrap(&out.text, &f, inner.w.max(1));
            let n = lines.len() as i32;
            let lh = g.size("あ", &f).1;
            let total = lh * n;
            let spread = n > 1 && matches!(st.va, VA::Justify | VA::Distributed) && total < q.h;
            let gap = if spread { (q.h - total) / (n - 1) } else { 0 };
            let mut y = match st.va {
                _ if total > q.h || spread => q.y,
                VA::Top | VA::Justify => q.y,
                VA::Bottom => q.bottom() - total - lw,
                _ => q.y + (q.h - lw - total) / 2,
            };
            g.clip(r(q.x, q.y, q.w - lw, q.h - lw), || {
                for (i, t) in lines.iter().enumerate() {
                    let w = g.size(t, &f).0;
                    if ha == HA::Distributed || (ha == HA::Justify && (i as i32) + 1 < n) {
                        self.spread(t, &f, color, inner.x, y, inner.w);
                    } else {
                        let tx = match ha {
                            HA::Right => inner.right() - w,
                            HA::Center | HA::CenterAcross => inner.x + (inner.w - w) / 2,
                            _ => inner.x,
                        };
                        g.out(tx, y, t, &f, color);
                    }
                    y += lh + gap;
                }
            });
            return;
        }
        let mut text = out.text.replace(['\n', '\r'], "");
        let (mut w, mut h) = g.size(&text, &f);
        if st.shrink {
            while w > inner.w && f.px > 3 {
                f.px -= 1;
                (w, h) = g.size(&text, &f);
            }
        }
        // 数値が入りきらないとき
        if num && w > inner.w + pad {
            let general = &*st.fmt == "General";
            if let (Value::Num(n), true) = (&x.v, general) {
                let d = g.size("0", &f).0.max(1);
                text = numfmt::general_fit(*n, ((inner.w + pad).max(0) / d) as usize).unwrap_or_default();
                w = g.size(&text, &f).0;
            }
            if text.is_empty() || !general {
                let d = g.size("#", &f).0.max(1);
                text = "#".repeat(((q.w - 2) / d).max(1) as usize);
                w = g.size(&text, &f).0;
                inner = r(q.x + 1, q.y, q.w - 2, inner.h);
            }
        }
        let ty = match st.va {
            VA::Top | VA::Justify => q.y,
            VA::Bottom => q.bottom() - h - lw,
            _ => q.y + (q.h - lw - h) / 2,
        } + match st.script {
            1 => -h / 4,
            2 => h / 4,
            _ => 0,
        };
        if ha == HA::Fill {
            if w > 0 {
                text = text.repeat((inner.w / w).max(1) as usize);
            }
            return g.clip(r(q.x, q.y, q.w - lw, q.h), || g.out(inner.x, ty, &text, &f, color));
        }
        if let Some((i, ch)) = out.fill.filter(|_| !text.starts_with('#')) {
            let (a, b) = out.text.split_at(i);
            let (wa, wb, wc) = (g.size(a, &f).0, g.size(b, &f).0, g.size(&ch.to_string(), &f).0.max(1));
            let n = if ch == ' ' { 0 } else { ((inner.w - wa - wb) / wc).max(0) as usize };
            return g.clip(r(q.x, q.y, q.w - lw, q.h), || {
                g.out(inner.x, ty, &(a.to_string() + &ch.to_string().repeat(n)), &f, color);
                g.out(inner.right() - wb, ty, b, &f, color);
            });
        }
        // はみ出し: 隣が空なら続けて描く
        let mut clip = r(q.x, q.y, q.w - lw, q.h - lw);
        if ha == HA::CenterAcross {
            let mut e = c;
            while e < MAX_COL && self.empty(rw, e + 1) && self.b.styles.get(self.s.style_at(rw, e + 1)).ha == HA::CenterAcross {
                e += 1;
            }
            let ww = (self.geo.cols.pos(e as u32 + 1) - self.geo.cols.pos(c as u32)) as i32;
            clip.w = ww - lw;
            inner.w = ww - 2 * pad;
            if e > c && l.fill.is_none() {
                g.fill(clip, 0xFFFFFF);
            }
        }
        let tx = match ha {
            HA::Right => inner.right() - w,
            HA::Center | HA::CenterAcross => inner.x + (inner.w - w) / 2,
            _ => inner.x,
        };
        if !num && !merged && ha != HA::CenterAcross && (matches!(x.v, Value::Str(_)) || self.s.formulas) {
            let mut k = c;
            while tx + w > clip.right() && k < MAX_COL && self.empty(rw, k + 1) {
                k += 1;
                self.unline(rw, k - 1, k, clip.right(), q, lw);
                clip.w += self.geo.cols.size(k as u32);
            }
            let mut k = c;
            while tx < clip.x && k > 0 && self.empty(rw, k - 1) {
                k -= 1;
                self.unline(rw, k, k + 1, clip.x - lw, q, lw);
                let d = self.geo.cols.size(k as u32);
                clip.x -= d;
                clip.w += d;
            }
        }
        g.clip(clip, || {
            g.out(tx, ty, &text, &f, color);
            if st.under == 2 || st.under == 4 {
                g.fill(r(tx, ty + h - lw, w, lw), if color == AUTO { 0 } else { color });
            }
        });
    }
    /// はみ出した文字の下の目盛線を消す
    fn unline(&self, rw: u32, a: u16, b: u16, x: i32, q: R, lw: i32) {
        if self.grid && self.look(rw, a).fill.is_none() && self.look(rw, b).fill.is_none() {
            self.g.fill(r(x, q.y, lw, q.h - lw), 0xFFFFFF);
        }
    }
    fn spread(&self, t: &str, f: &Font, c: Rgb, x: i32, y: i32, w: i32) {
        let ch: Vec<String> = t.chars().map(|c| c.to_string()).collect();
        let ws: Vec<i32> = ch.iter().map(|c| self.g.size(c, f).0).collect();
        let free = (w - ws.iter().sum::<i32>()).max(0);
        let n = ch.len() as i32;
        let mut p = if n == 1 { x + free / 2 } else { x };
        for (i, t) in ch.iter().enumerate() {
            let d = if n > 1 { free * i as i32 / (n - 1) } else { 0 };
            self.g.out(p + d, y, t, f, c);
            p += ws[i];
        }
    }
    #[allow(clippy::too_many_arguments)]
    fn rotated(&self, t: &str, st: &Style, f: Font, c: Rgb, q: R, ha: HA, pad: i32) {
        let t = t.replace(['\n', '\r'], " ");
        let deg = if st.rot <= 90 { st.rot as i32 } else { 90 - st.rot as i32 };
        let (w, h) = self.g.size(&t, &f);
        let (sn, cs) = (deg as f64).to_radians().sin_cos();
        let (w, h) = (w as f64, h as f64);
        let xs = [0.0, w * cs, h * sn, w * cs + h * sn];
        let ys = [0.0, -w * sn, h * cs, h * cs - w * sn];
        let mm = |v: &[f64; 4]| v.iter().fold((f64::MAX, f64::MIN), |a, x| (a.0.min(*x), a.1.max(*x)));
        let ((x0, x1), (y0, y1)) = (mm(&xs), mm(&ys));
        let (bw, bh) = ((x1 - x0) as i32, (y1 - y0) as i32);
        let x = match ha {
            HA::Right => q.right() - pad - bw,
            HA::Left => q.x + pad,
            _ => q.x + (q.w - bw) / 2,
        };
        let y = match st.va {
            VA::Top => q.y + 1,
            VA::Center => q.y + (q.h - bh) / 2,
            _ => q.bottom() - bh - 2,
        };
        self.g.clip(q, || self.g.out(x - x0 as i32, y - y0 as i32, &t, &f.turn(deg), c));
    }
    fn vertical(&self, t: &str, st: &Style, f: Font, c: Rgb, q: R, ha: HA) {
        let lh = self.g.size("あ", &f).1;
        let ch: Vec<String> = t.chars().filter(|c| !c.is_control()).map(|c| if c == 'ー' { '｜' } else { c }.to_string()).collect();
        let total = lh * ch.len() as i32;
        let mut y = match st.va {
            VA::Top => q.y,
            VA::Bottom => q.bottom() - total,
            _ => q.y + (q.h - total) / 2,
        }
        .max(q.y);
        let cx = match ha {
            HA::Left => q.x + lh / 2 + 2,
            HA::Right => q.right() - lh / 2 - 2,
            _ => q.x + q.w / 2,
        };
        self.g.clip(q, || {
            for t in &ch {
                self.g.out(cx - self.g.size(t, &f).0 / 2, y, t, &f, c);
                y += lh;
            }
        });
    }
    fn spark(&self, k: &Spark, q: R) {
        let v: Vec<Option<f64>> = points(self.b, &Src::Ref(k.src)).iter().map(|p| if let Value::Num(n) = p.0 { Some(n) } else { None }).collect();
        let (lo, hi) = v.iter().flatten().fold((f64::MAX, f64::MIN), |a, x| (a.0.min(*x), a.1.max(*x)));
        if lo > hi {
            return;
        }
        let p = Gp::new(&self.g);
        let i = q.inset((4.0 * self.geo.z) as i32);
        let (x, y, w, h) = (i.x as f32, i.y as f32, i.w.max(1) as f32, i.h.max(1) as f32);
        let n = v.len() as f32;
        if k.kind == 0 {
            let t = |v: f64| if hi > lo { ((v - lo) / (hi - lo)) as f32 } else { 0.5 };
            let at = |i: usize, v: f64| (x + if n > 1.0 { w * i as f32 / (n - 1.0) } else { w / 2.0 }, y + h * (1.0 - t(v)));
            let mut run = vec![];
            for (i, d) in v.iter().enumerate() {
                match d {
                    Some(d) => run.push(at(i, *d)),
                    None => p.lines(&std::mem::take(&mut run), k.color, 1.5 * self.lw, 0, false),
                }
            }
            p.lines(&run, k.color, 1.5 * self.lw, 0, false);
            if k.markers {
                v.iter().enumerate().filter_map(|(i, d)| d.map(|d| at(i, d))).for_each(|a| p.dot(a.0, a.1, 4.0 * self.geo.z, k.color, 255));
            }
        } else {
            let win = k.kind == 2;
            let (lo, hi) = if win { (-1.0, 1.0) } else { (lo.min(0.0), hi.max(0.0)) };
            let sp = (hi - lo).max(1e-300);
            let zero = y + h * (hi / sp) as f32;
            for (i, d) in v.iter().enumerate() {
                let Some(d) = d else { continue };
                let d = if win && *d != 0.0 { d.signum() } else { *d };
                let bw = w / n;
                p.rect(x + bw * i as f32 + bw * 0.1, zero, bw * 0.8, -(d / sp) as f32 * h, if d < 0.0 { 0xD00000 } else { k.color }, 255);
            }
        }
    }
    /// 中身に合う行の高さ（ポイント）。標準で足りれば None
    pub fn fit_row(&self, rw: u32) -> Option<f32> {
        let mut h = 0;
        let z = self.geo.z;
        let def = self.b.styles.get(0).clone();
        for (c, col) in self.s.cols.iter().enumerate() {
            let c = c as u16;
            if col.is_empty() || self.s.col_hidden(c) {
                continue;
            }
            let Some(x) = self.s.get(rw, c) else { continue };
            let st = self.b.styles.get(x.s);
            let plain = !st.wrap && st.rot == 0 && st.size <= def.size && st.font == def.font;
            if plain || (x.v.is_empty() && st.size <= def.size) || self.s.merge_at(rw, c).is_some() {
                continue;
            }
            let l = self.look(rw, c);
            let f = self.font(&l);
            let lh = self.g.size("あ", &f).1;
            let t = self.display(rw, c, x, &l).0.text;
            h = h.max(match st.rot {
                0 if st.wrap && !matches!(x.v, Value::Num(_)) => {
                    let w = self.geo.cols.size(c as u32) - 2 * (3.0 * z).round().max(2.0) as i32 - (9.0 * z) as i32 * st.indent as i32;
                    lh * self.g.wrap(&t, &f, w.max(1)).len() as i32
                }
                0 => lh,
                255 => lh * t.chars().count() as i32,
                a => {
                    let d = (if a <= 90 { a as f64 } else { a as f64 - 90.0 }).to_radians();
                    (self.g.size(&t, &f).0 as f64 * d.sin() + lh as f64 * d.cos()) as i32 + 4
                }
            });
        }
        let pt = ((h + 1) as f32 / z * 0.75 * 4.0).ceil() / 4.0;
        (h > 0 && pt > self.s.def_h).then_some(pt.min(409.5))
    }
    /// 中身に合う列の幅（100% での px）
    pub fn fit_col(&self, c: u16, rows: Option<(u32, u32)>) -> Option<f32> {
        let (a, b) = rows.unwrap_or((0, MAX_ROW));
        let mut w = 0;
        let z = self.geo.z;
        if self.s.cols.len() <= c as usize {
            return None;
        }
        for (rw, x) in self.s.col_iter(c, a, b) {
            if (x.v.is_empty() && x.f.is_none()) || self.s.row_hidden(rw) || self.s.merge_at(rw, c).is_some_and(|m| m.c1 != m.c2) {
                continue;
            }
            let l = self.look(rw, c);
            let f = self.font(&l);
            let t = self.display(rw, c, x, &l).0.text;
            let mut n = match l.st.rot {
                0 => t.split('\n').map(|t| self.g.size(t, &f).0).max().unwrap_or(0),
                _ => self.g.size("あ", &f).1,
            } + (9.0 * z) as i32 * l.st.indent as i32;
            if l.cf.as_ref().is_some_and(|c| c.icon.is_some()) || filter_head(self.s, rw, c).is_some() {
                n += (18.0 * z) as i32;
            }
            w = w.max(n);
        }
        (w > 0).then_some((w as f32 / z + 8.0).ceil().min(width_px(255.0)))
    }
}
/// フィルターの見出しなら、(テーブルの番号, 絞り込み中か)
pub fn filter_head(s: &Sheet, rw: u32, c: u16) -> Option<(Option<usize>, bool)> {
    let on = |f: &AutoFilter| (f.range.r1 == rw && f.range.has(rw, c)).then(|| f.cols.contains_key(&(c - f.range.c1)));
    if let Some(x) = s.filter.as_ref().and_then(on) {
        return Some((None, x));
    }
    s.tables.iter().enumerate().filter(|(_, t)| t.header).find_map(|(i, t)| t.filter.as_ref().and_then(on).map(|x| (Some(i), x)))
}

/// 条件付き書式のアイコン。pos は 0 がいちばん小さい値
pub fn icon(p: &Gp, set: u8, pos: u8, x: f32, y: f32, d: f32) {
    let name = ICONS[set as usize % ICONS.len()];
    let n = (name.as_bytes()[0] - b'0') as usize;
    let k = (pos as usize).min(n - 1);
    const RED: Rgb = 0xE0524A;
    const YEL: Rgb = 0xEFB73E;
    const GRN: Rgb = 0x57A773;
    let tri = |k: usize| match n {
        3 => [RED, YEL, GRN][k],
        4 => [RED, 0xEC8C45, YEL, GRN][k],
        _ => [RED, 0xEC8C45, YEL, 0x9CBF5A, GRN][k],
    };
    let at = |v: &[P]| v.iter().map(|q| (x + q.0 * d, y + q.1 * d)).collect::<Vec<_>>();
    let body = &name[1..];
    match body {
        _ if body.starts_with("Arrows") => {
            let c = if body.ends_with("Gray") { 0x7F7F7F } else { tri(k) };
            let deg = (180.0 * (1.0 - k as f32 / (n - 1) as f32) - 90.0).to_radians();
            let (s, o) = deg.sin_cos();
            // 右向きの矢印を回す
            let a = [(-0.45, -0.14), (0.05, -0.14), (0.05, -0.4), (0.48, 0.0), (0.05, 0.4), (0.05, 0.14), (-0.45, 0.14)];
            p.fill(&at(&a.map(|(u, v): P| (0.5 + u * o - v * s, 0.5 + u * s + v * o))), c, 255);
        }
        "Flags" => {
            p.rect(x + d * 0.18, y + d * 0.08, d * 0.1, d * 0.88, 0x606060, 255);
            p.fill(&at(&[(0.28, 0.1), (0.92, 0.33), (0.28, 0.58)]), tri(k), 255);
        }
        "RedToBlack" => p.dot(x + d / 2.0, y + d / 2.0, d * 0.86, [0x404040, 0xB0B0B0, 0xF0A8A0, RED][k], 255),
        "Rating" => {
            for i in 0..4 {
                let h = 0.25 + 0.2 * i as f32;
                let on = i < k + (n == 4) as usize;
                p.rect(x + d * (0.06 + 0.23 * i as f32), y + d * (0.95 - h), d * 0.18, d * h, if on { 0x4472C4 } else { 0xD0D0D0 }, 255);
            }
        }
        "Quarters" => {
            p.dot(x + d / 2.0, y + d / 2.0, d * 0.9, 0xD8D8D8, 255);
            p.pie(x + d / 2.0, y + d / 2.0, d * 0.45, -90.0, 90.0 * (4 - k) as f32, 0x505050);
        }
        "Signs" | "Symbols" | "Symbols2" => {
            let c = tri(k);
            let ring = body != "Symbols2";
            match (body, k) {
                ("Symbols2", _) => {}
                ("Signs", 0) => p.fill(&at(&[(0.5, 0.02), (0.98, 0.5), (0.5, 0.98), (0.02, 0.5)]), c, 255),
                ("Signs", 1) => p.fill(&at(&[(0.5, 0.06), (0.97, 0.94), (0.03, 0.94)]), c, 255),
                _ => p.dot(x + d / 2.0, y + d / 2.0, d * 0.94, c, 255),
            }
            if body == "Signs" {
                return;
            }
            let ink = if ring { 0xFFFFFF } else { c };
            let t = d * if ring { 0.13 } else { 0.18 };
            match k {
                0 => {
                    p.lines(&at(&[(0.3, 0.3), (0.7, 0.7)]), ink, t, 0, false);
                    p.lines(&at(&[(0.7, 0.3), (0.3, 0.7)]), ink, t, 0, false);
                }
                1 => {
                    p.lines(&at(&[(0.5, 0.2), (0.5, 0.6)]), ink, t, 0, false);
                    p.dot(x + d * 0.5, y + d * 0.76, t * 1.1, ink, 255);
                }
                _ => p.lines(&at(&[(0.25, 0.52), (0.44, 0.7), (0.76, 0.32)]), ink, t, 0, false),
            }
        }
        _ => {
            let c = if n == 4 { [0x404040, RED, YEL, GRN][k] } else { tri(k) };
            if body == "TrafficLights2" {
                p.rect(x, y, d, d, 0x404040, 255);
            }
            p.dot(x + d / 2.0, y + d / 2.0, d * 0.86, c, 255);
        }
    }
}
