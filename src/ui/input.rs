//! マウスとキーボードの操作。
use super::edit::How;
use super::view::*;
use super::*;
use karusheet::formula::quote_sheet;
use karusheet::i18n;
use karusheet::ops::{Fill, PasteOpt, What};

pub fn down_key(k: u16) -> bool {
    unsafe { GetKeyState(k as i32) < 0 }
}
/// 見出しの境目など、つかめる場所
#[derive(PartialEq, Clone, Debug)]
enum Hot {
    None,
    ColEdge(u16),
    RowEdge(u32),
    ColHead,
    RowHead,
    Corner,
    FillDot,
    Border,
    Handle(usize, u8),
    Cell,
}
impl App {
    pub fn mouse(&self) -> Option<(i32, i32)> {
        let mut p = POINT { x: 0, y: 0 };
        unsafe { (GetCursorPos(&mut p) != 0 && ScreenToClient(self.w, &mut p) != 0).then_some((p.x, p.y)) }
    }
    fn spot(&mut self, x: i32, y: i32) -> Hot {
        let l = self.lay;
        let (geo, _) = self.geo();
        let d = self.px(4);
        let head_y = y >= l.grid.y + l.gut.1 && y < l.cells.y;
        let head_x = x >= l.gut.0 && x < l.cells.x;
        if head_y && x >= l.cells.x && x < l.cells.right() {
            let c = self.cell_at(x, l.cells.y).1;
            let q = self.rect_of(&Range::cell(0, 0, c));
            if x >= q.right() - d {
                // 隠れた列があれば、その最後の列を引き出す
                return Hot::ColEdge(c);
            }
            if x < q.x + d && c > 0 {
                let p = geo.cols.step(c as u32, false) as u16;
                return Hot::ColEdge(if p == c { c - 1 } else { p });
            }
            return Hot::ColHead;
        }
        if head_x && y >= l.cells.y && y < l.cells.bottom() {
            let rw = self.cell_at(l.cells.x, y).0;
            let q = self.rect_of(&Range::cell(0, rw, 0));
            if y >= q.bottom() - d {
                return Hot::RowEdge(rw);
            }
            if y < q.y + d && rw > 0 {
                let p = geo.rows.step(rw, false);
                return Hot::RowEdge(if p == rw { rw - 1 } else { p });
            }
            return Hot::RowHead;
        }
        if head_x && head_y {
            return Hot::Corner;
        }
        if !l.cells.has(x, y) {
            return Hot::None;
        }
        if let Some((i, q)) = self.obj_at(x, y) {
            if self.obj == Some(i) {
                for (k, h) in handles(q).iter().enumerate() {
                    if (h.0 - x).abs() <= self.px(6) && (h.1 - y).abs() <= self.px(6) {
                        return Hot::Handle(i, k as u8);
                    }
                }
            }
            return Hot::Handle(i, 8);
        }
        let sel = self.sels();
        if self.ed.is_none() && sel.len() == 1 && self.obj.is_none() && !self.sh().protect.on {
            let q = self.rect_of(&sel[0]);
            let e = self.px(6);
            if (x - q.right()).abs() <= e && (y - q.bottom()).abs() <= e {
                return Hot::FillDot;
            }
            let k = self.px(3);
            let o = r(q.x - k, q.y - k, q.w + 2 * k, q.h + 2 * k);
            if o.has(x, y) && !q.inset(k).has(x, y) {
                return Hot::Border;
            }
        }
        Hot::Cell
    }
    pub fn cursor(&mut self) {
        let Some((x, y)) = self.mouse() else { return };
        let l = self.lay;
        let c = if DEPTH.with(|d| d.get()) > 0 || self.abar_rect.has(x, y) || y < l.grid.y || y >= l.sheets.y || x >= l.vbar.x {
            IDC_ARROW
        } else if self.draw_shape.is_some() {
            IDC_CROSS
        } else {
            match self.spot(x, y) {
                Hot::ColEdge(_) => IDC_SIZEWE,
                Hot::RowEdge(_) => IDC_SIZENS,
                Hot::FillDot => IDC_CROSS,
                Hot::Border => IDC_SIZEALL,
                Hot::Handle(i, k) => {
                    if self.obj == Some(i) {
                        [IDC_SIZENWSE, IDC_SIZENS, IDC_SIZENESW, IDC_SIZEWE, IDC_SIZENWSE, IDC_SIZENS, IDC_SIZENESW, IDC_SIZEWE, IDC_SIZEALL][k as usize]
                    } else {
                        IDC_SIZEALL
                    }
                }
                Hot::Cell => {
                    let a = self.cell_at(x, y);
                    if self.sh().links.contains_key(&a) {
                        IDC_HAND
                    } else {
                        IDC_CROSS
                    }
                }
                _ => IDC_ARROW,
            }
        };
        unsafe { SetCursor(LoadCursorW(null_mut(), c)) };
    }
    fn capture(&self) {
        unsafe {
            SetCapture(self.w);
            SetTimer(self.w, TIMER_SCROLL, 60, None);
        }
    }
    pub fn down(&mut self, x: i32, y: i32, shift: bool, ctrl: bool, dbl: bool) {
        let l = self.lay;
        if self.pal_click(x, y) || self.action_click(x, y) {
            return;
        }
        // ダイアログの範囲入力中は、セルの選択だけを受け付ける
        if DEPTH.with(|d| d.get()) > 0 {
            if l.sheets.has(x, y) {
                if let Some((_, i)) = self.tab_rects.iter().find(|t| t.0.has(x, y)).copied().filter(|t| t.1 != usize::MAX) {
                    self.b.active = i;
                    self.layout();
                    self.redraw();
                }
            } else if l.cells.has(x, y) && !PICK.with(|p| p.get()).is_null() {
                let a = self.cell_at(x, y);
                self.drag = Drag::Point;
                self.ghost = Some(Range::cell(self.sh().id, a.0, a.1));
                self.pick(a, a);
                self.capture();
            }
            return;
        }
        if !self.ac.is_empty() && self.ac_rect.has(x, y) {
            let k = (y - self.ac_rect.y) / self.px(23) + (self.ac_sel as i32 - 9).max(0);
            self.ac_sel = (k.max(0) as usize).min(self.ac.len() - 1);
            return self.accept();
        }
        if y < l.grid.y {
            return self.down_top(x, y, dbl);
        }
        if l.vbar.has(x, y) {
            let t = self.thumbs().0;
            if y >= t.y && y < t.bottom() {
                self.drag = Drag::VBar(y, self.v().top.0);
                self.capture();
            } else {
                let p = self.panes();
                let n = p.last().map_or(10, |p| (p.rg.r2 - p.rg.r1) as i32).max(1);
                self.scroll(if y < t.y { -n } else { n }, 0);
            }
            return;
        }
        if y >= l.sheets.y {
            return self.down_bottom(x, y, shift, ctrl, dbl);
        }
        for (q, rows, (at, lv), t, _) in self.outline() {
            if q.has(x, y) && !t.is_empty() && self.leave() {
                let si = self.si();
                self.edit(i18n::t("アウトライン"), |b| {
                    if at == u32::MAX {
                        b.show_level(si, lv, rows);
                    } else {
                        b.toggle_group(si, at, lv, rows);
                    }
                    Ok(())
                });
                return;
            }
        }
        let sp = self.spot(x, y);
        let a = self.cell_at(x, y);
        // 数式の入力中は、選んだセルを参照として入れる
        if self.ed.is_some() && matches!(sp, Hot::Cell | Hot::ColHead | Hot::RowHead) && self.can_point() {
            let p = match sp {
                Hot::ColHead => ((0, a.1), (MAX_ROW, a.1)),
                Hot::RowHead => ((a.0, 0), (a.0, MAX_COL)),
                _ => match self.ed.as_ref().and_then(|e| e.point.clone()).filter(|_| shift) {
                    Some(p) => (p.a, a),
                    None => (a, a),
                },
            };
            if ctrl {
                // 離れた範囲を続けて入れる
                if let Some(to) = self.ed.as_ref().and_then(|e| e.point.as_ref()).map(|p| p.to) {
                    let t = self.ed_text();
                    let w: Vec<u16> = t.encode_utf16().collect();
                    self.set_ed(&format!("{},{}", String::from_utf16_lossy(&w[..to]), String::from_utf16_lossy(&w[to..])), to + 1);
                    if let Some(e) = &mut self.ed {
                        e.point = None;
                    }
                }
            }
            self.point(p.0, p.1);
            self.drag = Drag::Point;
            self.capture();
            return;
        }
        if !self.leave() {
            return;
        }
        self.focus();
        self.tab_col = None;
        if let (Some(k), true) = (self.draw_shape, l.cells.has(x, y)) {
            self.drag = Drag::Draw(k, (x, y));
            self.capture();
            return;
        }
        match sp {
            Hot::None => {}
            Hot::Corner => self.select(Range::new(0, 0, 0, MAX_ROW, MAX_COL)),
            Hot::ColEdge(c) => {
                if dbl {
                    self.fit_cols(c);
                } else {
                    let w = self.geo().0.cols.size(c as u32);
                    self.drag = Drag::Col(c, x, w);
                    self.capture();
                }
            }
            Hot::RowEdge(rw) => {
                if dbl {
                    let v: Vec<u32> = self.sels().iter().filter(|g| g.r1 <= rw && rw <= g.r2 && g.c1 == 0 && g.c2 == MAX_COL).flat_map(|g| g.r1..=g.r2.min(g.r1 + 5000)).chain([rw]).collect();
                    let si = self.si();
                    self.edit(i18n::t("行の高さの自動調整"), |b| {
                        for r in &v {
                            b.sheet_mut(si).row_mut(*r).hidden = false;
                        }
                        Ok(())
                    });
                    self.fit_rows(v.into_iter(), true);
                    self.after(None);
                } else {
                    let h = self.geo().0.rows.size(rw);
                    self.drag = Drag::Row(rw, y, h);
                    self.capture();
                }
            }
            Hot::Handle(i, k) => {
                self.obj = Some(i);
                self.moved();
                let t = if matches!(self.sh().objs[i].kind, ObjKind::Chart(_)) { ribbon::CHART_TAB } else { ribbon::SHAPE_TAB };
                if dbl {
                    self.tab = t;
                    self.rib = None;
                    self.run(if t == ribbon::CHART_TAB { "cedit" } else { "stext" });
                    return;
                }
                let o = self.sh().objs[i].clone();
                let (g, _) = self.geo();
                let z = g.z as f64;
                let at = (g.cols.pos(o.c as u32) as f64 / z + o.dx as f64, g.rows.pos(o.r) as f64 / z + o.dy as f64, o.w, o.h);
                self.drag = Drag::Obj(i, k, (x, y), at);
                self.capture();
            }
            Hot::FillDot => {
                let g = self.sel();
                if dbl {
                    return self.fill_down(g);
                }
                self.drag = Drag::Fill(g);
                self.ghost = Some(g);
                self.capture();
            }
            Hot::Border => {
                let g = self.sel();
                if dbl {
                    return self.edge_jump(x, y, g, shift);
                }
                self.drag = Drag::Move(g, (a.0.clamp(g.r1, g.r2), a.1.clamp(g.c1, g.c2)));
                self.ghost = Some(g);
                self.capture();
            }
            Hot::ColHead | Hot::RowHead | Hot::Cell => {
                let k = match sp {
                    Hot::ColHead => 2,
                    Hot::RowHead => 1,
                    _ => 0,
                };
                if k == 0 {
                    if let Some(q) = self.dv_button().filter(|q| q.has(x, y)) {
                        return self.dv_open(q);
                    }
                    let s = self.sh().clone();
                    if let Some((t, _)) = filter_head(&s, a.0, a.1) {
                        let q = btn_rect(self.rect_of(&Range::cell(s.id, a.0, a.1)), self.s);
                        if q.has(x, y) {
                            return self.filter_menu(a.0, a.1, t, q);
                        }
                    }
                    if dbl {
                        if self.pivot_at().is_some() {
                            return self.run("pdetail");
                        }
                        self.go(a.0, a.1);
                        self.begin(None, true);
                        return;
                    }
                }
                self.ext_mode = false;
                self.obj = None;
                let s = self.sh().clone();
                let v = self.v();
                let start = match k {
                    1 => (a.0, 0),
                    2 => (0, a.1),
                    _ => a,
                };
                let end = match k {
                    1 => (a.0, MAX_COL),
                    2 => (MAX_ROW, a.1),
                    _ => a,
                };
                if shift {
                    v.end = end;
                } else {
                    v.anchor = start;
                    v.end = end;
                    let m = s.merge_at(start.0, start.1).filter(|_| k == 0);
                    v.act = m.map_or(start, |m| (m.r1, m.c1));
                    if ctrl {
                        v.sel.push(Range::cell(s.id, start.0, start.1));
                    } else {
                        v.sel = vec![Range::cell(s.id, start.0, start.1)];
                    }
                }
                self.drag = Drag::Select(k);
                self.stretch(k == 0);
                self.capture();
            }
        }
    }
    /// anchor と end から、最後の選択範囲を作り直す
    pub fn stretch(&mut self, expand: bool) {
        let s = self.sh().clone();
        let v = self.v();
        let (a, b) = (v.anchor, v.end);
        let g = Range::new(s.id, a.0.min(b.0), a.1.min(b.1), a.0.max(b.0), a.1.max(b.1));
        let n = v.sel.len() - 1;
        v.sel[n] = if expand { s.expand(g) } else { g };
        self.moved();
    }
    /// ダイアログの範囲欄へ書き込む
    fn pick(&mut self, a: (u32, u16), b: (u32, u16)) {
        let s = self.sh().clone();
        let g = s.expand(Range::new(s.id, a.0.min(b.0), a.1.min(b.1), a.0.max(b.0), a.1.max(b.1)));
        self.ghost = Some(g);
        let t = format!("{}!{}", quote_sheet(&s.name), g.abs_a1());
        set_text(PICK.with(|p| p.get()), &t);
        self.redraw();
    }
    fn down_top(&mut self, x: i32, y: i32, dbl: bool) {
        let l = self.lay;
        if l.tabs.has(x, y) {
            if let Some((id, q)) = self.quick().into_iter().find(|q| q.1.has(x, y)) {
                if id == "file" {
                    return self.file_menu(q);
                }
                return self.run(id);
            }
            if x >= l.w - self.px(34) {
                return self.run("full");
            }
            if let Some((_, i)) = self.ribbon().tabs.iter().find(|t| t.0.has(x, y)).copied() {
                if dbl || self.fold {
                    self.fold = dbl && !self.fold;
                    self.back = None;
                }
                (self.tab, self.rscroll, self.rib) = (i, 0, None);
                self.layout();
                self.redraw();
            }
            return;
        }
        if l.ribbon.has(x, y) {
            let w = self.px(18);
            let full = self.ribbon().width;
            let room = self.px(300);
            if (x < w && self.rscroll > 0) || (x > l.w - w && full - self.rscroll > l.w) {
                self.rscroll = (self.rscroll + if x < w { -room } else { room }).max(0);
                self.rib = None;
                return self.redraw();
            }
            if let Some((id, it, q)) = self.ribbon().hit(x, y) {
                if dbl && id != "painter" && !matches!(id.as_str(), "bigger" | "smaller" | "indent" | "outdent" | "decup" | "decdown" | "bold" | "italic") {
                    return;
                }
                if it.combo > 0 || it.split || !id.is_empty() {
                    if id == "painter" {
                        return self.painter(dbl);
                    }
                    if id == "more" {
                        return self.more_menu(q);
                    }
                    // 数式の編集中でも、関数の挿入だけは続けられる
                    if self.ed.is_some() && !matches!(id.as_str(), "fx" | "sum") && !id.starts_with("fn:") && !self.leave() {
                        return;
                    }
                    self.click(&id, q);
                }
            }
            return;
        }
        // 数式バーの左側
        let px = |v: i32| (v as f32 * self.s) as i32;
        if x >= px(114) && x < px(138) {
            self.name_menu();
        } else if x >= px(142) && x < px(167) {
            self.cancel();
        } else if x >= px(167) && x < px(192) {
            self.leave();
        } else if x >= px(192) && x < px(220) {
            self.run("fx");
        } else if x >= l.w - px(28) {
            self.fbar_lines = if self.fbar_lines > 1 { 1 } else { 4 };
            self.layout();
            self.redraw();
        }
    }
    fn down_bottom(&mut self, x: i32, y: i32, shift: bool, ctrl: bool, dbl: bool) {
        let l = self.lay;
        let px = |v: i32| (v as f32 * self.s) as i32;
        if l.status.has(x, y) {
            let q = self.zoom_bar;
            let z = self.sh().zoom;
            if q.has(x, y) {
                self.drag = Drag::Zoom;
                self.capture();
                self.set_zoom(zoom_from((x - q.x) as f32 / q.w as f32));
            } else if x >= q.x - px(22) && x < q.x {
                self.set_zoom((z - 1) / 10 * 10);
            } else if x >= q.right() && x < q.right() + px(22) {
                self.set_zoom((z / 10 + 1) * 10);
            } else if x >= q.right() + px(22) {
                self.run("zoom");
            }
            return;
        }
        if x >= l.hbar.x {
            let t = self.thumbs().1;
            if x >= t.x && x < t.right() {
                self.drag = Drag::HBar(x, self.v().top.1);
                self.capture();
            } else {
                let n = self.panes().last().map_or(5, |p| (p.rg.c2 - p.rg.c1) as i32).max(1);
                self.scroll(0, if x < t.x { -n } else { n });
            }
            return;
        }
        if x < px(50) {
            if x < px(27) {
                self.tab_first = self.tab_first.saturating_sub(1);
            } else if self.tab_first + 1 < self.b.sheets.len() {
                self.tab_first += 1;
            }
            return self.redraw();
        }
        let Some((_, i)) = self.tab_rects.iter().find(|t| t.0.has(x, y)).copied() else { return };
        // 数式の入力中は、確定せずに別のシートを見られる
        if self.ed.is_some() && (self.can_point() || self.ed.as_ref().is_some_and(|e| e.si != self.b.active)) && i != usize::MAX {
            return self.show_sheet(i);
        }
        if !self.leave() {
            return;
        }
        if i == usize::MAX {
            return self.run("addsheet");
        }
        if dbl {
            return self.run("renamesheet");
        }
        let id = self.b.sheets[i].id;
        if ctrl || shift {
            if self.group.is_empty() {
                self.group = vec![self.sh().id];
            }
            if shift {
                let (a, b) = (self.si().min(i), self.si().max(i));
                self.group = self.b.sheets[a..=b].iter().filter(|s| s.state == 0).map(|s| s.id).collect();
            } else if !self.group.contains(&id) {
                self.group.push(id);
            }
        } else if !self.group.contains(&id) || self.group.len() < 2 {
            self.group.clear();
            self.drag = Drag::Tab(i);
            self.capture();
        }
        self.show_sheet(i);
    }
    pub fn mv(&mut self, x: i32, y: i32) {
        let l = self.lay;
        if self.drag == Drag::None {
            return self.hover(x, y);
        }
        let a = self.cell_at(x.clamp(l.cells.x, l.cells.right() - 1), y.clamp(l.cells.y, l.cells.bottom() - 1));
        match self.drag.clone() {
            Drag::Select(k) => {
                let e = match k {
                    1 => (a.0, MAX_COL),
                    2 => (MAX_ROW, a.1),
                    _ => a,
                };
                if self.v().end != e {
                    self.v().end = e;
                    self.stretch(k == 0);
                }
            }
            Drag::Point => {
                if DEPTH.with(|d| d.get()) > 0 {
                    if let Some(g) = self.ghost {
                        let s = self.v().anchor;
                        let _ = s;
                        // 起点は最初に押したセル
                        let o = self.note.unwrap_or((g.r1, g.c1));
                        self.note = Some(o);
                        self.pick(o, a);
                    }
                } else if let Some(p) = self.ed.as_ref().and_then(|e| e.point.clone()) {
                    let b = (if p.b.0 == MAX_ROW && p.a.0 == 0 { MAX_ROW } else { a.0 }, if p.b.1 == MAX_COL && p.a.1 == 0 { MAX_COL } else { a.1 });
                    if b != p.b {
                        self.point(p.a, b);
                    }
                }
            }
            Drag::Fill(g) => {
                // はみ出しの大きいほうの向きへ伸ばす
                let (dn, up) = (a.0 as i64 - g.r2 as i64, g.r1 as i64 - a.0 as i64);
                let (rt, lf) = (a.1 as i64 - g.c2 as i64, g.c1 as i64 - a.1 as i64);
                let m = [dn, up, rt, lf].into_iter().max().unwrap_or(0);
                let mut n = g;
                if m > 0 {
                    if m == dn {
                        n.r2 = a.0;
                    } else if m == rt {
                        n.c2 = a.1;
                    } else if m == up {
                        n.r1 = a.0;
                    } else {
                        n.c1 = a.1;
                    }
                } else if g.has(a.0, a.1) && (a.0 < g.r2 || a.1 < g.c2) {
                    // 内側へ戻すと、外れた部分を消す
                    if g.r2 - a.0 >= (g.c2 - a.1) as u32 {
                        n.r2 = a.0;
                    } else {
                        n.c2 = a.1;
                    }
                }
                if self.ghost != Some(n) {
                    self.ghost = Some(n);
                    self.redraw();
                }
            }
            Drag::Move(g, o) => {
                let dr = (a.0 as i64 - o.0 as i64).clamp(-(g.r1 as i64), (MAX_ROW - g.r2) as i64);
                let dc = (a.1 as i64 - o.1 as i64).clamp(-(g.c1 as i64), (MAX_COL - g.c2) as i64);
                let n = Range { r1: (g.r1 as i64 + dr) as u32, r2: (g.r2 as i64 + dr) as u32, c1: (g.c1 as i64 + dc) as u16, c2: (g.c2 as i64 + dc) as u16, ..g };
                if self.ghost != Some(n) {
                    self.ghost = Some(n);
                    self.redraw();
                }
            }
            Drag::Col(c, x0, w) => {
                let z = self.geo().0.z;
                let px = ((w + x - x0).max(0) as f32 / z).round();
                self.msg = karusheet::tf!("幅: {0} ({1} ピクセル)", px_width(px), format!("{:.0}", px));
                self.size_preview(Some(c), None, px);
            }
            Drag::Row(rw, y0, h) => {
                let z = self.geo().0.z;
                let px = ((h + y - y0).max(0) as f32 / z).round();
                self.msg = karusheet::tf!("高さ: {0} ({1} ピクセル)", px * 0.75, format!("{:.0}", px));
                self.size_preview(None, Some(rw), px);
            }
            Drag::Obj(i, k, p, o) => {
                if (x - p.0).abs() + (y - p.1).abs() > 2 {
                    self.move_obj(i, k, x - p.0, y - p.1, o);
                }
            }
            Drag::Draw(..) => self.redraw(),
            Drag::VBar(y0, t) => {
                let n = self.extent().0;
                let h = self.thumbs().0.h;
                let d = (y - y0) as f64 / (self.lay.vbar.h - h).max(1) as f64 * n as f64;
                self.scroll_to(Some((t as f64 + d).clamp(0.0, MAX_ROW as f64) as u32), None);
            }
            Drag::HBar(x0, t) => {
                let n = self.extent().1;
                let w = self.thumbs().1.w;
                let d = (x - x0) as f64 / (self.lay.hbar.w - w).max(1) as f64 * n as f64;
                self.scroll_to(None, Some((t as f64 + d).clamp(0.0, MAX_COL as f64) as u16));
            }
            Drag::Tab(_) => unsafe {
                SetCursor(LoadCursorW(null_mut(), IDC_SIZEWE));
            },
            Drag::Zoom => {
                let q = self.zoom_bar;
                self.set_zoom(zoom_from((x - q.x) as f32 / q.w.max(1) as f32));
            }
            Drag::None => {}
        }
    }
    fn scroll_to(&mut self, rw: Option<u32>, c: Option<u16>) {
        let (g, _) = self.geo();
        let (_, _, f) = self.bounds();
        let v = self.v();
        if let Some(r) = rw {
            v.top.0 = g.rows.shown(r.max(f.0));
        }
        if let Some(c) = c {
            v.top.1 = g.cols.shown(c.max(f.1) as u32) as u16;
        }
        self.layout();
        self.redraw();
    }
    /// 幅・高さを変えている間の見た目（確定は離したとき）
    fn size_preview(&mut self, c: Option<u16>, rw: Option<u32>, px: f32) {
        let si = self.si();
        let s = self.b.sheet_mut(si);
        if let Some(c) = c {
            let i = s.col_mut(c);
            (i.auto, i.width, i.hidden) = (false, Some(px_width(px)), px < 1.0);
        }
        if let Some(r) = rw {
            let i = s.row_mut(r);
            (i.height, i.custom, i.hidden) = (Some(px * 0.75), true, px < 1.0);
        }
        self.layout();
        self.redraw();
    }
    fn move_obj(&mut self, i: usize, k: u8, dx: i32, dy: i32, o: (f64, f64, f32, f32)) {
        let (g, _) = self.geo();
        let z = g.z as f64;
        let (dx, dy) = (dx as f64 / z, dy as f64 / z);
        let (mut x, mut y, mut w, mut h) = (o.0, o.1, o.2 as f64, o.3 as f64);
        if k == 8 {
            x += dx;
            y += dy;
        } else {
            let (l, t) = (matches!(k, 0 | 6 | 7), matches!(k, 0..=2));
            if matches!(k, 0 | 2 | 3 | 4 | 6 | 7) {
                w += if l { -dx } else { dx };
            }
            if !matches!(k, 3 | 7) {
                h += if t { -dy } else { dy };
            }
            // 画像の角は縦横の比を保つ（Shift でほかの図形も）
            let keep = matches!(self.sh().objs[i].kind, ObjKind::Image(..)) != down_key(VK_SHIFT);
            if k.is_multiple_of(2) && keep {
                h = w * o.3 as f64 / o.2 as f64;
            }
            (w, h) = (w.max(8.0), h.max(8.0));
            if l {
                x = o.0 + o.2 as f64 - w;
            }
            if t {
                y = o.1 + o.3 as f64 - h;
            }
        }
        self.put_obj(i, x.max(0.0), y.max(0.0), w as f32, h as f32);
        self.redraw();
    }
    /// シート上の位置（100% の px）で図形を置く
    pub fn put_obj(&mut self, i: usize, x: f64, y: f64, w: f32, h: f32) {
        let (g, _) = self.geo();
        let z = g.z as f64;
        let (px, py) = ((x * z).round() as i64, (y * z).round() as i64);
        let (c, rw) = (g.cols.at(px), g.rows.at(py));
        let si = self.si();
        let o = Rc::make_mut(&mut self.b.sheet_mut(si).objs[i]);
        (o.c, o.r, o.w, o.h) = (c as u16, rw, w, h);
        o.dx = ((px - g.cols.pos(c)) as f64 / z) as f32;
        o.dy = ((py - g.rows.pos(rw)) as f64 / z) as f32;
    }
    pub fn up(&mut self, x: i32, y: i32) {
        let d = std::mem::replace(&mut self.drag, Drag::None);
        unsafe {
            KillTimer(self.w, TIMER_SCROLL);
            ReleaseCapture();
        }
        let ghost = self.ghost.take();
        let si = self.si();
        match d {
            Drag::Select(_) => {
                self.sync_bar();
                if let Some((c, keep)) = self.brush.clone() {
                    let mut g = self.sel();
                    if g.is_cell() {
                        (g.r2, g.c2) = ((g.r1 + c.g.r2 - c.g.r1).min(MAX_ROW), (g.c1 + c.g.c2 - c.g.c1).min(MAX_COL));
                    }
                    self.edit(i18n::t("書式のコピー"), |b| b.paste(si, g, &c, PasteOpt { what: What::Formats, ..Default::default() }));
                    if !keep {
                        self.brush = None;
                    }
                    return self.redraw();
                }
                let g = self.sel();
                let a = self.act();
                let s = self.sh().clone();
                if g.is_cell() && !down_key(VK_CONTROL) && !down_key(VK_SHIFT) && self.sels().len() == 1 {
                    if let Some(t) = s.links.get(&a).cloned() {
                        self.follow(&t);
                    } else if let Some(f) = s.get(a.0, a.1).and_then(|x| x.f.clone()) {
                        if let karusheet::formula::Expr::Func(k, v) = &f.ast {
                            if karusheet::funcs::all()[*k as usize].name == "HYPERLINK" && !v.is_empty() {
                                let t = self.b.eval_at(&Formula { ast: v[0].clone(), ..(*f).clone() }, s.id, a.0, a.1).show();
                                self.follow(&t);
                            }
                        }
                    }
                }
            }
            Drag::Point => {
                self.note = None;
                if DEPTH.with(|d| d.get()) > 0 {
                    unsafe { SetFocus(PICK.with(|p| p.get())) };
                }
            }
            Drag::Fill(g) => {
                let Some(n) = ghost.filter(|n| *n != g) else { return self.redraw() };
                if g.union(&n) == g {
                    // 縮めた分を消す
                    let del = if n.r2 < g.r2 { Range { r1: n.r2 + 1, ..g } } else { Range { c1: n.c2 + 1, ..g } };
                    self.edit(i18n::t("クリア"), |b| b.clear(si, del, true, false, false, false));
                } else {
                    let copy = down_key(VK_CONTROL);
                    let one = g.is_cell()
                        && matches!(self.sh().val(g.r1, g.c1), Value::Num(_))
                        && self.sh().get(g.r1, g.c1).is_some_and(|x| x.f.is_none() && !karusheet::numfmt::is_date(&self.b.styles.get(x.s).fmt));
                    // 数値1つは Ctrl を押すと連続、ほかは Ctrl でコピー
                    let mode = if copy == one {
                        if one {
                            Fill::Series
                        } else {
                            Fill::Auto
                        }
                    } else if copy {
                        Fill::Copy
                    } else {
                        Fill::Auto
                    };
                    if self.edit(i18n::t("オートフィル"), |b| b.fill(si, g, n, mode)).is_some() {
                        self.select(n);
                        self.fill_options(g, n);
                        return;
                    }
                }
                self.select(n);
            }
            Drag::Move(g, _) => {
                let Some(n) = ghost.filter(|n| *n != g) else { return self.redraw() };
                let copy = down_key(VK_CONTROL);
                let s = self.sh().clone();
                let full = s.iter(n).any(|(r, c, x)| x.has_content() && !g.has(r, c));
                if full && ask(self.w, i18n::t("既にデータがあります。置き換えますか?"), false) != Some(true) {
                    return self.redraw();
                }
                if self
                    .edit(if copy { i18n::t("コピー") } else { i18n::t("移動") }, |b| {
                        let c = b.copy(si, g, !copy);
                        b.paste(si, n, &c, Default::default())
                    })
                    .is_some()
                {
                    self.select(n);
                }
            }
            Drag::Col(c, x0, w) => {
                self.msg.clear();
                let z = self.geo().0.z;
                let px = ((w + x - x0).max(0) as f32 / z).round();
                let old = w as f32 / z;
                self.size_preview(Some(c), None, old.round());
                if x == x0 {
                    return;
                }
                let v = self.full_cols(c);
                self.edit(i18n::t("列の幅"), |b| {
                    for c in v {
                        let i = b.sheet_mut(si).col_mut(c);
                        (i.auto, i.width, i.hidden) = (false, Some(px_width(px).max(0.0)), px < 1.0);
                    }
                    Ok(())
                });
            }
            Drag::Row(rw, y0, h) => {
                self.msg.clear();
                let z = self.geo().0.z;
                let px = ((h + y - y0).max(0) as f32 / z).round();
                if y == y0 {
                    return;
                }
                self.size_preview(None, Some(rw), (h as f32 / z).round());
                let v: Vec<u32> = self.sels().iter().find(|g| g.c1 == 0 && g.c2 == MAX_COL && g.r1 <= rw && rw <= g.r2).map_or(vec![rw], |g| (g.r1..=g.r2.min(g.r1 + 100_000)).collect());
                self.edit(i18n::t("行の高さ"), |b| {
                    for r in v {
                        let i = b.sheet_mut(si).row_mut(r);
                        (i.height, i.custom, i.hidden) = (Some((px * 0.75).min(409.5)), true, px < 1.0);
                    }
                    Ok(())
                });
            }
            Drag::Obj(i, _, p, o) => {
                if (x - p.0).abs() + (y - p.1).abs() > 2 {
                    // 元の位置に戻してから、1つの操作として記録する
                    let to = self.sh().objs[i].clone();
                    self.put_obj(i, o.0, o.1, o.2, o.3);
                    self.edit(i18n::t("図形の移動"), |b| {
                        b.sheet_mut(si).objs[i] = to;
                        Ok(())
                    });
                    self.obj = Some(i);
                    self.moved();
                }
            }
            Drag::Draw(k, p) => {
                self.draw_shape = None;
                let z = self.geo().0.z;
                let (w, h) = ((x - p.0).abs() as f32 / z, (y - p.1).abs() as f32 / z);
                let (w, h) = if w < 5.0 && h < 5.0 { (140.0, 80.0) } else { (w.max(5.0), h.max(5.0)) };
                self.add_obj(ObjKind::Shape(super::cmd::new_shape(k)), Some((x.min(p.0), y.min(p.1))), w, h);
                if k == 11 {
                    self.run("stext");
                }
            }
            Drag::Tab(i) => {
                let to = self.tab_rects.iter().find(|t| t.0.has(x, y) && t.1 != usize::MAX).map(|t| t.1).filter(|t| *t != i);
                if let Some(t) = to {
                    let id = self.b.sheets[i].id;
                    if down_key(VK_CONTROL) {
                        self.edit(i18n::t("シートのコピー"), |b| b.copy_sheet(i, t));
                    } else {
                        self.edit(i18n::t("シートの移動"), |b| b.move_sheet(i, t));
                        if let Some(p) = self.b.pos(id) {
                            self.show_sheet(p);
                        }
                    }
                }
            }
            _ => {}
        }
        self.redraw();
    }
    pub fn full_cols(&mut self, c: u16) -> Vec<u16> {
        self.sels().iter().find(|g| g.r1 == 0 && g.r2 == MAX_ROW && g.c1 <= c && c <= g.c2).map_or(vec![c], |g| (g.c1..=g.c2).collect())
    }
    /// 列の幅を中身に合わせる
    pub fn fit_cols(&mut self, c: u16) {
        let v = self.full_cols(c);
        self.fit_col_list(v, None);
    }
    pub fn fit_col_list(&mut self, v: Vec<u16>, rows: Option<(u32, u32)>) {
        let (geo, stats) = self.geo();
        let s = self.sh().clone();
        let n = s.cols.len() as u16;
        let w: Vec<(u16, Option<f32>)> =
            self.with_dc(|g, b| v.iter().filter(|c| **c < n || s.col_hidden(**c)).map(|c| (*c, Painter { b, s: &s, geo: &geo, g, stats: &stats, lw: 1.0, grid: false }.fit_col(*c, rows))).collect());
        let si = self.si();
        self.edit(i18n::t("列の幅の自動調整"), |b| {
            for (c, w) in w {
                let i = b.sheet_mut(si).col_mut(c);
                i.hidden = false;
                if let Some(w) = w {
                    (i.width, i.auto) = (Some(px_width(w)), true);
                }
            }
            Ok(())
        });
    }
    /// ■ のダブルクリック: 隣の列の長さまで下へ埋める
    fn fill_down(&mut self, g: Range) {
        let s = self.sh().clone();
        let has = |r: u32, c: u16| s.get(r, c).is_some_and(|x| x.has_content() || x.spill);
        let side = [g.c1.checked_sub(1), (g.c2 < MAX_COL).then(|| g.c2 + 1)].into_iter().flatten().find(|c| g.r2 < MAX_ROW && has(g.r2 + 1, *c));
        if let Some(c) = side {
            let mut e = g.r2;
            while e < MAX_ROW && has(e + 1, c) {
                e += 1;
            }
            let (n, si) = (Range { r2: e, ..g }, self.si());
            if self.edit(i18n::t("オートフィル"), |b| b.fill(si, g, n, Fill::Auto)).is_some() {
                self.select(n);
            }
        }
    }
    fn edge_jump(&mut self, x: i32, y: i32, g: Range, shift: bool) {
        let q = self.rect_of(&g);
        let d = [(y - q.y).abs(), (y - q.bottom()).abs(), (x - q.x).abs(), (x - q.right()).abs()];
        let k = (0..4).min_by_key(|i| d[*i]).unwrap_or(0);
        let (dr, dc) = [(-1, 0), (1, 0), (0, -1), (0, 1)][k];
        self.arrow(dr, dc, shift, true);
    }
    fn hover(&mut self, x: i32, y: i32) {
        let l = self.lay;
        let mut id = String::new();
        let mut tip = String::new();
        if DEPTH.with(|d| d.get()) == 0 {
            if let Some((i, it, _)) = self.action_hit(x, y) {
                id = i;
                tip = i18n::t(it.tip).into();
            } else if l.tabs.has(x, y) {
                if let Some((i, _)) = self.quick().into_iter().find(|q| q.1.has(x, y)) {
                    id = i.into();
                    let last = |v: &[karusheet::book::Snap], d: &str| v.last().map_or(d.to_string(), |s| format!("{d}: {}", s.label));
                    tip = match i {
                        "save" => i18n::t("上書き保存 (Ctrl+S)").into(),
                        "undo" => last(&self.b.undo, i18n::t("元に戻す (Ctrl+Z)")),
                        "redo" => last(&self.b.redo, i18n::t("やり直し (Ctrl+Y)")),
                        _ => String::new(),
                    };
                }
            } else if l.ribbon.has(x, y) {
                if let Some((i, it, _)) = self.ribbon().hit(x, y) {
                    id = i;
                    tip = i18n::t(it.tip).into();
                }
            } else if l.vbar.has(x, y) {
                id = "vbar".into();
            } else if l.sheets.has(x, y) {
                if x >= l.hbar.x {
                    id = "hbar".into();
                } else if self.tab_rects.iter().any(|t| t.1 == usize::MAX && t.0.has(x, y)) {
                    id = "addsheet".into();
                    tip = i18n::t("新しいシート (Shift+F11)").into();
                }
            }
            let a = self.cell_at(x, y);
            let s = self.sh().clone();
            let k = (l.cells.has(x, y) && self.obj_at(x, y).is_none()).then(|| s.merge_at(a.0, a.1).map_or(a, |m| (m.r1, m.c1)));
            let n = k.filter(|k| s.notes.contains_key(k));
            if n != self.note {
                self.note = n;
                self.redraw();
            }
            if let Some(k) = k {
                if let Some(t) = s.links.get(&k) {
                    tip = karusheet::tf!("{0}\nクリックで開きます。セルを選ぶには Ctrl を押しながらクリックします。", t);
                } else if n.is_none() {
                    tip = match self.b.warn_at(&s, k.0, k.1) {
                        1 => i18n::t("数値が文字列として保存されています").into(),
                        2 => i18n::t("周りのセルと数式が違います").into(),
                        _ => String::new(),
                    };
                    if let (Some(Value::Err(e)), true) = (s.get(k.0, k.1).map(|x| &x.v), tip.is_empty()) {
                        tip = err_help(*e).into();
                    }
                }
            }
        }
        if id != self.hot {
            self.hot = id;
            self.redraw();
        }
        self.set_tip(&tip);
        let mut t = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: self.w, dwHoverTime: 0 };
        unsafe { TrackMouseEvent(&mut t) };
    }
    pub fn init_tip(&self) {
        unsafe {
            let t = self.tip_info(null_mut());
            SendMessageW(self.tip, TTM_ADDTOOLW, 0, &t as *const _ as isize);
            SendMessageW(self.tip, TTM_SETMAXTIPWIDTH, 0, 420);
            SendMessageW(self.tip, TTM_SETDELAYTIME, TTDT_INITIAL as usize, 500);
        }
    }
    fn tip_info(&self, p: *mut u16) -> TTTOOLINFOW {
        let mut t: TTTOOLINFOW = unsafe { std::mem::zeroed() };
        t.cbSize = std::mem::size_of::<TTTOOLINFOW>() as u32;
        t.uFlags = TTF_SUBCLASS | TTF_IDISHWND;
        t.hwnd = self.w;
        t.uId = self.w as usize;
        t.lpszText = p;
        t
    }
    fn set_tip(&self, s: &str) {
        thread_local!(static LAST: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) });
        LAST.with(|l| {
            if *l.borrow() != s {
                *l.borrow_mut() = s.into();
                let mut w = wide(s);
                unsafe {
                    SendMessageW(self.tip, TTM_POP, 0, 0);
                    SendMessageW(self.tip, TTM_UPDATETIPTEXTW, 0, &self.tip_info(w.as_mut_ptr()) as *const _ as isize);
                }
            }
        });
    }
    pub fn on_wheel(&mut self, d: i32, ctrl: bool, shift: bool, horz: bool, sx: i32, sy: i32) {
        if DEPTH.with(|d| d.get()) > 0 {
            return;
        }
        let mut p = POINT { x: sx, y: sy };
        unsafe { ScreenToClient(self.w, &mut p) };
        if self.lay.ribbon.has(p.x, p.y) {
            self.rscroll = (self.rscroll - d).max(0);
            self.rib = None;
            return self.redraw();
        }
        if ctrl {
            let z = self.sh().zoom as i32;
            return self.set_zoom((z + if d > 0 { 10 } else { -10 }).clamp(10, 400) as u16);
        }
        self.wheel += d;
        let n = self.wheel / 40;
        self.wheel -= n * 40;
        // 分割した上（左）の区画の上では、その区画だけを動かす
        let (_, (fh, fw), _) = self.bounds();
        let c = self.lay.cells;
        let sideways = horz || shift;
        if n != 0 && self.v().split.is_some() && ((!sideways && p.y < c.y + fh) || (sideways && p.x < c.x + fw)) {
            let (g, _) = self.geo();
            let v = self.v();
            let mut s = v.stop;
            let k = if horz { n } else { -n };
            for _ in 0..k.abs() {
                if sideways {
                    s.1 = g.cols.step(s.1 as u32, k > 0) as u16;
                } else {
                    s.0 = g.rows.step(s.0, k > 0);
                }
            }
            v.stop = s;
            return self.redraw();
        }
        if n != 0 {
            if horz {
                self.scroll(0, n);
            } else if shift {
                self.scroll(0, -n);
            } else {
                self.scroll(-n, 0);
            }
        }
    }
    pub fn set_zoom(&mut self, z: u16) {
        let z = z.clamp(10, 400);
        if z != self.sh().zoom {
            self.view_set(|s| s.zoom = z);
        }
    }
    pub fn timer(&mut self, id: usize) {
        match id {
            TIMER_ANT => {
                if self.clip.is_none() {
                    unsafe { KillTimer(self.w, TIMER_ANT) };
                } else {
                    self.ant += 2;
                    self.redraw();
                }
            }
            TIMER_SAVE => self.backup(),
            // AI の close: 返事を送り終えてから閉じる
            super::ai::TIMER_AI_CLOSE => unsafe {
                KillTimer(self.w, id);
                PostMessageW(self.w, WM_CLOSE, 0, 0);
            },
            TIMER_SCROLL => {
                // 表の外まで引っぱったら、その向きへ送る
                if matches!(self.drag, Drag::Select(_) | Drag::Point | Drag::Fill(_) | Drag::Move(..)) {
                    let Some((x, y)) = self.mouse() else { return };
                    let c = self.lay.cells;
                    let f = |p: i32, a: i32, b: i32| {
                        if p < a {
                            -1 - (a - p) / 40
                        } else if p >= b {
                            1 + (p - b) / 40
                        } else {
                            0
                        }
                    };
                    let k = if let Drag::Select(k) = self.drag { k } else { 0 };
                    let (dr, dc) = (if k == 2 { 0 } else { f(y, c.y, c.bottom()) }, if k == 1 { 0 } else { f(x, c.x, c.right()) });
                    if (dr, dc) != (0, 0) {
                        self.scroll(dr, dc);
                        self.mv(x, y);
                    }
                }
            }
            _ => {}
        }
    }

    // ───── キーボード ─────
    /// 1つ隣の見えるセル（結合セルは飛び越える）
    pub fn step(&mut self, p: (u32, u16), dr: i32, dc: i32) -> (u32, u16) {
        let (g, _) = self.geo();
        let s = self.sh().clone();
        let m = s.merge_at(p.0, p.1);
        let (mut rw, mut c) = p;
        if let Some(m) = m {
            if dr > 0 {
                rw = m.r2;
            }
            if dc > 0 {
                c = m.c2;
            }
            if dr < 0 {
                rw = m.r1;
            }
            if dc < 0 {
                c = m.c1;
            }
        }
        for _ in 0..dr.abs() {
            rw = g.rows.step(rw, dr > 0);
        }
        for _ in 0..dc.abs() {
            c = g.cols.step(c as u32, dc > 0) as u16;
        }
        (rw, c)
    }
    /// データの端まで（Ctrl+矢印）
    pub fn jump(&mut self, p: (u32, u16), dr: i32, dc: i32) -> (u32, u16) {
        let s = self.sh().clone();
        let full = |r: u32, c: u16| s.get(r, c).is_some_and(|x| !x.v.is_empty() || x.f.is_some());
        let next = |p: (u32, u16)| {
            let (r, c) = (p.0 as i64 + dr as i64, p.1 as i64 + dc as i64);
            ((0..=MAX_ROW as i64).contains(&r) && (0..=MAX_COL as i64).contains(&c)).then_some((r as u32, c as u16))
        };
        let Some(mut q) = next(p) else { return p };
        let u = s.used().unwrap_or((0, 0));
        if full(p.0, p.1) && full(q.0, q.1) {
            while let Some(n) = next(q).filter(|n| full(n.0, n.1)) {
                q = n;
            }
            return q;
        }
        while !full(q.0, q.1) {
            // 使っている範囲の外は、一気に端まで
            if dr > 0 && (q.0 > u.0 || q.1 > u.1) {
                return (MAX_ROW, q.1);
            }
            if dc > 0 && (q.1 > u.1 || q.0 > u.0) {
                return (q.0, MAX_COL);
            }
            match next(q) {
                Some(n) => q = n,
                None => return q,
            }
        }
        q
    }
    pub fn arrow(&mut self, dr: i32, dc: i32, shift: bool, ctrl: bool) {
        self.tab_col = None;
        if let Some(i) = self.obj {
            // 図形は矢印で少しずつ動かす
            let o = self.sh().objs[i].clone();
            let (g, _) = self.geo();
            let z = g.z as f64;
            let (x, y) = (g.cols.pos(o.c as u32) as f64 / z + o.dx as f64, g.rows.pos(o.r) as f64 / z + o.dy as f64);
            let before = self.b.snap(i18n::t("図形の移動"));
            self.put_obj(i, (x + dc as f64 * 2.0).max(0.0), (y + dr as f64 * 2.0).max(0.0), o.w, o.h);
            self.b.commit(before);
            return self.redraw();
        }
        let ctrl = ctrl || std::mem::take(&mut self.end_mode);
        if shift || self.ext_mode {
            let s = self.sh().clone();
            let e = self.v().end;
            // 結合セルでも必ず広がる（縮む）まで進める
            let mut n = if ctrl { self.jump(e, dr, dc) } else { self.step(e, dr, dc) };
            let before = self.sel();
            loop {
                let a = self.v().anchor;
                let g = s.expand(Range::new(s.id, a.0.min(n.0), a.1.min(n.1), a.0.max(n.0), a.1.max(n.1)));
                let m = self.step(n, dr, dc);
                if g != before || m == n || ctrl {
                    break;
                }
                n = m;
            }
            self.v().end = n;
            self.stretch(true);
            self.reveal(n.0, n.1);
            self.layout();
            return self.redraw();
        }
        let a = self.act();
        let n = if ctrl { self.jump(a, dr, dc) } else { self.step(a, dr, dc) };
        self.go_merged(n);
    }
    pub fn go_merged(&mut self, n: (u32, u16)) {
        let m = self.sh().merge_at(n.0, n.1);
        let n = m.map_or(n, |m| (m.r1, m.c1));
        self.go(n.0, n.1);
    }
    /// Enter と Tab。範囲を選んでいれば、その中を順に進む
    pub fn advance(&mut self, dr: i32, dc: i32) {
        let sel = self.sels();
        let a = self.act();
        let s = self.sh().clone();
        let one = sel.len() == 1 && (sel[0].is_cell() || s.merge_at(a.0, a.1) == Some(sel[0]));
        if one {
            let col = self.tab_col;
            let mut n = self.step(a, dr, dc);
            if dr > 0 {
                if let Some(c) = col {
                    n.1 = c;
                }
            }
            self.go_merged(n);
            if dc != 0 {
                self.tab_col = Some(col.unwrap_or(a.1));
            }
            return;
        }
        // 複数の範囲をまたいで進む
        let mut k = sel.iter().position(|g| g.has(a.0, a.1)).unwrap_or(0);
        let g = sel[k];
        let (mut rw, mut c) = (a.0 as i64 + dr as i64, a.1 as i64 + dc as i64);
        if rw > g.r2 as i64 {
            (rw, c) = (g.r1 as i64, c + 1);
        } else if rw < g.r1 as i64 {
            (rw, c) = (g.r2 as i64, c - 1);
        }
        if c > g.c2 as i64 {
            (c, rw) = (g.c1 as i64, if dc != 0 { rw + 1 } else { rw });
        } else if c < g.c1 as i64 {
            (c, rw) = (g.c2 as i64, if dc != 0 { rw - 1 } else { rw });
        }
        let fwd = dr + dc > 0;
        if rw > g.r2 as i64 || (dr != 0 && fwd && c == g.c1 as i64 && rw == g.r1 as i64 && a.1 == g.c2 && a.0 == g.r2) {
            k = (k + 1) % sel.len();
            (rw, c) = (sel[k].r1 as i64, sel[k].c1 as i64);
        } else if rw < g.r1 as i64 {
            k = (k + sel.len() - 1) % sel.len();
            (rw, c) = (sel[k].r2 as i64, sel[k].c2 as i64);
        }
        let n = (rw as u32, c as u16);
        self.v().act = n;
        self.reveal(n.0, n.1);
        self.layout();
        self.moved();
    }
    /// メッセージを配る前の処理。扱ったら true
    pub fn pre(&mut self, m: &MSG) -> bool {
        let ours = m.hwnd == self.edit || m.hwnd == self.bar || m.hwnd == self.name || m.hwnd == self.cmd || m.hwnd == self.w;
        if !ours {
            return false;
        }
        match m.message {
            WM_KEYDOWN | WM_SYSKEYDOWN => self.on_key(m.wParam as u16, m.message == WM_SYSKEYDOWN, m.hwnd),
            WM_CHAR if m.hwnd == self.edit && self.ed.is_none() => {
                let c = m.wParam as u32;
                if c < 32 || c == 127 {
                    return true;
                }
                if self.obj.is_some() {
                    return true;
                }
                // 最初の1文字で編集を始め、文字そのものは入力欄に任せる
                !self.begin(Some(""), false)
            }
            _ => false,
        }
    }
    fn on_key(&mut self, k: u16, alt: bool, h: HWND) -> bool {
        let (shift, ctrl) = (down_key(VK_SHIFT), down_key(VK_CONTROL));
        if h == self.cmd {
            return self.pal_key(k);
        }
        if alt && k == VK_Q {
            self.pal_open();
            return true;
        }
        if h == self.name {
            match k {
                VK_RETURN => {
                    let t = get_text(self.name);
                    self.focus();
                    self.goto_text(&t, true);
                }
                VK_ESCAPE => {
                    self.focus();
                    self.sync_bar();
                }
                _ => return false,
            }
            return true;
        }
        if self.ed.is_some() {
            return self.edit_key(k, alt, shift, ctrl);
        }
        let dir = match k {
            VK_UP => Some((-1, 0)),
            VK_DOWN => Some((1, 0)),
            VK_LEFT => Some((0, -1)),
            VK_RIGHT => Some((0, 1)),
            _ => None,
        };
        if alt {
            let id = match k {
                VK_DOWN => return self.alt_down(),
                VK_RIGHT if shift => "group",
                VK_LEFT if shift => "ungroup",
                VK_F8 | VK_F11 => return true,
                VK_F1 => "chart:0",
                VK_F5 => "refresh",
                VK_OEM_PLUS | VK_OEM_MINUS if k == VK_OEM_MINUS && shift => "sum",
                VK_OEM_1 | VK_OEM_PLUS if shift || k == VK_OEM_PLUS => "sum",
                VK_OEM_7 => "styles",
                VK_RETURN => {
                    // 直前の操作の繰り返し
                    return true;
                }
                _ => return false,
            };
            self.run(id);
            return true;
        }
        if let Some((dr, dc)) = dir {
            if unsafe { GetKeyState(VK_SCROLL as i32) } & 1 != 0 && !shift && !ctrl {
                self.scroll(dr, dc);
            } else {
                self.arrow(dr, dc, shift, ctrl);
            }
            return true;
        }
        let page = |a: &mut App| {
            let p = a.panes();
            p.last().map_or((10, 5), |p| ((p.rg.r2 - p.rg.r1).max(1) as i32, (p.rg.c2 - p.rg.c1).max(1) as i32))
        };
        match k {
            VK_PRIOR | VK_NEXT => {
                let d = if k == VK_NEXT { 1 } else { -1 };
                if ctrl {
                    return self.next_sheet(d);
                }
                let n = page(self).0;
                self.scroll(d * n, 0);
                self.arrow(d * n, 0, shift, false);
            }
            VK_HOME => {
                let f = self.sh().freeze;
                let a = if shift { self.v().end } else { self.act() };
                let n = if ctrl { (f.0, f.1) } else { (a.0, f.1) };
                self.to(n, shift);
            }
            VK_END if ctrl => {
                let u = self.sh().used().unwrap_or((0, 0));
                self.to(u, shift);
            }
            VK_END => {
                self.end_mode = !self.end_mode;
                self.redraw();
            }
            VK_RETURN if self.obj.is_some() => self.run("cedit"),
            VK_RETURN if ctrl => {}
            VK_RETURN => self.advance(if shift { -1 } else { 1 }, 0),
            VK_TAB if ctrl => return true,
            VK_TAB => {
                if let Some(i) = self.obj {
                    let n = self.sh().objs.len();
                    self.obj = Some((i + if shift { n - 1 } else { 1 }) % n);
                    self.moved();
                } else {
                    // 表の最後のセルなら、行を増やす
                    let a = self.act();
                    let t = self.sh().table_at(a.0, a.1).cloned();
                    if let Some(t) = t.filter(|t| !shift && a == (t.data().r2, t.range.c2) && self.sel().is_cell()) {
                        let (si, g) = (self.si(), Range { r1: t.data().r2, r2: t.data().r2, ..t.range });
                        let ok = self.edit(i18n::t("テーブルの行の追加"), |b| {
                            let below = Range { r1: g.r1 + 1, r2: g.r1 + 1, ..g };
                            b.shift(si, below, true, true)?;
                            let i = b.sheets[si].tables.iter().position(|x| x.id == t.id).ok_or("")?;
                            let x = Rc::make_mut(&mut b.sheet_mut(si).tables[i]);
                            if x.range.r2 == t.range.r2 {
                                x.range.r2 += 1;
                            }
                            if let Some(f) = &mut x.filter {
                                f.range.r2 = f.range.r2.max(below.r2);
                            }
                            let c = b.copy(si, g, false);
                            b.paste(si, below, &c, PasteOpt { what: What::Formats, ..Default::default() })?;
                            for (k, col) in t.cols.iter().enumerate() {
                                if let Some(f) = &col.calc {
                                    b.sheet_mut(si).cell_mut(below.r1, g.c1 + k as u16).f = Some(f.clone());
                                }
                            }
                            Ok(())
                        });
                        if ok.is_some() {
                            self.go(a.0 + 1, t.range.c1);
                        }
                    } else {
                        self.advance(0, if shift { -1 } else { 1 });
                    }
                }
            }
            VK_ESCAPE => {
                self.clip_cancel();
                self.brush = None;
                self.draw_shape = None;
                self.ext_mode = false;
                self.end_mode = false;
                self.obj = None;
                self.moved();
            }
            VK_BACK if self.obj.is_none() => {
                self.begin(Some(""), false);
            }
            VK_DELETE | VK_BACK => self.run(if self.obj.is_some() {
                "delobj"
            } else if ctrl {
                "clearall"
            } else {
                "clearc"
            }),
            VK_SPACE if ctrl && shift => self.select_all(),
            VK_SPACE if ctrl => {
                let g = self.sel();
                self.widen(Range { r1: 0, r2: MAX_ROW, ..g });
            }
            VK_SPACE if shift => {
                let g = self.sel();
                self.widen(Range { c1: 0, c2: MAX_COL, ..g });
            }
            VK_F8 => {
                self.ext_mode = !self.ext_mode;
                self.redraw();
            }
            VK_F2 if !shift => {
                if self.obj.is_some() {
                    self.run("stext");
                } else {
                    self.begin(None, true);
                }
            }
            VK_F4 | VK_Y if (k == VK_F4) != ctrl => {
                if k == VK_Y && !self.b.redo.is_empty() {
                    self.undo(true);
                } else {
                    let c = self.last_cmd.clone();
                    if !c.is_empty() {
                        self.run(&c);
                    }
                }
            }
            VK_APPS => self.key_menu(),
            VK_F10 if shift => self.key_menu(),
            _ => {
                let id = match (ctrl, shift, k) {
                    (true, false, VK_C | VK_INSERT) => "copy",
                    (true, false, VK_X) => "cut",
                    (true, false, VK_V) => "paste",
                    (false, true, VK_INSERT) => "paste",
                    (true, true, VK_V) => "pastev",
                    (true, false, VK_Z) => "undo",
                    (true, true, VK_Z) => "redo",
                    (true, false, VK_S) => "save",
                    (true, true, VK_S) | (false, false, VK_F12) => "saveas",
                    (true, false, VK_O) => "open",
                    (true, false, VK_N) => "new",
                    (true, false, VK_W) => "close",
                    (true, false, VK_P) => "preview",
                    (true, false, VK_B | VK_2) => "bold",
                    (true, false, VK_I | VK_3) => "italic",
                    (true, false, VK_U | VK_4) => "under",
                    (true, false, VK_5) => "strike",
                    (true, false, VK_1) => "cells",
                    (true, false, VK_F) => "find",
                    (true, false, VK_H) => "replace",
                    (true, false, VK_G) | (false, false, VK_F5) => "goto",
                    (true, false, VK_K) => "link",
                    (true, false, VK_T | VK_L) => "table",
                    (true, false, VK_D) => "filldown",
                    (true, false, VK_R) => "fillright",
                    (true, false, VK_E) => "flash",
                    (true, false, VK_Q) => "quick",
                    (true, true, VK_L) => "filter",
                    (true, false, VK_9) => "hiderow",
                    (true, true, VK_9) => "showrow",
                    (true, false, VK_0) => "hidecol",
                    (true, true, VK_0) => "showcol",
                    (true, false, VK_8) => "outlinesym",
                    (true, false, VK_6) => "hideobj",
                    (true, true, VK_1) => "comma",
                    (true, true, VK_3) => "fdate",
                    (true, true, VK_4) => "yen",
                    (true, true, VK_5) => "percent",
                    (true, true, VK_6) => "borderbox",
                    (true, true, VK_7 | VK_OEM_102) => "noborder",
                    (true, true, VK_8 | VK_OEM_1) | (true, _, VK_MULTIPLY) => "region",
                    (true, false, VK_A) => "all",
                    // 日本語配列の ; と : は、Excel と同じく日付と時刻
                    (true, false, VK_OEM_PLUS) => "date",
                    (true, false, VK_OEM_1) => "time",
                    (true, true, VK_OEM_PLUS) | (true, _, VK_ADD) => "inscells",
                    (true, _, VK_OEM_MINUS | VK_SUBTRACT) => "delcells",
                    (true, true, VK_OEM_3) => "showf",
                    (true, true, VK_F) => "cells",
                    (true, true, VK_U) => "fbarbig",
                    (true, false, VK_F1) => "full",
                    (true, false, VK_F3) => "names",
                    (true, true, VK_F3) => "namesfrom",
                    (false, false, VK_F3) => "pastename",
                    (false, true, VK_F3) => "fx",
                    (false, true, VK_F2) => "note",
                    (false, true, VK_F5) => "find",
                    (false, true, VK_F4) => "findnext",
                    (false, true, VK_F11) => "addsheet",
                    (false, false, VK_F11) => "chartsheet",
                    (false, _, VK_F9) | (true, _, VK_F9) => "calc",
                    (false, false, VK_F1) => "palette",
                    (true, false, VK_OEM_4) => "selprec",
                    (true, false, VK_OEM_6) => "seldep",
                    (true, false, VK_OEM_PERIOD) => "corner",
                    (true, false, VK_F6 | VK_TAB) => return true,
                    _ => return ctrl,
                };
                self.run(id);
            }
        }
        true
    }
    pub fn to(&mut self, n: (u32, u16), shift: bool) {
        if shift {
            self.v().end = n;
            self.stretch(true);
            self.reveal(n.0, n.1);
            self.layout();
            self.redraw();
        } else {
            self.go_merged(n);
        }
    }
    /// 起点のセルを保ったまま、選択を行全体・列全体などに広げる
    pub fn widen(&mut self, g: Range) {
        let v = self.v();
        let n = v.sel.len() - 1;
        v.sel[n] = g;
        (v.anchor, v.end) = ((g.r1, g.c1), (g.r2, g.c2));
        self.moved();
    }
    pub fn select_all(&mut self) {
        let a = self.act();
        let s = self.sh().clone();
        // 1回目はひとかたまりの表、2回目はシート全体
        let g = s.region(a.0, a.1);
        let g = if self.sel() == g || g.is_cell() { s.all() } else { g };
        let v = self.v();
        v.sel = vec![g];
        (v.anchor, v.end) = ((g.r1, g.c1), (g.r2, g.c2));
        self.moved();
    }
    fn next_sheet(&mut self, d: i32) -> bool {
        let n = self.b.sheets.len() as i32;
        let mut i = self.si() as i32 + d;
        while (0..n).contains(&i) {
            if self.b.sheets[i as usize].state == 0 {
                self.show_sheet(i as usize);
                break;
            }
            i += d;
        }
        true
    }
    fn alt_down(&mut self) -> bool {
        let a = self.act();
        let s = self.sh().clone();
        if let Some(q) = self.dv_button() {
            self.dv_open(q);
        } else if let Some((t, _)) = filter_head(&s, a.0, a.1) {
            let q = btn_rect(self.rect_of(&Range::cell(s.id, a.0, a.1)), self.s);
            self.filter_menu(a.0, a.1, t, q);
        } else {
            self.pick_from_column();
        }
        true
    }
    fn edit_key(&mut self, k: u16, alt: bool, shift: bool, ctrl: bool) -> bool {
        let full = self.ed.as_ref().is_some_and(|e| e.full);
        if alt {
            if k == VK_RETURN {
                let (a, b) = self.caret();
                let w: Vec<u16> = self.ed_text().encode_utf16().collect();
                let t = format!("{}\n{}", String::from_utf16_lossy(&w[..a]), String::from_utf16_lossy(&w[b..]));
                self.set_ed(&t, a + 1);
                return true;
            }
            return false;
        }
        let list = !self.ac.is_empty();
        match k {
            VK_ESCAPE => {
                if list {
                    self.ac.clear();
                    self.redraw();
                } else {
                    self.cancel();
                }
            }
            VK_TAB if list => self.accept(),
            VK_UP | VK_DOWN if list => {
                let n = self.ac.len();
                self.ac_sel = (self.ac_sel + if k == VK_DOWN { 1 } else { n - 1 }) % n;
                self.redraw();
            }
            VK_RETURN => {
                let how = match (ctrl, shift) {
                    (true, true) => How::Array,
                    (true, false) => How::Fill,
                    _ => How::Normal,
                };
                if self.commit(how) && !ctrl {
                    self.advance(if shift { -1 } else { 1 }, 0);
                }
            }
            VK_TAB => {
                if self.commit(How::Normal) {
                    self.advance(0, if shift { -1 } else { 1 });
                }
            }
            VK_F2 => {
                if let Some(e) = &mut self.ed {
                    (e.full, e.point) = (!e.full, None);
                }
                self.redraw();
            }
            VK_F4 => self.f4(),
            VK_F9 => {
                // 選んだ部分（なければ全体）を計算した値に置き換える
                let t = self.ed_text();
                let (a, b) = self.caret();
                let w: Vec<u16> = t.encode_utf16().collect();
                let (a, b) = if a == b { (t.starts_with('=') as usize, w.len()) } else { (a, b) };
                let src = String::from_utf16_lossy(&w[a..b]);
                let Some((si, rw, c)) = self.ed.as_ref().map(|e| (e.si, e.r, e.c)) else { return true };
                if let Ok(f) = self.b.parse(&format!("={}", src.trim_start_matches('=')), rw, c) {
                    let v = lit(&self.b.eval_at(&f, self.b.sheets[si].id, rw, c));
                    let end = a + v.encode_utf16().count();
                    self.set_ed(&format!("{}{v}{}", String::from_utf16_lossy(&w[..a]), String::from_utf16_lossy(&w[b..])), end);
                }
            }
            VK_UP | VK_DOWN | VK_LEFT | VK_RIGHT if !full => {
                let (dr, dc) = match k {
                    VK_UP => (-1, 0),
                    VK_DOWN => (1, 0),
                    VK_LEFT => (0, -1),
                    _ => (0, 1),
                };
                if self.can_point() {
                    self.point_key(dr, dc, shift, ctrl);
                } else if self.commit(How::Normal) {
                    self.arrow(dr, dc, false, ctrl);
                }
            }
            VK_PRIOR | VK_NEXT if ctrl => {
                self.next_sheet(if k == VK_NEXT { 1 } else { -1 });
            }
            VK_F3 if shift => self.run("fx"),
            VK_F3 => self.run("pastename"),
            VK_A if ctrl => {
                let n = self.ed_text().encode_utf16().count();
                self.set_caret(0, n);
            }
            VK_S if ctrl => {
                if self.leave() {
                    self.run("save");
                }
            }
            VK_OEM_PLUS | VK_OEM_1 if ctrl => {
                let t = self.now_text(k == VK_OEM_PLUS);
                unsafe { SendMessageW(self.ed_box(), EM_REPLACESEL, 1, wide(&t).as_ptr() as isize) };
            }
            _ => return false,
        }
        true
    }
}
use karusheet::formula::Formula;
/// 数式の中に書ける形の値
pub fn lit(v: &Value) -> String {
    match v {
        Value::Str(s) => format!("\"{}\"", s.replace('"', "\"\"")),
        Value::Arr(a) => {
            let rows: Vec<String> = (0..a.rows).map(|r| (0..a.cols).map(|c| lit(a.at(r, c))).collect::<Vec<_>>().join(",")).collect();
            format!("{{{}}}", rows.join(";"))
        }
        Value::Empty => "0".into(),
        v => v.show(),
    }
}
pub fn err_help(e: Er) -> &'static str {
    match e {
        Er::Null => i18n::t("#NULL!: 共通部分のない2つの範囲を指定しています"),
        Er::Div0 => i18n::t("#DIV/0!: 0 または空白のセルで割っています"),
        Er::Value => i18n::t("#VALUE!: 値の種類が正しくありません"),
        Er::Ref => i18n::t("#REF!: 参照先のセルがなくなっています"),
        Er::Name => i18n::t("#NAME?: 関数や名前が見つかりません"),
        Er::Num => i18n::t("#NUM!: 計算できない数値、または大きすぎる・小さすぎる数値です"),
        Er::NA => i18n::t("#N/A: 値が見つかりません"),
        Er::Spill => i18n::t("#SPILL!: 結果を書き出す先に、ほかのデータがあります"),
        Er::Calc => i18n::t("#CALC!: 計算できない配列です"),
    }
}
