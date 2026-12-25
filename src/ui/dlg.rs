//! ダイアログの共通部品。項目を並べて書くだけで、上から順に配置する。
use super::gfx::*;
use karusheet::i18n;
use karusheet::style::{Rgb, AUTO};
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Controls::Dialogs::*;
use windows_sys::Win32::UI::Controls::*;
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const SS_CENTERIMAGE: u32 = 512;
const SS_NOPREFIX: u32 = 128;
pub const UI_FONT: &str = "Yu Gothic UI";

enum Item {
    /// 見出し, 初期値, セル範囲を選べるか, 行数, 伏せ字
    Text(String, String, bool, i32, bool),
    Check(String, bool),
    /// 見出し, 選択肢, 選択, 自由入力できるか（その初期値）
    Combo(String, Vec<String>, usize, Option<String>),
    /// 見出し, 項目, 選択, 行数
    List(String, Vec<String>, usize, i32),
    /// 見出し, 項目とチェック, 行数, 検索欄
    Checks(String, Vec<(String, bool)>, i32, bool),
    Color(String, Option<Rgb>),
    Note(String),
    /// 読むだけの長い文章（ライセンスなど）, 行数
    View(String, i32),
}
#[derive(Clone, Debug, PartialEq)]
pub enum V {
    S(String),
    B(bool),
    /// 番号と文字列
    I(usize, String),
    L(Vec<bool>),
    C(Option<Rgb>),
}
#[derive(Clone, Debug)]
pub struct Vals {
    pub v: Vec<V>,
    /// 押したボタン（0 = OK、1 以降は追加のボタン）
    pub btn: usize,
}
impl Vals {
    pub fn s(&self, i: usize) -> &str {
        match &self.v[i] {
            V::S(s) | V::I(_, s) => s,
            _ => "",
        }
    }
    pub fn b(&self, i: usize) -> bool {
        self.v[i] == V::B(true)
    }
    pub fn i(&self, i: usize) -> usize {
        if let V::I(n, _) = &self.v[i] {
            *n
        } else {
            0
        }
    }
    pub fn n(&self, i: usize) -> Option<f64> {
        karusheet::numfmt::parse_number(self.s(i).trim()).map(|x| x.0)
    }
    pub fn l(&self, i: usize) -> Vec<bool> {
        if let V::L(v) = &self.v[i] {
            v.clone()
        } else {
            vec![]
        }
    }
    pub fn c(&self, i: usize) -> Option<Rgb> {
        if let V::C(c) = &self.v[i] {
            *c
        } else {
            None
        }
    }
}
type Live<'a> = Box<dyn Fn(&Vals) -> String + 'a>;
pub struct Form<'a> {
    title: String,
    items: Vec<(usize, Item)>,
    pages: Vec<String>,
    buttons: Vec<String>,
    ok: String,
    width: i32,
    label: i32,
    at: Option<(i32, i32)>,
    live: Option<Live<'a>>,
    start: usize,
}
struct St<'a> {
    f: &'a Form<'a>,
    /// 項目ごとの部品。先頭が見出し
    h: Vec<Vec<HWND>>,
    checks: Vec<Vec<bool>>,
    /// 検索で絞り込んだ後の、表示順 → 元の番号
    shown: Vec<Vec<usize>>,
    colors: Vec<Option<Rgb>>,
    tab: HWND,
    info: HWND,
    done: Option<Option<usize>>,
    fill: bool,
}
thread_local! {
    /// 最後に触ったセル範囲の入力欄。シートを選ぶとここに入る
    pub static PICK: std::cell::Cell<HWND> = const { std::cell::Cell::new(null_mut()) };
    pub static DEPTH: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

impl<'a> Form<'a> {
    pub fn new(title: &str) -> Form<'a> {
        Form { title: title.into(), items: vec![], pages: vec![], buttons: vec![], ok: "OK".into(), width: 400, label: 130, at: None, live: None, start: 0 }
    }
    fn add(mut self, i: Item) -> Self {
        self.items.push((self.pages.len().max(1) - 1, i));
        self
    }
    pub fn page(mut self, t: &str) -> Self {
        self.pages.push(t.into());
        self
    }
    pub fn text(self, l: &str, v: &str) -> Self {
        self.add(Item::Text(l.into(), v.into(), false, 1, false))
    }
    pub fn pass(self, l: &str) -> Self {
        self.add(Item::Text(l.into(), String::new(), false, 1, true))
    }
    pub fn range(self, l: &str, v: &str) -> Self {
        self.add(Item::Text(l.into(), v.into(), true, 1, false))
    }
    pub fn multi(self, l: &str, v: &str, lines: i32) -> Self {
        self.add(Item::Text(l.into(), v.into(), false, lines, false))
    }
    pub fn check(self, l: &str, v: bool) -> Self {
        self.add(Item::Check(l.into(), v))
    }
    pub fn combo<S: AsRef<str>>(self, l: &str, v: &[S], i: usize) -> Self {
        self.add(Item::Combo(l.into(), v.iter().map(|s| s.as_ref().into()).collect(), i, None))
    }
    pub fn pick<S: AsRef<str>>(self, l: &str, v: &[S], cur: &str) -> Self {
        self.add(Item::Combo(l.into(), v.iter().map(|s| s.as_ref().into()).collect(), 0, Some(cur.into())))
    }
    pub fn list<S: AsRef<str>>(self, l: &str, v: &[S], i: usize, rows: i32) -> Self {
        self.add(Item::List(l.into(), v.iter().map(|s| s.as_ref().into()).collect(), i, rows))
    }
    pub fn checks(self, l: &str, v: Vec<(String, bool)>, rows: i32, search: bool) -> Self {
        self.add(Item::Checks(l.into(), v, rows, search))
    }
    pub fn color(self, l: &str, v: Option<Rgb>) -> Self {
        self.add(Item::Color(l.into(), v))
    }
    pub fn note(self, t: &str) -> Self {
        self.add(Item::Note(t.into()))
    }
    /// スクロールして読む、書き換えられない文章
    pub fn view(self, t: &str, lines: i32) -> Self {
        self.add(Item::View(t.into(), lines))
    }
    pub fn button(mut self, t: &str) -> Self {
        self.buttons.push(t.into());
        self
    }
    pub fn ok(mut self, t: &str) -> Self {
        self.ok = t.into();
        self
    }
    pub fn width(mut self, w: i32, label: i32) -> Self {
        (self.width, self.label) = (w, label);
        self
    }
    pub fn at(mut self, x: i32, y: i32) -> Self {
        self.at = Some((x, y));
        self
    }
    /// 値が変わるたびに、下の欄に出す説明を作る
    pub fn live(mut self, f: impl Fn(&Vals) -> String + 'a) -> Self {
        self.live = Some(Box::new(f));
        self
    }
    pub fn start(mut self, p: usize) -> Self {
        self.start = p;
        self
    }
    pub fn show(self, owner: HWND) -> Option<Vals> {
        unsafe { run(&self, owner) }
    }
}
pub fn scale(h: HWND) -> f32 {
    let d = unsafe { GetDpiForWindow(h) };
    if d == 0 {
        1.0
    } else {
        d as f32 / 96.0
    }
}
pub fn get_text(h: HWND) -> String {
    unsafe {
        let n = GetWindowTextLengthW(h);
        let mut v = vec![0u16; n as usize + 1];
        let n = GetWindowTextW(h, v.as_mut_ptr(), n + 1);
        String::from_utf16_lossy(&v[..n as usize]).replace("\r\n", "\n")
    }
}
pub fn set_text(h: HWND, s: &str) {
    unsafe { SetWindowTextW(h, wide(&s.replace("\r\n", "\n").replace('\n', "\r\n")).as_ptr()) };
}
pub fn child(p: HWND, class: &str, text: &str, style: u32, ex: u32, q: R, id: usize) -> HWND {
    unsafe { CreateWindowExW(ex, wide(class).as_ptr(), wide(&text.replace('\n', "\r\n")).as_ptr(), WS_CHILD | style, q.x, q.y, q.w, q.h, p, id as HMENU, GetModuleHandleW(null()), null()) }
}

/// AI から実行しているとき: 画面を出さず、項目名をキーにして args から値を入れる。
/// 項目名は見出し（チェックはその文字）。見出しが無ければ value、同じ名前が続けば 名前#2。
/// 調べるだけのときは項目を書き留めて取り消す。最初の空の入力欄だけは必ず要る
fn ai_fill(f: &Form) -> Option<Vals> {
    use karusheet::json::{obj, s, Json};
    super::ai::with(|c| {
        let mut names: Vec<Option<String>> = vec![];
        for (_, it) in &f.items {
            let base = match it {
                Item::Text(l, ..) | Item::Combo(l, ..) | Item::List(l, ..) | Item::Checks(l, ..) | Item::Color(l, _) | Item::Check(l, _) => {
                    let l = l.trim();
                    if l.is_empty() {
                        "value".to_string()
                    } else {
                        // args の名前は英語の識別子（見出しの言語によらない）
                        karusheet::i18n::ident(l)
                    }
                }
                Item::Note(_) | Item::View(..) => {
                    names.push(None);
                    continue;
                }
            };
            let (mut n, mut k) = (base.clone(), 2);
            while names.iter().flatten().any(|x| *x == n) {
                n = format!("{base}{k}");
                k += 1;
            }
            names.push(Some(n));
        }
        let first = names.iter().position(|n| n.is_some());
        let (mut v, mut schema, mut miss) = (vec![], vec![], vec![]);
        for (i, (_, it)) in f.items.iter().enumerate() {
            let Some(name) = names[i].clone() else {
                v.push(V::S(String::new()));
                continue;
            };
            let req = f.pages.len() <= 1 && Some(i) == first && matches!(it, Item::Text(_, d, ..) if d.is_empty());
            let label = match it {
                Item::Text(l, ..) | Item::Combo(l, ..) | Item::List(l, ..) | Item::Checks(l, ..) | Item::Color(l, _) | Item::Check(l, _) => l.trim().to_string(),
                _ => String::new(),
            };
            let mut d = vec![("name", s(&name)), ("label", s(&label)), ("dialog", s(&f.title))];
            if let Some(p) = f.pages.get(f.items[i].0).filter(|_| f.pages.len() > 1) {
                d.push(("page", s(p)));
            }
            let a = c.arg(&name);
            let bad = |c: &mut super::ai::Ctx, a: &Json, ch: &[String]| c.invalid.push(karusheet::tf!("{0}: 「{1}」は選べません。選べるもの: {2}", name, a.text(), ch.join(" / ")));
            let val = match it {
                Item::Text(_, def, range, lines, hide) => {
                    d.push((
                        "type",
                        s(if *hide {
                            "password"
                        } else if *range {
                            "range"
                        } else {
                            "string"
                        }),
                    ));
                    if !hide && !def.is_empty() {
                        d.push(("default", s(def)));
                    }
                    if *lines > 1 {
                        d.push(("multiline", true.into()));
                    }
                    V::S(a.map_or(def.clone(), |a| a.text()))
                }
                Item::Check(_, def) => {
                    d.extend([("type", s("bool")), ("default", (*def).into())]);
                    V::B(a.map_or(*def, |a| a.truthy()))
                }
                Item::Combo(_, ch, sel, free) => {
                    d.extend([("type", s(if free.is_some() { "string" } else { "choice" })), ("choices", ch.clone().into())]);
                    match free {
                        Some(cur) => {
                            d.push(("default", s(cur)));
                            let t = a.map_or(cur.clone(), |a| match a {
                                Json::Num(n) if n.fract() == 0.0 && (n as usize) < ch.len() => ch[n as usize].clone(),
                                a => a.text(),
                            });
                            V::I(ch.iter().position(|x| *x == t).unwrap_or(usize::MAX), t)
                        }
                        None => {
                            d.push(("default", ch.get(*sel).cloned().into()));
                            let k = match &a {
                                Some(a) => super::ai::pick(ch, a).unwrap_or_else(|| {
                                    bad(c, a, ch);
                                    *sel
                                }),
                                None => *sel,
                            };
                            V::I(k, ch.get(k).cloned().unwrap_or_default())
                        }
                    }
                }
                Item::List(_, ch, sel, _) => {
                    d.extend([("type", s("choice")), ("choices", ch.clone().into()), ("default", ch.get(*sel).cloned().into())]);
                    let k = match &a {
                        Some(a) => super::ai::pick(ch, a).unwrap_or_else(|| {
                            bad(c, a, ch);
                            *sel
                        }),
                        None => *sel,
                    };
                    V::I(k, ch.get(k).cloned().unwrap_or_default())
                }
                Item::Checks(_, list, ..) => {
                    let ch: Vec<String> = list.iter().map(|x| x.0.clone()).collect();
                    let def: Vec<String> = list.iter().filter(|x| x.1).map(|x| x.0.clone()).collect();
                    d.extend([("type", s("list")), ("choices", ch.clone().into()), ("default", def.into())]);
                    let on = match &a {
                        None => list.iter().map(|x| x.1).collect(),
                        Some(Json::Arr(x)) if x.iter().all(|y| matches!(y, Json::Bool(_))) && x.len() == ch.len() => x.iter().map(|y| y.truthy()).collect(),
                        Some(Json::Arr(x)) => {
                            let want: Vec<String> = x.iter().map(|y| y.text()).collect();
                            let has = |y: &String| want.iter().any(|w| super::ai::pick(std::slice::from_ref(y), &s(w.as_str())).is_some());
                            if let Some(w) = want.iter().find(|w| super::ai::pick(&ch, &s(w.as_str())).is_none()) {
                                bad(c, &s(w.as_str()), &ch);
                            }
                            ch.iter().map(has).collect()
                        }
                        Some(x) if x.text() == "all" => vec![true; ch.len()],
                        Some(x) if x.text() == "none" => vec![false; ch.len()],
                        Some(x) => ch.iter().map(|y| *y == x.text()).collect(),
                    };
                    V::L(on)
                }
                Item::Color(_, def) => {
                    d.extend([("type", s("color")), ("default", super::ai::hex(*def))]);
                    match a.map(|a| super::ai::parse_color(&a)) {
                        None => V::C(*def),
                        Some(Ok(x)) => V::C(x),
                        Some(Err(e)) => {
                            c.invalid.push(format!("{name}: {e}"));
                            V::C(*def)
                        }
                    }
                }
                Item::Note(_) | Item::View(..) => V::S(String::new()),
            };
            d.push(("required", req.into()));
            let d = obj(d);
            if req && c.args.iter().all(|x| x.0 != name) {
                miss.push(d.clone());
            }
            schema.push(d);
            v.push(val);
        }
        let mut btn = 0;
        if !f.buttons.is_empty() {
            let ch: Vec<String> = std::iter::once(f.ok.clone()).chain(f.buttons.iter().cloned()).collect();
            schema.push(obj(vec![("name", s("button")), ("dialog", s(&f.title)), ("type", s("choice")), ("choices", ch.clone().into()), ("default", s(&f.ok)), ("required", false.into())]));
            if let Some(a) = c.arg("button") {
                btn = super::ai::pick(&ch, &a).unwrap_or_else(|| {
                    c.invalid.push(karusheet::tf!("button: 「{0}」は選べません。選べるもの: {1}", a.text(), ch.join(" / ")));
                    0
                });
            }
        }
        if c.probe || !c.count_dialog() {
            schema.into_iter().for_each(|d| c.describe(d));
            return None;
        }
        // 一覧と「追加」「削除」などを繰り返す画面は、1 回の実行で 1 つの操作だけ行い、次に開いたら閉じる
        if c.answered.contains(&f.title) {
            return None;
        }
        c.answered.push(f.title.clone());
        if !miss.is_empty() {
            miss.into_iter().for_each(|d| c.missing(d));
            return None;
        }
        if !c.invalid.is_empty() {
            return None;
        }
        Some(Vals { v, btn })
    })
    .flatten()
}

unsafe fn run(f: &Form, owner: HWND) -> Option<Vals> {
    if super::ai::active() {
        return ai_fill(f);
    }
    let _modal = super::ai::modal(i18n::t("ダイアログ"));
    let s = scale(owner);
    let px = |v: i32| (v as f32 * s).round() as i32;
    let class = wide("karu_dlg");
    let mut wc: WNDCLASSW = std::mem::zeroed();
    wc.lpfnWndProc = Some(proc);
    wc.hInstance = GetModuleHandleW(null());
    wc.lpszClassName = class.as_ptr();
    wc.hCursor = LoadCursorW(null_mut(), IDC_ARROW);
    wc.hbrBackground = GetStockObject(WHITE_BRUSH);
    RegisterClassW(&wc);
    let w = CreateWindowExW(
        WS_EX_DLGMODALFRAME | WS_EX_CONTROLPARENT,
        class.as_ptr(),
        wide(&f.title).as_ptr(),
        WS_POPUP | WS_CAPTION | WS_SYSMENU | WS_CLIPCHILDREN,
        0,
        0,
        100,
        100,
        owner,
        null_mut(),
        wc.hInstance,
        null(),
    );
    let mut st = St { f, h: vec![], checks: vec![], shown: vec![], colors: vec![], tab: null_mut(), info: null_mut(), done: None, fill: false };
    let font_h = font(UI_FONT, px(13)).handle();
    let set_font = |h: HWND| SendMessageW(h, WM_SETFONT, font_h as usize, 1);
    let (m, row, gap) = (px(14), px(26), px(7));
    let (cw, lw) = (px(f.width), px(f.label));
    let dc = GetDC(w);
    let g = G { dc };
    let top = if f.pages.len() > 1 { px(44) } else { m };
    if f.pages.len() > 1 {
        st.tab = child(w, "SysTabControl32", "", WS_VISIBLE | WS_CLIPSIBLINGS | WS_TABSTOP | TCS_BUTTONS | TCS_FLATBUTTONS, 0, r(px(8), px(8), cw + m * 2 - px(16), px(28)), 900);
        set_font(st.tab);
        for (i, p) in f.pages.iter().enumerate() {
            let mut t = wide(p);
            let mut it: TCITEMW = std::mem::zeroed();
            it.mask = TCIF_TEXT;
            it.pszText = t.as_mut_ptr();
            SendMessageW(st.tab, TCM_INSERTITEMW, i, &it as *const _ as isize);
        }
        SendMessageW(st.tab, TCM_SETCURSEL, f.start, 0);
    }
    let mut ys = vec![top; f.pages.len().max(1)];
    for (i, (pg, it)) in f.items.iter().enumerate() {
        let y = ys[*pg];
        let id = 1000 + i * 4;
        let mut hs = vec![];
        let mut chk = vec![];
        let mut col = None;
        let mut h = row;
        // 見出しが空なら、部品を左端から置く
        let cap = match it {
            Item::Text(l, ..) | Item::Combo(l, ..) | Item::List(l, ..) | Item::Checks(l, ..) | Item::Color(l, _) => l.as_str(),
            _ => "",
        };
        let x = if cap.is_empty() { m } else { m + lw };
        let q = r(x, y, cw + m - x, row);
        if !cap.is_empty() {
            hs.push(child(w, "STATIC", cap, SS_CENTERIMAGE | SS_NOPREFIX, 0, r(m, y, lw - px(6), row), 0));
        }
        match it {
            Item::Text(_, v, _, n, hide) => {
                let mut stl = WS_TABSTOP | ES_AUTOHSCROLL as u32;
                let mut b = q;
                if *n > 1 {
                    stl = WS_TABSTOP | WS_VSCROLL | (ES_MULTILINE | ES_WANTRETURN | ES_AUTOVSCROLL) as u32;
                    b.h = px(19) * n + px(8);
                    h = b.h;
                }
                if *hide {
                    stl |= ES_PASSWORD as u32;
                }
                hs.push(child(w, "EDIT", v, stl, WS_EX_CLIENTEDGE, b, id));
            }
            Item::Check(l, v) => {
                let b = child(w, "BUTTON", l, WS_TABSTOP | BS_AUTOCHECKBOX as u32, 0, r(m, y, cw, px(22)), id);
                SendMessageW(b, BM_SETCHECK, *v as usize, 0);
                hs.push(b);
                h = px(20);
            }
            Item::Combo(_, v, n, cur) => {
                let stl = WS_TABSTOP | WS_VSCROLL | if cur.is_some() { CBS_DROPDOWN | CBS_AUTOHSCROLL } else { CBS_DROPDOWNLIST } as u32;
                let b = child(w, "COMBOBOX", "", stl, 0, r(q.x, q.y, q.w, px(320)), id);
                for t in v {
                    SendMessageW(b, CB_ADDSTRING, 0, wide(t).as_ptr() as isize);
                }
                match cur {
                    Some(c) => set_text(b, c),
                    None => {
                        SendMessageW(b, CB_SETCURSEL, *n, 0);
                    }
                }
                hs.push(b);
            }
            Item::List(_, v, n, rows) => {
                h = px(18) * rows + px(4);
                let b = child(w, "LISTBOX", "", WS_TABSTOP | WS_VSCROLL | (LBS_NOTIFY | LBS_NOINTEGRALHEIGHT) as u32, WS_EX_CLIENTEDGE, r(q.x, q.y, q.w, h), id);
                for t in v {
                    SendMessageW(b, LB_ADDSTRING, 0, wide(t).as_ptr() as isize);
                }
                SendMessageW(b, LB_SETCURSEL, *n, 0);
                hs.push(b);
            }
            Item::Checks(_, v, rows, search) => {
                chk = v.iter().map(|x| x.1).collect();
                let mut yy = y;
                let mut extra = vec![];
                if *search {
                    let e = child(w, "EDIT", "", WS_TABSTOP | ES_AUTOHSCROLL as u32, WS_EX_CLIENTEDGE, r(q.x, yy, q.w, row), id + 1);
                    SendMessageW(e, EM_SETCUEBANNER, 1, wide(i18n::t("検索")).as_ptr() as isize);
                    extra.push(e);
                    yy += row + px(4);
                }
                extra.push(child(w, "BUTTON", i18n::t("(すべて選択)"), WS_TABSTOP | BS_AUTO3STATE as u32, 0, r(q.x + px(4), yy, q.w, px(22)), id + 2));
                yy += px(22);
                let lh = px(20) * rows + px(4);
                let b = child(w, "SysListView32", "", WS_TABSTOP | WS_BORDER | LVS_REPORT | LVS_NOCOLUMNHEADER | LVS_SINGLESEL | LVS_SHOWSELALWAYS, 0, r(q.x, yy, q.w, lh), id);
                SendMessageW(b, LVM_SETEXTENDEDLISTVIEWSTYLE, 0, (LVS_EX_CHECKBOXES | LVS_EX_FULLROWSELECT | LVS_EX_DOUBLEBUFFER) as isize);
                let mut c: LVCOLUMNW = std::mem::zeroed();
                c.mask = LVCF_WIDTH;
                c.cx = q.w - px(24);
                SendMessageW(b, LVM_INSERTCOLUMNW, 0, &c as *const _ as isize);
                hs.push(b);
                hs.extend(extra);
                h = yy + lh - y;
            }
            Item::Color(_, v) => {
                col = *v;
                hs.push(child(w, "BUTTON", "", WS_TABSTOP | BS_OWNERDRAW as u32, 0, r(q.x, q.y, px(120).min(q.w), row), id));
            }
            Item::Note(t) => {
                h = g.para_h(cw, t, &font(UI_FONT, px(13))) + px(2);
                hs.push(child(w, "STATIC", t, SS_NOPREFIX, 0, r(m, y, cw, h), 0));
            }
            Item::View(t, n) => {
                h = px(17) * n + px(8);
                let stl = WS_TABSTOP | WS_VSCROLL | (ES_MULTILINE | ES_AUTOVSCROLL | ES_READONLY) as u32;
                let e = child(w, "EDIT", "", stl, WS_EX_CLIENTEDGE, r(m, y, cw, h), id);
                // 標準の上限（3 万字ほど）より長い文章も入れる
                SendMessageW(e, EM_SETLIMITTEXT, 0, 0);
                set_text(e, t);
                hs.push(e);
            }
        }
        hs.iter().for_each(|h| {
            set_font(*h);
        });
        st.h.push(hs);
        st.checks.push(chk);
        st.shown.push(vec![]);
        st.colors.push(col);
        ys[*pg] += h + gap;
    }
    let mut y = ys.into_iter().max().unwrap_or(top);
    if f.live.is_some() {
        st.info = child(w, "STATIC", "", WS_VISIBLE | SS_NOPREFIX, 0, r(m, y, cw, px(38)), 0);
        set_font(st.info);
        y += px(42);
    }
    y += px(6);
    let (bw, bh) = (px(88), px(30));
    let mut x = m + cw - bw;
    for (t, id, def) in [(i18n::t("キャンセル"), 2, false), (f.ok.as_str(), 1, true)] {
        let _ = def;
        let b = child(w, "BUTTON", t, WS_VISIBLE | WS_TABSTOP | BS_OWNERDRAW as u32, 0, r(x, y, bw, bh), id);
        set_font(b);
        x -= bw + px(8);
    }
    let mut x = m;
    for (i, t) in f.buttons.iter().enumerate() {
        let bw = (g.size(t, &font(UI_FONT, px(13))).0 + px(22)).max(px(70));
        set_font(child(w, "BUTTON", t, WS_VISIBLE | WS_TABSTOP | BS_OWNERDRAW as u32, 0, r(x, y, bw, bh), 10 + i));
        x += bw + px(6);
    }
    ReleaseDC(w, dc);
    y += bh + m;
    // OK と追加のボタンが重ならない幅にする
    let need = x + (bw + px(8)) * 2 + m;
    let cwid = (cw + 2 * m).max(need);
    let mut q = r(0, 0, cwid, y).win();
    if need > cw + 2 * m {
        for (i, id) in [2, 1].into_iter().enumerate() {
            SetWindowPos(GetDlgItem(w, id), null_mut(), cwid - m - bw - (bw + px(8)) * i as i32, y - bh - m, bw, bh, SWP_NOZORDER);
        }
    }
    windows_sys::Win32::UI::HiDpi::AdjustWindowRectExForDpi(&mut q, WS_CAPTION | WS_SYSMENU, 0, WS_EX_DLGMODALFRAME, (s * 96.0) as u32);
    let (ww, wh) = (q.right - q.left, q.bottom - q.top);
    let mut o: RECT = std::mem::zeroed();
    GetWindowRect(owner, &mut o);
    let mut mi: MONITORINFO = std::mem::zeroed();
    mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
    GetMonitorInfoW(MonitorFromWindow(owner, MONITOR_DEFAULTTONEAREST), &mut mi);
    let a = mi.rcWork;
    let (wx, wy) = f.at.unwrap_or((o.left + (o.right - o.left - ww) / 2, o.top + (o.bottom - o.top - wh) / 2));
    SetWindowPos(w, null_mut(), wx.min(a.right - ww).max(a.left), wy.min(a.bottom - wh).max(a.top), ww, wh, SWP_NOZORDER);
    SetWindowLongPtrW(w, GWLP_USERDATA, &mut st as *mut St as isize);
    let sp = &mut st as *mut St;
    for i in 0..f.items.len() {
        (*sp).fill_checks(i, "");
    }
    (*sp).show_page(f.start);
    (*sp).update();
    let picks = f.items.iter().any(|i| matches!(i.1, Item::Text(_, _, true, ..)));
    let old_pick = PICK.with(|p| p.replace(null_mut()));
    DEPTH.with(|d| d.set(d.get() + 1));
    if !picks {
        EnableWindow(owner, 0);
    }
    ShowWindow(w, SW_SHOW);
    // 最初の入力欄へ
    let first = f.items.iter().zip(&(*sp).h).find(|(i, _)| i.0 == f.start && !matches!(i.1, Item::Note(_) | Item::Color(..) | Item::View(..))).map(|(i, h)| (i, h.clone()));
    match first {
        Some((i, h)) => {
            let k = matches!(&i.1, Item::Checks(_, _, _, true)) as usize;
            let cap = !matches!(&i.1, Item::Check(..)) && h.len() > 1 && !matches!(&i.1, Item::Checks(l, ..) if l.is_empty());
            let t = h[(k + cap as usize).min(h.len() - 1)];
            SetFocus(t);
            if matches!(i.1, Item::Text(..)) {
                SendMessageW(t, EM_SETSEL, 0, -1);
            }
        }
        None => {
            SetFocus(GetDlgItem(w, 1));
        }
    }
    if let Some(a) = answer() {
        (*sp).answer(&a);
    }
    let mut msg: MSG = std::mem::zeroed();
    while (*sp).done.is_none() {
        if GetMessageW(&mut msg, null_mut(), 0, 0) <= 0 {
            PostQuitMessage(msg.wParam as i32);
            break;
        }
        if IsDialogMessageW(w, &msg) == 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    let out = (*sp).done.flatten().map(|btn| Vals { btn, ..(*sp).vals() });
    if !picks {
        EnableWindow(owner, 1);
    }
    SetWindowLongPtrW(w, GWLP_USERDATA, 0);
    DestroyWindow(w);
    DEPTH.with(|d| d.set(d.get() - 1));
    PICK.with(|p| p.set(old_pick));
    SetActiveWindow(owner);
    out
}

impl St<'_> {
    /// 「0=文字|2=1|ok」の形の答えを、部品に入れてから閉じる
    unsafe fn answer(&mut self, a: &str) {
        let mut end = None;
        for x in a.split('|') {
            let Some((i, v)) = x.split_once('=').and_then(|(i, v)| Some((i.parse::<usize>().ok()?, v))) else {
                end = match x {
                    "ok" => Some(0),
                    _ => x.strip_prefix("btn").and_then(|n| n.parse().ok()),
                };
                continue;
            };
            let h = self.main(i);
            let n: usize = v.parse().unwrap_or(0);
            match &self.f.items[i].1 {
                Item::Text(..) => set_text(h, v),
                Item::Check(..) => {
                    SendMessageW(h, BM_SETCHECK, n, 0);
                }
                Item::Combo(_, _, _, Some(_)) => set_text(h, v),
                Item::Combo(..) => {
                    SendMessageW(h, CB_SETCURSEL, n, 0);
                }
                Item::List(..) => {
                    SendMessageW(h, LB_SETCURSEL, n, 0);
                }
                Item::Checks(..) => self.checks[i] = v.chars().map(|c| c == '1').collect(),
                Item::Color(..) => self.colors[i] = u32::from_str_radix(v, 16).ok(),
                Item::Note(_) | Item::View(..) => println!("  [項目 {i} は入力欄ではない]"),
            }
        }
        self.update();
        println!("  <{}>", get_text(self.info).replace('\n', " "));
        self.done = Some(end);
    }
    /// 項目 i の値を持つ部品
    fn main(&self, i: usize) -> HWND {
        let cap = match &self.f.items[i].1 {
            Item::Text(l, ..) | Item::Combo(l, ..) | Item::List(l, ..) | Item::Checks(l, ..) | Item::Color(l, _) => !l.is_empty(),
            _ => false,
        };
        self.h[i][cap as usize]
    }
    unsafe fn vals(&self) -> Vals {
        let v = self
            .f
            .items
            .iter()
            .enumerate()
            .map(|(i, (_, it))| {
                let h = self.main(i);
                match it {
                    Item::Text(..) => V::S(get_text(h)),
                    Item::Check(..) => V::B(SendMessageW(h, BM_GETCHECK, 0, 0) == 1),
                    Item::Combo(_, l, _, free) => {
                        let k = SendMessageW(h, CB_GETCURSEL, 0, 0);
                        let k = if k < 0 { usize::MAX } else { k as usize };
                        match (free, l.get(k)) {
                            (None, Some(t)) => V::I(k, t.clone()),
                            _ => V::I(k, get_text(h)),
                        }
                    }
                    Item::List(_, l, ..) => {
                        let k = SendMessageW(h, LB_GETCURSEL, 0, 0).max(0) as usize;
                        V::I(k, l.get(k).cloned().unwrap_or_default())
                    }
                    Item::Checks(..) => V::L(self.checks[i].clone()),
                    Item::Color(..) => V::C(self.colors[i]),
                    Item::Note(_) | Item::View(..) => V::S(String::new()),
                }
            })
            .collect();
        Vals { v, btn: 0 }
    }
    unsafe fn update(&self) {
        if let (Some(l), false) = (&self.f.live, self.info.is_null()) {
            set_text(self.info, &l(&self.vals()));
        }
    }
    unsafe fn show_page(&self, p: usize) {
        for (i, (pg, _)) in self.f.items.iter().enumerate() {
            for h in &self.h[i] {
                ShowWindow(*h, if *pg == p { SW_SHOW } else { SW_HIDE });
            }
        }
    }
    unsafe fn fill_checks(&mut self, i: usize, find: &str) {
        let Item::Checks(_, v, ..) = &self.f.items[i].1 else { return };
        self.fill = true;
        let h = self.main(i);
        let key = find.to_lowercase();
        self.shown[i] = v.iter().enumerate().filter(|x| key.is_empty() || x.1 .0.to_lowercase().contains(&key)).map(|x| x.0).take(10_000).collect();
        SendMessageW(h, WM_SETREDRAW, 0, 0);
        SendMessageW(h, LVM_DELETEALLITEMS, 0, 0);
        for (k, j) in self.shown[i].iter().enumerate() {
            let mut t = wide(&v[*j].0);
            let mut it: LVITEMW = std::mem::zeroed();
            it.mask = LVIF_TEXT;
            it.iItem = k as i32;
            it.pszText = t.as_mut_ptr();
            SendMessageW(h, LVM_INSERTITEMW, 0, &it as *const _ as isize);
            self.set_check(h, k, self.checks[i][*j]);
        }
        SendMessageW(h, WM_SETREDRAW, 1, 0);
        InvalidateRect(h, null(), 1);
        self.fill = false;
        self.sync_all(i);
    }
    unsafe fn set_check(&self, h: HWND, k: usize, on: bool) {
        let mut it: LVITEMW = std::mem::zeroed();
        it.stateMask = LVIS_STATEIMAGEMASK;
        it.state = (on as u32 + 1) << 12;
        SendMessageW(h, LVM_SETITEMSTATE, k, &it as *const _ as isize);
    }
    /// 「すべて選択」の状態を合わせる
    unsafe fn sync_all(&self, i: usize) {
        let n = self.shown[i].iter().filter(|k| self.checks[i][**k]).count();
        let s = if n == 0 { 0 } else { 1 + (n < self.shown[i].len()) as usize };
        SendMessageW(GetDlgItem(GetParent(self.main(i)), (1000 + i * 4 + 2) as i32), BM_SETCHECK, s, 0);
    }
}

/// 標準の色と「その他の色」を選ぶ。戻り値の外側が None なら取り消し
pub fn choose_color(owner: HWND, cur: Option<Rgb>) -> Option<Rgb> {
    if let Some(c) = super::ai::color() {
        return c.map(|c| c.unwrap_or(AUTO));
    }
    if answer().is_some() {
        return None;
    }
    thread_local!(static CUST: std::cell::RefCell<[u32; 16]> = const { std::cell::RefCell::new([0xFFFFFF; 16]) });
    CUST.with(|c| unsafe {
        let mut c = c.borrow_mut();
        let mut cc: CHOOSECOLORW = std::mem::zeroed();
        cc.lStructSize = std::mem::size_of::<CHOOSECOLORW>() as u32;
        cc.hwndOwner = owner;
        cc.rgbResult = cref(cur.filter(|c| *c != AUTO).unwrap_or(0xFFFFFF));
        cc.lpCustColors = c.as_mut_ptr();
        cc.Flags = CC_RGBINIT | CC_FULLOPEN;
        let _modal = super::ai::modal(i18n::t("色の選択"));
        (ChooseColorW(&mut cc) != 0).then(|| cref(cc.rgbResult))
    })
}
pub const STD_COLORS: [(&str, Rgb); 12] = [
    ("黒", 0x000000),
    ("白", 0xFFFFFF),
    ("濃い赤", 0xC00000),
    ("赤", 0xFF0000),
    ("オレンジ", 0xFFC000),
    ("黄", 0xFFFF00),
    ("薄い緑", 0x92D050),
    ("緑", 0x00B050),
    ("薄い青", 0x00B0F0),
    ("青", 0x0070C0),
    ("濃い青", 0x002060),
    ("紫", 0x7030A0),
];

unsafe extern "system" fn proc(w: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let p = GetWindowLongPtrW(w, GWLP_USERDATA) as *mut St;
    if p.is_null() {
        return DefWindowProcW(w, m, wp, lp);
    }
    let s = &mut *p;
    match m {
        WM_CTLCOLORSTATIC | WM_CTLCOLORBTN => {
            SetBkColor(wp as HDC, 0xFFFFFF);
            if lp as HWND == s.info {
                SetTextColor(wp as HDC, 0x666666);
            }
            return GetStockObject(WHITE_BRUSH) as isize;
        }
        WM_CLOSE => {
            s.done = Some(None);
            return 0;
        }
        WM_DRAWITEM => {
            let d = &*(lp as *const DRAWITEMSTRUCT);
            let i = (wp.max(1000) - 1000) / 4;
            let g = G { dc: d.hDC };
            let q = r(0, 0, d.rcItem.right, d.rcItem.bottom);
            // OK・キャンセルなどのボタンは平らに描く（OK だけ差し色で塗る）
            if d.CtlID < 1000 {
                use super::ribbon::{ACCENT, HOVER, INK};
                let k = scale(w);
                let main = d.CtlID == 1;
                let down = d.itemState & ODS_SELECTED != 0;
                let bg = match (main, down) {
                    (true, false) => ACCENT,
                    (true, true) => 0x3E48B0,
                    (false, false) => HOVER,
                    (false, true) => 0xE2E4E8,
                };
                g.fill(q, 0xFFFFFF);
                g.round(q, (8.0 * k) as i32, bg, if d.itemState & ODS_FOCUS != 0 && !main { 0xB9BEF0 } else { bg });
                let mut t = [0u16; 64];
                let n = GetWindowTextW(d.hwndItem, t.as_mut_ptr(), 64).max(0) as usize;
                let f = font(UI_FONT, (13.0 * k) as i32);
                g.text(q, &String::from_utf16_lossy(&t[..n]), &if main { f.bold() } else { f }, if main { 0xFFFFFF } else { INK }, At::C);
                return 1;
            }
            g.fill(q, 0xFFFFFF);
            g.frame(q, if d.itemState & ODS_FOCUS != 0 { super::ribbon::ACCENT } else { 0xB0B0B0 });
            let f = font(UI_FONT, (13.0 * scale(w)) as i32);
            match s.colors.get(i).copied().flatten() {
                Some(c) => g.fill(q.inset(4), if c == AUTO { 0 } else { c }),
                None => g.text(q, i18n::t("なし"), &f, 0x666666, At::C),
            }
            return 1;
        }
        WM_NOTIFY => {
            let n = &*(lp as *const NMHDR);
            if n.hwndFrom == s.tab && n.code == TCN_SELCHANGE {
                s.show_page(SendMessageW(s.tab, TCM_GETCURSEL, 0, 0).max(0) as usize);
                InvalidateRect(w, null(), 1);
            } else if n.code == LVN_ITEMCHANGED && !s.fill {
                let l = &*(lp as *const NMLISTVIEW);
                let i = (n.idFrom.max(1000) - 1000) / 4;
                if l.uNewState & LVIS_STATEIMAGEMASK != 0 && l.iItem >= 0 && i < s.shown.len() {
                    if let Some(k) = s.shown[i].get(l.iItem as usize).copied() {
                        s.checks[i][k] = l.uNewState & LVIS_STATEIMAGEMASK == 2 << 12;
                        s.sync_all(i);
                        s.update();
                    }
                }
            }
            return 0;
        }
        WM_COMMAND => {
            let (id, code, h) = (wp & 0xFFFF, (wp >> 16) as u32, lp as HWND);
            match id {
                1 => s.done = Some(Some(0)),
                2 => s.done = Some(None),
                10..=19 if code == BN_CLICKED => s.done = Some(Some(id - 9)),
                1000.. => {
                    let (i, sub) = ((id - 1000) / 4, (id - 1000) % 4);
                    match &s.f.items[i].1 {
                        Item::Text(_, _, range, ..) => {
                            if code == EN_SETFOCUS {
                                PICK.with(|p| p.set(if *range { h } else { null_mut() }));
                            } else if code == EN_CHANGE {
                                s.update();
                            }
                        }
                        Item::Checks(_, v, ..) => {
                            if sub == 1 && code == EN_CHANGE {
                                // 絞り込んだら、見えているものだけを選んだ状態にする
                                let t = get_text(h);
                                let key = t.to_lowercase();
                                for (k, x) in v.iter().enumerate() {
                                    s.checks[i][k] = if t.is_empty() { x.1 } else { x.0.to_lowercase().contains(&key) };
                                }
                                s.fill_checks(i, &t);
                            } else if sub == 2 && code == BN_CLICKED {
                                let on = !s.shown[i].iter().all(|k| s.checks[i][*k]);
                                let list = s.main(i);
                                s.fill = true;
                                for (n, k) in s.shown[i].clone().into_iter().enumerate() {
                                    s.checks[i][k] = on;
                                    s.set_check(list, n, on);
                                }
                                s.fill = false;
                                s.sync_all(i);
                                s.update();
                            }
                        }
                        Item::Color(..) if code == BN_CLICKED => {
                            let m = CreatePopupMenu();
                            AppendMenuW(m, MF_STRING, 1, wide(i18n::t("なし・自動")).as_ptr());
                            for (k, c) in STD_COLORS.iter().enumerate() {
                                AppendMenuW(m, MF_STRING, 10 + k, wide(i18n::t(c.0)).as_ptr());
                            }
                            AppendMenuW(m, MF_STRING, 2, wide(i18n::t("その他の色...")).as_ptr());
                            let mut q: RECT = std::mem::zeroed();
                            GetWindowRect(h, &mut q);
                            let k = TrackPopupMenu(m, TPM_RETURNCMD | TPM_NONOTIFY, q.left, q.bottom, 0, w, null());
                            DestroyMenu(m);
                            match k {
                                0 => {}
                                1 => s.colors[i] = None,
                                2 => {
                                    if let Some(c) = choose_color(w, s.colors[i]) {
                                        s.colors[i] = Some(c);
                                    }
                                }
                                k => s.colors[i] = Some(STD_COLORS[k as usize - 10].1),
                            }
                            InvalidateRect(h, null(), 1);
                            s.update();
                        }
                        Item::List(..) if code == LBN_DBLCLK => s.done = Some(Some(0)),
                        Item::List(..) | Item::Check(..) => s.update(),
                        Item::Combo(..) if code == CBN_SELCHANGE || code == CBN_EDITCHANGE => {
                            // 選んだ文字が欄に入ってから計算する
                            PostMessageW(w, WM_APP, 0, 0);
                        }
                        _ => {}
                    }
                }
                _ => {}
            }
            return 0;
        }
        WM_APP => {
            s.update();
            return 0;
        }
        _ => {}
    }
    DefWindowProcW(w, m, wp, lp)
}

thread_local! {
    /// 確認用の操作（--shot）のとき、ダイアログとメニューへの答えを先に入れておく
    static ANSWERS: std::cell::RefCell<Option<std::collections::VecDeque<String>>> = const { std::cell::RefCell::new(None) };
}
pub fn set_answers(v: &str) {
    ANSWERS.with(|a| *a.borrow_mut() = Some(v.split(" / ").filter(|x| !x.is_empty()).map(String::from).collect()));
}
pub fn clear_answers() {
    ANSWERS.with(|a| *a.borrow_mut() = None);
}
/// 確認用の操作のときだけ Some。答えがなければ空文字
pub fn answer() -> Option<String> {
    ANSWERS.with(|a| a.borrow_mut().as_mut().map(|q| q.pop_front().unwrap_or_default()))
}
pub fn message(h: HWND, t: &str, title: &str, flags: u32) -> i32 {
    if let Some(k) = super::ai::message(t, flags) {
        return k;
    }
    if ANSWERS.with(|a| a.borrow().is_some()) {
        println!("  [{}]", t.replace('\n', " "));
        if flags & 0xF == MB_OK {
            return IDOK;
        }
        return match answer().as_deref() {
            Some("yes") => IDYES,
            Some("no") => IDNO,
            _ => IDCANCEL,
        };
    }
    let _modal = super::ai::modal(i18n::t("メッセージ"));
    unsafe { MessageBoxW(h, wide(t).as_ptr(), wide(title).as_ptr(), flags) }
}
pub fn say(h: HWND, t: &str) {
    message(h, t, i18n::t("かるシート"), MB_OK | MB_ICONINFORMATION);
}
pub fn warn(h: HWND, t: &str) {
    message(h, t, i18n::t("かるシート"), MB_OK | MB_ICONWARNING);
}
/// はい=Some(true) いいえ=Some(false) 取り消し=None
pub fn ask(h: HWND, t: &str, cancel: bool) -> Option<bool> {
    let k = message(h, t, i18n::t("かるシート"), if cancel { MB_YESNOCANCEL } else { MB_YESNO } | MB_ICONQUESTION);
    match k {
        IDYES => Some(true),
        IDNO => Some(false),
        _ => None,
    }
}
