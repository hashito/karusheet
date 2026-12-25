//! 描画の小さな包み（GDI と、なめらかな図形用の GDI+）。
use karusheet::style::{Rgb, AUTO};
use std::cell::RefCell;
use std::collections::HashMap;
use std::ptr::{null, null_mut};
use std::rc::Rc;
use windows_sys::Win32::Foundation::{RECT, SIZE};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::Graphics::GdiPlus::*;
use windows_sys::Win32::UI::Shell::SHCreateMemStream;

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct R {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}
pub fn r(x: i32, y: i32, w: i32, h: i32) -> R {
    R { x, y, w, h }
}
impl R {
    pub fn has(&self, x: i32, y: i32) -> bool {
        x >= self.x && y >= self.y && x < self.x + self.w && y < self.y + self.h
    }
    pub fn right(&self) -> i32 {
        self.x + self.w
    }
    pub fn bottom(&self) -> i32 {
        self.y + self.h
    }
    pub fn inset(&self, d: i32) -> R {
        r(self.x + d, self.y + d, self.w - 2 * d, self.h - 2 * d)
    }
    pub fn and(&self, o: &R) -> Option<R> {
        let (x, y) = (self.x.max(o.x), self.y.max(o.y));
        let q = r(x, y, self.right().min(o.right()) - x, self.bottom().min(o.bottom()) - y);
        (q.w > 0 && q.h > 0).then_some(q)
    }
    pub fn win(&self) -> RECT {
        RECT { left: self.x, top: self.y, right: self.right(), bottom: self.bottom() }
    }
}
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct Font {
    pub name: Rc<str>,
    /// 文字の高さ（px）
    pub px: i32,
    pub bold: bool,
    pub italic: bool,
    pub under: bool,
    pub strike: bool,
    /// 1/10 度
    pub esc: i32,
}
pub fn font(name: &str, px: i32) -> Font {
    Font { name: name.into(), px, bold: false, italic: false, under: false, strike: false, esc: 0 }
}
impl Font {
    pub fn bold(mut self) -> Font {
        self.bold = true;
        self
    }
    pub fn turn(mut self, deg: i32) -> Font {
        self.esc = deg * 10;
        self
    }
    pub fn handle(&self) -> HFONT {
        thread_local!(static CACHE: RefCell<HashMap<Font, HFONT>> = Default::default());
        CACHE.with(|c| {
            let mut c = c.borrow_mut();
            if let Some(h) = c.get(self) {
                return *h;
            }
            if c.len() > 600 {
                for (_, h) in c.drain() {
                    unsafe { DeleteObject(h) };
                }
            }
            let n = wide(&self.name);
            let w = if self.bold { 700 } else { 400 };
            let h = unsafe {
                CreateFontW(-self.px.max(1), 0, self.esc, self.esc, w, self.italic as u32, self.under as u32, self.strike as u32, DEFAULT_CHARSET as u32, 0, 0, CLEARTYPE_QUALITY as u32, 0, n.as_ptr())
            };
            c.insert(self.clone(), h);
            h
        })
    }
}
pub fn cref(c: Rgb) -> u32 {
    let c = if c == AUTO { 0 } else { c };
    (c & 255) << 16 | (c & 0xFF00) | (c >> 16 & 255)
}
/// 左寄せ・中央・右寄せ
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum At {
    L,
    C,
    R,
}
#[derive(Clone, Copy)]
pub struct G {
    pub dc: HDC,
}
impl G {
    pub fn fill(&self, q: R, c: Rgb) {
        if q.w > 0 && q.h > 0 {
            unsafe {
                // DC_BRUSH は印刷では効かないので、文字の背景として塗る
                SetBkColor(self.dc, cref(c));
                ExtTextOutW(self.dc, 0, 0, ETO_OPAQUE, &q.win(), null(), 0, null());
            }
        }
    }
    pub fn frame(&self, q: R, c: Rgb) {
        self.frame_w(q, c, 1)
    }
    pub fn frame_w(&self, q: R, c: Rgb, w: i32) {
        self.fill(r(q.x, q.y, q.w, w), c);
        self.fill(r(q.x, q.bottom() - w, q.w, w), c);
        self.fill(r(q.x, q.y + w, w, q.h - 2 * w), c);
        self.fill(r(q.right() - w, q.y + w, w, q.h - 2 * w), c);
    }
    /// 角を丸めた塗り
    pub fn round(&self, q: R, rad: i32, fill: Rgb, line: Rgb) {
        unsafe {
            SetDCBrushColor(self.dc, cref(fill));
            SetDCPenColor(self.dc, cref(line));
            let (b, p) = (SelectObject(self.dc, GetStockObject(DC_BRUSH)), SelectObject(self.dc, GetStockObject(DC_PEN)));
            RoundRect(self.dc, q.x, q.y, q.right(), q.bottom(), rad * 2, rad * 2);
            SelectObject(self.dc, b);
            SelectObject(self.dc, p);
        }
    }
    pub fn line(&self, a: (i32, i32), b: (i32, i32), c: Rgb, w: i32) {
        unsafe {
            let p = CreatePen(PS_SOLID, w, cref(c));
            let o = SelectObject(self.dc, p);
            MoveToEx(self.dc, a.0, a.1, null_mut());
            LineTo(self.dc, b.0, b.1);
            SelectObject(self.dc, o);
            DeleteObject(p);
        }
    }
    pub fn poly(&self, p: &[(i32, i32)], c: Rgb) {
        let v: Vec<_> = p.iter().map(|p| windows_sys::Win32::Foundation::POINT { x: p.0, y: p.1 }).collect();
        unsafe {
            let (b, q) = (CreateSolidBrush(cref(c)), CreatePen(PS_SOLID, 1, cref(c)));
            let (b0, q0) = (SelectObject(self.dc, b), SelectObject(self.dc, q));
            Polygon(self.dc, v.as_ptr(), v.len() as i32);
            SelectObject(self.dc, b0);
            SelectObject(self.dc, q0);
            DeleteObject(b);
            DeleteObject(q);
        }
    }
    pub fn clip<T>(&self, q: R, f: impl FnOnce() -> T) -> T {
        unsafe {
            SaveDC(self.dc);
            IntersectClipRect(self.dc, q.x, q.y, q.right(), q.bottom());
            let v = f();
            RestoreDC(self.dc, -1);
            v
        }
    }
    pub fn size(&self, s: &str, f: &Font) -> (i32, i32) {
        if s.is_empty() {
            return (0, self.size(" ", f).1);
        }
        let w: Vec<u16> = s.encode_utf16().collect();
        let mut z = SIZE { cx: 0, cy: 0 };
        unsafe {
            SelectObject(self.dc, f.handle());
            GetTextExtentPoint32W(self.dc, w.as_ptr(), w.len() as i32, &mut z);
        }
        (z.cx, z.cy)
    }
    /// 左上を指定して1行書く
    pub fn out(&self, x: i32, y: i32, s: &str, f: &Font, c: Rgb) {
        if s.is_empty() {
            return;
        }
        let w: Vec<u16> = s.encode_utf16().collect();
        unsafe {
            SelectObject(self.dc, f.handle());
            SetBkMode(self.dc, TRANSPARENT as _);
            SetTextColor(self.dc, cref(c));
            ExtTextOutW(self.dc, x, y, 0, null(), w.as_ptr(), w.len() as u32, null());
        }
    }
    /// 枠の中に1行（上下中央、はみ出しは…）
    pub fn text(&self, q: R, s: &str, f: &Font, c: Rgb, at: At) {
        self.draw(q, s, f, c, DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS | [DT_LEFT, DT_CENTER, DT_RIGHT][at as usize]);
    }
    pub fn draw(&self, q: R, s: &str, f: &Font, c: Rgb, flags: u32) {
        // 空の Vec のポインターは無効なので、Windows に渡さない
        if s.is_empty() {
            return;
        }
        let w: Vec<u16> = s.encode_utf16().collect();
        unsafe {
            SelectObject(self.dc, f.handle());
            SetBkMode(self.dc, TRANSPARENT as _);
            SetTextColor(self.dc, cref(c));
            DrawTextW(self.dc, w.as_ptr(), w.len() as i32, &mut q.win(), flags);
        }
    }
    /// 幅 w で折り返したときの高さ
    pub fn para_h(&self, w: i32, s: &str, f: &Font) -> i32 {
        if s.is_empty() {
            return self.size(" ", f).1;
        }
        let t: Vec<u16> = s.encode_utf16().collect();
        let mut q = r(0, 0, w, 0).win();
        unsafe {
            SelectObject(self.dc, f.handle());
            DrawTextW(self.dc, t.as_ptr(), t.len() as i32, &mut q, DT_WORDBREAK | DT_NOPREFIX | DT_EDITCONTROL | DT_CALCRECT);
        }
        q.bottom
    }
    /// 幅に収まるよう行に分ける
    pub fn wrap(&self, s: &str, f: &Font, w: i32) -> Vec<String> {
        let mut out = vec![];
        for l in s.split('\n') {
            let l = l.trim_end_matches('\r');
            if self.size(l, f).0 <= w {
                out.push(l.to_string());
                continue;
            }
            let ch: Vec<char> = l.chars().collect();
            let mut i = 0;
            while i < ch.len() {
                let fits = |n: usize| self.size(&ch[i..i + n].iter().collect::<String>(), f).0 <= w;
                let (mut lo, mut hi) = (1, ch.len() - i);
                while lo < hi {
                    let m = (lo + hi).div_ceil(2);
                    if fits(m) {
                        lo = m
                    } else {
                        hi = m - 1
                    }
                }
                let mut n = lo;
                // 英単語の途中では切らない
                if i + n < ch.len() && ch[i + n].is_ascii_alphanumeric() && ch[i + n - 1].is_ascii_alphanumeric() {
                    if let Some(k) = (1..n).rev().find(|k| !ch[i + k - 1].is_ascii_alphanumeric()) {
                        n = k;
                    }
                }
                // 行頭に句読点を置かない
                if i + n < ch.len() && n > 1 && "、。，．）」』】,.)".contains(ch[i + n]) {
                    n -= 1;
                }
                out.push(ch[i..i + n].iter().collect());
                i += n;
            }
        }
        out
    }
}

/// 画面の裏で描いてから一度に写す
pub struct Back {
    pub g: G,
    bmp: HBITMAP,
    old: HGDIOBJ,
    w: i32,
    h: i32,
}
impl Back {
    pub fn new(dc: HDC, w: i32, h: i32) -> Back {
        unsafe {
            let m = CreateCompatibleDC(dc);
            let bmp = CreateCompatibleBitmap(dc, w.max(1), h.max(1));
            let old = SelectObject(m, bmp);
            Back { g: G { dc: m }, bmp, old, w, h }
        }
    }
    pub fn fits(&self, w: i32, h: i32) -> bool {
        self.w == w && self.h == h
    }
    pub fn show(&self, dc: HDC, q: R) {
        unsafe { BitBlt(dc, q.x, q.y, q.w, q.h, self.g.dc, q.x, q.y, SRCCOPY) };
    }
    /// 絵だけを取り出す（受け取った側が片付ける）
    pub fn take(mut self) -> HBITMAP {
        unsafe { SelectObject(self.g.dc, self.old) };
        std::mem::replace(&mut self.bmp, null_mut())
    }
    /// PNG として保存
    pub fn png(&self, path: &str) -> bool {
        // image/png のエンコーダー
        const PNG: windows_sys::core::GUID = windows_sys::core::GUID { data1: 0x557CF406, data2: 0x1A04, data3: 0x11D3, data4: [0x9A, 0x73, 0, 0, 0xF8, 0x1E, 0xF3, 0x2E] };
        start();
        unsafe {
            SelectObject(self.g.dc, self.old);
            let mut b = null_mut();
            let mut ok = GdipCreateBitmapFromHBITMAP(self.bmp, null_mut(), &mut b) == 0;
            if ok {
                ok = GdipSaveImageToFile(b as _, wide(path).as_ptr(), &PNG, null()) == 0;
                GdipDisposeImage(b as _);
            }
            SelectObject(self.g.dc, self.bmp);
            ok
        }
    }
}
impl Drop for Back {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.g.dc, self.old);
            DeleteObject(self.bmp);
            DeleteDC(self.g.dc);
        }
    }
}

// ───────── GDI+ ─────────
/// 使うときになって初めて読み込む（起動を速くするため）
fn start() {
    thread_local!(static T: std::cell::Cell<usize> = const { std::cell::Cell::new(0) });
    T.with(|t| {
        if t.get() == 0 {
            let mut k = 0;
            unsafe {
                let mut i: GdiplusStartupInput = std::mem::zeroed();
                i.GdiplusVersion = 1;
                GdiplusStartup(&mut k, &i, null_mut());
            }
            t.set(k.max(1));
        }
    })
}
fn argb(c: Rgb, a: u8) -> u32 {
    (a as u32) << 24 | if c == AUTO { 0 } else { c & 0xFFFFFF }
}
pub type P = (f32, f32);
fn pts(p: &[P]) -> Vec<PointF> {
    p.iter().map(|p| PointF { X: p.0, Y: p.1 }).collect()
}
/// (cx, cy) を中心に deg 度回して描く。GDI+ も DC の座標変換に従うので、GDI の文字と図形の両方に効く
pub fn rotated(g: &G, cx: f32, cy: f32, deg: f32, f: impl FnOnce()) {
    if deg.rem_euclid(360.0) == 0.0 {
        return f();
    }
    let (s, c) = deg.to_radians().sin_cos();
    let x = XFORM { eM11: c, eM12: s, eM21: -s, eM22: c, eDx: cx - c * cx + s * cy, eDy: cy - s * cx - c * cy };
    unsafe {
        let old = SetGraphicsMode(g.dc, GM_ADVANCED);
        SetWorldTransform(g.dc, &x);
        f();
        ModifyWorldTransform(g.dc, null(), MWT_IDENTITY);
        SetGraphicsMode(g.dc, old);
    }
}
pub struct Gp(*mut GpGraphics);
impl Gp {
    pub fn new(g: &G) -> Gp {
        start();
        let mut x = null_mut();
        unsafe {
            GdipCreateFromHDC(g.dc, &mut x);
            // 印刷では 1/100 インチ単位が標準なので、画面と同じにする
            GdipSetPageUnit(x, UnitPixel);
            GdipSetSmoothingMode(x, SmoothingModeAntiAlias);
            GdipSetInterpolationMode(x, 7);
        }
        Gp(x)
    }
    fn brush(&self, c: Rgb, a: u8, f: impl FnOnce(*mut GpBrush)) {
        let mut b = null_mut();
        unsafe {
            GdipCreateSolidFill(argb(c, a), &mut b);
            f(b as _);
            GdipDeleteBrush(b as _);
        }
    }
    fn pen(&self, c: Rgb, w: f32, dash: i32, f: impl FnOnce(*mut GpPen)) {
        let mut p = null_mut();
        unsafe {
            GdipCreatePen1(argb(c, 255), w, UnitPixel, &mut p);
            GdipSetPenLineJoin(p, 2);
            if dash > 0 {
                GdipSetPenDashStyle(p, dash);
            }
            f(p);
            GdipDeletePen(p);
        }
    }
    pub fn fill(&self, p: &[P], c: Rgb, a: u8) {
        let p = pts(p);
        self.brush(c, a, |b| unsafe {
            GdipFillPolygon(self.0, b, p.as_ptr(), p.len() as i32, FillModeWinding);
        });
    }
    pub fn rect(&self, x: f32, y: f32, w: f32, h: f32, c: Rgb, a: u8) {
        let (x, w) = if w < 0.0 { (x + w, -w) } else { (x, w) };
        let (y, h) = if h < 0.0 { (y + h, -h) } else { (y, h) };
        self.brush(c, a, |b| unsafe {
            GdipFillRectangle(self.0, b, x, y, w, h);
        });
    }
    pub fn lines(&self, p: &[P], c: Rgb, w: f32, dash: i32, smooth: bool) {
        if p.len() > 1 {
            let p = pts(p);
            self.pen(c, w, dash, |q| unsafe {
                if smooth {
                    GdipDrawCurve(self.0, q, p.as_ptr(), p.len() as i32);
                } else {
                    GdipDrawLines(self.0, q, p.as_ptr(), p.len() as i32);
                }
            });
        }
    }
    pub fn outline(&self, p: &[P], c: Rgb, w: f32) {
        let p = pts(p);
        self.pen(c, w, 0, |q| unsafe {
            GdipDrawPolygon(self.0, q, p.as_ptr(), p.len() as i32);
        });
    }
    pub fn dot(&self, x: f32, y: f32, d: f32, c: Rgb, a: u8) {
        self.oval(x - d / 2.0, y - d / 2.0, d, d, c, a)
    }
    pub fn oval(&self, x: f32, y: f32, w: f32, h: f32, c: Rgb, a: u8) {
        self.brush(c, a, |b| unsafe {
            GdipFillEllipse(self.0, b, x, y, w, h);
        });
    }
    pub fn ring(&self, x: f32, y: f32, w: f32, h: f32, c: Rgb, t: f32) {
        self.pen(c, t, 0, |q| unsafe {
            GdipDrawEllipse(self.0, q, x, y, w, h);
        });
    }
    pub fn pie(&self, cx: f32, cy: f32, rad: f32, from: f32, sweep: f32, c: Rgb) {
        self.brush(c, 255, |b| unsafe {
            GdipFillPie(self.0, b, cx - rad, cy - rad, rad * 2.0, rad * 2.0, from, sweep);
        });
    }
    pub fn image(&self, d: &Rc<Vec<u8>>, x: f32, y: f32, w: f32, h: f32) -> bool {
        match load(d) {
            Some(i) => unsafe { GdipDrawImageRect(self.0, i, x, y, w, h) == 0 },
            None => false,
        }
    }
}
impl Drop for Gp {
    fn drop(&mut self) {
        unsafe { GdipDeleteGraphics(self.0) };
    }
}
type Images = HashMap<*const Vec<u8>, (Rc<Vec<u8>>, *mut GpImage)>;
fn load(d: &Rc<Vec<u8>>) -> Option<*mut GpImage> {
    thread_local!(static CACHE: RefCell<Images> = Default::default());
    start();
    CACHE.with(|c| {
        let mut c = c.borrow_mut();
        let e = c.entry(Rc::as_ptr(d)).or_insert_with(|| {
            let mut i = null_mut();
            unsafe {
                // ストリームは画像が生きている間必要なので、解放しない
                let s = SHCreateMemStream(d.as_ptr(), d.len() as u32);
                if !s.is_null() {
                    GdipLoadImageFromStream(s, &mut i);
                }
            }
            (d.clone(), i)
        });
        (!e.1.is_null()).then_some(e.1)
    })
}
pub fn image_size(d: &Rc<Vec<u8>>) -> Option<(u32, u32)> {
    let i = load(d)?;
    let (mut w, mut h) = (0, 0);
    unsafe {
        GdipGetImageWidth(i, &mut w);
        GdipGetImageHeight(i, &mut h);
    }
    (w > 0 && h > 0).then_some((w, h))
}
