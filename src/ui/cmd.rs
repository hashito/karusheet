//! コマンドの振り分けと、書式・シート・表示のコマンド。
use super::pop::Row;
use super::view::FORMATS;
use super::*;
use karusheet::formula::Formula;
use karusheet::i18n;
use karusheet::io::crypt;
use karusheet::numfmt;
use karusheet::ops::Fill;

pub type Res<T = ()> = Result<T, String>;

pub fn new_shape(k: u8) -> Shape {
    let text = k == 11;
    Shape {
        geom: k,
        fill: Some(if text { 0xFFFFFF } else { 0x4472C4 }).filter(|_| k != 5),
        line: Some(if text { 0x7F7F7F } else { 0x2F528F }),
        width: if k == 5 { 1.5 } else { 1.0 },
        text: String::new(),
        size: 1100,
        color: if text { 0 } else { 0xFFFFFF },
    }
}
/// 罫線の種類: 名前, borders の番号, 線
pub const BORDERS: [(&str, u8, u8); 14] = [
    ("下罫線", 6, 1),
    ("上罫線", 4, 1),
    ("左罫線", 3, 1),
    ("右罫線", 5, 1),
    ("枠なし", 2, 0),
    ("格子", 0, 1),
    ("外枠", 1, 1),
    ("太い外枠", 1, 2),
    ("下二重罫線", 6, 6),
    ("下太罫線", 6, 2),
    ("上罫線と下罫線", 11, 1),
    ("内側の横線", 7, 1),
    ("内側の縦線", 8, 1),
    ("格子（点線）", 0, 4),
];
const LINES: [&str; 14] = ["なし", "細線", "中線", "破線", "点線", "太線", "二重線", "極細線", "中破線", "一点鎖線", "中一点鎖線", "二点鎖線", "中二点鎖線", "斜め一点鎖線"];
const HA_JA: [&str; 8] = ["標準", "左詰め", "中央揃え", "右詰め", "繰り返し", "両端揃え", "選択範囲内で中央", "均等割り付け"];
const VA_JA: [&str; 5] = ["上詰め", "中央揃え", "下詰め", "両端揃え", "均等割り付け"];
const PAT_JA: [&str; 19] = [
    "なし",
    "塗りつぶし",
    "75% 灰色",
    "50% 灰色",
    "25% 灰色",
    "12.5% 灰色",
    "6.25% 灰色",
    "横縞",
    "縦縞",
    "右下がり斜線",
    "右上がり斜線",
    "左下がり格子",
    "極太格子",
    "実線 横",
    "実線 縦",
    "実線 右下がり",
    "実線 右上がり",
    "実線 格子",
    "実線 斜め格子",
];
/// 繰り返し (F4) の対象
const REPEAT: &[&str] = &[
    "bold",
    "italic",
    "under",
    "strike",
    "border",
    "fill",
    "color",
    "top",
    "middle",
    "bottom",
    "left",
    "center",
    "right",
    "wrap",
    "merge",
    "indent",
    "outdent",
    "yen",
    "percent",
    "comma",
    "decup",
    "decdown",
    "bigger",
    "smaller",
    "insrow",
    "inscol",
    "delrow",
    "delcol",
    "clearc",
    "clearall",
    "clearf",
    "hiderow",
    "hidecol",
    "group",
    "ungroup",
    "borderbox",
    "noborder",
];
/// 保護したシートでは使えないもの
const LOCKED: &[&str] = &[
    "font",
    "size",
    "bigger",
    "smaller",
    "bold",
    "italic",
    "under",
    "strike",
    "border",
    "fill",
    "color",
    "top",
    "middle",
    "bottom",
    "rot",
    "wrap",
    "left",
    "center",
    "right",
    "outdent",
    "indent",
    "merge",
    "fmt",
    "yen",
    "percent",
    "comma",
    "decup",
    "decdown",
    "cf",
    "table",
    "styles",
    "insert",
    "delete",
    "cells",
    "painter",
    "asc",
    "desc",
    "sort",
    "filter",
    "split",
    "dedupe",
    "dv",
    "group",
    "ungroup",
    "subtotal",
    "image",
    "shape",
    "textbox",
    "charts",
    "link",
    "note",
    "delnote",
    "delobj",
    "flash",
    "insrow",
    "inscol",
    "delrow",
    "delcol",
    "inscells",
    "delcells",
    "hiderow",
    "showrow",
    "hidecol",
    "showcol",
    "pivot",
    "refresh",
    "consolidate",
    "goal",
    "scenario",
    "datatable",
    "advfilter",
    "lock",
    "clearall",
    "clearf",
    "fdate",
    "borderbox",
    "noborder",
    "rowh",
    "colw",
    "autorow",
    "autocol",
];

impl App {
    /// メニュー。番号の代わりに文字の id を返す。("-", "") は区切り、(">", 名前) から ("<", "") までは下の階層
    pub fn menu<A: AsRef<str>, B: AsRef<str>>(&self, v: &[(A, B)], at: (i32, i32)) -> Option<String> {
        if let Some(k) = super::ai::choose(v) {
            return k;
        }
        if let Some(a) = answer() {
            return v.iter().map(|x| x.0.as_ref()).find(|x| *x == a).map(String::from);
        }
        unsafe {
            let root = CreatePopupMenu();
            let mut st = vec![root];
            for (i, (id, t)) in v.iter().enumerate() {
                let m = st[st.len() - 1];
                let (id, t) = (id.as_ref(), t.as_ref());
                let (t, chk) = t.strip_prefix('✓').map_or((t, false), |t| (t, true));
                match id {
                    "-" => {
                        AppendMenuW(m, MF_SEPARATOR, 0, null());
                    }
                    ">" => {
                        let s = CreatePopupMenu();
                        AppendMenuW(m, MF_POPUP, s as usize, wide(t).as_ptr());
                        st.push(s);
                    }
                    "<" => {
                        st.pop();
                    }
                    _ => {
                        let f = MF_STRING | if chk { MF_CHECKED } else { 0 } | if id.is_empty() { MF_GRAYED } else { 0 };
                        AppendMenuW(m, f, i + 1, wide(&t.replace('&', "&&")).as_ptr());
                    }
                }
            }
            let mut p = POINT { x: at.0, y: at.1 };
            ClientToScreen(self.w, &mut p);
            let _modal = super::ai::modal(i18n::t("メニュー"));
            let k = TrackPopupMenu(root, TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON, p.x, p.y, 0, self.w, null());
            DestroyMenu(root);
            (k > 0).then(|| v[k as usize - 1].0.as_ref().to_string())
        }
    }
    /// メニューから選んだものをそのまま実行する
    fn go_menu(&mut self, v: &[(&str, &str)], at: (i32, i32)) {
        if let Some(id) = self.menu(v, at) {
            self.run(&id);
        }
    }
    pub fn run(&mut self, id: &str) {
        let a = self.act();
        let at = match self.rib.as_ref().and_then(|r| r.rect(id.trim_end_matches('▼'))).filter(|_| self.lay.ribbon.h > 0) {
            Some(q) => (q.x, q.bottom()),
            None => {
                let q = self.cell_rect(a.0, a.1);
                (q.x.clamp(0, self.lay.w), q.bottom().clamp(self.lay.grid.y, self.lay.grid.bottom()))
            }
        };
        self.exec(id, at);
    }
    pub fn click(&mut self, id: &str, q: R) {
        self.exec(id, (q.x, q.bottom()));
    }
    /// 選択中の（作業グループならすべてのシートの）範囲
    pub fn targets(&mut self) -> Vec<(usize, Range)> {
        let sel = self.sels();
        let ids = if self.group.len() > 1 { self.group.clone() } else { vec![self.sh().id] };
        ids.iter().filter_map(|i| self.b.pos(*i).map(|p| (p, *i))).flat_map(|(p, id)| sel.iter().map(move |g| (p, Range { sheet: id, ..*g }))).collect()
    }
    pub fn each(&mut self, label: &str, mut f: impl FnMut(&mut Book, usize, Range) -> Res) -> bool {
        let t = self.targets();
        self.edit(label, |b| t.into_iter().try_for_each(|(si, g)| f(b, si, g))).is_some()
    }
    pub fn styled(&mut self, label: &str, mut f: impl FnMut(&mut Style, u32, u16)) {
        self.each(label, |b, si, g| b.restyle(si, g, &mut f));
    }
    pub fn style(&mut self) -> Rc<Style> {
        let a = self.act();
        let s = self.sh().style_at(a.0, a.1);
        self.b.styles.get(s).clone()
    }
    pub fn is_on(&self, id: &str, st: &Style, s: &Sheet) -> bool {
        let t = || self.vs.get(&s.id).and_then(|v| s.table_at(v.act.0, v.act.1));
        let ch = || match self.obj.and_then(|i| s.objs.get(i)).map(|o| &o.kind) {
            Some(ObjKind::Chart(c)) => Some(c),
            _ => None,
        };
        match id {
            "bold" => st.bold,
            "italic" => st.italic,
            "under" => st.under > 0,
            "strike" => st.strike,
            "top" => st.va == VA::Top,
            "middle" => st.va == VA::Center,
            "bottom" => st.va == VA::Bottom,
            "left" => st.ha == HA::Left,
            "center" => st.ha == HA::Center,
            "right" => st.ha == HA::Right,
            "wrap" => st.wrap,
            "lock" => st.locked,
            "merge" => self.vs.get(&s.id).is_some_and(|v| s.merge_at(v.act.0, v.act.1).is_some()),
            "painter" => self.brush.is_some(),
            "filter" => s.filter.is_some() || t().is_some_and(|t| t.filter.is_some()),
            "gridlines" => s.grid,
            "headings" => s.heads,
            "fbar" => self.fbar,
            "aipipe" => super::ai::enabled(),
            "zeros" => s.zeros,
            "showf" => s.formulas,
            "pagebreaks" => self.breaks,
            "freeze" => s.freeze != (0, 0),
            "split" => self.vs.get(&s.id).is_some_and(|v| v.split.is_some()),
            "protect" => s.protect.on,
            "protectbook" => self.b.locked,
            "shownotes" => !s.notes.is_empty() && s.notes.values().all(|n| n.show),
            "pgrid" => s.page.grid,
            "phead" => s.page.headings,
            "fitw" => s.page.fit == Some((1, 0)),
            "fitp" => s.page.fit == Some((1, 1)),
            "ttotal" => t().is_some_and(|t| t.totals),
            "tband" => t().is_some_and(|t| t.banded),
            "tfilter" => t().is_some_and(|t| t.filter.is_some()),
            "tfirst" => t().is_some_and(|t| t.first_col),
            "tlast" => t().is_some_and(|t| t.last_col),
            "clabels" => ch().is_some_and(|c| c.labels),
            "clegend" => ch().is_some_and(|c| c.legend > 0),
            "cgrid" => ch().is_some_and(|c| c.grid),
            _ => false,
        }
    }
    fn exec(&mut self, id: &str, at: (i32, i32)) {
        if self.ed.is_some() && !matches!(id, "fx" | "sum" | "pastename") && !id.starts_with("fn:") && !self.leave() {
            return;
        }
        let base = id.trim_end_matches('▼');
        if self.sh().protect.on && (LOCKED.contains(&base) || base.starts_with("chart:") || base.starts_with("spark:")) {
            return warn(self.w, i18n::t("シートが保護されているため、この操作はできません。\n[校閲] タブの [シートの保護] で解除できます。"));
        }
        if REPEAT.contains(&id) {
            self.last_cmd = id.into();
        }
        let st = self.style();
        let si = self.si();
        match id {
            // ───── クリップボード ─────
            "copy" => self.copy(false),
            "cut" => self.copy(true),
            "paste" => self.paste(Default::default()),
            "pastev" => self.paste_by("v"),
            "paste▼" => {
                let v = [("v", i18n::t("値")), ("vf", i18n::t("値と数値の書式")), ("f", i18n::t("数式")), ("ff", i18n::t("数式と数値の書式")), ("fmt", i18n::t("書式設定")), ("nb", i18n::t("罫線なし")), ("w", i18n::t("列幅")), ("t", i18n::t("行/列の入れ替え")), ("link", i18n::t("リンク貼り付け")), ("-", ""), ("sp", i18n::t("形式を選択して貼り付け..."))];
                if let Some(k) = self.menu(&v, at) {
                    self.paste_by(&k);
                }
            }
            "pastesp" => self.paste_by("sp"),
            // ───── フォント ─────
            "font" => {
                let v = fonts(self.w);
                let rows = v.iter().map(|f| Row { text: f.clone(), font: Some(f.clone()), ..Default::default() }).collect();
                let q = r(at.0, at.1, self.px(240), 0);
                if let Some(i) = pop::list(self.w, q, rows, v.iter().position(|x| **x == *st.font)) {
                    let f: Rc<str> = v[i].as_str().into();
                    self.styled(i18n::t("フォント"), |s, _, _| s.font = f.clone());
                }
            }
            "size" => {
                let v = ["6", "8", "9", "10", "10.5", "11", "12", "14", "16", "18", "20", "22", "24", "26", "28", "36", "48", "72", i18n::t("その他...")];
                let cur = numfmt::general(st.size as f64 / 100.0);
                let Some(i) = pop::list(self.w, r(at.0, at.1, self.px(80), 0), pop::rows(&v), v.iter().position(|x| *x == cur)) else { return };
                let n = if i == v.len() - 1 { Form::new(i18n::t("フォント サイズ")).text(i18n::t("サイズ (1～409)"), &cur).show(self.w).and_then(|f| f.n(0)) } else { v[i].parse().ok() };
                if let Some(n) = n.filter(|n| (1.0..=409.0).contains(n)) {
                    self.styled(i18n::t("フォント サイズ"), |s, _, _| s.size = (n * 100.0) as u32);
                }
            }
            "bigger" | "smaller" => {
                const V: [u32; 18] = [600, 800, 900, 1000, 1100, 1200, 1400, 1600, 1800, 2000, 2200, 2400, 2600, 2800, 3600, 4800, 7200, 9600];
                let up = id == "bigger";
                self.styled(i18n::t("フォント サイズ"), |s, _, _| s.size = if up { V.iter().find(|v| **v > s.size).copied().unwrap_or(s.size) } else { V.iter().rev().find(|v| **v < s.size).copied().unwrap_or(s.size) });
            }
            "bold" => self.styled(i18n::t("太字"), |s, _, _| s.bold = !st.bold),
            "italic" => self.styled(i18n::t("斜体"), |s, _, _| s.italic = !st.italic),
            "under" => self.styled(i18n::t("下線"), |s, _, _| s.under = (st.under == 0) as u8),
            "under▼" => {
                if let Some(k) = self.menu(&[("1", i18n::t("下線")), ("2", i18n::t("二重下線")), ("3", i18n::t("下線（会計）")), ("4", i18n::t("二重下線（会計）")), ("0", i18n::t("なし"))], at) {
                    self.styled(i18n::t("下線"), |s, _, _| s.under = k.parse().unwrap_or(0));
                }
            }
            "strike" => self.styled(i18n::t("取り消し線"), |s, _, _| s.strike = !st.strike),
            "border" => self.put_border(self.last_border as usize, 0),
            "borderbox" => self.put_border(6, 0),
            "noborder" => self.put_border(4, 0),
            "border▼" => {
                let mut v: Vec<(String, &str)> = BORDERS.iter().enumerate().map(|(i, b)| (i.to_string(), i18n::t(b.0))).collect();
                v.push(("-".into(), ""));
                v.push(("more".into(), i18n::t("その他の罫線...")));
                match self.menu(&v, at).as_deref() {
                    Some("more") => self.cells(3),
                    Some(k) => {
                        let i: usize = k.parse().unwrap_or(0);
                        self.last_border = i as u8;
                        self.put_border(i, 0);
                        self.last_cmd = "border".into();
                    }
                    None => {}
                }
            }
            "fill" | "fill▼" => {
                if id.ends_with('▼') {
                    let Some(c) = pop::palette(self.w, at, i18n::t("塗りつぶしなし"), self.last_fill) else { return };
                    self.last_fill = c;
                    self.last_cmd = "fill".into();
                }
                let c = self.last_fill;
                self.styled(i18n::t("塗りつぶしの色"), |s, _, _| (s.pattern, s.fill) = (c.is_some() as u8, c.unwrap_or(AUTO)));
            }
            "color" | "color▼" => {
                if id.ends_with('▼') {
                    let Some(c) = pop::palette(self.w, at, i18n::t("自動"), self.last_color) else { return };
                    self.last_color = c;
                    self.last_cmd = "color".into();
                }
                let c = self.last_color.unwrap_or(AUTO);
                self.styled(i18n::t("フォントの色"), |s, _, _| s.color = c);
            }
            // ───── 配置 ─────
            "top" | "middle" | "bottom" => {
                let v = [VA::Top, VA::Center, VA::Bottom][["top", "middle", "bottom"].iter().position(|x| *x == id).unwrap_or(0)];
                self.styled(i18n::t("縦位置"), |s, _, _| s.va = v);
            }
            "left" | "center" | "right" => {
                let v = [HA::Left, HA::Center, HA::Right][["left", "center", "right"].iter().position(|x| *x == id).unwrap_or(0)];
                let v = if st.ha == v { HA::General } else { v };
                self.styled(i18n::t("横位置"), |s, _, _| s.ha = v);
            }
            "wrap" => self.styled(i18n::t("折り返し"), |s, _, _| s.wrap = !st.wrap),
            "rot" => {
                if let Some(k) = self.menu(&[("45", i18n::t("左回りに回転")), ("135", i18n::t("右回りに回転")), ("255", i18n::t("縦書き")), ("90", i18n::t("左へ 90 度回転")), ("180", i18n::t("右へ 90 度回転")), ("0", i18n::t("回転なし")), ("-", ""), ("x", i18n::t("セルの配置の設定..."))], at) {
                    match k.parse::<u8>() {
                        Ok(n) => self.styled(i18n::t("文字の方向"), |s, _, _| s.rot = n),
                        _ => self.cells(1),
                    }
                }
            }
            "indent" => self.styled(i18n::t("インデント"), |s, _, _| {
                s.indent = (s.indent + 1).min(250);
                if s.ha == HA::General {
                    s.ha = HA::Left;
                }
            }),
            "outdent" => self.styled(i18n::t("インデント"), |s, _, _| s.indent = s.indent.saturating_sub(1)),
            "merge" => {
                let g = self.sel();
                let on = self.sh().merges.iter().any(|m| m.intersect(&g).is_some());
                self.merge(if on { "un" } else { "mc" });
            }
            "merge▼" => {
                if let Some(k) = self.menu(&[("mc", i18n::t("セルを結合して中央揃え")), ("ma", i18n::t("横方向に結合")), ("m", i18n::t("セルの結合")), ("un", i18n::t("セル結合の解除"))], at) {
                    self.merge(&k);
                }
            }
            // ───── 表示形式 ─────
            "fmt" => {
                let mut v: Vec<&str> = FORMATS.iter().map(|f| i18n::t(f.0)).collect();
                v.push(i18n::t("その他の表示形式..."));
                let cur = FORMATS.iter().position(|f| *f.1 == *st.fmt);
                if let Some(i) = pop::list(self.w, r(at.0, at.1, self.px(170), 0), pop::rows(&v), cur) {
                    if i < FORMATS.len() {
                        self.set_fmt(FORMATS[i].1);
                    } else {
                        self.cells(0);
                    }
                }
            }
            "yen" => self.set_fmt(FORMATS[3].1),
            "percent" => self.set_fmt("0%"),
            "comma" => self.set_fmt("#,##0"),
            "fdate" => self.set_fmt("yyyy/m/d"),
            "decup" | "decdown" => {
                let a = self.act();
                let n = self.sh().val(a.0, a.1).num().unwrap_or(0.0);
                let f: Rc<str> = numfmt::change_decimals(&st.fmt, n, id == "decup").into();
                self.styled(i18n::t("小数点以下の桁数"), |s, _, _| s.fmt = f.clone());
            }
            "cells" => self.cells(0),
            "styles" => {
                let rows = PRESETS.iter().map(|p| Row { text: i18n::t(p.0).into(), bold: p.3, color: Some(if p.1 == AUTO { 0 } else { p.1 }), fill: Some(p.2).filter(|c| *c != AUTO), ..Default::default() }).collect();
                if let Some(i) = pop::list(self.w, r(at.0, at.1, self.px(200), 0), rows, None) {
                    let p = &PRESETS[i];
                    let d = (**self.b.styles.get(0)).clone();
                    self.styled(i18n::t("セルのスタイル"), |s, _, _| {
                        if i == 0 {
                            return *s = d.clone();
                        }
                        (s.named, s.bold) = (p.0.into(), p.3);
                        s.color = p.1;
                        if p.2 != AUTO {
                            (s.pattern, s.fill) = (1, p.2);
                        }
                        if p.4 > 0 {
                            s.size = p.4;
                        }
                        if !p.5.is_empty() {
                            s.fmt = p.5.into();
                        }
                        if p.0 == i18n::t("集計") {
                            (s.border[1], s.border[3]) = (Line { kind: 1, color: 0x4472C4 }, Line { kind: 6, color: 0x4472C4 });
                        }
                    });
                }
            }
            "painter" => self.painter(false),
            // ───── 挿入・削除 ─────
            "insert" => self.go_menu(&[("inscells", i18n::t("セルの挿入...")), ("insrow", i18n::t("シートの行を挿入")), ("inscol", i18n::t("シートの列を挿入")), ("-", ""), ("addsheet", i18n::t("シートの挿入"))], at),
            "delete" => self.go_menu(&[("delcells", i18n::t("セルの削除...")), ("delrow", i18n::t("シートの行を削除")), ("delcol", i18n::t("シートの列を削除")), ("-", ""), ("delsheet", i18n::t("シートの削除"))], at),
            "insrow" | "inscol" | "delrow" | "delcol" => {
                let (ins, row) = (id.starts_with("ins"), id.ends_with("row"));
                self.shift_all(row, ins, true);
            }
            "inscells" | "delcells" => {
                let g = self.sel();
                let ins = id == "inscells";
                let (fr, fc) = (g.c1 == 0 && g.c2 == MAX_COL, g.r1 == 0 && g.r2 == MAX_ROW);
                if fr || fc {
                    return self.shift_all(fr, ins, true);
                }
                let v = if ins { [i18n::t("右方向にシフト"), i18n::t("下方向にシフト"), i18n::t("行全体"), i18n::t("列全体")] } else { [i18n::t("左方向にシフト"), i18n::t("上方向にシフト"), i18n::t("行全体"), i18n::t("列全体")] };
                let Some(f) = Form::new(if ins { i18n::t("セルの挿入") } else { i18n::t("セルの削除") }).list("", &v, 1, 4).width(220, 0).show(self.w) else { return };
                let k = f.i(0);
                self.shift_all(k == 1 || k == 2, ins, k > 1);
            }
            "format" => self.go_menu(
                &[
                    ("rowh", i18n::t("行の高さ...")),
                    ("autorow", i18n::t("行の高さの自動調整")),
                    ("colw", i18n::t("列の幅...")),
                    ("autocol", i18n::t("列の幅の自動調整")),
                    ("stdw", i18n::t("既定の幅...")),
                    ("-", ""),
                    (">", i18n::t("非表示/再表示")),
                    ("hiderow", i18n::t("行を表示しない")),
                    ("hidecol", i18n::t("列を表示しない")),
                    ("hidesheet", i18n::t("シートを表示しない")),
                    ("-", ""),
                    ("showrow", i18n::t("行の再表示")),
                    ("showcol", i18n::t("列の再表示")),
                    ("showsheet", i18n::t("シートの再表示...")),
                    ("<", ""),
                    ("-", ""),
                    ("renamesheet", i18n::t("シート名の変更...")),
                    ("movesheet", i18n::t("シートの移動またはコピー...")),
                    ("tabcolor", i18n::t("シート見出しの色")),
                    ("-", ""),
                    ("protect", i18n::t("シートの保護...")),
                    ("lock", i18n::t("セルのロック")),
                    ("cells", i18n::t("セルの書式設定...")),
                ],
                at,
            ),
            "rowh" => {
                let a = self.act();
                let h = self.sh().rows.get(&a.0).and_then(|i| i.height).unwrap_or(self.sh().def_h);
                if let Some(n) = Form::new(i18n::t("行の高さ")).text(i18n::t("高さ (0～409)"), &h.to_string()).width(280, 120).show(self.w).and_then(|f| f.n(0)) {
                    self.rows_do(i18n::t("行の高さ"), |i| (i.height, i.custom, i.hidden) = (Some((n as f32).clamp(0.0, 409.0)), true, n <= 0.0));
                }
            }
            "colw" => {
                let a = self.act();
                let w = self.sh().colinfo.get(&a.1).and_then(|i| i.width).unwrap_or(self.sh().def_w);
                if let Some(n) = Form::new(i18n::t("列の幅")).text(i18n::t("幅 (0～255)"), &w.to_string()).width(280, 120).show(self.w).and_then(|f| f.n(0)) {
                    self.cols_do(i18n::t("列の幅"), |i| (i.auto, i.width, i.hidden) = (false, Some((n as f32).clamp(0.0, 255.0)), n <= 0.0));
                }
            }
            "stdw" => {
                let w = self.sh().def_w;
                if let Some(n) = Form::new(i18n::t("既定の幅")).text(i18n::t("標準の列幅"), &w.to_string()).width(280, 120).show(self.w).and_then(|f| f.n(0)) {
                    self.edit(i18n::t("既定の幅"), |b| {
                        b.sheet_mut(si).def_w = (n as f32).clamp(0.5, 255.0);
                        Ok(())
                    });
                }
            }
            "autorow" => {
                let v: Vec<u32> = self.sels().iter().map(|g| self.b.clip_used(si, *g)).flat_map(|g| g.r1..=g.r2).collect();
                self.edit(i18n::t("行の高さの自動調整"), |b| {
                    for r in v.iter().filter(|r| b.sheets[si].rows.contains_key(r)).copied().collect::<Vec<_>>() {
                        b.sheet_mut(si).row_mut(r).custom = false;
                    }
                    Ok(())
                });
                self.fit_rows(v.into_iter(), true);
                self.after(None);
            }
            "autocol" => {
                let g = self.sel();
                let rows = (g.r2 < MAX_ROW).then_some((g.r1, g.r2));
                self.fit_col_list((g.c1..=g.c2).collect(), rows);
            }
            "hiderow" => self.rows_do(i18n::t("行を表示しない"), |i| i.hidden = true),
            "hidecol" => self.cols_do(i18n::t("列を表示しない"), |i| i.hidden = true),
            "showrow" => self.rows_do(i18n::t("行の再表示"), |i| i.hidden = false),
            "showcol" => self.cols_do(i18n::t("列の再表示"), |i| i.hidden = false),
            // ───── 編集 ─────
            "fillmenu" => self.go_menu(&[("filldown", i18n::t("下方向へコピー (Ctrl+D)")), ("fillright", i18n::t("右方向へコピー (Ctrl+R)")), ("fillup", i18n::t("上方向へコピー")), ("fillleft", i18n::t("左方向へコピー")), ("-", ""), ("series", i18n::t("連続データの作成...")), ("flash", i18n::t("フラッシュ フィル (Ctrl+E)"))], at),
            "filldown" | "fillright" | "fillup" | "fillleft" => {
                self.each(i18n::t("フィル"), |b, si, mut g| {
                    // 1行（列）だけ選んでいるときは、隣から写す
                    let src = match id {
                        "filldown" => {
                            g.r1 -= (g.rows() == 1 && g.r1 > 0) as u32;
                            Range { r2: g.r1, ..g }
                        }
                        "fillright" => {
                            g.c1 -= (g.cols() == 1 && g.c1 > 0) as u16;
                            Range { c2: g.c1, ..g }
                        }
                        "fillup" => Range { r1: g.r2, ..g },
                        _ => Range { c1: g.c2, ..g },
                    };
                    if src == g {
                        return Ok(());
                    }
                    b.fill(si, src, g, Fill::Copy)
                });
            }
            "series" => {
                let g = self.sel();
                let Some(f) = Form::new(i18n::t("連続データ"))
                    .combo(i18n::t("範囲"), &[i18n::t("行"), i18n::t("列")], (g.rows() >= g.cols()) as usize)
                    .combo(i18n::t("種類"), &[i18n::t("加算"), i18n::t("乗算"), i18n::t("日付（日）"), i18n::t("日付（週日）"), i18n::t("日付（月）"), i18n::t("日付（年）")], 0)
                    .text(i18n::t("増分値"), "1")
                    .text(i18n::t("停止値（省略可）"), "")
                    .show(self.w)
                else {
                    return;
                };
                let (vert, kind, step, stop) = (f.i(0) == 1, f.i(1) as u8, f.n(2).unwrap_or(1.0), f.n(3));
                self.edit(i18n::t("連続データ"), |b| b.series(si, g, vert, kind, step, stop));
            }
            "clear" => self.go_menu(&[("clearall", i18n::t("すべてクリア")), ("clearf", i18n::t("書式のクリア")), ("clearc", i18n::t("数式と値のクリア")), ("clearn", i18n::t("メモのクリア")), ("clearl", i18n::t("ハイパーリンクのクリア"))], at),
            "clearall" | "clearf" | "clearc" | "clearn" | "clearl" => {
                let k = id.as_bytes()[5];
                let a = k == b'a';
                self.each(i18n::t("クリア"), |b, si, g| b.clear(si, g, a || k == b'c', a || k == b'f', a || k == b'n', a || k == b'l'));
            }
            "sortmenu" => self.go_menu(&[("asc", i18n::t("昇順")), ("desc", i18n::t("降順")), ("sort", i18n::t("ユーザー設定の並べ替え...")), ("-", ""), ("filter", i18n::t("フィルター")), ("unfilter", i18n::t("クリア")), ("refilter", i18n::t("再適用"))], at),
            "findmenu" => self.go_menu(
                &[
                    ("find", i18n::t("検索... (Ctrl+F)")),
                    ("replace", i18n::t("置換... (Ctrl+H)")),
                    ("goto", i18n::t("ジャンプ... (Ctrl+G)")),
                    ("special", i18n::t("条件を選択してジャンプ...")),
                    ("-", ""),
                    ("sp:formula", i18n::t("数式")),
                    ("sp:note", i18n::t("メモ")),
                    ("sp:cf", i18n::t("条件付き書式")),
                    ("sp:const", i18n::t("定数")),
                    ("sp:dv", i18n::t("データの入力規則")),
                ],
                at,
            ),
            // ───── シート ─────
            "addsheet" => {
                let at = si + 1;
                self.edit(i18n::t("シートの挿入"), |b| b.insert_sheet(at));
                self.group.clear();
                let i = at.min(self.b.sheets.len() - 1);
                self.show_sheet(i);
            }
            "delsheet" => {
                let ids = if self.group.len() > 1 { self.group.clone() } else { vec![self.sh().id] };
                let data = ids.iter().filter_map(|i| self.b.sheet(*i)).any(|s| s.used_content().is_some() || !s.objs.is_empty());
                if data && ask(self.w, i18n::t("選んだシートを削除しますか?\nシートの内容も消えます（元に戻す で取り消せます）。"), false) != Some(true) {
                    return;
                }
                self.group.clear();
                self.edit(i18n::t("シートの削除"), |b| ids.iter().try_for_each(|i| b.pos(*i).map_or(Ok(()), |p| b.delete_sheet(p))));
                if self.sh().state != 0 {
                    if let Some(i) = self.b.sheets.iter().position(|s| s.state == 0) {
                        self.show_sheet(i);
                    }
                }
            }
            "renamesheet" => {
                let n = self.sh().name.clone();
                if let Some(f) = Form::new(i18n::t("シート名の変更")).text(i18n::t("シート名"), &n).width(320, 90).show(self.w) {
                    self.edit(i18n::t("シート名の変更"), |b| b.rename_sheet(si, f.s(0).trim()));
                }
            }
            "movesheet" => {
                let mut v: Vec<String> = self.b.sheets.iter().map(|s| s.name.clone()).collect();
                v.push(i18n::t("(末尾へ移動)").into());
                let Some(f) = Form::new(i18n::t("シートの移動またはコピー")).list(i18n::t("挿入先（前）"), &v, si, 8).check(i18n::t("コピーを作成する"), false).show(self.w) else { return };
                let (to, copy) = (f.i(0), f.b(1));
                let id = self.sh().id;
                self.edit(if copy { i18n::t("シートのコピー") } else { i18n::t("シートの移動") }, |b| if copy { b.copy_sheet(si, to) } else { b.move_sheet(si, if to > si { to - 1 } else { to }) });
                if let Some(i) = if copy { Some(to) } else { self.b.pos(id) } {
                    self.show_sheet(i);
                }
            }
            "copysheet" => {
                self.edit(i18n::t("シートのコピー"), |b| b.copy_sheet(si, si + 1));
                self.show_sheet(si + 1);
            }
            "tabcolor" => {
                let cur = self.sh().tab;
                if let Some(c) = pop::palette(self.w, (at.0, at.1), i18n::t("色なし"), cur) {
                    let ids = if self.group.len() > 1 { self.group.clone() } else { vec![self.sh().id] };
                    self.edit(i18n::t("シート見出しの色"), |b| {
                        for p in ids.iter().filter_map(|i| b.pos(*i)).collect::<Vec<_>>() {
                            b.sheet_mut(p).tab = c;
                        }
                        Ok(())
                    });
                }
            }
            "hidesheet" => {
                if self.b.locked {
                    return warn(self.w, i18n::t("ブックが保護されているため、シートの構成は変更できません。"));
                }
                if self.b.sheets.iter().filter(|s| s.state == 0).count() < 2 {
                    return warn(self.w, i18n::t("表示するシートが少なくとも 1 枚必要です。"));
                }
                self.edit(i18n::t("シートを表示しない"), |b| {
                    b.sheet_mut(si).state = 1;
                    Ok(())
                });
                let n = self.b.sheets.len();
                if let Some(i) = (si + 1..n).chain((0..si).rev()).find(|i| self.b.sheets[*i].state == 0) {
                    self.show_sheet(i);
                }
            }
            "showsheet" => {
                if self.b.locked {
                    return warn(self.w, i18n::t("ブックが保護されているため、シートの構成は変更できません。"));
                }
                let v: Vec<(usize, String)> = self.b.sheets.iter().enumerate().filter(|s| s.1.state == 1).map(|(i, s)| (i, s.name.clone())).collect();
                if v.is_empty() {
                    return say(self.w, i18n::t("表示していないシートはありません。"));
                }
                let n: Vec<&String> = v.iter().map(|x| &x.1).collect();
                if let Some(f) = Form::new(i18n::t("シートの再表示")).list("", &n, 0, 8).width(260, 0).show(self.w) {
                    let i = v[f.i(0)].0;
                    self.edit(i18n::t("シートの再表示"), |b| {
                        b.sheet_mut(i).state = 0;
                        Ok(())
                    });
                    self.show_sheet(i);
                }
            }
            "allsheets" => {
                self.group = self.b.sheets.iter().filter(|s| s.state == 0).map(|s| s.id).collect();
                self.redraw();
            }
            "ungroupsheets" => {
                self.group.clear();
                self.redraw();
            }
            "protect" => {
                let p = self.sh().protect.clone();
                if p.on {
                    if p.needs_password() {
                        let Some(f) = Form::new(i18n::t("シート保護の解除")).pass(i18n::t("パスワード")).show(self.w) else { return };
                        match p.check(f.s(0)) {
                            Some(true) => {}
                            Some(false) => return warn(self.w, i18n::t("パスワードが正しくありません。")),
                            None => return warn(self.w, i18n::t("このブックの保護方式には対応していません。作成したアプリで解除してください。")),
                        }
                    }
                    self.edit(i18n::t("シート保護の解除"), |b| {
                        b.sheet_mut(si).protect = Default::default();
                        Ok(())
                    });
                } else {
                    let Some(f) =
                        Form::new(i18n::t("シートの保護")).note(i18n::t("ロックされたセルを変更できないようにします。\nパスワードは省略できます。忘れると解除できません。")).pass(i18n::t("パスワード")).pass(i18n::t("確認のため再入力")).show(self.w)
                    else {
                        return;
                    };
                    if f.s(1) != f.s(2) {
                        return warn(self.w, i18n::t("2つのパスワードが一致しません。"));
                    }
                    self.edit(i18n::t("シートの保護"), |b| {
                        b.sheet_mut(si).protect = crypt::lock(f.s(1));
                        Ok(())
                    });
                }
            }
            "protectbook" => {
                self.b.locked = !self.b.locked;
                self.b.modified = true;
                self.title();
                self.msg = if self.b.locked { i18n::t("シートの追加・削除・名前の変更をできないようにしました") } else { i18n::t("ブックの保護を解除しました") }.into();
                self.redraw();
            }
            "lock" => self.styled(i18n::t("セルのロック"), |s, _, _| s.locked = !st.locked),
            // ───── 表示 ─────
            "gridlines" => self.view_set(|s| s.grid = !s.grid),
            "headings" => self.view_set(|s| s.heads = !s.heads),
            "zeros" => self.view_set(|s| s.zeros = !s.zeros),
            "showf" => self.view_set(|s| s.formulas = !s.formulas),
            "fbar" | "fbarbig" | "pagebreaks" | "full" => {
                match id {
                    "fbar" => self.fbar = !self.fbar,
                    "fbarbig" => self.fbar_lines = if self.fbar_lines > 1 { 1 } else { 4 },
                    "pagebreaks" => self.breaks = !self.breaks,
                    _ => self.fold = !self.fold,
                }
                self.rib = None;
                self.layout();
                self.redraw();
            }
            "zoom" => {
                let z = self.sh().zoom;
                if let Some(n) = Form::new(i18n::t("ズーム")).pick(i18n::t("倍率 (10～400%)"), &["400", "200", "150", "125", "100", "75", "50", "25"], &z.to_string()).width(280, 130).show(self.w).and_then(|f| f.n(0)) {
                    self.set_zoom(n.clamp(10.0, 400.0) as u16);
                }
            }
            "zoom100" => self.set_zoom(100),
            "zoomsel" => {
                let g = self.sel();
                let g = self.b.clip_used(si, g);
                let (geo, _) = self.geo();
                let (_, _, w, h) = geo.rect(&g);
                let c = self.lay.cells;
                let k = (c.w as f64 / w.max(1) as f64).min(c.h as f64 / h.max(1) as f64) * self.sh().zoom as f64;
                self.set_zoom(k.clamp(10.0, 400.0) as u16);
                self.v().top = (g.r1, g.c1);
                self.layout();
                self.redraw();
            }
            "freeze" | "freeze▼" | "fz:row" | "fz:col" => {
                let k = if id == "freeze▼" {
                    match self.menu(&[("freeze", i18n::t("選んだセルの上と左を固定")), ("fz:row", i18n::t("先頭行の固定")), ("fz:col", i18n::t("先頭列の固定")), ("-", ""), ("un", i18n::t("固定の解除"))], at) {
                        Some(k) => k,
                        None => return,
                    }
                } else if id == "freeze" && self.sh().freeze != (0, 0) {
                    "un".into()
                } else {
                    id.into()
                };
                let a = self.act();
                let f = match &*k {
                    "un" => (0, 0),
                    "fz:row" => (1, 0),
                    "fz:col" => (0, 1),
                    _ if a == (0, 0) => (1, 0),
                    _ => a,
                };
                // 固定する部分が画面より大きいと動かせなくなる
                let (g, _) = self.geo();
                if g.rows.pos(f.0) > self.lay.cells.h as i64 * 4 / 5 || g.cols.pos(f.1 as u32) > self.lay.cells.w as i64 * 4 / 5 {
                    return warn(self.w, i18n::t("固定する範囲が画面に収まりません。もっと上か左のセルを選んでください。"));
                }
                self.view_set(|s| s.freeze = f);
                self.v().split = None;
                self.b.modified = true;
                self.title();
            }
            "split" => {
                // 選んだセルの上と左で分ける。もう一度でやめる
                if self.v().split.is_some() {
                    self.v().split = None;
                } else {
                    let a = self.act();
                    let q = self.cell_rect(a.0, a.1);
                    let c = self.lay.cells;
                    let (mut h, w) = (q.y - c.y, q.x - c.x);
                    if h <= 0 && w <= 0 {
                        h = c.h / 2;
                    }
                    if self.sh().freeze != (0, 0) {
                        self.view_set(|s| s.freeze = (0, 0));
                    }
                    let v = self.v();
                    v.stop = v.top;
                    v.split = Some((h.max(0), w.max(0)));
                }
                self.layout();
                self.redraw();
            }
            "outlinesym" => {
                self.no_outline = !self.no_outline;
                self.layout();
                self.redraw();
            }
            "hideobj" => {
                self.no_objs = !self.no_objs;
                if self.no_objs {
                    self.obj = None;
                }
                self.redraw();
            }
            "corner" => {
                let g = self.sel();
                let a = self.act();
                let v = [(g.r1, g.c1), (g.r1, g.c2), (g.r2, g.c2), (g.r2, g.c1)];
                let i = v.iter().position(|x| *x == a).unwrap_or(3);
                let n = v[(i + 1) % 4];
                self.v().act = n;
                self.reveal(n.0, n.1);
                self.layout();
                self.moved();
            }
            "all" => self.select_all(),
            "region" => {
                let a = self.act();
                let g = self.sh().region(a.0, a.1);
                self.widen(g);
            }
            "undo" => self.undo(false),
            "redo" => self.undo(true),
            "date" | "time" => {
                let t = self.now_text(id == "date");
                self.put_text(&t);
            }
            "palette" => self.pal_open(),
            "more" => self.more_menu(r(at.0, at.1, 0, 0)),
            "help" => say(
                self.w,
                &format!("{} {}{}", i18n::t("かるシート"), env!("CARGO_PKG_VERSION"), i18n::t("\n\nよく使うキー\nAlt+Q または F1 やりたいこと検索\nF2 編集　F4 絶対参照・繰り返し　F9 再計算\nCtrl+1 セルの書式設定　Ctrl+T テーブル\nCtrl+Shift+L フィルター　Ctrl+E フラッシュ フィル\nCtrl+; 今日の日付　Ctrl+: 今の時刻\nAlt+Enter セル内で改行　Alt+↓ リストを開く\nCtrl+PageUp / PageDown シートの切り替え")),
            ),
            _ => self.exec2(id, at),
        }
    }
    pub fn now_text(&self, date: bool) -> String {
        let (y, m, d, t) = karusheet::platform::local_time();
        if date {
            format!("{y}/{m}/{d}")
        } else {
            let k = (t / 60.0) as i64;
            format!("{}:{:02}", k / 60, k % 60)
        }
    }
    /// 今のセルに文字を入れる（キー入力と同じ扱い）
    pub fn put_text(&mut self, t: &str) {
        if self.begin(Some(t), false) {
            self.commit(super::edit::How::Normal);
        }
    }
    pub fn set_fmt(&mut self, f: &str) {
        let f: Rc<str> = f.into();
        self.styled(i18n::t("表示形式"), |s, _, _| s.fmt = f.clone());
    }
    fn put_border(&mut self, i: usize, color: Rgb) {
        let (n, w, k) = BORDERS[i.min(BORDERS.len() - 1)];
        self.each(i18n::t(n), |b, si, g| b.borders(si, g, w, Line { kind: k, color }));
    }
    fn merge(&mut self, k: &str) {
        if k == "un" {
            self.each(i18n::t("セル結合の解除"), |b, si, g| {
                b.unmerge(si, g);
                Ok(())
            });
            return;
        }
        let s = self.sh().clone();
        for g in self.sels() {
            if g.is_cell() {
                return warn(self.w, i18n::t("結合するセルを 2 つ以上選んでください。"));
            }
            let n = s.iter(g).filter(|x| x.2.has_content()).take(2).count();
            if n > 1 && k != "ma" && ask(self.w, i18n::t("セルを結合すると、左上の端にあるセルの値だけが残り、ほかの値は消えます。\n続けますか?"), false) != Some(true)
            {
                return;
            }
        }
        self.each(i18n::t("セルの結合"), |b, si, g| b.merge(si, g, k == "ma", k == "mc"));
        let g = self.sel();
        self.select(g);
    }
    pub fn painter(&mut self, keep: bool) {
        if self.brush.is_some() && !keep {
            self.brush = None;
        } else {
            let (si, g) = (self.si(), self.sel());
            self.brush = Some((self.b.copy(si, g, false), keep));
        }
        self.redraw();
    }
    /// 行・列・セルの挿入と削除。whole は行全体・列全体
    fn shift_all(&mut self, rows: bool, ins: bool, whole: bool) {
        let label = karusheet::tf!(
            "{0}の{1}",
            if !whole {
                "セル"
            } else if rows {
                "行"
            } else {
                "列"
            },
            if ins { "挿入" } else { "削除" }
        );
        let mut t = self.targets();
        // 下（右）から処理して、残りの位置がずれないようにする
        t.sort_by_key(|(_, g)| std::cmp::Reverse((g.r1, g.c1)));
        if !rows {
            t.sort_by_key(|(_, g)| std::cmp::Reverse(g.c1));
        }
        // コピー中なら、空けた所に貼り付ける
        let clip = self.clip.as_ref().map(|c| c.0.clone()).filter(|c| ins && t.len() == 1 && !c.cut);
        let mut dest = None;
        let d = &mut dest;
        self.edit(&label, |b| {
            for (si, mut g) in t {
                if let Some(c) = &clip {
                    (g.r2, g.c2) = (g.r2.max(g.r1 + c.rows.len().max(1) as u32 - 1), g.c2.max((g.c1 + (c.g.c2 - c.g.c1)).min(MAX_COL)));
                    if c.g.r2 == MAX_ROW {
                        g.r2 = MAX_ROW;
                    }
                }
                if whole && rows {
                    (g.c1, g.c2) = (0, MAX_COL);
                } else if whole {
                    (g.r1, g.r2) = (0, MAX_ROW);
                }
                b.shift(si, g, rows, ins)?;
                if let Some(c) = &clip {
                    b.paste(si, g, c, Default::default())?;
                    *d = Some(g);
                }
            }
            Ok(())
        });
        if let Some(g) = dest {
            self.clip_cancel();
            self.select(g);
        }
    }
    fn rows_do(&mut self, label: &str, mut f: impl FnMut(&mut RowInfo)) {
        self.each(label, |b, si, g| {
            // 列全体を選んでいるときは、設定のある行と使っている行だけ
            let end = if g.r2 - g.r1 > 100_000 { b.sheets[si].used().map_or(0, |u| u.0).max(b.sheets[si].rows.keys().last().copied().unwrap_or(0)).max(g.r1) } else { g.r2 };
            for r in g.r1..=end.min(g.r2) {
                f(b.sheet_mut(si).row_mut(r));
            }
            Ok(())
        });
    }
    fn cols_do(&mut self, label: &str, mut f: impl FnMut(&mut ColInfo)) {
        self.each(label, |b, si, g| {
            (g.c1..=g.c2).for_each(|c| f(b.sheet_mut(si).col_mut(c)));
            Ok(())
        });
    }
    /// セルの書式設定。変えた項目だけを反映する
    fn cells(&mut self, page: usize) {
        let o = self.style();
        let a = self.act();
        let v = self.sh().val(a.0, a.1);
        let g = self.sel();
        let merged = self.sh().merges.iter().any(|m| m.intersect(&g).is_some());
        let mut names: Vec<&str> = FORMATS.iter().map(|f| i18n::t(f.0)).collect();
        names.push(i18n::t("ユーザー定義（下の欄に入力）"));
        let cat = FORMATS.iter().position(|f| *f.1 == *o.fmt).unwrap_or(FORMATS.len());
        let deg = match o.rot {
            255 => 0,
            n if n > 90 => 90 - n as i32,
            n => n as i32,
        };
        let op = |c: Rgb| Some(c).filter(|c| *c != AUTO);
        let mut bn = vec![i18n::t("変更しない")];
        bn.extend(BORDERS.iter().map(|b| i18n::t(b.0)));
        bn.extend([i18n::t("斜線（右下がり）"), i18n::t("斜線（右上がり）")]);
        let pickf = |f: &Vals| if f.i(0) != cat && f.i(0) < FORMATS.len() { FORMATS[f.i(0)].1.to_string() } else { f.s(1).to_string() };
        let Some(f) = Form::new(i18n::t("セルの書式設定"))
            .width(440, 130)
            .page(i18n::t("表示形式"))
            .list(i18n::t("分類"), &names, cat, 9)
            .text(i18n::t("表示形式"), &o.fmt)
            .note(i18n::t("例: #,##0.00 / yyyy/mm/dd / [赤]0;-0 / 0\"個\""))
            .page(i18n::t("配置"))
            .combo(i18n::t("横位置"), &i18n::tv(&HA_JA), o.ha as usize)
            .combo(i18n::t("縦位置"), &i18n::tv(&VA_JA), o.va as usize)
            .text(i18n::t("インデント"), &o.indent.to_string())
            .text(i18n::t("角度 (-90～90)"), &deg.to_string())
            .check(i18n::t("縦書き"), o.rot == 255)
            .check(i18n::t("折り返して全体を表示する"), o.wrap)
            .check(i18n::t("縮小して全体を表示する"), o.shrink)
            .check(i18n::t("セルを結合する"), merged)
            .page(i18n::t("フォント"))
            .pick(i18n::t("フォント名"), &fonts(self.w), &o.font)
            .pick(i18n::t("サイズ"), &["8", "9", "10", "10.5", "11", "12", "14", "16", "18", "20", "24", "28", "36", "48", "72"], &numfmt::general(o.size as f64 / 100.0))
            .check(i18n::t("太字"), o.bold)
            .check(i18n::t("斜体"), o.italic)
            .combo(i18n::t("下線"), &[i18n::t("なし"), i18n::t("下線"), i18n::t("二重下線"), i18n::t("下線（会計）"), i18n::t("二重下線（会計）")], o.under as usize)
            .check(i18n::t("取り消し線"), o.strike)
            .combo(i18n::t("文字飾り"), &[i18n::t("なし"), i18n::t("上付き"), i18n::t("下付き")], o.script as usize)
            .color(i18n::t("色"), op(o.color))
            .page(i18n::t("罫線"))
            .combo(i18n::t("位置"), &bn, 0)
            .combo(i18n::t("線の種類"), &i18n::tv(&LINES), 1)
            .color(i18n::t("線の色"), None)
            .page(i18n::t("塗りつぶし"))
            .color(i18n::t("背景色"), op(o.fill).filter(|_| o.pattern > 0))
            .combo(i18n::t("パターン"), &i18n::tv(&PAT_JA), o.pattern as usize)
            .color(i18n::t("パターンの色"), op(o.pat_color))
            .page(i18n::t("保護"))
            .check(i18n::t("ロック"), o.locked)
            .check(i18n::t("数式を表示しない"), o.hidden)
            .note(i18n::t("シートを保護したときに有効になります。"))
            .live(|f| karusheet::tf!("サンプル: {0}", numfmt::format(&v, &pickf(f)).text))
            .start(page)
            .show(self.w)
        else {
            return;
        };
        // 項目の番号: 0-2 表示形式, 3-10 配置, 11-18 フォント, 19-21 罫線, 22-24 塗り, 25-26 保護
        let mut n = (*o).clone();
        n.fmt = pickf(&f).as_str().into();
        n.ha = HA_ALL[f.i(3).min(7)];
        n.va = VA_ALL[f.i(4).min(4)];
        n.indent = f.n(5).unwrap_or(0.0).clamp(0.0, 250.0) as u8;
        let d = f.n(6).unwrap_or(0.0).clamp(-90.0, 90.0) as i32;
        n.rot = if f.b(7) {
            255
        } else if d < 0 {
            (90 - d) as u8
        } else {
            d as u8
        };
        (n.wrap, n.shrink) = (f.b(8), f.b(9));
        n.font = f.s(11).into();
        n.size = f.n(12).map_or(o.size, |x| (x.clamp(1.0, 409.0) * 100.0) as u32);
        (n.bold, n.italic, n.under, n.strike, n.script) = (f.b(13), f.b(14), f.i(15) as u8, f.b(16), f.i(17) as u8);
        n.color = f.c(18).unwrap_or(AUTO);
        n.fill = f.c(22).unwrap_or(AUTO);
        n.pattern = f.i(23) as u8;
        if n.fill != AUTO && n.pattern == 0 && n.fill != o.fill {
            n.pattern = 1;
        }
        if n.fill == AUTO && n.pattern == 1 {
            n.pattern = 0;
        }
        n.pat_color = f.c(24).unwrap_or(AUTO);
        (n.locked, n.hidden) = (f.b(25), f.b(26));
        let (bi, line) = (f.i(19), Line { kind: f.i(20) as u8, color: f.c(21).unwrap_or(0) });
        let join = f.b(10);
        self.each(i18n::t("セルの書式設定"), |b, si, g| {
            b.restyle(si, g, &mut |s, _, _| {
                macro_rules! set { ($($k:ident)*) => { $(if n.$k != o.$k { s.$k = n.$k.clone(); })* } }
                set!(fmt ha va indent rot wrap shrink font size bold italic under strike script color fill pattern pat_color locked hidden);
            })?;
            match bi {
                0 => {}
                i if i <= BORDERS.len() => {
                    let (_, w, k) = BORDERS[i - 1];
                    // 種類の決まっている罫線（二重・太線）は、その線を使う
                    let kind = if k > 1 && line.kind == 1 { k } else { line.kind };
                    b.borders(si, g, w, Line { kind, ..line })?;
                }
                i => b.borders(si, g, if i == BORDERS.len() + 1 { 9 } else { 10 }, line)?,
            }
            if join != merged {
                if join {
                    b.merge(si, g, false, false)?;
                } else {
                    b.unmerge(si, g);
                }
            }
            Ok(())
        });
    }

    // ───── 右クリック ─────
    pub fn right(&mut self, x: i32, y: i32) {
        if DEPTH.with(|d| d.get()) > 0 || !self.leave() {
            return;
        }
        self.focus();
        let l = self.lay;
        if l.sheets.has(x, y) {
            let Some((_, i)) = self.tab_rects.iter().find(|t| t.0.has(x, y) && t.1 != usize::MAX).copied() else { return };
            if !self.group.contains(&self.b.sheets[i].id) {
                self.group.clear();
            }
            self.show_sheet(i);
            let mut v = vec![
                ("addsheet", i18n::t("挿入")),
                ("delsheet", i18n::t("削除")),
                ("renamesheet", i18n::t("名前の変更...")),
                ("movesheet", i18n::t("移動またはコピー...")),
                ("copysheet", i18n::t("コピー")),
                ("-", ""),
                ("protect", i18n::t("シートの保護...")),
                ("tabcolor", i18n::t("シート見出しの色")),
                ("-", ""),
            ];
            v.extend([
                ("hidesheet", i18n::t("非表示")),
                ("showsheet", i18n::t("再表示...")),
                ("-", ""),
                ("allsheets", i18n::t("すべてのシートを選択")),
                ("ungroupsheets", i18n::t("作業グループの解除")),
            ]);
            if let Some(id) = self.menu(&v, (x, y)) {
                self.exec(&id, (x, (y - self.px(260)).max(0)));
            }
            return;
        }
        if !l.grid.has(x, y) {
            return;
        }
        if l.cells.has(x, y) {
            if let Some((i, _)) = self.obj_at(x, y) {
                self.obj = Some(i);
                self.moved();
                let chart = matches!(self.sh().objs[i].kind, ObjKind::Chart(_));
                let mut v = vec![("cut", i18n::t("切り取り")), ("copy", i18n::t("コピー")), ("paste", i18n::t("貼り付け")), ("-", "")];
                if chart {
                    v.extend([
                        ("ctype", i18n::t("グラフの種類の変更...")),
                        ("cdata", i18n::t("データの選択...")),
                        ("cedit", i18n::t("グラフの書式設定...")),
                        ("cseries", i18n::t("系列の書式設定...")),
                        ("cimage", i18n::t("画像として保存...")),
                    ]);
                } else {
                    v.extend([("stext", i18n::t("文字の編集...")), ("sedit", i18n::t("サイズと書式...")), ("rot:r", i18n::t("右へ 90 度回転")), ("rot:n", i18n::t("回転の角度..."))]);
                }
                v.extend([("-", ""), ("front", i18n::t("最前面へ移動")), ("back", i18n::t("最背面へ移動")), ("-", ""), ("delobj", i18n::t("削除"))]);
                return self.go_menu(&v, (x, y));
            }
        }
        let a = self.cell_at(x, y);
        let (row, col) = (x < l.cells.x, y < l.cells.y);
        let hit = match (row, col) {
            (true, true) => self.sh().all(),
            (true, _) => Range::new(0, a.0, 0, a.0, MAX_COL),
            (_, true) => Range::new(0, 0, a.1, MAX_ROW, a.1),
            _ => Range::cell(0, a.0, a.1),
        };
        if !self.sels().iter().any(|g| g.r1 <= hit.r1 && g.r2 >= hit.r2 && g.c1 <= hit.c1 && g.c2 >= hit.c2) {
            self.select(hit);
        }
        self.cell_menu((x, y), row, col);
    }
    pub fn key_menu(&mut self) {
        let a = self.act();
        let q = self.cell_rect(a.0, a.1);
        self.cell_menu((q.x + q.w / 2, q.bottom()), false, false);
    }
    fn cell_menu(&mut self, at: (i32, i32), row: bool, col: bool) {
        let mut v = vec![
            ("cut", i18n::t("切り取り")),
            ("copy", i18n::t("コピー")),
            ("paste", i18n::t("貼り付け")),
            ("pastev", i18n::t("値の貼り付け")),
            ("pastesp", i18n::t("形式を選択して貼り付け...")),
            ("-", ""),
        ];
        v.push(("inscells", if self.clip.is_some() { i18n::t("コピーしたセルの挿入") } else { i18n::t("挿入...") }));
        v.extend([("delcells", i18n::t("削除...")), ("clearc", i18n::t("数式と値のクリア")), ("-", "")]);
        if row || col {
            if row {
                v.extend([("rowh", i18n::t("行の高さ...")), ("autorow", i18n::t("行の高さの自動調整")), ("hiderow", i18n::t("非表示")), ("showrow", i18n::t("再表示"))]);
            }
            if col {
                v.extend([("colw", i18n::t("列の幅...")), ("autocol", i18n::t("列の幅の自動調整")), ("hidecol", i18n::t("非表示")), ("showcol", i18n::t("再表示"))]);
            }
            v.extend([("-", ""), ("cells", i18n::t("セルの書式設定..."))]);
            return self.go_menu(&v, at);
        }
        let a = self.act();
        let s = self.sh().clone();
        v.extend([
            (">", i18n::t("並べ替え")),
            ("asc", i18n::t("昇順")),
            ("desc", i18n::t("降順")),
            ("sort", i18n::t("ユーザー設定の並べ替え...")),
            ("<", ""),
            (">", i18n::t("フィルター")),
            ("fv", i18n::t("選択したセルの値で絞り込む")),
            ("fc", i18n::t("選択したセルの色で絞り込む")),
            ("unfilter", i18n::t("クリア")),
            ("refilter", i18n::t("再適用")),
            ("<", ""),
        ]);
        if s.table_at(a.0, a.1).is_some() {
            v.extend([(">", i18n::t("テーブル")), ("ttotal", i18n::t("集計行")), ("trange", i18n::t("範囲に変換")), ("<", "")]);
        }
        if self.pivot_at().is_some() {
            v.extend([(">", i18n::t("ピボットテーブル")), ("refresh", i18n::t("更新")), ("pfields", i18n::t("フィールドの設定...")), ("pdetail", i18n::t("明細の表示")), ("<", "")]);
        }
        v.extend([("-", ""), ("note", if s.notes.contains_key(&a) { i18n::t("メモの編集...") } else { i18n::t("メモの挿入...") })]);
        if s.notes.contains_key(&a) {
            v.push(("delnote", i18n::t("メモの削除")));
        }
        if self.b.warn_at(&s, a.0, a.1) == 1 {
            v.push(("tonum", i18n::t("文字列を数値に変換する")));
        }
        v.extend([
            ("cells", i18n::t("セルの書式設定...")),
            ("picklist", i18n::t("ドロップダウン リストから選択")),
            ("furigana", i18n::t("ふりがなの表示")),
            ("defname", i18n::t("名前の定義...")),
            ("link", i18n::t("リンク...")),
        ]);
        if s.links.contains_key(&a) {
            v.push(("clearl", i18n::t("リンクの削除")));
        }
        // 読み仮名はファイルに持たないので出さない
        v.retain(|x| x.0 != "furigana");
        self.go_menu(&v, at);
    }
    /// 見出しの並びで、今のシートが見えるようにする
    pub fn reveal_tab(&mut self) {
        let a = self.b.active;
        if a < self.tab_first {
            self.tab_first = a;
            return;
        }
        let end = self.lay.hbar.x - self.px(98);
        loop {
            let names: Vec<String> = self.b.sheets[self.tab_first..=a].iter().filter(|s| s.state == 0).map(|s| s.name.clone()).collect();
            let f = font(UI_FONT, self.px(13)).bold();
            let pad = self.px(26);
            let w: i32 = self.with_dc(|g, _| names.iter().map(|n| g.size(n, &f).0 + pad).sum());
            if w <= end || self.tab_first >= a {
                break;
            }
            self.tab_first += 1;
        }
    }
    /// 文字で書かれた参照（範囲・名前・テーブル）を読む。複数はカンマ区切り
    pub fn refs(&self, t: &str) -> Option<Vec<Range>> {
        let t = t.trim().trim_start_matches('=');
        if t.is_empty() {
            return None;
        }
        let id = self.sh().id;
        let f: Rc<Formula> = self.b.parse(&format!("=({t})"), 0, 0).ok()?;
        match self.b.eval_raw(&f, id, 0, 0) {
            Value::Ref(g) => Some(vec![g]),
            Value::Refs(v) => Some(v.to_vec()),
            _ => None,
        }
    }
    pub fn rng(&self, t: &str) -> Res<Range> {
        self.refs(t).and_then(|v| v.first().copied()).ok_or_else(|| karusheet::tf!("参照「{0}」が正しくありません。", t))
    }
    /// 参照を文字にする。今のシートなら番地だけ
    pub fn ref_text(&self, g: &Range) -> String {
        if g.sheet == self.sh().id {
            g.abs_a1()
        } else {
            karusheet::io::chart::full_ref(&self.b, g)
        }
    }
    /// 数式を実行し、失敗したら知らせる
    pub fn ok<T>(&self, v: Res<T>) -> Option<T> {
        v.map_err(|e| warn(self.w, &e)).ok()
    }
}

/// 入っているフォントの名前
pub fn fonts(w: HWND) -> Vec<String> {
    thread_local!(static V: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(vec![]) });
    unsafe extern "system" fn each(l: *const LOGFONTW, _: *const TEXTMETRICW, _: u32, p: LPARAM) -> i32 {
        let n = &(*l).lfFaceName;
        let s = String::from_utf16_lossy(&n[..n.iter().position(|c| *c == 0).unwrap_or(32)]);
        if !s.starts_with('@') {
            (*(p as *mut Vec<String>)).push(s);
        }
        1
    }
    V.with(|c| {
        let mut v = c.borrow_mut();
        if v.is_empty() {
            unsafe {
                let dc = GetDC(w);
                let mut l: LOGFONTW = std::mem::zeroed();
                l.lfCharSet = DEFAULT_CHARSET;
                EnumFontFamiliesExW(dc, &l, Some(each), &mut *v as *mut Vec<String> as isize, 0);
                ReleaseDC(w, dc);
            }
            v.sort();
            v.dedup();
            // 日本語の名前を先に
            v.sort_by_key(|s| s.is_ascii());
        }
        v.clone()
    })
}
