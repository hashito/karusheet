//! 画面。1つのウィンドウに全部を描き、文字の入力だけ標準の EDIT を使う。
mod action;
mod ai;
mod chart;
mod cmd;
mod cmd2;
mod dlg;
mod edit;
mod file;
mod gfx;
mod grid;
mod input;
mod obj;
mod palette;
mod pop;
mod print;
mod ribbon;
mod view;

use dlg::*;
use gfx::*;
use grid::*;
use karusheet::book::{Book, Key};
use karusheet::cond::Stat;
use karusheet::data::FindOpt;
use karusheet::i18n;
use karusheet::ops::Clip;
use karusheet::sheet::*;
use karusheet::style::*;
use karusheet::value::*;
use std::collections::HashMap;
use std::ptr::{null, null_mut};
use std::rc::Rc;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::DataExchange::AddClipboardFormatListener;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Controls::*;
use windows_sys::Win32::UI::HiDpi::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

/// シートごとの選択と表示位置
#[derive(Clone)]
pub struct Vs {
    pub sel: Vec<Range>,
    pub act: (u32, u16),
    /// Shift で広げるときの起点と、反対側の端
    pub anchor: (u32, u16),
    pub end: (u32, u16),
    pub top: (u32, u16),
    /// ウィンドウの分割: 区切りの位置（表の左上からの px、高さ, 幅）。固定とは同時に使わない
    pub split: Option<(i32, i32)>,
    /// 分割したときの、上（左）の区画の先頭
    pub stop: (u32, u16),
}
/// 編集中の状態
pub struct Ed {
    pub si: usize,
    pub r: u32,
    pub c: u16,
    /// F2 やクリックで入った（矢印キーが文字の移動になる）
    pub full: bool,
    pub point: Option<Point>,
}
#[derive(Clone)]
pub struct Point {
    /// 文字列の中の位置（UTF-16）
    pub from: usize,
    pub to: usize,
    pub a: (u32, u16),
    pub b: (u32, u16),
}
#[derive(Clone, PartialEq)]
pub enum Drag {
    None,
    /// 行見出し・列見出しのどちらから始めたか（0セル 1行 2列）
    Select(u8),
    Point,
    /// 選択範囲の右下の ■
    Fill(Range),
    /// 選択範囲の枠: 元の範囲, つかんだセル
    Move(Range, (u32, u16)),
    Col(u16, i32, i32),
    Row(u32, i32, i32),
    /// 図形: 番号, つかんだ場所（8=全体, 0-7=四隅と辺）, 開始位置, 元の位置と大きさ
    Obj(usize, u8, (i32, i32), (f64, f64, f32, f32)),
    /// 図形をこれから描く
    Draw(u8, (i32, i32)),
    VBar(i32, u32),
    HBar(i32, u16),
    Tab(usize),
    Zoom,
}
#[derive(Default, Clone, Copy)]
pub struct Lay {
    pub w: i32,
    pub h: i32,
    pub tabs: R,
    pub ribbon: R,
    pub fbar: R,
    /// やりたいこと検索の欄
    pub find: R,
    /// 行列番号とアウトラインを含む表全体
    pub grid: R,
    pub cells: R,
    /// アウトラインの記号の幅・高さ
    pub gut: (i32, i32),
    pub vbar: R,
    pub hbar: R,
    pub sheets: R,
    pub status: R,
}
pub struct Pane {
    pub clip: R,
    pub rg: Range,
    pub ox: i64,
    pub oy: i64,
}
pub struct App {
    pub w: HWND,
    pub edit: HWND,
    pub bar: HWND,
    pub name: HWND,
    /// やりたいこと検索の入力欄
    pub cmd: HWND,
    pub tip: HWND,
    pub b: Book,
    pub s: f32,
    pub lay: Lay,
    pub back: Option<Back>,
    pub tab: usize,
    pub fold: bool,
    pub rscroll: i32,
    pub rib: Option<ribbon::Ribbon>,
    pub vs: HashMap<u16, Vs>,
    cache: Option<(Rc<Sheet>, f32, Rc<Geo>, Rc<Vec<Stat>>)>,
    stat: Option<(Rc<Sheet>, Vec<Range>, String)>,
    pub ed: Option<Ed>,
    pub lock: bool,
    pub clip: Option<(Clip, u32)>,
    pub drag: Drag,
    pub ghost: Option<Range>,
    pub obj: Option<usize>,
    pub hot: String,
    pub brush: Option<(Clip, bool)>,
    pub last_fill: Option<Rgb>,
    pub last_color: Option<Rgb>,
    pub last_border: u8,
    pub arrows: Vec<(Key, Range)>,
    pub marks: Vec<(u16, u32, u16)>,
    pub ac: Vec<(String, String)>,
    /// やりたいこと検索の候補
    pub pal: Vec<palette::Cmd>,
    pub pal_sel: usize,
    /// やりたいこと検索を開いている
    pub pal_on: bool,
    /// 分類から辿っているときの分類
    pub pal_cat: Option<usize>,
    pub pal_rect: R,
    /// 選んだものの近くに出るアクション
    pub abar: Vec<action::ABtn>,
    pub abar_rect: R,
    pub ac_sel: usize,
    pub ac_rect: R,
    pub find: FindOpt,
    pub replace: String,
    pub fbar: bool,
    /// アウトライン記号を隠す（Ctrl+8）
    pub no_outline: bool,
    /// 図形を隠す（Ctrl+6）
    pub no_objs: bool,
    pub fbar_lines: i32,
    pub breaks: bool,
    pub tab_first: usize,
    pub tab_rects: Vec<(R, usize)>,
    pub group: Vec<u16>,
    pub watch: Vec<Key>,
    pub draw_shape: Option<u8>,
    pub end_mode: bool,
    pub ext_mode: bool,
    /// Tab で進んだときに Enter で戻る列
    pub tab_col: Option<u16>,
    pub last_cmd: String,
    pub msg: String,
    pub wheel: i32,
    pub zoom_bar: R,
    pub note: Option<(u32, u16)>,
    pub ant: i32,
    /// 処理の途中で別のメッセージが同じ App を書き換えるので、
    /// 参照の中身が変わらないという最適化をさせない
    _shared: (std::marker::PhantomPinned, std::cell::UnsafeCell<()>),
}

static mut APP: *mut App = null_mut();
/// ウィンドウは1つ、スレッドも1つなので、どこからでも同じものを使う
pub fn app() -> &'static mut App {
    unsafe { &mut *APP }
}
pub const TIMER_ANT: usize = 1;
pub const TIMER_SAVE: usize = 2;
pub const TIMER_SCROLL: usize = 3;

impl App {
    pub fn si(&self) -> usize {
        self.b.active
    }
    pub fn sh(&self) -> &Rc<Sheet> {
        &self.b.sheets[self.b.active]
    }
    pub fn v(&mut self) -> &mut Vs {
        let s = self.b.sheets[self.b.active].clone();
        self.vs.entry(s.id).or_insert_with(|| {
            let g = Range { sheet: s.id, ..s.cur };
            Vs { sel: vec![s.expand(g)], act: (g.r1, g.c1), anchor: (g.r1, g.c1), end: (g.r2, g.c2), top: s.top, split: None, stop: (0, 0) }
        })
    }
    pub fn act(&mut self) -> (u32, u16) {
        self.v().act
    }
    /// 選択範囲（最後に選んだもの）
    pub fn sel(&mut self) -> Range {
        let v = self.v();
        *v.sel.last().unwrap_or(&v.sel[0])
    }
    pub fn sels(&mut self) -> Vec<Range> {
        self.v().sel.clone()
    }
    pub fn key(&mut self) -> Key {
        let a = self.act();
        (self.sh().id, a.0, a.1)
    }
    pub fn px(&self, v: i32) -> i32 {
        (v as f32 * self.s).round() as i32
    }
    pub fn redraw(&self) {
        unsafe { InvalidateRect(self.w, null(), 0) };
    }
    pub fn geo(&mut self) -> (Rc<Geo>, Rc<Vec<Stat>>) {
        let s = self.sh().clone();
        let z = self.s * s.zoom as f32 / 100.0;
        if let Some((o, oz, g, st)) = &self.cache {
            if Rc::ptr_eq(o, &s) && *oz == z {
                return (g.clone(), st.clone());
            }
            // 中身だけ変わったときは、行と列の位置を使い回す
            let same = Rc::ptr_eq(&o.rows, &s.rows) && Rc::ptr_eq(&o.colinfo, &s.colinfo) && o.def_h == s.def_h && o.def_w == s.def_w && o.formulas == s.formulas && *oz == z && o.id == s.id;
            if same {
                let g = g.clone();
                let st = Rc::new(self.b.cf_stats(&s));
                self.cache = Some((s, z, g.clone(), st.clone()));
                return (g, st);
            }
        }
        let g = Rc::new(Geo::new(&s, z));
        let st = Rc::new(self.b.cf_stats(&s));
        self.cache = Some((s, z, g.clone(), st.clone()));
        (g, st)
    }
    pub fn layout(&mut self) {
        let mut q: RECT = unsafe { std::mem::zeroed() };
        unsafe { GetClientRect(self.w, &mut q) };
        let (w, h) = (q.right, q.bottom);
        let ds = self.s;
        let px = move |v: i32| (v as f32 * ds).round() as i32;
        let th = px(48);
        let rh = if self.fold { 0 } else { px(44) };
        let fh = if self.fbar { px(12) + px(20) * self.fbar_lines } else { 0 };
        let (sh, st, bar) = (px(28), px(24), px(14));
        let mut l = Lay { w, h, tabs: r(0, 0, w, th), ribbon: r(0, th, w, rh), fbar: r(0, th + rh, w, fh), ..Default::default() };
        l.status = r(0, h - st, w, st);
        l.sheets = r(0, h - st - sh, w, sh);
        let top = th + rh + fh;
        l.grid = r(0, top, w - bar, (l.sheets.y - top).max(0));
        l.vbar = r(w - bar, top, bar, l.grid.h);
        let s = self.sh().clone();
        let z = s.zoom as f32 / 100.0;
        let d = |m: Option<u8>| m.filter(|m| *m > 0).map_or(0, |m| (m as i32 + 1) * px(15) + px(4));
        let d = |m: Option<u8>| if self.no_outline { 0 } else { d(m) };
        l.gut = (d(s.rows.values().map(|r| r.level).max()), d(s.colinfo.values().map(|r| r.level).max()));
        let v = self.v().top.0;
        let digits = (v + 60).to_string().len().max(3) as i32;
        let (hw, hh) = if s.heads { (((digits * 8 + 12) as f32 * self.s * z.max(0.6)) as i32, (21.0 * self.s * z.max(0.6)) as i32) } else { (0, 0) };
        let (x, y) = (l.gut.0 + hw, top + l.gut.1 + hh);
        l.cells = r(x, y, (l.grid.right() - x).max(0), (l.grid.bottom() - y).max(0));
        l.hbar = r(w - px(320).min(w / 3) - bar, l.sheets.y + px(7), px(320).min(w / 3), bar);
        l.find = if self.fold {
            // バーを出さないときは、検索欄を真ん中に大きく
            let sw = (w * 2 / 5).clamp(px(220), px(560));
            let x = ((w - sw) / 2).max(px(176));
            r(x, (th - px(34)) / 2, sw.min(w - x - px(8) - px(34) * 3 - px(12)).max(px(120)), px(34))
        } else {
            let sw = (w - px(1080) + px(300)).clamp(px(150), px(300));
            r(w - px(8) - px(34) * 3 - px(12) - sw, (th - px(32)) / 2, sw, px(32))
        };
        self.lay = l;
        unsafe {
            let show = if self.fbar { SWP_SHOWWINDOW } else { SWP_HIDEWINDOW };
            let f = SWP_NOZORDER | SWP_NOACTIVATE | show;
            SetWindowPos(self.name, null_mut(), px(16), l.fbar.y + px(8), px(96), px(18), f);
            SetWindowPos(self.bar, null_mut(), px(228), l.fbar.y + px(7), (w - px(258)).max(10), px(20) * self.fbar_lines, f);
            let q = l.find;
            SetWindowPos(self.cmd, null_mut(), q.x + px(34), q.y + (q.h - px(19)) / 2, (q.w - px(40)).max(10), px(19), SWP_NOZORDER | SWP_NOACTIVATE);
        }
        self.place_edit();
    }
    /// 固定または分割の区切り: (1 つ目の区画の先頭, 区切りの位置 px (高さ, 幅), 2 つ目の区画の先頭の下限)
    pub fn bounds(&mut self) -> ((u32, u16), (i32, i32), (u32, u16)) {
        let (g, _) = self.geo();
        let f = self.sh().freeze;
        let c = self.lay.cells;
        let v = self.v();
        match v.split {
            Some((h, w)) => (v.stop, (h.clamp(0, (c.h - 8).max(0)), w.clamp(0, (c.w - 8).max(0))), (0, 0)),
            None => ((0, 0), (g.rows.pos(f.0) as i32, g.cols.pos(f.1 as u32) as i32), f),
        }
    }
    /// 固定した行・列（または分割）で分けた、最大4つの区画
    pub fn panes(&mut self) -> Vec<Pane> {
        let (g, _) = self.geo();
        let s = self.sh().clone();
        let c = self.lay.cells;
        let (first, (fh, fw), lo) = self.bounds();
        let split = self.v().split.is_some();
        let v = self.v();
        v.top.0 = v.top.0.max(lo.0);
        v.top.1 = v.top.1.max(lo.1);
        let t = v.top;
        let last = |a: &Axis, from: u32, room: i32| a.at(a.pos(from) + room.max(1) as i64 - 1);
        let mut out = vec![];
        // 固定では 1 つ目の区画は固定した行まで、分割では表の終わりまで（高さで切れる）
        let (rend, cend) = if split { (MAX_ROW + 1, MAX_COL as u32 + 1) } else { (lo.0, lo.1 as u32) };
        let ys = [(first.0, rend, 0, fh), (t.0, MAX_ROW + 1, fh, c.h - fh)];
        let xs = [(first.1 as u32, cend, 0, fw), (t.1 as u32, MAX_COL as u32 + 1, fw, c.w - fw)];
        for (r0, rend, y, h) in ys {
            for (c0, cend, x, w) in xs {
                if rend <= r0 || cend <= c0 || w <= 0 || h <= 0 {
                    continue;
                }
                let clip = r(c.x + x, c.y + y, w.min(c.w - x), h.min(c.h - y));
                if clip.w <= 0 || clip.h <= 0 {
                    continue;
                }
                let rg = Range { sheet: s.id, r1: r0, c1: c0 as u16, r2: last(&g.rows, r0, clip.h).min(rend - 1), c2: last(&g.cols, c0, clip.w).min(cend - 1) as u16 };
                out.push(Pane { clip, rg, ox: clip.x as i64 - g.cols.pos(c0), oy: clip.y as i64 - g.rows.pos(r0) });
            }
        }
        out
    }
    /// 画面上の位置 → セル。表の外は近いセルに寄せる
    pub fn cell_at(&mut self, x: i32, y: i32) -> (u32, u16) {
        let (g, _) = self.geo();
        let c = self.lay.cells;
        let (first, (fh, fw), _) = self.bounds();
        let t = self.v().top;
        let one = |p: i32, a: &Axis, first: u32, fw: i32, top: u32| {
            let i = if p < fw && fw > 0 { a.at(a.pos(first) + p.max(0) as i64) } else { a.at((a.pos(top) + (p - fw) as i64).max(0)) };
            a.shown(i)
        };
        (one(y - c.y, &g.rows, first.0, fh, t.0), one(x - c.x, &g.cols, first.1 as u32, fw, t.1 as u32) as u16)
    }
    /// 範囲の画面上の位置（はみ出す分も含む）
    pub fn rect_of(&mut self, m: &Range) -> R {
        let (g, _) = self.geo();
        let c = self.lay.cells;
        let (first, (fh, fw), lo) = self.bounds();
        let split = self.v().split.is_some();
        let t = self.v().top;
        let at = |i: u32, a: &Axis, first: u32, fw: i32, lo: u32, top: u32| {
            let inside = if split { i >= first && a.pos(i) - a.pos(first) < fw as i64 } else { i < lo };
            if inside {
                a.pos(i) - a.pos(first)
            } else {
                fw as i64 + a.pos(i) - a.pos(top)
            }
        };
        let (x, y) = (at(m.c1 as u32, &g.cols, first.1 as u32, fw, lo.1 as u32, t.1 as u32), at(m.r1, &g.rows, first.0, fh, lo.0, t.0));
        let (_, _, w, h) = g.rect(m);
        let k = |v: i64| v.clamp(-100_000, 100_000) as i32;
        r(c.x + k(x), c.y + k(y), k(w), k(h))
    }
    pub fn cell_rect(&mut self, rw: u32, c: u16) -> R {
        let s = self.sh().clone();
        self.rect_of(&s.merge_at(rw, c).unwrap_or(Range::cell(s.id, rw, c)))
    }
    /// (r, c) が見えるようにスクロールする
    pub fn reveal(&mut self, rw: u32, c: u16) {
        let (g, _) = self.geo();
        let (_, (fh, fw), f) = self.bounds();
        let a = self.lay.cells;
        let v = self.v();
        let one = |i: u32, ax: &Axis, fz: u32, top: u32, room: i32, fpx: i32| {
            let room = (room as i64 - fpx as i64).max(1);
            if i < fz {
                return top;
            }
            if i < top {
                return i;
            }
            let mut t = top;
            if ax.pos(i + 1) - ax.pos(t) > room {
                t = ax.at((ax.pos(i + 1) - room).max(0));
                if ax.pos(i + 1) - ax.pos(t) > room && t < i {
                    t += 1;
                }
            }
            t.max(fz)
        };
        v.top = (one(rw, &g.rows, f.0, v.top.0, a.h, fh), one(c as u32, &g.cols, f.1 as u32, v.top.1 as u32, a.w, fw) as u16);
    }
    pub fn scroll(&mut self, dr: i32, dc: i32) {
        let (g, _) = self.geo();
        let (_, _, f) = self.bounds();
        let v = self.v();
        let mv = |mut i: u32, n: i32, a: &Axis, lo: u32| {
            for _ in 0..n.abs() {
                i = a.step(i, n > 0);
            }
            i.max(lo)
        };
        v.top = (mv(v.top.0, dr, &g.rows, f.0), mv(v.top.1 as u32, dc, &g.cols, f.1 as u32) as u16);
        self.layout();
        self.redraw();
    }
    /// 1つのセル（または範囲）を選ぶ
    pub fn select(&mut self, g: Range) {
        let s = self.sh().clone();
        let g = s.expand(Range { sheet: s.id, ..g });
        let v = self.v();
        v.sel = vec![g];
        v.act = (g.r1, g.c1);
        v.anchor = v.act;
        v.end = (g.r2, g.c2);
        self.obj = None;
        self.moved();
    }
    pub fn go(&mut self, rw: u32, c: u16) {
        let id = self.sh().id;
        self.select(Range::cell(id, rw, c));
        // 結合セルの途中へは入らない
        self.reveal(rw, c);
        self.layout();
    }
    /// 選択が変わった後の共通処理
    pub fn moved(&mut self) {
        self.msg.clear();
        self.sync_bar();
        self.sync_tab();
        self.place_edit();
        self.redraw();
    }
    /// 選んでいるものに合わせて、専用のタブを出し入れする
    pub fn sync_tab(&mut self) {
        let t = self.tabs();
        if !t.contains(&self.tab) {
            self.tab = 0;
            self.rscroll = 0;
        }
        self.rib = None;
    }
    pub fn tabs(&mut self) -> Vec<usize> {
        let mut t: Vec<usize> = (0..ribbon::FIXED).collect();
        let s = self.sh().clone();
        let a = self.act();
        match self.obj.and_then(|i| s.objs.get(i)).map(|o| matches!(o.kind, ObjKind::Chart(_))) {
            Some(true) => t.push(ribbon::CHART_TAB),
            Some(false) => t.push(ribbon::SHAPE_TAB),
            None => {}
        }
        if self.obj.is_none() && s.table_at(a.0, a.1).is_some() {
            t.push(ribbon::TABLE_TAB);
        }
        if self.obj.is_none() && self.pivot_at().is_some() {
            t.push(ribbon::PIVOT_TAB);
        }
        t
    }
    pub fn pivot_at(&mut self) -> Option<usize> {
        let a = self.act();
        self.sh().pivots.iter().position(|p| p.out.is_some_and(|g| g.has(a.0, a.1)) || p.at == a)
    }
    /// シートを切り替える
    pub fn show_sheet(&mut self, i: usize) {
        if i < self.b.sheets.len() && self.b.sheets[i].state == 0 {
            self.b.active = i;
            self.obj = None;
            self.arrows.retain(|_| true);
            self.layout();
            self.reveal_tab();
            if self.ed.is_none() {
                self.moved();
            } else {
                self.redraw();
            }
        }
    }
    /// 元に戻せる操作を行い、失敗したら理由を出す
    pub fn edit<T>(&mut self, label: &str, f: impl FnOnce(&mut Book) -> Result<T, String>) -> Option<T> {
        let before = self.sh().clone();
        match self.b.try_edit(label, f) {
            Ok(v) => {
                self.after(Some(before));
                Some(v)
            }
            Err(e) => {
                self.after(None);
                if !e.is_empty() {
                    warn(self.w, &e);
                }
                None
            }
        }
    }
    /// 変更後: 行の高さを合わせ、画面を更新する
    pub fn after(&mut self, before: Option<Rc<Sheet>>) {
        self.b.active = self.b.active.min(self.b.sheets.len() - 1);
        if let Some(o) = before {
            self.fit_changed(&o);
        }
        if let Some(k) = self.b.circular.take() {
            let n = self.b.sheet(k.0).map_or(String::new(), |s| s.name.clone());
            self.msg = karusheet::tf!("循環参照: {0}!{1}", n, cell_name(k.1, k.2));
            if !self.b.iterate {
                self.redraw();
                warn(self.w, &karusheet::tf!("循環参照があります。\n数式が自分自身のセルを直接または間接的に参照しています: {0}!{1}", n, cell_name(k.1, k.2)));
            }
        }
        if self.obj.is_some_and(|i| i >= self.sh().objs.len()) {
            self.obj = None;
        }
        let m = std::mem::take(&mut self.msg);
        self.layout();
        self.moved();
        self.msg = m;
        self.title();
    }
    /// 変わったセルのある行の高さを、中身に合わせ直す
    fn fit_changed(&mut self, old: &Rc<Sheet>) {
        let new = self.sh().clone();
        if Rc::ptr_eq(old, &new) || old.id != new.id {
            return;
        }
        let mut rows = std::collections::BTreeSet::new();
        karusheet::book::diff(old, &new, &mut |r, _, _, _| {
            if rows.len() < 3000 {
                rows.insert(r);
            }
        });
        // 列幅が変わると折り返しも変わる
        if !Rc::ptr_eq(&old.colinfo, &new.colinfo) && old.colinfo != new.colinfo {
            rows.extend(new.iter(new.all()).filter(|(_, _, x)| self.b.styles.get(x.s).wrap).map(|x| x.0).take(3000));
        }
        self.fit_rows(rows.into_iter(), false);
    }
    pub fn fit_rows(&mut self, rows: impl Iterator<Item = u32>, force: bool) {
        let (geo, stats) = self.geo();
        let s = self.sh().clone();
        let mut out = vec![];
        self.with_dc(|g, b| {
            let p = Painter { b, s: &s, geo: &geo, g, stats: &stats, lw: 1.0, grid: false };
            for rw in rows {
                let i = s.rows.get(&rw).copied().unwrap_or_default();
                if i.custom && !force {
                    continue;
                }
                let h = p.fit_row(rw);
                if h != i.height || (force && i.custom) {
                    out.push((rw, h));
                }
            }
        });
        if !out.is_empty() {
            let si = self.si();
            let sh = self.b.sheet_mut(si);
            for (rw, h) in out {
                let i = sh.row_mut(rw);
                i.height = h;
                i.custom = false;
            }
        }
    }
    pub fn with_dc<T>(&self, f: impl FnOnce(G, &Book) -> T) -> T {
        unsafe {
            let dc = GetDC(self.w);
            let v = f(G { dc }, &self.b);
            ReleaseDC(self.w, dc);
            v
        }
    }
    pub fn title(&self) {
        let t = karusheet::tf!("{0}{1} - かるシート", if self.b.modified { "*" } else { "" }, self.b.file_name());
        set_text(self.w, &t);
    }
    /// 表示だけの設定（元に戻すの対象外）
    pub fn view_set(&mut self, f: impl FnOnce(&mut Sheet)) {
        let si = self.si();
        f(self.b.sheet_mut(si));
        self.layout();
        self.redraw();
    }
    pub fn undo(&mut self, redo: bool) {
        // 倍率や枠の固定は、今の状態を保つ
        let keep: Vec<Rc<Sheet>> = self.b.sheets.clone();
        let label = if redo { self.b.redo.last() } else { self.b.undo.last() }.map(|s| s.label.clone());
        if !(if redo { self.b.do_redo() } else { self.b.do_undo() }) {
            return;
        }
        for i in 0..self.b.sheets.len() {
            if let Some(k) = keep.iter().find(|k| k.id == self.b.sheets[i].id).cloned() {
                let s = &self.b.sheets[i];
                if (s.zoom, s.grid, s.heads, s.formulas, s.zeros, s.freeze) != (k.zoom, k.grid, k.heads, k.formulas, k.zeros, k.freeze) {
                    let s = self.b.sheet_mut(i);
                    (s.zoom, s.grid, s.heads, s.formulas, s.zeros, s.freeze) = (k.zoom, k.grid, k.heads, k.formulas, k.zeros, k.freeze);
                }
            }
        }
        self.after(None);
        self.msg = format!("{}: {}", if redo { i18n::t("やり直しました") } else { i18n::t("元に戻しました") }, label.unwrap_or_default());
        self.redraw();
    }
}

unsafe extern "system" fn edit_proc(w: HWND, m: u32, wp: WPARAM, lp: LPARAM, _: usize, _: usize) -> LRESULT {
    let a = app();
    match m {
        // 日本語変換の開始。まだ編集中でなければ、ここで入力を始める
        WM_IME_STARTCOMPOSITION if w == a.edit && a.ed.is_none() => {
            if !a.begin(Some(""), false) {
                return 0;
            }
        }
        WM_PASTE if w == a.edit && a.ed.is_none() => return 0,
        WM_CONTEXTMENU if w == a.edit && a.ed.is_none() => return 0,
        // 入力欄の上での操作も、必要なら表へ渡す
        WM_MOUSEWHEEL => return SendMessageW(a.w, m, wp, lp),
        WM_CHAR if (w == a.name || w == a.cmd) && (wp == 13 || wp == 27 || wp == 9) => return 0,
        _ => {}
    }
    DefSubclassProc(w, m, wp, lp)
}

unsafe extern "system" fn proc(w: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if APP.is_null() {
        return DefWindowProcW(w, m, wp, lp);
    }
    let a = app();
    let (x, y) = (lp as i16 as i32, (lp >> 16) as i16 as i32);
    match m {
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let dc = BeginPaint(w, &mut ps);
            a.paint(dc);
            EndPaint(w, &ps);
            0
        }
        WM_ERASEBKGND => 1,
        WM_SIZE => {
            a.back = None;
            a.rib = None;
            a.layout();
            a.redraw();
            0
        }
        WM_DPICHANGED => {
            a.s = (wp & 0xFFFF) as f32 / 96.0;
            a.fonts();
            let q = &*(lp as *const RECT);
            SetWindowPos(w, null_mut(), q.left, q.top, q.right - q.left, q.bottom - q.top, SWP_NOZORDER | SWP_NOACTIVATE);
            0
        }
        WM_SETFOCUS => {
            SetFocus(a.edit);
            0
        }
        WM_ACTIVATE => {
            if wp & 0xFFFF != 0 {
                a.clip_check();
            }
            DefWindowProcW(w, m, wp, lp)
        }
        WM_CLIPBOARDUPDATE => {
            a.clip_check();
            0
        }
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
            a.down(x, y, wp & 4 != 0, wp & 8 != 0, m == WM_LBUTTONDBLCLK);
            0
        }
        WM_MOUSEMOVE => {
            a.mv(x, y);
            0
        }
        WM_LBUTTONUP => {
            a.up(x, y);
            0
        }
        WM_CAPTURECHANGED => {
            if a.drag != Drag::None && lp as HWND != w {
                a.drag = Drag::None;
                a.ghost = None;
                KillTimer(w, TIMER_SCROLL);
                a.redraw();
            }
            0
        }
        WM_MOUSELEAVE => {
            a.hot.clear();
            a.redraw();
            0
        }
        WM_RBUTTONDOWN => {
            a.right(x, y);
            0
        }
        WM_MOUSEWHEEL | WM_MOUSEHWHEEL => {
            a.on_wheel((wp >> 16) as i16 as i32, wp & 8 != 0, wp & 4 != 0 || m == WM_MOUSEHWHEEL, m == WM_MOUSEHWHEEL, x, y);
            0
        }
        WM_SETCURSOR => {
            if wp as HWND == w && lp & 0xFFFF == HTCLIENT as isize {
                a.cursor();
                return 1;
            }
            DefWindowProcW(w, m, wp, lp)
        }
        WM_TIMER => {
            a.timer(wp);
            0
        }
        WM_COMMAND => {
            a.on_ctl(lp as HWND, (wp >> 16) as u32);
            0
        }
        WM_CTLCOLOREDIT => {
            let dc = wp as HDC;
            let (mut bg, mut fg) = (0xFFFFFF, 0x222222);
            if lp as HWND == a.edit {
                if let Some((f, c)) = a.edit_colors() {
                    (bg, fg) = (f, c);
                }
            }
            SetBkColor(dc, cref(bg));
            SetTextColor(dc, cref(fg));
            SetDCBrushColor(dc, cref(bg));
            GetStockObject(DC_BRUSH) as isize
        }
        WM_DROPFILES => {
            let d = wp as HDROP;
            let mut v = vec![0u16; 1024];
            let n = DragQueryFileW(d, 0, v.as_mut_ptr(), 1024);
            DragFinish(d);
            a.open_path(&String::from_utf16_lossy(&v[..n as usize]));
            0
        }
        WM_CLOSE => {
            if a.may_close() {
                DestroyWindow(w);
            }
            0
        }
        WM_QUERYENDSESSION => a.may_close() as isize,
        WM_DESTROY => {
            a.save_recent(None);
            a.drop_backup();
            PostQuitMessage(0);
            0
        }
        // 2回目以降の計算や印刷画面から届く更新
        WM_APP => {
            a.after(None);
            0
        }
        // AI からの操作（パイプのスレッドから）
        ai::WM_AI => ai::on_message(a, lp),
        _ => DefWindowProcW(w, m, wp, lp),
    }
}

impl App {
    pub fn fonts(&mut self) {
        unsafe {
            for (h, px) in [(self.bar, 14), (self.name, 13), (self.cmd, 13)] {
                SendMessageW(h, WM_SETFONT, font(UI_FONT, self.px(px)).handle() as usize, 1);
            }
        }
        (self.back, self.rib, self.cache) = (None, None, None);
        self.layout();
        self.redraw();
    }
    /// 日本語入力などで使う入力欄へ戻す
    pub fn focus(&self) {
        unsafe { SetFocus(self.edit) };
    }
}

pub fn run() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    // --lang ja|en|auto: この起動だけ画面の言語を指定する
    let over = args.iter().position(|a| a == "--lang").map(|i| {
        args.remove(i);
        if i < args.len() {
            args.remove(i)
        } else {
            String::new()
        }
    });
    ai::apply_lang(over.as_deref());
    // AI からの操作: karusheet.exe ai ...
    if args.first().is_some_and(|a| a == "ai") {
        std::process::exit(ai::cli(&args[1..]));
    }
    let a = create(false);
    let w = a.w;
    unsafe {
        AddClipboardFormatListener(w);
        SetTimer(w, TIMER_SAVE, 180_000, None);
        if let Some(p) = args.first().filter(|a| !a.starts_with("--")) {
            a.open_path(p);
        }
        a.moved();
        a.title();
        // 画面の確認用: 操作を順に実行して画像に残す
        if let Some(i) = args.iter().position(|x| x == "--shot") {
            let q = r(0, 0, 1400, 860);
            SetWindowPos(w, null_mut(), q.x, q.y, q.w, q.h, SWP_NOZORDER | SWP_NOACTIVATE);
            a.script(args.get(i + 1).map_or("", |s| s));
            a.drop_backup();
            return;
        }
        ShowWindow(w, SW_SHOWDEFAULT);
        a.focus();
        if args.is_empty() {
            a.offer_recover();
        }
        ai::serve(w);
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            if !a.pre(&msg) {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        ai::stop();
    }
}

/// ウィンドウとアプリを作る。headless なら表示しない大きさ固定のウィンドウ（AI の画面なし実行・テスト用）
/// テストで画面の状態（ウィンドウ・言語）を使うものを順に走らせる
#[cfg(test)]
pub static TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
pub fn create(headless: bool) -> &'static mut App {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let ic = INITCOMMONCONTROLSEX { dwSize: 8, dwICC: ICC_STANDARD_CLASSES | ICC_TAB_CLASSES | ICC_LISTVIEW_CLASSES };
        InitCommonControlsEx(&ic);
        let inst = GetModuleHandleW(null());
        let class = wide("karusheet");
        let mut wc: WNDCLASSW = std::mem::zeroed();
        wc.style = CS_DBLCLKS;
        wc.lpfnWndProc = Some(proc);
        wc.hInstance = inst;
        wc.hIcon = LoadIconW(inst, 1 as _);
        wc.lpszClassName = class.as_ptr();
        RegisterClassW(&wc);
        let w = CreateWindowExW(
            WS_EX_ACCEPTFILES,
            class.as_ptr(),
            wide(i18n::t("かるシート")).as_ptr(),
            WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
            CW_USEDEFAULT,
            0,
            CW_USEDEFAULT,
            0,
            null_mut(),
            null_mut(),
            inst,
            null(),
        );
        let ml = (ES_MULTILINE | ES_AUTOVSCROLL | ES_WANTRETURN | ES_NOHIDESEL) as u32;
        let edit = child(w, "EDIT", "", WS_VISIBLE | WS_CLIPSIBLINGS | ml, 0, r(0, 0, 1, 1), 1);
        let bar = child(w, "EDIT", "", WS_VISIBLE | ml, 0, r(0, 0, 1, 1), 2);
        let name = child(w, "EDIT", "", WS_VISIBLE | ES_AUTOHSCROLL as u32, 0, r(0, 0, 1, 1), 3);
        let cmd = child(w, "EDIT", "", WS_VISIBLE | ES_AUTOHSCROLL as u32, 0, r(0, 0, 1, 1), 4);
        let tip = CreateWindowExW(WS_EX_TOPMOST, wide("tooltips_class32").as_ptr(), null(), WS_POPUP | TTS_NOPREFIX | TTS_ALWAYSTIP, 0, 0, 0, 0, w, null_mut(), inst, null());
        let a = App {
            w,
            edit,
            bar,
            name,
            cmd,
            tip,
            b: Book::new(),
            s: scale(w),
            lay: Default::default(),
            back: None,
            tab: 0,
            // アイコンのバーは出さず、アクションと検索で操作する
            fold: true,
            rscroll: 0,
            rib: None,
            vs: Default::default(),
            cache: None,
            stat: None,
            ed: None,
            lock: false,
            clip: None,
            drag: Drag::None,
            ghost: None,
            obj: None,
            hot: String::new(),
            brush: None,
            last_fill: Some(0xFFFF00),
            last_color: Some(0xFF0000),
            last_border: 0,
            arrows: vec![],
            marks: vec![],
            ac: vec![],
            pal: vec![],
            pal_sel: 0,
            pal_on: false,
            pal_cat: None,
            pal_rect: R::default(),
            abar: vec![],
            abar_rect: R::default(),
            ac_sel: 0,
            ac_rect: R::default(),
            find: FindOpt { values: false, ..Default::default() },
            replace: String::new(),
            fbar: true,
            no_outline: false,
            no_objs: false,
            fbar_lines: 1,
            breaks: false,
            tab_first: 0,
            tab_rects: vec![],
            group: vec![],
            watch: vec![],
            draw_shape: None,
            end_mode: false,
            ext_mode: false,
            tab_col: None,
            last_cmd: String::new(),
            msg: String::new(),
            wheel: 0,
            zoom_bar: R::default(),
            note: None,
            ant: 0,
            _shared: Default::default(),
        };
        APP = Box::into_raw(Box::new(a));
        let a = app();
        for h in [edit, bar, name, cmd] {
            SetWindowSubclass(h, Some(edit_proc), 1, 0);
            SendMessageW(h, EM_SETLIMITTEXT, 32767, 0);
        }
        // 検索欄の空のときの案内
        let cue = wide(i18n::t("やりたいことを入力  Alt+Q"));
        SendMessageW(cmd, EM_SETCUEBANNER, 1, cue.as_ptr() as isize);
        a.init_tip();
        if headless {
            SetWindowPos(w, null_mut(), 0, 0, 1400, 860, SWP_NOZORDER | SWP_NOACTIVATE);
        }
        a.fonts();
        a.moved();
        a.title();
        a
    }
}
