//! 選んだものの近くに出るアクション バー。選んだもの（セル・テーブル・ピボット・グラフ・図形）に合う操作だけを並べる。
use super::dlg::UI_FONT;
use super::gfx::*;
use super::ribbon::{icon_font, items, It, ACCENT, HOVER, INK, LINE, SUB, TABS, TINT};
use super::*;
use karusheet::i18n;

/// タブに無いアクション
static CELLS: It = It { id: "cells", label: "", glyph: '\u{E713}', tip: "セルの書式設定 (Ctrl+1)", split: false, combo: 0 };
static MORE: It = It { id: "palette", label: "", glyph: '\u{E712}', tip: "ほかのアクション (Alt+Q)", split: false, combo: 0 };

/// 選んだものの種類ごとのアクション（"" は区切り）
const CELL: &[&str] = &["bold", "italic", "fill", "color", "border", "", "yen", "percent", "", "sum", "sort", "filter", "", "charts", "table", "", "cells"];
const TABLE: &[&str] = &["bold", "fill", "", "sort", "ttotal", "tband", "tstyle", "", "charts", "pivot", "", "cells"];
const PIVOT: &[&str] = &["pfields", "pfilter", "pgroup", "pcalc", "refresh", "", "pchart", "pdetail"];
const CHART: &[&str] = &["ctype", "cdata", "cswap", "", "cedit", "cseries", "clabels", "clegend", "", "cimage", "delobj"];
const SHAPE: &[&str] = &["stext", "sfill", "sline", "", "rotate", "front", "back", "", "delobj"];

fn find(id: &str) -> Option<&'static It> {
    if id == "cells" {
        return Some(&CELLS);
    }
    (0..TABS.len()).flat_map(items).flatten().find(|i| i.id == id)
}

pub struct ABtn {
    pub q: R,
    pub it: &'static It,
    pub drop: R,
}

impl App {
    /// 今のアクションの並び。出さないときは空
    fn actions(&mut self) -> &'static [&'static str] {
        let busy = self.ed.is_some() || self.drag != Drag::None || self.pal_on || self.draw_shape.is_some() || self.brush.is_some() || DEPTH.with(|d| d.get()) > 0;
        if busy {
            return &[];
        }
        let t = self.tabs();
        if t.contains(&ribbon::CHART_TAB) {
            CHART
        } else if t.contains(&ribbon::SHAPE_TAB) {
            SHAPE
        } else if t.contains(&ribbon::PIVOT_TAB) {
            PIVOT
        } else if t.contains(&ribbon::TABLE_TAB) {
            TABLE
        } else {
            CELL
        }
    }
    /// 選んだものの画面上の位置
    fn target_rect(&mut self) -> Option<R> {
        if let Some(i) = self.obj {
            let (geo, _) = self.geo();
            let s = self.sh().clone();
            let p = self.panes().pop()?;
            return s.objs.get(i).map(|o| view::obj_rect(&geo, o, &p));
        }
        let m = *self.sels().last()?;
        let c = self.lay.cells;
        let q = self.rect_of(&m);
        // 見えている部分に切り詰める
        let x1 = q.x.max(c.x);
        let y1 = q.y.max(c.y);
        let x2 = q.right().min(c.right());
        let y2 = q.bottom().min(c.bottom());
        (x2 > x1 && y2 > y1).then(|| r(x1, y1, x2 - x1, y2 - y1))
    }
    /// 並べて位置を決める。選んだものの下（入らなければ上、それも無理なら表の下端）
    fn place_actions(&mut self, g: &G) {
        self.abar.clear();
        self.abar_rect = R::default();
        let ids = self.actions();
        if ids.is_empty() {
            return;
        }
        let Some(t) = self.target_rect() else { return };
        let ds = self.s;
        let px = move |v: i32| (v as f32 * ds).round() as i32;
        let (bw, bh, pad) = (px(32), px(32), px(5));
        let _ = g;
        let mut v: Vec<(Option<&'static It>, i32)> = vec![];
        let mut w = pad;
        for id in ids.iter().chain(std::iter::once(&"palette")) {
            if id.is_empty() {
                v.push((None, px(9)));
                w += px(9);
                continue;
            }
            let it = if *id == "palette" { Some(&MORE) } else { find(id) };
            if let Some(it) = it {
                let bw = bw + if it.split { px(11) } else { 0 };
                v.push((Some(it), bw));
                w += bw;
            }
        }
        w += pad;
        let h = bh + pad * 2;
        let c = self.lay.cells;
        let gap = px(8);
        let y = if t.bottom() + gap + h <= c.bottom() {
            t.bottom() + gap
        } else if t.y - gap - h >= c.y {
            t.y - gap - h
        } else {
            c.bottom() - h - gap
        };
        let x = t.x.clamp(c.x + px(4), (c.right() - w - px(4)).max(c.x + px(4)));
        self.abar_rect = r(x, y, w, h);
        let mut xx = x + pad;
        for (it, bw) in v {
            if let Some(it) = it {
                let q = r(xx, y + pad, bw, bh);
                let drop = if it.split { r(q.right() - px(12), q.y, px(12), q.h) } else { R::default() };
                self.abar.push(ABtn { q, it, drop });
            }
            xx += bw;
        }
    }
    pub fn paint_actions(&mut self, g: &G) {
        self.place_actions(g);
        let q = self.abar_rect;
        if q.w == 0 {
            return;
        }
        let ds = self.s;
        let px = move |v: i32| (v as f32 * ds).round() as i32;
        // 浮いて見えるよう、薄い影を重ねてから白い札を描く
        g.round(r(q.x, q.y + px(2), q.w, q.h), q.h / 2, 0xE3E5E9, 0xE3E5E9);
        g.round(q, q.h / 2, 0xFFFFFF, LINE);
        let a = self.act();
        let s = self.sh().clone();
        let st = self.b.styles.get(s.style_at(a.0, a.1)).clone();
        let gi = icon_font(px(15));
        let mut last = q.x + px(5);
        for b in &self.abar {
            if b.q.x - last > px(4) {
                g.fill(r(last + (b.q.x - last) / 2, b.q.y + px(9), 1, b.q.h - px(18)), LINE);
            }
            last = b.q.right();
            let i = b.it;
            let hover = self.hot.trim_end_matches('▼') == i.id;
            let on = self.is_on(i.id, &st, &s);
            if on {
                g.round(b.q, b.q.h / 2, TINT, TINT);
            } else if hover {
                g.round(b.q, b.q.h / 2, HOVER, HOVER);
            }
            let w = b.q.w - if i.split { px(11) } else { 0 };
            let ink = if on || i.id == "palette" { ACCENT } else { INK };
            if i.glyph == '\0' {
                g.text(r(b.q.x, b.q.y, w, b.q.h), i18n::t(i.label), &font(UI_FONT, px(13)).bold(), ink, At::C);
            } else {
                let bar = match i.id {
                    "fill" => Some(self.last_fill.unwrap_or(0xFFFFFF)),
                    "color" => Some(self.last_color.unwrap_or(0)),
                    _ => None,
                };
                let up = if bar.is_some() { px(3) } else { 0 };
                g.text(r(b.q.x, b.q.y - up, w, b.q.h), &i.glyph.to_string(), &gi, ink, At::C);
                if let Some(c) = bar {
                    g.round(r(b.q.x + (w - px(14)) / 2, b.q.bottom() - px(8), px(14), px(3)), px(1), c, if c == 0xFFFFFF { 0xD0D0D0 } else { c });
                }
            }
            if i.split {
                g.text(b.drop, "\u{E70D}", &icon_font(px(7)), SUB, At::C);
            }
        }
    }
    /// アクション バーの上のボタン（▼ の上なら末尾に ▼）
    pub fn action_hit(&self, x: i32, y: i32) -> Option<(String, &'static It, R)> {
        if !self.abar_rect.has(x, y) {
            return None;
        }
        let b = self.abar.iter().find(|b| b.q.has(x, y))?;
        let d = b.it.split && b.drop.has(x, y);
        Some((format!("{}{}", b.it.id, if d { "▼" } else { "" }), b.it, b.q))
    }
    /// バーの上を押したとき。扱ったら true
    pub fn action_click(&mut self, x: i32, y: i32) -> bool {
        if !self.abar_rect.has(x, y) {
            return false;
        }
        if let Some((id, _, q)) = self.action_hit(x, y) {
            if id == "palette" {
                self.pal_open();
            } else {
                self.click(&id, q);
            }
            self.redraw();
        }
        true
    }
}
