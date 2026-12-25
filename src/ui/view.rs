//! 画面全体の描画。
use super::ribbon::{icon_font, Ribbon, ACCENT, HOVER, INK, LINE, SUB, TINT};
use super::*;
use karusheet::formula::{Expr, Sh};
use karusheet::i18n;
use karusheet::numfmt;
use std::fmt::Write;

pub const REF_COLORS: [Rgb; 7] = [0x3B6FD4, 0xC0392B, 0x8E44AD, 0x1E8449, 0xCA6F1E, 0x117A8B, 0x9C2F6F];
const HEAD: Rgb = 0xFFFFFF;
const EDGE: Rgb = LINE;

impl App {
    pub fn ribbon(&mut self) -> &Ribbon {
        if self.rib.is_none() {
            let tabs = if self.fold { vec![] } else { self.tabs() };
            let l = self.lay;
            let x0 = self.px(170);
            let (s, t) = (self.s, self.tab);
            let q = self.with_dc(|g, _| Ribbon::layout(&g, s, &tabs, t, x0, l.ribbon.y, l.ribbon.h, l.w));
            self.rscroll = 0;
            self.rib = Some(q);
        }
        self.rib.as_ref().unwrap()
    }
    pub fn paint(&mut self, dc: HDC) {
        let l = self.lay;
        if l.w <= 0 || l.h <= 0 {
            return;
        }
        if !self.back.as_ref().is_some_and(|b| b.fits(l.w, l.h)) {
            self.back = Some(Back::new(dc, l.w, l.h));
        }
        let g = self.back.as_ref().unwrap().g;
        g.fill(r(0, 0, l.w, l.h), 0xFFFFFF);
        self.paint_grid(&g);
        self.paint_actions(&g);
        self.paint_top(&g);
        self.paint_bottom(&g);
        self.paint_ac(&g);
        self.paint_pal(&g);
        if !dc.is_null() {
            self.back.as_ref().unwrap().show(dc, r(0, 0, l.w, l.h));
        }
    }
    fn paint_top(&mut self, g: &G) {
        let l = self.lay;
        let ds = self.s;
        let px = move |v: i32| (v as f32 * ds).round() as i32;
        g.fill(r(0, 0, l.w, l.fbar.bottom()), 0xFFFFFF);
        self.ribbon();
        let rib = self.rib.take().unwrap();
        // 左上: 印とブックの名前（押すとファイルのメニュー）、右上: 保存・元に戻す・やり直し
        for (id, q) in self.quick() {
            if self.hot == id {
                g.round(q, px(8), HOVER, HOVER);
            }
            if id == "file" {
                let m = r(q.x + px(6), q.y + (q.h - px(24)) / 2, px(24), px(24));
                g.round(m, px(7), ACCENT, ACCENT);
                g.text(m, "シ", &font(UI_FONT, px(14)).bold(), 0xFFFFFF, At::C);
                let name = self.b.file_name();
                let dirty = if self.b.modified { " •" } else { "" };
                g.text(r(m.right() + px(8), q.y, q.right() - m.right() - px(12), q.h), &format!("{name}{dirty}"), &font(UI_FONT, px(13)).bold(), INK, At::L);
                continue;
            }
            let (t, on) = match id {
                "save" => ("\u{E74E}", true),
                "undo" => ("\u{E7A7}", !self.b.undo.is_empty()),
                "redo" => ("\u{E7A6}", !self.b.redo.is_empty()),
                _ => ("", true),
            };
            g.text(q, t, &icon_font(px(15)), if on { INK } else { 0xC9CCD1 }, At::C);
        }
        // やりたいこと検索
        let fq = l.find;
        let focus = self.pal_on;
        g.round(fq, px(16), 0xFFFFFF, if focus { ACCENT } else { 0xDDE0E5 });
        g.text(r(fq.x + px(10), fq.y, px(22), fq.h), "\u{E721}", &icon_font(px(13)), if focus { ACCENT } else { SUB }, At::C);
        let a = self.act();
        let s = self.sh().clone();
        let st = self.b.styles.get(s.style_at(a.0, a.1)).clone();
        let me = &*self;
        let on = |id: &str| me.is_on(id, &st, &s);
        let text = |id: &str| match id {
            "font" => st.font.to_string(),
            "size" => numfmt::general(st.size as f64 / 100.0),
            _ => fmt_name(&st.fmt).to_string(),
        };
        let bar = |id: &str| match id {
            "fill" => Some(me.last_fill.unwrap_or(0xFFFFFF)),
            "color" => Some(me.last_color.unwrap_or(0)),
            _ => None,
        };
        let hot = (!me.hot.is_empty()).then_some(me.hot.as_str());
        rib.paint(g, self.s, self.tab, l.ribbon.y, l.ribbon.h, hot, &on, &text, &bar);
        self.rib = Some(rib);
        if self.fbar {
            let b = l.fbar;
            let h = px(22);
            let y = b.y + px(5);
            // 名前ボックスと数式の欄は、角の丸い淡い枠だけ
            g.round(r(px(8), y - px(1), px(128), h + px(2)), px(6), 0xFFFFFF, LINE);
            g.text(r(px(114), y, px(18), h), "\u{E70D}", &icon_font(px(8)), SUB, At::C);
            let ed = self.ed.is_some();
            let i = icon_font(px(12));
            for (k, (t, c)) in [("\u{E711}", 0xD9534F), ("\u{E73E}", ACCENT)].into_iter().enumerate() {
                g.text(r(px(144 + 25 * k as i32), y, px(22), h), t, &i, if ed { c } else { 0xD5D8DD }, At::C);
            }
            g.text(r(px(194), y, px(26), h), "fx", &Font { italic: true, ..font("Cambria", px(15)) }, SUB, At::C);
            g.round(r(px(222), y - px(1), l.w - px(230), b.h - px(8)), px(6), 0xFFFFFF, LINE);
            if self.pal_on {
                g.text(r(px(232), y, l.w - px(270), h), &get_text(self.bar).replace('\n', " "), &font(UI_FONT, px(14)), INK, At::L);
            }
            g.text(r(l.w - px(28), y, px(18), h), if self.fbar_lines > 1 { "\u{E70E}" } else { "\u{E70D}" }, &icon_font(px(8)), SUB, At::C);
        }
        g.fill(r(0, l.fbar.bottom() - 1, l.w, 1), LINE);
    }
    /// 上の行のボタン（ファイル・保存・元に戻す・やり直し）
    pub fn quick(&self) -> [(&'static str, R); 4] {
        let ds = self.s;
        let px = move |v: i32| (v as f32 * ds).round() as i32;
        let (h, w) = (self.lay.tabs.h, self.lay.w);
        let y = (h - px(34)) / 2;
        let b = |k: i32| r(w - px(8) - px(34) * k, y, px(34), px(34));
        [("file", r(px(6), y, px(156), px(34))), ("save", b(3)), ("undo", b(2)), ("redo", b(1))]
    }
    fn paint_bottom(&mut self, g: &G) {
        let l = self.lay;
        let ds = self.s;
        let px = move |v: i32| (v as f32 * ds).round() as i32;
        let f = font(UI_FONT, px(13));
        let ic = icon_font(px(10));
        g.fill(r(0, l.sheets.y, l.w, l.h - l.sheets.y), 0xFFFFFF);
        g.fill(r(0, l.sheets.y, l.w, 1), LINE);
        g.text(r(px(6), l.sheets.y, px(20), l.sheets.h), "\u{E76B}", &ic, if self.tab_first > 0 { SUB } else { 0xD5D8DD }, At::C);
        g.text(r(px(28), l.sheets.y, px(20), l.sheets.h), "\u{E76C}", &ic, SUB, At::C);
        self.tab_rects.clear();
        let mut x = px(54);
        let end = l.hbar.x - px(44);
        // シートは丸い札で並べる
        for (i, s) in self.b.sheets.iter().enumerate().skip(self.tab_first) {
            if s.state > 0 {
                continue;
            }
            let on = i == self.b.active;
            let ff = if on { f.clone().bold() } else { f.clone() };
            let w = g.size(&s.name, &ff).0 + px(28);
            if x + w > end {
                break;
            }
            let q = r(x, l.sheets.y, w, l.sheets.h);
            let pill = r(q.x + px(2), q.y + px(4), q.w - px(4), q.h - px(7));
            let grp = self.group.contains(&s.id);
            if on || grp {
                g.round(pill, pill.h / 2, TINT, TINT);
            }
            if let Some(c) = s.tab {
                g.round(r(pill.x + px(8), pill.y + pill.h / 2 - px(3), px(6), px(6)), px(3), c, c);
            }
            g.text(r(pill.x + if s.tab.is_some() { px(6) } else { 0 }, pill.y, pill.w, pill.h), &s.name, &ff, if on { ACCENT } else { INK }, At::C);
            self.tab_rects.push((q, i));
            x += w;
        }
        let q = r(x + px(4), l.sheets.y, px(28), l.sheets.h);
        let add = r(q.x + px(2), q.y + px(4), q.w - px(4), q.h - px(7));
        if self.hot == "addsheet" {
            g.round(add, add.h / 2, HOVER, HOVER);
        }
        g.text(add, "\u{E710}", &icon_font(px(11)), if self.hot == "addsheet" { ACCENT } else { SUB }, At::C);
        self.tab_rects.push((q, usize::MAX));
        // スクロールバー
        let (a, b) = self.thumbs();
        g.fill(l.vbar, 0xFFFFFF);
        g.round(l.hbar, px(6), 0xF4F5F7, 0xF4F5F7);
        let hot = |k| if self.hot == k { 0xA9AEB6 } else { 0xD3D6DB };
        g.round(a, px(3), hot("vbar"), hot("vbar"));
        g.round(b, px(3), hot("hbar"), hot("hbar"));
        // 状態の表示
        let y = l.status.y;
        let f = font(UI_FONT, px(12));
        let mode = match &self.ed {
            Some(e) if e.point.is_some() => i18n::t("参照"),
            Some(e) if e.full => i18n::t("編集"),
            Some(_) => i18n::t("入力"),
            None if self.draw_shape.is_some() => i18n::t("図形を描く範囲をドラッグしてください"),
            None if self.brush.is_some() => i18n::t("書式を付ける範囲を選んでください"),
            None if self.b.pending() => i18n::t("再計算 (F9) が必要です"),
            None => i18n::t("準備完了"),
        };
        let mut t = if self.msg.is_empty() { mode.to_string() } else { self.msg.clone() };
        for (on, s) in [(self.end_mode, i18n::t("End モード")), (self.ext_mode, i18n::t("選択範囲の拡張")), (self.group.len() > 1, i18n::t("作業グループ"))] {
            if on {
                let _ = write!(t, "{}", karusheet::tf!("　{0}", s));
            }
        }
        let zw = px(230);
        g.text(r(px(12), y, l.w / 2 - px(12), l.status.h), &t, &f, SUB, At::L);
        let st = self.stats();
        g.text(r(l.w / 2, y, l.w / 2 - zw - px(10), l.status.h), &st, &f, INK, At::R);
        let z = self.sh().zoom;
        let q = r(l.w - zw + px(24), y, px(120), l.status.h);
        self.zoom_bar = q;
        g.text(r(q.x - px(22), y, px(20), q.h), "\u{E738}", &icon_font(px(10)), SUB, At::C);
        g.text(r(q.right() + px(2), y, px(20), q.h), "\u{E710}", &icon_font(px(10)), SUB, At::C);
        let t = zoom_to(z);
        let k = (q.w as f32 * t) as i32;
        g.round(r(q.x, y + q.h / 2 - px(2), q.w, px(4)), px(2), 0xE6E8EB, 0xE6E8EB);
        g.round(r(q.x, y + q.h / 2 - px(2), k, px(4)), px(2), ACCENT, ACCENT);
        g.round(r(q.x + k - px(6), y + q.h / 2 - px(6), px(12), px(12)), px(6), 0xFFFFFF, ACCENT);
        g.text(r(q.right() + px(24), y, px(52), q.h), &format!("{z}%"), &f, INK, At::C);
    }
    /// 縦・横のつまみ
    pub fn thumbs(&mut self) -> (R, R) {
        let l = self.lay;
        let ds = self.s;
        let px = move |v: i32| (v as f32 * ds).round() as i32;
        let (n, m) = self.extent();
        let t = self.v().top;
        let p = self.panes();
        let g = p.last().map_or(Range::cell(0, 0, 0), |p| p.rg);
        let vis = ((g.r2 - g.r1).max(1) as f32, (g.c2 - g.c1).max(1) as f32);
        let vh = ((l.vbar.h as f32 * vis.0 / (n as f32 + vis.0)) as i32).clamp(px(24).min(l.vbar.h), l.vbar.h.max(1));
        let hw = ((l.hbar.w as f32 * vis.1 / (m as f32 + vis.1)) as i32).clamp(px(24).min(l.hbar.w), l.hbar.w.max(1));
        let y = ((l.vbar.h - vh) as f64 * t.0 as f64 / n.max(1) as f64) as i32;
        let x = ((l.hbar.w - hw) as f64 * t.1 as f64 / m.max(1) as f64) as i32;
        (r(l.vbar.x + px(4), l.vbar.y + y.min(l.vbar.h - vh), px(7), vh), r(l.hbar.x + x.min(l.hbar.w - hw), l.hbar.y + px(3), hw, px(7)))
    }
    /// スクロールできる行数と列数（使っている範囲と今の位置から決める）
    pub fn extent(&mut self) -> (u32, u16) {
        let u = self.sh().used().unwrap_or((0, 0));
        let t = self.v().top;
        (u.0.max(t.0).saturating_add(30).min(MAX_ROW), u.1.max(t.1).saturating_add(10).min(MAX_COL))
    }
    /// 選択範囲の集計
    fn stats(&mut self) -> String {
        let s = self.sh().clone();
        let sel = self.sels();
        if sel.len() == 1 && sel[0].is_cell() || self.ed.is_some() {
            return String::new();
        }
        if let Some((o, g, t)) = &self.stat {
            if Rc::ptr_eq(o, &s) && *g == sel {
                return t.clone();
            }
        }
        let (mut cnt, mut n, mut sum, mut lo, mut hi) = (0u64, 0u64, 0.0, f64::MAX, f64::MIN);
        let mut err = None;
        for (i, g) in sel.iter().enumerate() {
            for (rw, c, x) in s.iter(*g) {
                if x.v.is_empty() || s.row_hidden(rw) || sel[..i].iter().any(|g| g.has(rw, c)) {
                    continue;
                }
                cnt += 1;
                match x.v {
                    Value::Num(v) => {
                        n += 1;
                        sum += v;
                        lo = lo.min(v);
                        hi = hi.max(v);
                    }
                    Value::Err(e) => err = Some(e),
                    _ => {}
                }
            }
        }
        let a = self.act();
        let f = self.b.styles.get(s.style_at(a.0, a.1)).fmt.clone();
        let show = |v: f64| if &*f == "General" { numfmt::general(numfmt::parse15(&format!("{v:.9}")).unwrap_or(v)) } else { numfmt::format_num(v, &f).text.trim().to_string() };
        let t = match (n, cnt, err) {
            (_, 0, _) => String::new(),
            (0, ..) | (_, _, Some(_)) => karusheet::tf!("データの個数: {0}", cnt),
            _ => karusheet::tf!("平均: {0}　データの個数: {1}　最小: {2}　最大: {3}　合計: {4}", show(sum / n as f64), cnt, show(lo), show(hi), show(sum)),
        };
        self.stat = Some((s, sel, t.clone()));
        t
    }
    fn paint_grid(&mut self, g: &G) {
        let l = self.lay;
        let (geo, stats) = self.geo();
        let s = self.sh().clone();
        let panes = self.panes();
        let sel = self.sels();
        let a = self.act();
        let ds = self.s;
        let px = move |v: i32| (v as f32 * ds).round() as i32;
        for p in &panes {
            let pt = Painter { b: &self.b, s: &s, geo: &geo, g: *g, stats: &stats, lw: self.s.floor().max(1.0), grid: s.grid };
            pt.area(p.rg, p.ox, p.oy, p.clip);
        }
        // 区画ごとに、範囲を画面の位置へ直して描く
        let each = |f: &dyn Fn(&dyn Fn(&Range) -> R, &Pane)| {
            for p in &panes {
                let at = |m: &Range| {
                    let (x, y, w, h) = geo.rect(m);
                    let k = |v: i64| v.clamp(-50_000, 50_000) as i32;
                    let (x0, y0) = (k(p.ox + x), k(p.oy + y));
                    r(x0, y0, k(p.ox + x + w) - x0, k(p.oy + y + h) - y0)
                };
                g.clip(p.clip, || f(&at, p));
            }
        };
        let id = s.id;
        let heads: Vec<(u32, u16, bool)> = s
            .filter
            .iter()
            .chain(s.tables.iter().filter(|t| t.header).filter_map(|t| t.filter.as_ref()))
            .flat_map(|f| (f.range.c1..=f.range.c2).map(|c| (f.range.r1, c, f.cols.contains_key(&(c - f.range.c1)))))
            .collect();
        each(&|at, p| {
            // セルの角の印
            for (rw, c) in s.notes.keys().filter(|k| p.rg.has(k.0, k.1)) {
                let q = at(&s.merge_at(*rw, *c).unwrap_or(Range::cell(id, *rw, *c)));
                let d = px(6);
                g.poly(&[(q.right() - 2 - d, q.y), (q.right() - 2, q.y), (q.right() - 2, q.y + d)], 0xC0392B);
            }
            for rw in p.rg.r1..=p.rg.r2 {
                if s.row_hidden(rw) {
                    continue;
                }
                for c in p.rg.c1..=p.rg.c2 {
                    if self.b.warn_at(&s, rw, c) > 0 {
                        let q = at(&Range::cell(id, rw, c));
                        let d = px(5);
                        g.poly(&[(q.x, q.y), (q.x + d, q.y), (q.x, q.y + d)], 0x2E8B57);
                    }
                }
            }
            for (rw, c, on) in heads.iter().filter(|h| p.rg.has(h.0, h.1)) {
                let q = btn_rect(at(&Range::cell(id, *rw, *c)), self.s);
                g.round(q, 2, if *on { TINT } else { 0xFFFFFF }, 0xBDBDBD);
                g.text(q, if *on { "\u{E71C}" } else { "\u{E70D}" }, &icon_font(q.w * 5 / 9), if *on { ACCENT } else { 0x444444 }, At::C);
            }
            for (_, rw, c) in self.marks.iter().filter(|m| m.0 == id) {
                let q = at(&Range::cell(id, *rw, *c));
                Gp::new(g).ring(q.x as f32 - 4.0, q.y as f32 - 2.0, q.w as f32 + 8.0, q.h as f32 + 4.0, 0xE00000, 2.0 * self.s);
            }
            if self.breaks {
                let (pr, pc) = self.page_lines();
                for (rw, hard) in pr {
                    let y = at(&Range::cell(id, rw, 0)).y - 1;
                    dash_line(g, r(p.clip.x, y, p.clip.w, px(2)), 0x2F6FD0, hard);
                }
                for (c, hard) in pc {
                    let x = at(&Range::cell(id, 0, c)).x - 1;
                    dash_line(g, r(x, p.clip.y, px(2), p.clip.h), 0x2F6FD0, hard);
                }
            }
            // 図形
            for (i, o) in s.objs.iter().enumerate().filter(|_| !self.no_objs) {
                let q = obj_rect(&geo, o, p);
                if q.and(&p.clip).is_some() {
                    chart::object(&self.b, o, g, q, geo.z);
                    if self.obj == Some(i) {
                        g.frame_w(r(q.x - 1, q.y - 1, q.w + 2, q.h + 2), 0x8A8A8A, 1);
                        for h in handles(q) {
                            let d = px(4);
                            g.round(r(h.0 - d, h.1 - d, d * 2, d * 2), d, 0xFFFFFF, 0x666666);
                        }
                    }
                }
            }
        });
        // 参照元・参照先の矢印
        for (k, m) in self.arrows.clone() {
            let (q, t) = (self.rect_of(&Range { sheet: id, ..m }), self.rect_of(&Range::cell(id, k.1, k.2)));
            if k.0 != id || m.sheet != id {
                continue;
            }
            g.clip(l.cells, || {
                if !m.is_cell() {
                    g.frame(q, 0x2F6FD0);
                }
                let p = Gp::new(g);
                let (x0, y0) = (q.x as f32 + (geo.cols.size(m.c1 as u32) / 2) as f32, q.y as f32 + (geo.rows.size(m.r1) / 2) as f32);
                let (x1, y1) = ((t.x + t.w / 2) as f32, (t.y + t.h / 2) as f32);
                p.dot(x0, y0, 7.0 * self.s, 0x2F6FD0, 255);
                p.lines(&[(x0, y0), (x1, y1)], 0x2F6FD0, 1.4 * self.s, 0, false);
                let d = ((x1 - x0).powi(2) + (y1 - y0).powi(2)).sqrt().max(1.0);
                let (u, v) = ((x1 - x0) / d * 9.0 * self.s, (y1 - y0) / d * 9.0 * self.s);
                p.fill(&[(x1, y1), (x1 - u - v * 0.45, y1 - v + u * 0.45), (x1 - u + v * 0.45, y1 - v - u * 0.45)], 0x2F6FD0, 255);
            });
        }
        // 選択
        let refs = self.edit_refs();
        let ed_here = self.ed.as_ref().is_none_or(|e| e.si == self.b.active);
        let amer = s.merge_at(a.0, a.1).unwrap_or(Range::cell(id, a.0, a.1));
        let dv = self.dv_button();
        let clip = self.clip.as_ref().filter(|c| c.0.src.id == id).map(|c| c.0.g);
        each(&|at, p| {
            let w = px(2);
            if self.obj.is_none() && ed_here {
                for m in &sel {
                    let Some(v) = m.intersect(&p.rg) else { continue };
                    if sel.len() > 1 || (*m != amer) {
                        // 選択中のセルだけ白く残して、薄く色を重ねる
                        shade(g, at(&v), amer.intersect(&p.rg).filter(|x| m.intersect(x).is_some()).map(|x| at(&x)));
                    }
                }
                if self.ed.is_none() {
                    let m = sel[sel.len() - 1];
                    let q = at(&m);
                    let o = r(q.x - 1, q.y - 1, q.w + 1, q.h + 1);
                    if sel.len() == 1 {
                        g.frame_w(r(o.x - w / 2, o.y - w / 2, o.w + w, o.h + w), ACCENT, w);
                        let d = px(6);
                        // 右下のつまみは丸
                        let k = d + px(2);
                        g.round(r(q.right() - k / 2 - 1, q.bottom() - k / 2 - 1, k, k), k / 2, ACCENT, 0xFFFFFF);
                    } else {
                        g.frame(at(&amer), ACCENT);
                    }
                }
            }
            for (m, c) in refs.iter().filter(|m| m.0.sheet == id) {
                let q = at(m);
                g.frame_w(r(q.x - 1, q.y - 1, q.w + 1, q.h + 1), *c, w);
            }
            if let Some(m) = &self.ghost {
                let q = at(m);
                g.frame_w(r(q.x - 1, q.y - 1, q.w + 1, q.h + 1), if matches!(self.drag, Drag::Point) { 0x3B6FD4 } else { 0x888888 }, w);
            }
            if let Some(m) = clip {
                let q = at(&m);
                ants(g, r(q.x - 1, q.y - 1, q.w + 1, q.h + 1), w, self.ant);
            }
            if let Some(q) = dv.filter(|_| self.ed.is_none() && self.obj.is_none()) {
                g.round(q, 2, 0xFFFFFF, 0xAAAAAA);
                g.text(q, "\u{E70D}", &icon_font(q.w / 2), 0x444444, At::C);
            }
        });
        if let Drag::Draw(k, (x, y)) = &self.drag {
            if let Some((x1, y1)) = self.mouse() {
                let q = r(*x.min(&x1), *y.min(&y1), (x - x1).abs(), (y - y1).abs());
                chart::shape(g, &super::cmd::new_shape(*k), q, geo.z);
            }
        }
        // 固定した枠の線
        let (_, (fh, fw), _) = self.bounds();
        if self.v().split.is_some() {
            // 分割の境目は太めの淡い帯
            let t = self.px(4);
            if fh > 0 {
                g.fill(r(0, l.cells.y + fh - t / 2, l.grid.w, t), 0xD5D8DE);
            }
            if fw > 0 {
                g.fill(r(l.cells.x + fw - t / 2, l.grid.y, t, l.grid.h), 0xD5D8DE);
            }
        } else {
            if s.freeze.0 > 0 {
                g.fill(r(0, l.cells.y + fh - 1, l.grid.w, 1), 0x9A9A9A);
            }
            if s.freeze.1 > 0 {
                g.fill(r(l.cells.x + fw - 1, l.grid.y, 1, l.grid.h), 0x9A9A9A);
            }
        }
        self.paint_heads(g, &geo, &s, &panes, &sel);
        self.paint_notes(g, &s);
        self.paint_watch(g);
    }
    fn paint_heads(&mut self, g: &G, geo: &Geo, s: &Sheet, panes: &[Pane], sel: &[Range]) {
        let l = self.lay;
        let ds = self.s;
        let px = move |v: i32| (v as f32 * ds).round() as i32;
        let top = r(0, l.grid.y, l.grid.w, l.cells.y - l.grid.y);
        let left = r(0, l.cells.y, l.cells.x, l.cells.h);
        g.fill(top, HEAD);
        g.fill(left, HEAD);
        let z = geo.z.max(0.6 * self.s);
        let f = font(UI_FONT, (12.0 * z) as i32);
        let (hy, hx) = (l.grid.y + l.gut.1, l.gut.0);
        if s.heads {
            for p in panes.iter().filter(|p| p.clip.y == l.cells.y) {
                g.clip(r(p.clip.x, hy, p.clip.w, l.cells.y - hy), || {
                    for c in p.rg.c1..=p.rg.c2 {
                        let w = geo.cols.size(c as u32);
                        if w == 0 {
                            continue;
                        }
                        let x = (p.ox + geo.cols.pos(c as u32)) as i32;
                        let on = sel.iter().any(|m| m.c1 <= c && c <= m.c2);
                        let full = on && sel.iter().any(|m| m.c1 <= c && c <= m.c2 && m.r1 == 0 && m.r2 == MAX_ROW);
                        let q = r(x, hy, w, l.cells.y - hy);
                        if on {
                            g.fill(q, if full { ACCENT } else { TINT });
                        }
                        g.text(
                            r(q.x, q.y, q.w, q.h - 1),
                            &col_name(c),
                            &f,
                            if full {
                                0xFFFFFF
                            } else if on {
                                ACCENT
                            } else {
                                SUB
                            },
                            At::C,
                        );
                        g.fill(r(q.right() - 1, q.y, 1, q.h), EDGE);
                        // 隠れた列のしるし
                        if c < MAX_COL && geo.cols.size(c as u32 + 1) == 0 {
                            g.fill(r(q.right() - 2, q.y, 2, q.h), 0x8A8A8A);
                        }
                    }
                });
            }
            for p in panes.iter().filter(|p| p.clip.x == l.cells.x) {
                g.clip(r(hx, p.clip.y, l.cells.x - hx, p.clip.h), || {
                    for rw in p.rg.r1..=p.rg.r2 {
                        let h = geo.rows.size(rw);
                        if h == 0 {
                            continue;
                        }
                        let y = (p.oy + geo.rows.pos(rw)) as i32;
                        let on = sel.iter().any(|m| m.r1 <= rw && rw <= m.r2);
                        let full = on && sel.iter().any(|m| m.r1 <= rw && rw <= m.r2 && m.c1 == 0 && m.c2 == MAX_COL);
                        let q = r(hx, y, l.cells.x - hx, h);
                        if on {
                            g.fill(q, if full { ACCENT } else { TINT });
                        }
                        let filt = s.rows.get(&(rw + 1)).is_some_and(|i| i.filtered) || s.filter.as_ref().is_some_and(|f| !f.cols.is_empty() && f.range.r1 < rw && rw <= f.range.r2);
                        g.text(
                            r(q.x, q.y, q.w, q.h - 1),
                            &(rw + 1).to_string(),
                            &f,
                            if full {
                                0xFFFFFF
                            } else if filt {
                                0x2F6FD0
                            } else if on {
                                ACCENT
                            } else {
                                SUB
                            },
                            At::C,
                        );
                        g.fill(r(q.x, q.bottom() - 1, q.w, 1), EDGE);
                        if rw < MAX_ROW && geo.rows.size(rw + 1) == 0 && s.rows.get(&(rw + 1)).is_some_and(|i| i.hidden) {
                            g.fill(r(q.x, q.bottom() - 2, q.w, 2), 0x8A8A8A);
                        }
                    }
                });
            }
            g.fill(r(0, l.cells.y - 1, l.grid.w, 1), EDGE);
            g.fill(r(l.cells.x - 1, l.grid.y, 1, l.grid.h), EDGE);
            let d = px(9);
            g.poly(&[(l.cells.x - px(4), l.cells.y - px(4)), (l.cells.x - px(4) - d, l.cells.y - px(4)), (l.cells.x - px(4), l.cells.y - px(4) - d)], 0xB8B8B8);
        }
        for (q, _, _, t, line) in self.outline() {
            if let Some((a, b, vert)) = line {
                let m = if vert { q.x + q.w / 2 } else { q.y + q.h / 2 };
                if vert {
                    g.clip(left, || {
                        g.fill(r(m, a, 1, b - a), 0x888888);
                        g.fill(r(m, if q.y >= b { a } else { b - 1 }, px(5), 1), 0x888888);
                    });
                } else {
                    g.clip(r(l.cells.x, l.grid.y, l.cells.w, l.gut.1), || {
                        g.fill(r(a, m, b - a, 1), 0x888888);
                        g.fill(r(if q.x >= b { a } else { b - 1 }, m, 1, px(5)), 0x888888);
                    });
                }
            }
            if t.is_empty() {
                continue;
            }
            g.fill(q, 0xFFFFFF);
            g.frame(q, 0x999999);
            g.text(q, &t, &font(UI_FONT, px(11)), 0x333333, At::C);
        }
    }
    /// アウトラインの記号: (位置, 行か, 押したときの番号とレベル, 文字, 括りの線)
    #[allow(clippy::type_complexity)]
    pub fn outline(&mut self) -> Vec<(R, bool, (u32, u8), String, Option<(i32, i32, bool)>)> {
        let l = self.lay;
        let s = self.sh().clone();
        let mut out = vec![];
        let d = self.px(13);
        let st = self.px(15);
        for rows in [true, false] {
            let g = if rows { l.gut.0 } else { l.gut.1 };
            if g == 0 {
                continue;
            }
            let max = (g - self.px(4)) / st - 1;
            for k in 0..=max {
                let q = if rows { r(self.px(2) + st * k, l.cells.y - d - self.px(3), d, d) } else { r(l.cells.x - d - self.px(3), l.grid.y + self.px(2) + st * k, d, d) };
                out.push((q, rows, (u32::MAX, k as u8 + 1), (k + 1).to_string(), None));
            }
            let lv: Vec<(u32, u8, bool, bool)> =
                if rows { s.rows.iter().map(|(i, x)| (*i, x.level, x.collapsed, x.off())).collect() } else { s.colinfo.iter().map(|(i, x)| (*i as u32, x.level, x.collapsed, x.hidden)).collect() };
            let after = if rows { s.sum_below } else { s.sum_right };
            let (ga, _) = self.geo();
            let ax = if rows { &ga.rows } else { &ga.cols };
            for k in 1..=max as u8 {
                let mut i = 0;
                while i < lv.len() {
                    if lv[i].1 < k {
                        i += 1;
                        continue;
                    }
                    let mut j = i;
                    while j + 1 < lv.len() && lv[j + 1].0 == lv[j].0 + 1 && lv[j + 1].1 >= k {
                        j += 1;
                    }
                    let (a, b) = (lv[i].0, lv[j].0);
                    let at = if after { b + 1 } else { a.saturating_sub(1) };
                    let closed = lv[i..=j].iter().all(|x| x.3);
                    let id = s.id;
                    let rg = |i: u32| if rows { Range::cell(id, i, 0) } else { Range::cell(id, 0, i as u16) };
                    let (qa, qb, qt) = (self.rect_of(&rg(a)), self.rect_of(&rg(b)), self.rect_of(&rg(at)));
                    let o = self.px(2) + st * (k as i32 - 1);
                    if ax.size(at) > 0 {
                        let (y, lim) = if rows { (qt.y + (qt.h - d) / 2, l.cells.y) } else { (qt.x + (qt.w - d) / 2, l.cells.x) };
                        let q = if rows { r(o, y, d, d) } else { r(y, l.grid.y + o, d, d) };
                        let line = (!closed).then_some(if rows { (qa.y, qb.bottom(), true) } else { (qa.x, qb.right(), false) });
                        let t = if y < lim {
                            ""
                        } else if closed {
                            "+"
                        } else {
                            "−"
                        };
                        out.push((q, rows, (at, k), t.to_string(), line));
                    }
                    i = j + 1;
                }
            }
        }
        out
    }
    fn paint_notes(&mut self, g: &G, s: &Sheet) {
        let f = font(UI_FONT, self.px(13));
        let hov = self.note;
        let show: Vec<(u32, u16)> = s.notes.iter().filter(|(k, n)| n.show || hov == Some(**k)).map(|x| *x.0).collect();
        let a = self.act();
        let prompt = self.b.dv_at(s, a.0, a.1).filter(|d| d.show_prompt && self.ed.is_none() && !(d.prompt.0.is_empty() && d.prompt.1.is_empty())).map(|d| d.prompt.clone());
        let mut boxes: Vec<((u32, u16), String, Rgb)> = show.into_iter().map(|k| (k, s.notes[&k].text.clone(), 0xFFFFE8)).collect();
        if let Some(p) = prompt {
            boxes.push((a, format!("{}{}{}", p.0, if p.0.is_empty() { "" } else { "\n" }, p.1), 0xFFFFFF));
        }
        for (k, t, c) in boxes {
            let q = self.cell_rect(k.0, k.1);
            if q.and(&self.lay.cells).is_none() {
                continue;
            }
            let pad = self.px(8);
            let w = self.px(200);
            let lines = g.wrap(&t, &f, w - pad * 2);
            let lh = g.size("あ", &f).1;
            let h = lh * lines.len() as i32 + pad * 2;
            let side = c == 0xFFFFE8;
            let x = if side { q.right() + self.px(10) } else { q.x + self.px(20) };
            let x = if x + w > self.lay.grid.right() { (q.x - w - self.px(10)).max(0) } else { x };
            let y = (if side { q.y - self.px(6) } else { q.bottom() + self.px(6) }).min(self.lay.grid.bottom() - h).max(self.lay.grid.y);
            g.fill(r(x + 2, y + 2, w, h), 0xDADADA);
            g.fill(r(x, y, w, h), c);
            g.frame(r(x, y, w, h), 0xB5B5B5);
            for (i, t) in lines.iter().enumerate() {
                g.out(x + pad, y + pad + lh * i as i32, t, &f, 0x333333);
            }
        }
    }
    fn paint_watch(&mut self, g: &G) {
        if self.watch.is_empty() {
            return;
        }
        let f = font(UI_FONT, self.px(12));
        let (w, lh) = (self.px(360), self.px(20));
        let h = lh * (self.watch.len() as i32 + 1) + self.px(8);
        let q = r(self.lay.grid.right() - w - self.px(10), self.lay.grid.bottom() - h - self.px(10), w, h);
        g.fill(q, 0xFFFFFF);
        g.frame(q, 0xB5B5B5);
        g.text(r(q.x + self.px(8), q.y + self.px(2), w, lh), i18n::t("ウォッチ（数式タブから追加・削除）"), &f, 0x888888, At::L);
        for (i, k) in self.watch.iter().enumerate() {
            let Some(s) = self.b.sheet(k.0) else { continue };
            let y = q.y + self.px(4) + lh * (i as i32 + 1);
            let t = [(format!("{}!{}", s.name, cell_name(k.1, k.2)), 8, 110), (self.b.shown(s, k.1, k.2), 122, 90), (self.b.formula_text(k.0, k.1, k.2).unwrap_or_default(), 216, 140)];
            for (t, x, w) in t {
                g.text(r(q.x + self.px(x), y, self.px(w), lh), &t, &f, 0x333333, At::L);
            }
        }
    }
    fn paint_ac(&mut self, g: &G) {
        let hint = self.arg_hint();
        let ds = self.s;
        let px = move |v: i32| (v as f32 * ds).round() as i32;
        let Some(e) = self.ed_rect() else { return };
        let f = font(UI_FONT, px(13));
        if !self.ac.is_empty() {
            let n = self.ac.len().min(10) as i32;
            let first = (self.ac_sel as i32 - 9).max(0);
            let (w, lh) = (px(430).min(self.lay.w - px(10)), px(23));
            let h = lh * n + 2;
            let y = if e.bottom() + h > self.lay.sheets.y && e.y > h { e.y - h } else { e.bottom() + 2 };
            let q = r(e.x.min(self.lay.w - w - px(4)).max(0), y, w, h);
            self.ac_rect = q;
            g.fill(r(q.x + 2, q.y + 2, q.w, q.h), 0xDDDDDD);
            g.fill(q, 0xFFFFFF);
            g.frame(q, 0xBBBBBB);
            for i in 0..n {
                let k = (first + i) as usize;
                let Some((a, b)) = self.ac.get(k) else { break };
                let y = q.y + 1 + lh * i;
                if k == self.ac_sel {
                    g.fill(r(q.x + 1, y, w - 2, lh), TINT);
                }
                let aw = g.size(a, &f).0 + px(16);
                g.text(r(q.x + px(8), y, aw, lh), a, &f, 0x222222, At::L);
                g.text(r(q.x + px(8) + aw, y, w - aw - px(16), lh), b, &font(UI_FONT, px(11)), 0x888888, At::L);
            }
        } else if let Some((parts, cur)) = hint {
            let fb = f.clone().bold();
            let w: i32 = parts.iter().enumerate().map(|(i, p)| g.size(p, if i == cur { &fb } else { &f }).0).sum::<i32>() + px(12);
            let h = px(23);
            let y = if e.bottom() + h > self.lay.sheets.y { e.y - h - 2 } else { e.bottom() + 3 };
            let q = r(e.x.min(self.lay.w - w).max(0), y, w, h);
            g.fill(q, 0xFFFFFF);
            g.frame(q, 0xC5C5C5);
            let mut x = q.x + px(6);
            for (i, p) in parts.iter().enumerate() {
                let f = if i == cur { &fb } else { &f };
                let w = g.size(p, f).0;
                g.out(x, y + (h - g.size("あ", f).1) / 2, p, f, 0x444444);
                x += w;
            }
        }
    }
    /// 編集中の数式が参照している範囲と色
    fn edit_refs(&mut self) -> Vec<(Range, Rgb)> {
        let Some(e) = &self.ed else { return vec![] };
        let t = self.ed_text();
        if !t.starts_with(['=', '+', '-']) {
            return vec![];
        }
        let (rw, c, id) = (e.r, e.c, self.b.sheets[e.si].id);
        let src = t.trim_start_matches(['=', '+']);
        // 入力の途中でも、閉じ括弧などを補って読めるところまで読む
        let ends = ["", ")", "))", ")))", "))))", "0", "0)", "0))", "0)))"];
        let f = ends.iter().find_map(|x| self.b.parse(&format!("={src}{x}"), rw, c).ok());
        let Some(f) = f else { return vec![] };
        let mut out: Vec<(Range, Rgb)> = vec![];
        let first = |s: &Sh| match s {
            Sh::Own => id,
            Sh::One(i) | Sh::Span(i, _) => *i,
        };
        let mut add = |m: Range| {
            if !out.iter().any(|x| x.0 == m) {
                out.push((m, REF_COLORS[out.len() % 7]));
            }
        };
        f.ast.walk(&mut |x| match x {
            Expr::Cell(s, a) => {
                if let Some(p) = a.at((rw, c)) {
                    add(Range::cell(first(s), p.0, p.1));
                }
            }
            Expr::Range(s, a, b) => {
                if let (Some(p), Some(q)) = (a.at((rw, c)), b.at((rw, c))) {
                    add(Range::new(first(s), p.0.min(q.0), p.1.min(q.1), p.0.max(q.0), p.1.max(q.1)));
                }
            }
            _ => {}
        });
        out
    }
    /// 入力規則のリストを開くボタンの位置
    pub fn dv_button(&mut self) -> Option<R> {
        let a = self.act();
        let s = self.sh().clone();
        self.b.dv_at(&s, a.0, a.1).filter(|d| d.kind == 3 && d.dropdown)?;
        let q = self.cell_rect(a.0, a.1);
        let d = self.px(18).min(q.h.max(self.px(12)));
        Some(r(q.right() + 1, q.bottom() - d - 1, d, d))
    }
    /// 区画ごとの図形の位置（最前面が後）
    pub fn obj_at(&mut self, x: i32, y: i32) -> Option<(usize, R)> {
        let (geo, _) = self.geo();
        let s = self.sh().clone();
        for p in self.panes().iter().filter(|p| p.clip.has(x, y)) {
            for (i, o) in s.objs.iter().enumerate().rev().filter(|_| !self.no_objs) {
                let q = obj_rect(&geo, o, p);
                if q.has(x, y) || (self.obj == Some(i) && r(q.x - 6, q.y - 6, q.w + 12, q.h + 12).has(x, y)) {
                    return Some((i, q));
                }
            }
        }
        None
    }
}
pub fn obj_rect(geo: &Geo, o: &Obj, p: &Pane) -> R {
    let z = geo.z;
    let k = |v: i64| v.clamp(-50_000, 50_000) as i32;
    let dx = ((o.dx * z) as i32).min(geo.cols.size(o.c as u32));
    let dy = ((o.dy * z) as i32).min(geo.rows.size(o.r));
    r(k(p.ox + geo.cols.pos(o.c as u32)) + dx, k(p.oy + geo.rows.pos(o.r)) + dy, (o.w * z) as i32, (o.h * z) as i32)
}
pub fn handles(q: R) -> [(i32, i32); 8] {
    let (mx, my, x2, y2) = (q.x + q.w / 2, q.y + q.h / 2, q.right(), q.bottom());
    [(q.x, q.y), (mx, q.y), (x2, q.y), (x2, my), (x2, y2), (mx, y2), (q.x, y2), (q.x, my)]
}
/// フィルターのボタン
pub fn btn_rect(q: R, s: f32) -> R {
    let d = ((17.0 * s) as i32).min(q.h - 2).min(q.w).max(6);
    r(q.right() - d - 2, q.bottom() - d - 2, d, d)
}
fn shade(g: &G, q: R, hole: Option<R>) {
    // 半透明の塗りを1色の小さな画像から引き伸ばす
    thread_local!(static PX: HDC = unsafe {
        let d = CreateCompatibleDC(null_mut());
        let s = GetDC(null_mut());
        SelectObject(d, CreateCompatibleBitmap(s, 1, 1));
        ReleaseDC(null_mut(), s);
        SetPixel(d, 0, 0, cref(ACCENT));
        d
    });
    let one = |q: R| {
        if q.w > 0 && q.h > 0 {
            let b = BLENDFUNCTION { BlendOp: 0, BlendFlags: 0, SourceConstantAlpha: 34, AlphaFormat: 0 };
            PX.with(|p| unsafe { AlphaBlend(g.dc, q.x, q.y, q.w, q.h, *p, 0, 0, 1, 1, b) });
        }
    };
    match hole.and_then(|h| h.and(&q)) {
        None => one(q),
        Some(h) => {
            one(r(q.x, q.y, q.w, h.y - q.y));
            one(r(q.x, h.bottom(), q.w, q.bottom() - h.bottom()));
            one(r(q.x, h.y, h.x - q.x, h.h));
            one(r(h.right(), h.y, q.right() - h.right(), h.h));
        }
    }
}
fn dash_line(g: &G, q: R, c: Rgb, solid: bool) {
    if solid {
        return g.fill(q, c);
    }
    if q.w > q.h {
        (q.x..q.right()).step_by(10).for_each(|x| g.fill(r(x, q.y, 6, q.h), c));
    } else {
        (q.y..q.bottom()).step_by(10).for_each(|y| g.fill(r(q.x, y, q.w, 6), c));
    }
}
/// コピー元を囲む動く点線
fn ants(g: &G, q: R, w: i32, phase: i32) {
    g.frame_w(q, 0xFFFFFF, w);
    let o = phase % 8;
    // 画面の外まで長い範囲では、見える分だけ描く
    let (x0, x1) = (q.x.max(-20), q.right().min(10_000));
    let (y0, y1) = (q.y.max(-20), q.bottom().min(10_000));
    for x in (x0 - 8 + o..x1).step_by(8) {
        g.clip(q, || {
            g.fill(r(x, q.y, 5, w), ACCENT);
            g.fill(r(x, q.bottom() - w, 5, w), ACCENT);
        });
    }
    for y in (y0 - 8 + o..y1).step_by(8) {
        g.clip(q, || {
            g.fill(r(q.x, y, w, 5), ACCENT);
            g.fill(r(q.right() - w, y, w, 5), ACCENT);
        });
    }
}
pub fn zoom_to(z: u16) -> f32 {
    let z = z.clamp(10, 400) as f32;
    if z <= 100.0 {
        (z - 10.0) / 180.0
    } else {
        0.5 + (z - 100.0) / 600.0
    }
}
pub fn zoom_from(t: f32) -> u16 {
    let t = t.clamp(0.0, 1.0);
    let z = if t <= 0.5 { 10.0 + t * 180.0 } else { 100.0 + (t - 0.5) * 600.0 };
    if (z - 100.0).abs() < 8.0 {
        100
    } else {
        (z / 5.0).round() as u16 * 5
    }
}
pub const FORMATS: [(&str, &str); 14] = [
    ("標準", "General"),
    ("数値", "0"),
    ("桁区切り", "#,##0"),
    ("通貨", "\"¥\"#,##0;[Red]\"¥\"-#,##0"),
    ("会計", "_ \"¥\"* #,##0_ ;_ \"¥\"* -#,##0_ ;_ \"¥\"* \"-\"_ ;_ @_ "),
    ("短い日付", "yyyy/m/d"),
    ("長い日付", "yyyy\"年\"m\"月\"d\"日\""),
    ("和暦", "ggge\"年\"m\"月\"d\"日\""),
    ("曜日付き日付", "m/d(aaa)"),
    ("時刻", "h:mm:ss"),
    ("パーセント", "0%"),
    ("分数", "# ?/?"),
    ("指数", "0.00E+00"),
    ("文字列", "@"),
];
pub fn fmt_name(f: &str) -> &str {
    FORMATS.iter().find(|x| x.1 == f).map(|x| i18n::t(x.0)).unwrap_or_else(|| {
        if numfmt::is_date(f) {
            i18n::t("日付/時刻")
        } else if f.contains('%') {
            i18n::t("パーセント")
        } else if f.contains("¥") || f.contains('$') {
            i18n::t("通貨")
        } else if f.contains("#,##") {
            i18n::t("数値")
        } else {
            i18n::t("ユーザー定義")
        }
    })
}
