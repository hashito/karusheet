//! 一覧や色見本を出す小さな窓。選ぶか、外を押すまで待つ。
use super::dlg::{choose_color, scale, UI_FONT};
use super::gfx::*;
use karusheet::data::tint;
use karusheet::i18n;
use karusheet::style::{Rgb, AUTO};
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Default)]
pub struct Row {
    pub text: String,
    pub font: Option<String>,
    pub bold: bool,
    pub color: Option<Rgb>,
    pub fill: Option<Rgb>,
    /// 選べない見出し
    pub head: bool,
    /// 色見本（text の代わり）
    pub swatch: Option<Rgb>,
}
struct Pop {
    items: Vec<(R, Row)>,
    hot: Option<usize>,
    sel: Option<usize>,
    top: i32,
    full: i32,
    view: R,
    s: f32,
}
impl Pop {
    fn at(&self, x: i32, y: i32) -> Option<usize> {
        if !self.view.has(x, y) {
            return None;
        }
        self.items.iter().position(|(q, t)| !t.head && q.has(x, y + self.top))
    }
    fn paint(&self, w: HWND) {
        unsafe {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let dc = BeginPaint(w, &mut ps);
            let mut q: RECT = std::mem::zeroed();
            GetClientRect(w, &mut q);
            let b = Back::new(dc, q.right, q.bottom);
            let all = r(0, 0, q.right, q.bottom);
            b.g.fill(all, 0xFFFFFF);
            for (i, (q, t)) in self.items.iter().enumerate() {
                let q = r(q.x, q.y - self.top, q.w, q.h);
                if q.bottom() < 0 || q.y > all.h {
                    continue;
                }
                let hot = self.hot == Some(i);
                if let Some(c) = t.swatch {
                    b.g.fill(q, c);
                    b.g.frame(q, if c == 0xFFFFFF { 0xD0D0D0 } else { c });
                    if hot || self.sel == Some(i) {
                        b.g.frame_w(r(q.x - 2, q.y - 2, q.w + 4, q.h + 4), if hot { super::ribbon::ACCENT } else { 0x888888 }, 2);
                    }
                    continue;
                }
                if let Some(c) = t.fill.filter(|c| *c != AUTO) {
                    b.g.fill(q.inset(1), c);
                }
                if hot {
                    if t.fill.is_some_and(|c| c != AUTO) {
                        b.g.frame_w(q, super::ribbon::ACCENT, 2);
                    } else {
                        b.g.fill(q, 0xE6F2EA);
                    }
                }
                let mut f = font(t.font.as_deref().unwrap_or(UI_FONT), (13.0 * self.s) as i32);
                f.bold = t.bold;
                let pad = (10.0 * self.s) as i32;
                b.g.text(r(q.x + pad, q.y, q.w - pad, q.h), &t.text, &f, if t.head { 0x888888 } else { t.color.unwrap_or(0x222222) }, At::L);
                if self.sel == Some(i) && !t.head {
                    b.g.fill(r(q.x, q.y + 2, (3.0 * self.s) as i32, q.h - 4), super::ribbon::ACCENT);
                }
            }
            if self.full > self.view.h {
                let h = (self.view.h * self.view.h / self.full).max(20);
                let y = self.top * (self.view.h - h) / (self.full - self.view.h);
                b.g.fill(r(all.w - 6, y, 4, h), 0xC0C0C0);
            }
            b.g.frame(all, 0xC6C6C6);
            b.show(dc, all);
            EndPaint(w, &ps);
        }
    }
    fn reveal(&mut self, i: usize) {
        let q = self.items[i].0;
        self.top = self.top.clamp((q.bottom() - self.view.h).max(0), q.y.max(0));
        self.clamp();
    }
    fn clamp(&mut self) {
        self.top = self.top.clamp(0, (self.full - self.view.h).max(0));
    }
}
unsafe extern "system" fn proc(w: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let p = GetWindowLongPtrW(w, GWLP_USERDATA) as *const Pop;
    match m {
        WM_PAINT if !p.is_null() => {
            (*p).paint(w);
            0
        }
        WM_MOUSEACTIVATE => MA_NOACTIVATE as isize,
        WM_ERASEBKGND => 1,
        _ => DefWindowProcW(w, m, wp, lp),
    }
}
/// items を表示して選ばせる。(x, y) は画面座標、above はその上に出すときの下端
fn run(owner: HWND, x: i32, y: i32, above: i32, wh: (i32, i32), items: Vec<(R, Row)>, sel: Option<usize>) -> Option<usize> {
    let _modal = super::ai::modal(i18n::t("ポップアップ"));
    unsafe {
        let class = wide("karu_pop");
        let mut wc: WNDCLASSW = std::mem::zeroed();
        wc.lpfnWndProc = Some(proc);
        wc.hInstance = GetModuleHandleW(null());
        wc.lpszClassName = class.as_ptr();
        wc.style = CS_DROPSHADOW;
        wc.hCursor = LoadCursorW(null_mut(), IDC_ARROW);
        RegisterClassW(&wc);
        let mut mi: MONITORINFO = std::mem::zeroed();
        mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST), &mut mi);
        let a = mi.rcWork;
        let full = wh.1;
        let s = scale(owner);
        let room = (a.bottom - y).max(above - a.top).max(60);
        let h = full.min((420.0 * s) as i32).min(room);
        let y = if y + h > a.bottom { above - h } else { y };
        let x = x.min(a.right - wh.0).max(a.left);
        let mut p = Pop { items, hot: sel, sel, top: 0, full, view: r(0, 0, wh.0, h), s };
        if let Some(i) = sel {
            p.top = p.items[i].0.y - h / 2;
            p.clamp();
        }
        let w = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE, class.as_ptr(), null(), WS_POPUP, x, y, wh.0, h, owner, null_mut(), wc.hInstance, null());
        let pp = &mut p as *mut Pop;
        SetWindowLongPtrW(w, GWLP_USERDATA, pp as isize);
        ShowWindow(w, SW_SHOWNOACTIVATE);
        SetCapture(w);
        let mut msg: MSG = std::mem::zeroed();
        let mut out = None;
        let mut typed = String::new();
        loop {
            if GetMessageW(&mut msg, null_mut(), 0, 0) <= 0 {
                PostQuitMessage(msg.wParam as i32);
                break;
            }
            let p = &mut *pp;
            let mut pt = msg.pt;
            ScreenToClient(w, &mut pt);
            let redraw = || InvalidateRect(w, null(), 0);
            match msg.message {
                WM_MOUSEMOVE | WM_NCMOUSEMOVE => {
                    let h = p.at(pt.x, pt.y);
                    if h != p.hot && h.is_some() {
                        p.hot = h;
                        redraw();
                    }
                }
                WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_NCLBUTTONDOWN => {
                    if !p.view.has(pt.x, pt.y) {
                        break;
                    }
                }
                WM_LBUTTONUP => {
                    if let Some(i) = p.at(pt.x, pt.y) {
                        out = Some(i);
                        break;
                    }
                }
                WM_MOUSEWHEEL => {
                    p.top -= ((msg.wParam >> 16) as i16 as i32) * (66.0 * s) as i32 / 120;
                    p.clamp();
                    redraw();
                }
                WM_KEYDOWN => {
                    let k = msg.wParam as u16;
                    let n = p.items.len() as i32;
                    let cols = p.items.iter().skip_while(|i| i.1.swatch.is_none()).take(10).count() as i32;
                    let grid = p.hot.is_some_and(|h| p.items[h].1.swatch.is_some()) && cols == 10;
                    let mut go = |d: i32| {
                        let mut i = p.hot.map_or(if d > 0 { -1 } else { n }, |h| h as i32) + d;
                        while (0..n).contains(&i) && p.items[i as usize].1.head {
                            i += d.signum();
                        }
                        if (0..n).contains(&i) {
                            p.hot = Some(i as usize);
                            p.reveal(i as usize);
                        }
                        redraw();
                    };
                    match k {
                        VK_ESCAPE => break,
                        VK_RETURN | VK_TAB => {
                            out = p.hot;
                            break;
                        }
                        VK_DOWN => go(if grid { 10 } else { 1 }),
                        VK_UP => go(if grid { -10 } else { -1 }),
                        VK_RIGHT => go(1),
                        VK_LEFT => go(-1),
                        VK_NEXT => (0..8).for_each(|_| go(1)),
                        VK_PRIOR => (0..8).for_each(|_| go(-1)),
                        _ => {
                            TranslateMessage(&msg);
                        }
                    }
                }
                WM_CHAR => {
                    if let Some(c) = char::from_u32(msg.wParam as u32).filter(|c| !c.is_control()) {
                        typed.extend(c.to_lowercase());
                        let f = |t: &str| p.items.iter().position(|i| !i.1.head && i.1.text.to_lowercase().starts_with(t));
                        if let Some(i) = f(&typed).or_else(|| {
                            typed = c.to_lowercase().collect();
                            f(&typed)
                        }) {
                            p.hot = Some(i);
                            p.reveal(i);
                            redraw();
                        }
                    }
                }
                WM_KEYUP | WM_SYSKEYUP => {}
                WM_SYSKEYDOWN => {
                    if msg.wParam as u16 == VK_UP || msg.wParam as u16 == VK_DOWN || msg.wParam as u16 == VK_MENU {
                        if msg.wParam as u16 != VK_MENU {
                            break;
                        }
                    } else {
                        DispatchMessageW(&msg);
                    }
                }
                _ => {
                    DispatchMessageW(&msg);
                }
            }
            // ほかのアプリに切り替わった
            if GetCapture() != w {
                break;
            }
        }
        SetWindowLongPtrW(w, GWLP_USERDATA, 0);
        ReleaseCapture();
        DestroyWindow(w);
        out
    }
}
pub fn list(owner: HWND, q: R, rows: Vec<Row>, sel: Option<usize>) -> Option<usize> {
    if rows.is_empty() {
        return None;
    }
    if let Some(k) = super::ai::pick_row(&rows.iter().map(|r| r.text.clone()).collect::<Vec<_>>()) {
        return k;
    }
    if let Some(a) = super::dlg::answer() {
        return a.parse().ok().or_else(|| rows.iter().position(|r| r.text == a));
    }
    let s = scale(owner);
    let h = (24.0 * s) as i32;
    let items: Vec<(R, Row)> = rows.into_iter().enumerate().map(|(i, t)| (r(1, 1 + h * i as i32, q.w - 2, h), t)).collect();
    let full = h * items.len() as i32 + 2;
    let mut p = POINT { x: q.x, y: q.bottom() };
    unsafe { ClientToScreen(owner, &mut p) };
    run(owner, p.x, p.y, p.y - q.h, (q.w, full), items, sel)
}
pub fn rows<S: AsRef<str>>(v: &[S]) -> Vec<Row> {
    v.iter().map(|t| Row { text: t.as_ref().into(), ..Default::default() }).collect()
}
pub const THEME: [Rgb; 10] = [0xFFFFFF, 0x000000, 0xE7E6E6, 0x44546A, 0x4472C4, 0xED7D31, 0xA5A5A5, 0xFFC000, 0x5B9BD5, 0x70AD47];
/// 色を選ぶ。none は先頭の項目の名前。戻り値 Some(None) は「なし・自動」
pub fn palette(owner: HWND, at: (i32, i32), none: &str, cur: Option<Rgb>) -> Option<Option<Rgb>> {
    if let Some(c) = super::ai::color() {
        return c;
    }
    if let Some(a) = super::dlg::answer() {
        return if a.is_empty() { None } else { Some(u32::from_str_radix(&a, 16).ok()) };
    }
    let s = scale(owner);
    let px = |v: i32| (v as f32 * s) as i32;
    let (d, gap, m) = (px(18), px(4), px(8));
    let w = m * 2 + d * 10 + gap * 9;
    let mut v = vec![];
    let mut y = px(4);
    let line = |y: &mut i32, t: &str, head: bool, v: &mut Vec<(R, Row)>| {
        v.push((r(1, *y, w - 2, px(26)), Row { text: t.into(), head, ..Default::default() }));
        *y += px(28);
    };
    line(&mut y, none, false, &mut v);
    line(&mut y, i18n::t("テーマの色"), true, &mut v);
    let shade = |c: Rgb, k: usize| match (k, c) {
        (0, _) => c,
        (_, 0xFFFFFF) => tint(c, [0.0, -0.05, -0.15, -0.25, -0.35, -0.5][k]),
        (_, 0x000000) => tint(c, [0.0, 0.5, 0.35, 0.25, 0.15, 0.05][k]),
        _ => tint(c, [0.0, 0.8, 0.6, 0.4, -0.25, -0.5][k]),
    };
    let sw = |v: &mut Vec<(R, Row)>, i: i32, y: i32, c: Rgb| v.push((r(m + (d + gap) * i, y, d, d), Row { swatch: Some(c), ..Default::default() }));
    for k in 0..6 {
        for (i, c) in THEME.iter().enumerate() {
            sw(&mut v, i as i32, y, shade(*c, k));
        }
        y += d + gap;
    }
    line(&mut y, i18n::t("標準の色"), true, &mut v);
    for (i, c) in super::dlg::STD_COLORS.iter().skip(2).enumerate() {
        sw(&mut v, i as i32, y, c.1);
    }
    y += d + gap * 2;
    line(&mut y, i18n::t("その他の色..."), false, &mut v);
    let last = v.len() - 1;
    let sel = cur.and_then(|c| v.iter().position(|x| x.1.swatch == Some(c)));
    let mut p = POINT { x: at.0, y: at.1 };
    unsafe { ClientToScreen(owner, &mut p) };
    let keys: Vec<Option<Rgb>> = v.iter().map(|x| x.1.swatch).collect();
    match run(owner, p.x, p.y, p.y, (w, y + px(2)), v, sel)? {
        0 => Some(None),
        i if i == last => choose_color(owner, cur).map(Some),
        i => Some(keys[i]),
    }
}
