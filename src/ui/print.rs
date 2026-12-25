//! ページの区切り、印刷プレビュー、印刷、ページ設定。
use super::*;
use karusheet::i18n;
use karusheet::numfmt;
use windows_sys::Win32::Storage::Xps::*;
use windows_sys::Win32::System::Memory::*;
use windows_sys::Win32::UI::Controls::Dialogs::*;

/// 番号, 名前, 幅, 高さ (mm)
pub const PAPERS: [(u16, &str, f32, f32); 9] = [
    (9, "A4", 210.0, 297.0),
    (8, "A3", 297.0, 420.0),
    (11, "A5", 148.0, 210.0),
    (12, "B4 (JIS)", 257.0, 364.0),
    (13, "B5 (JIS)", 182.0, 257.0),
    (43, "はがき", 100.0, 148.0),
    (1, "レター", 215.9, 279.4),
    (5, "リーガル", 215.9, 355.6),
    (3, "タブロイド", 279.4, 431.8),
];
pub struct Pages {
    pub rows: Vec<(u32, u32)>,
    pub cols: Vec<(u16, u16)>,
    /// 1 = 100%
    pub scale: f32,
    /// 用紙の大きさ（96dpi の px）
    pub paper: (f32, f32),
}
impl Pages {
    pub fn count(&self) -> usize {
        self.rows.len() * self.cols.len()
    }
}
pub fn paper_px(p: &PageSetup) -> (f32, f32) {
    let (_, _, w, h) = PAPERS.iter().find(|x| x.0 == p.paper).copied().unwrap_or(PAPERS[0]);
    let k = 96.0 / 25.4;
    if p.landscape {
        (h * k, w * k)
    } else {
        (w * k, h * k)
    }
}
/// 大きさの列を、1ページに入る分ずつに分ける
fn cut(a: u32, b: u32, room: f32, size: &dyn Fn(u32) -> f32, breaks: &[u32]) -> Vec<(u32, u32)> {
    let mut v = vec![];
    let (mut s, mut w) = (a, 0.0);
    for i in a..=b {
        let d = size(i);
        if i > s && (w + d > room + 0.01 || breaks.contains(&i)) {
            v.push((s, i - 1));
            (s, w) = (i, 0.0);
        }
        w += d;
    }
    v.push((s, b));
    v
}
pub fn paginate(b: &Book, s: &Sheet) -> Option<Pages> {
    let p = &s.page;
    let g = match p.area {
        Some(g) => g,
        None => {
            // 値・書式のあるセルと、図形が入る範囲
            let mut e: Option<(u32, u16)> = None;
            let mut add = |r: u32, c: u16| e = Some(e.map_or((r, c), |e| (e.0.max(r), e.1.max(c))));
            for (r, c, x) in s.iter(s.all()) {
                let st = b.styles.get(x.s);
                if !x.v.is_empty() || st.pattern > 0 || st.border.iter().any(|l| l.kind > 0) {
                    add(r, c);
                }
            }
            for o in &s.objs {
                let (mut r, mut h) = (o.r, o.dy + o.h);
                while h > s.row_px(r) && r < MAX_ROW {
                    h -= s.row_px(r);
                    r += 1;
                }
                let (mut c, mut w) = (o.c, o.dx + o.w);
                while w > s.col_px(c) && c < MAX_COL {
                    w -= s.col_px(c);
                    c += 1;
                }
                add(r, c);
            }
            let e = e?;
            Range::new(s.id, 0, 0, e.0, e.1)
        }
    };
    let paper = paper_px(p);
    let m = p.margins;
    let (w, h) = ((paper.0 - (m[0] + m[1]) * 96.0).max(40.0), (paper.1 - (m[2] + m[3]) * 96.0).max(40.0));
    let head = if p.headings { (40.0, 21.0) } else { (0.0, 0.0) };
    let tr: f32 = p.title_rows.map_or(0.0, |(a, b)| (a..=b).map(|r| s.row_px(r)).sum());
    let tc: f32 = p.title_cols.map_or(0.0, |(a, b)| (a..=b).map(|c| s.col_px(c)).sum());
    let split = |k: f32| {
        // 最初のページには、繰り返す行そのものが入っている
        let rows = cut(
            g.r1,
            g.r2,
            (h / k - head.1 - if p.title_rows.is_some_and(|t| t.1 < g.r1) || tr > 0.0 { tr } else { 0.0 }).max(10.0),
            &|r| if p.title_rows.is_some_and(|t| (t.0..=t.1).contains(&r)) { 0.0 } else { s.row_px(r) },
            &p.row_breaks,
        );
        let br: Vec<u32> = p.col_breaks.iter().map(|c| *c as u32).collect();
        let cols =
            cut(g.c1 as u32, g.c2 as u32, (w / k - head.0 - tc).max(10.0), &|c| if p.title_cols.is_some_and(|t| (t.0 as u32..=t.1 as u32).contains(&c)) { 0.0 } else { s.col_px(c as u16) }, &br);
        (rows, cols.into_iter().map(|x| (x.0 as u16, x.1 as u16)).collect::<Vec<_>>())
    };
    let mut k = p.scale.clamp(10, 400) as f32 / 100.0;
    if let Some((fw, fh)) = p.fit {
        k = 1.0;
        loop {
            let (r, c) = split(k);
            if k <= 0.1 || ((fw == 0 || c.len() <= fw as usize) && (fh == 0 || r.len() <= fh as usize)) {
                break;
            }
            k = (k - 0.01).max(0.1);
        }
    }
    let (rows, cols) = split(k);
    Some(Pages { rows, cols, scale: k, paper })
}
/// ヘッダーの記号を文字にする。戻り値は左・中央・右
fn header(t: &str, b: &Book, s: &Sheet, page: usize, total: usize) -> [String; 3] {
    let mut o: [String; 3] = Default::default();
    let mut at = 1;
    let mut c = t.chars().peekable();
    let (y, m, d, sec) = karusheet::platform::local_time();
    while let Some(x) = c.next() {
        if x != '&' {
            o[at].push(x);
            continue;
        }
        match c.next() {
            Some('L') => at = 0,
            Some('C') => at = 1,
            Some('R') => at = 2,
            Some('P') => o[at] += &(page + 1).to_string(),
            Some('N') => o[at] += &total.to_string(),
            Some('D') => o[at] += &format!("{y}/{m}/{d}"),
            Some('T') => o[at] += &format!("{}:{:02}", sec as i64 / 3600, sec as i64 / 60 % 60),
            Some('F') => o[at] += &b.file_name(),
            Some('A') => o[at] += &s.name,
            Some('Z') => o[at] += &(b.dir() + "\\"),
            Some('&') => o[at].push('&'),
            // フォント名・色・太字などの指定は読み飛ばす
            Some('"') => {
                for x in c.by_ref() {
                    if x == '"' {
                        break;
                    }
                }
            }
            Some('K') => {
                for _ in 0..6 {
                    c.next();
                }
            }
            Some(x) if x.is_ascii_digit() => {
                while c.peek().is_some_and(|x| x.is_ascii_digit()) {
                    c.next();
                }
            }
            _ => {}
        }
    }
    o
}
/// 1ページを描く。d は 96dpi の 1px に対する倍率、(x0, y0) は用紙の左上
#[allow(clippy::too_many_arguments)]
pub fn draw_page(b: &Book, s: &Sheet, p: &Pages, n: usize, base: usize, total: usize, g: G, d: f32, x0: i32, y0: i32) {
    let st = &s.page;
    let z = p.scale * d;
    let geo = Geo::new(&Sheet { formulas: false, ..s.clone() }, z);
    let stats = b.cf_stats(s);
    // 左の列から順に、上から下へ
    let (ci, ri) = (n / p.rows.len(), n % p.rows.len());
    let ((r1, r2), (c1, c2)) = (p.rows[ri], p.cols[ci]);
    let k = |v: f32| (v * d).round() as i32;
    let m = st.margins;
    let area = r(x0 + k(m[0] * 96.0), y0 + k(m[2] * 96.0), k(p.paper.0 - (m[0] + m[1]) * 96.0), k(p.paper.1 - (m[2] + m[3]) * 96.0));
    let hd = if st.headings { ((40.0 * z) as i32, (21.0 * z) as i32) } else { (0, 0) };
    let span = |a: &Axis, i: u32, j: u32| (a.pos(j + 1) - a.pos(i)) as i32;
    // 繰り返す行・列は、その分を本体から外して先頭に置く
    let tr = st.title_rows.filter(|t| t.1 < MAX_ROW);
    let tc = st.title_cols.filter(|t| t.1 < MAX_COL);
    let (th, tw) = (tr.map_or(0, |t| span(&geo.rows, t.0, t.1)), tc.map_or(0, |t| span(&geo.cols, t.0 as u32, t.1 as u32)));
    let r1 = tr.map_or(r1, |t| if r1 >= t.0 && r1 <= t.1 { t.1 + 1 } else { r1 });
    let c1 = tc.map_or(c1, |t| if c1 >= t.0 && c1 <= t.1 { t.1 + 1 } else { c1 });
    let bh = if r1 <= r2 { span(&geo.rows, r1, r2) } else { 0 };
    let bw = if c1 <= c2 { span(&geo.cols, c1 as u32, c2 as u32) } else { 0 };
    let (w, h) = (hd.0 + tw + bw, hd.1 + th + bh);
    let x = area.x + if st.center_h { ((area.w - w) / 2).max(0) } else { 0 };
    let y = area.y + if st.center_v { ((area.h - h) / 2).max(0) } else { 0 };
    let pt = Painter { b, s, geo: &geo, g, stats: &stats, lw: d.max(1.0), grid: st.grid };
    let part = |ra: Option<(u32, u32)>, ca: Option<(u16, u16)>, px: i32, py: i32| {
        let (Some((ra, rb)), Some((ca, cb))) = (ra.filter(|x| x.0 <= x.1), ca.filter(|x| x.0 <= x.1)) else { return };
        let q = r(px, py, span(&geo.cols, ca as u32, cb as u32), span(&geo.rows, ra, rb));
        let (ox, oy) = (px as i64 - geo.cols.pos(ca as u32), py as i64 - geo.rows.pos(ra));
        pt.area(Range::new(s.id, ra, ca, rb, cb), ox, oy, q);
        let pane = Pane { clip: q, rg: Range::new(s.id, ra, ca, rb, cb), ox, oy };
        g.clip(q, || {
            for o in &s.objs {
                let oq = super::view::obj_rect(&geo, o, &pane);
                if oq.and(&q).is_some() {
                    chart::object(b, o, &g, oq, z);
                }
            }
        });
        if st.grid {
            g.fill(r(q.x, q.y, q.w, 1), PRINT_GRID);
            g.fill(r(q.x, q.y, 1, q.h), PRINT_GRID);
        }
        if st.headings {
            let f = font(UI_FONT, (13.0 * z) as i32);
            if py == y + hd.1 {
                for c in ca..=cb {
                    let a = r((ox + geo.cols.pos(c as u32)) as i32, y, geo.cols.size(c as u32), hd.1);
                    g.frame(a, 0x999999);
                    g.text(a, &col_name(c), &f, 0x333333, At::C);
                }
            }
            if px == x + hd.0 {
                for rw in ra..=rb {
                    let a = r(x, (oy + geo.rows.pos(rw)) as i32, hd.0, geo.rows.size(rw));
                    if a.h > 0 {
                        g.frame(a, 0x999999);
                        g.text(a, &(rw + 1).to_string(), &f, 0x333333, At::C);
                    }
                }
            }
        }
    };
    let (bx, by) = (x + hd.0 + tw, y + hd.1 + th);
    part(tr, tc, x + hd.0, y + hd.1);
    part(tr, Some((c1, c2)), bx, y + hd.1);
    part(Some((r1, r2)), tc, x + hd.0, by);
    part(Some((r1, r2)), Some((c1, c2)), bx, by);
    let f = font("游ゴシック", (14.0 * d) as i32);
    let lh = g.size("あ", &f).1;
    for (t, top) in [(&st.header, true), (&st.footer, false)] {
        for (i, x) in header(t, b, s, base + n, total).iter().enumerate() {
            let lines: Vec<&str> = x.lines().collect();
            for (j, l) in lines.iter().enumerate() {
                let y = if top { y0 + k(m[4] * 96.0) + lh * j as i32 } else { y0 + k(p.paper.1 - m[5] * 96.0) - lh * (lines.len() - j) as i32 };
                g.text(r(area.x, y, area.w, lh), l, &f, 0, [At::L, At::C, At::R][i]);
            }
        }
    }
}

struct Prev {
    /// シートの番号とページ割り
    list: Vec<(usize, Pages)>,
    cur: usize,
    all: bool,
    done: bool,
    act: &'static str,
    btns: Vec<(R, &'static str)>,
    hot: &'static str,
}
impl Prev {
    fn total(&self) -> usize {
        self.list.iter().map(|x| x.1.count()).sum()
    }
    fn find(&self, n: usize) -> Option<(&(usize, Pages), usize)> {
        let mut n = n;
        for x in &self.list {
            if n < x.1.count() {
                return Some((x, n));
            }
            n -= x.1.count();
        }
        None
    }
}
const PBTN: [(&str, &str); 7] = [
    ("print", "印刷..."),
    ("pdf", "PDF として保存..."),
    ("pagesetup", "ページ設定..."),
    ("orient", "縦/横の切り替え"),
    ("all", "ブック全体/シート"),
    ("prev", "◀ 前のページ"),
    ("next", "次のページ ▶"),
];

unsafe extern "system" fn pproc(w: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let p = GetWindowLongPtrW(w, GWLP_USERDATA) as *mut Prev;
    if p.is_null() {
        return DefWindowProcW(w, m, wp, lp);
    }
    let p = &mut *p;
    let (x, y) = (lp as i16 as i32, (lp >> 16) as i16 as i32);
    let hit = |p: &Prev| p.btns.iter().find(|b| b.0.has(x, y)).map_or("", |b| b.1);
    let page = |p: &mut Prev, d: i32| {
        p.cur = (p.cur as i32 + d).clamp(0, p.total().max(1) as i32 - 1) as usize;
        InvalidateRect(w, null(), 0);
    };
    match m {
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let dc = BeginPaint(w, &mut ps);
            let mut q: RECT = std::mem::zeroed();
            GetClientRect(w, &mut q);
            let b = Back::new(dc, q.right, q.bottom);
            paint_prev(p, &b.g, q.right, q.bottom, scale(w));
            b.show(dc, r(0, 0, q.right, q.bottom));
            EndPaint(w, &ps);
            return 0;
        }
        WM_ERASEBKGND => return 1,
        WM_SIZE => {
            InvalidateRect(w, null(), 0);
            return 0;
        }
        WM_MOUSEMOVE => {
            let h = hit(p);
            if h != p.hot {
                p.hot = h;
                InvalidateRect(w, null(), 0);
            }
            return 0;
        }
        WM_LBUTTONDOWN => {
            match hit(p) {
                "" => {}
                "prev" => page(p, -1),
                "next" => page(p, 1),
                k => {
                    p.act = k;
                    p.done = true;
                }
            }
            return 0;
        }
        WM_MOUSEWHEEL => {
            page(p, if (wp >> 16) as i16 > 0 { -1 } else { 1 });
            return 0;
        }
        WM_KEYDOWN => {
            match wp as u16 {
                VK_ESCAPE => p.done = true,
                VK_PRIOR | VK_UP | VK_LEFT => page(p, -1),
                VK_NEXT | VK_DOWN | VK_RIGHT => page(p, 1),
                VK_HOME => page(p, -1_000_000),
                VK_END => page(p, 1_000_000),
                VK_RETURN | VK_P => {
                    p.act = "print";
                    p.done = true;
                }
                _ => {}
            }
            return 0;
        }
        WM_CLOSE => {
            p.done = true;
            return 0;
        }
        _ => {}
    }
    DefWindowProcW(w, m, wp, lp)
}
fn paint_prev(p: &mut Prev, g: &G, w: i32, h: i32, s: f32) {
    let px = |v: i32| (v as f32 * s) as i32;
    g.fill(r(0, 0, w, h), 0xF0F0F0);
    g.fill(r(0, 0, w, px(44)), 0xFFFFFF);
    g.fill(r(0, px(44), w, 1), 0xDDDDDD);
    let f = font(UI_FONT, px(13));
    let mut x = px(12);
    p.btns.clear();
    for (id, t) in PBTN {
        let t = i18n::t(t);
        let bw = g.size(t, &f).0 + px(24);
        let q = r(x, px(8), bw, px(28));
        let main = id == "print";
        let c = if main {
            ribbon::ACCENT
        } else if p.hot == id {
            0xEDEDED
        } else {
            0xFFFFFF
        };
        g.round(q, px(4), c, if main { c } else { 0xCCCCCC });
        g.text(q, t, &f, if main { 0xFFFFFF } else { 0x333333 }, At::C);
        p.btns.push((q, id));
        x += bw + px(8);
    }
    let total = p.total();
    g.text(r(x + px(8), 0, px(160), px(44)), &karusheet::tf!("{0} / {1} ページ", (p.cur + 1).min(total), total), &f, 0x444444, At::L);
    let Some(((si, pages), n)) = p.find(p.cur) else {
        return g.text(r(0, 0, w, h), i18n::t("印刷するデータがありません"), &f, 0x666666, At::C);
    };
    let a = app();
    let k = ((w - px(40)) as f32 / pages.paper.0).min((h - px(84)) as f32 / pages.paper.1).max(0.05);
    let (pw, ph) = ((pages.paper.0 * k) as i32, (pages.paper.1 * k) as i32);
    let q = r((w - pw) / 2, px(44) + (h - px(44) - ph) / 2, pw, ph);
    g.fill(r(q.x + 3, q.y + 3, q.w, q.h), 0xD0D0D0);
    g.fill(q, 0xFFFFFF);
    g.frame(q, 0xC0C0C0);
    let base = p.cur - n;
    g.clip(q, || draw_page(&a.b, &a.b.sheets[*si], pages, n, base, total, *g, k, q.x, q.y));
}

impl App {
    fn sheets_to_print(&self, all: bool) -> Vec<(usize, Pages)> {
        let g = &self.group;
        self.b
            .sheets
            .iter()
            .enumerate()
            .filter(|(i, s)| s.state == 0 && (all || *i == self.b.active || g.len() > 1 && g.contains(&s.id)))
            .filter_map(|(i, s)| paginate(&self.b, s).map(|p| (i, p)))
            .collect()
    }
    /// 改ページの位置（行, 列）。bool は手で入れたもの
    #[allow(clippy::type_complexity)]
    pub fn page_lines(&self) -> (Vec<(u32, bool)>, Vec<(u16, bool)>) {
        let s = self.sh();
        let Some(p) = paginate(&self.b, s) else { return (vec![], vec![]) };
        let mut r: Vec<(u32, bool)> = p.rows.iter().skip(1).map(|x| (x.0, s.page.row_breaks.contains(&x.0))).collect();
        let mut c: Vec<(u16, bool)> = p.cols.iter().skip(1).map(|x| (x.0, s.page.col_breaks.contains(&x.0))).collect();
        if let (Some(a), Some(b)) = (p.rows.last(), p.cols.last()) {
            r.push((a.1 + 1, true));
            c.push((b.1 + 1, true));
        }
        (r, c)
    }
    fn preview(&mut self) {
        if super::ai::unsupported(i18n::t("印刷プレビューは画面専用です。PDF は export（format: pdf）で保存できます")) {
            return;
        }
        if answer().is_some() {
            return;
        }
        let mut all = false;
        let mut cur = 0;
        loop {
            let list = self.sheets_to_print(all);
            let mut p = Prev { list, cur, all, done: false, act: "", btns: vec![], hot: "" };
            p.cur = p.cur.min(p.total().max(1) - 1);
            unsafe {
                let class = wide("karu_print");
                let mut wc: WNDCLASSW = std::mem::zeroed();
                wc.lpfnWndProc = Some(pproc);
                wc.hInstance = GetModuleHandleW(null());
                wc.lpszClassName = class.as_ptr();
                wc.hCursor = LoadCursorW(null_mut(), IDC_ARROW);
                wc.hIcon = LoadIconW(wc.hInstance, 1 as _);
                RegisterClassW(&wc);
                let mut q: RECT = std::mem::zeroed();
                GetWindowRect(self.w, &mut q);
                let w = CreateWindowExW(
                    0,
                    class.as_ptr(),
                    wide(i18n::t("印刷プレビュー")).as_ptr(),
                    WS_POPUP | WS_CAPTION | WS_SYSMENU | WS_THICKFRAME,
                    q.left,
                    q.top,
                    (q.right - q.left).max(700),
                    (q.bottom - q.top).max(500),
                    self.w,
                    null_mut(),
                    wc.hInstance,
                    null(),
                );
                SetWindowLongPtrW(w, GWLP_USERDATA, &mut p as *mut Prev as isize);
                let _modal = super::ai::modal(i18n::t("印刷プレビュー"));
                EnableWindow(self.w, 0);
                ShowWindow(w, SW_SHOW);
                SetFocus(w);
                let mut msg: MSG = std::mem::zeroed();
                let pp = &raw mut p;
                while !(*pp).done {
                    if GetMessageW(&mut msg, null_mut(), 0, 0) <= 0 {
                        PostQuitMessage(0);
                        (*pp).done = true;
                        break;
                    }
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                EnableWindow(self.w, 1);
                SetWindowLongPtrW(w, GWLP_USERDATA, 0);
                DestroyWindow(w);
                SetActiveWindow(self.w);
            }
            self.focus();
            cur = p.cur;
            match p.act {
                "print" => {
                    if self.print(p.all) {
                        return;
                    }
                }
                "pdf" => {
                    self.pdf(p.all);
                    return;
                }
                "pagesetup" => self.page_dlg(0),
                "orient" => self.page(i18n::t("印刷の向き"), |p| p.landscape = !p.landscape),
                "all" => all = !all,
                _ => return,
            }
        }
    }
    /// 用紙の設定を、プリンターの設定に書き込む
    fn mode(&self, m: &mut DEVMODEW, s: &Sheet) {
        m.Anonymous1.Anonymous1.dmOrientation = 1 + s.page.landscape as i16;
        m.Anonymous1.Anonymous1.dmPaperSize = s.page.paper as i16;
        m.dmFields |= DM_ORIENTATION | DM_PAPERSIZE;
    }
    fn print(&mut self, all: bool) -> bool {
        if super::ai::unsupported(i18n::t("印刷は AI からは実行できません。PDF は export（format: pdf）で保存できます")) {
            return false;
        }
        let list = self.sheets_to_print(all);
        let total: usize = list.iter().map(|x| x.1.count()).sum();
        if total == 0 {
            say(self.w, i18n::t("印刷するデータがありません。"));
            return false;
        }
        unsafe {
            let mut d: PRINTDLGW = std::mem::zeroed();
            d.lStructSize = std::mem::size_of::<PRINTDLGW>() as u32;
            d.hwndOwner = self.w;
            d.Flags = PD_RETURNDEFAULT;
            if PrintDlgW(&mut d) == 0 {
                warn(self.w, i18n::t("プリンターが見つかりません。Windows の設定でプリンターを追加してください。"));
                return false;
            }
            let m = GlobalLock(d.hDevMode) as *mut DEVMODEW;
            if !m.is_null() {
                self.mode(&mut *m, &self.b.sheets[list[0].0]);
                GlobalUnlock(d.hDevMode);
            }
            d.Flags = PD_RETURNDC | PD_NOSELECTION | PD_USEDEVMODECOPIESANDCOLLATE;
            let _modal = super::ai::modal(i18n::t("印刷"));
            (d.nMinPage, d.nMaxPage, d.nFromPage, d.nToPage) = (1, total.min(65535) as u16, 1, total.min(65535) as u16);
            if PrintDlgW(&mut d) == 0 {
                return false;
            }
            let (a, b) = if d.Flags & PD_PAGENUMS != 0 { (d.nFromPage as usize - 1, d.nToPage as usize) } else { (0, total) };
            let m = GlobalLock(d.hDevMode) as *mut DEVMODEW;
            let ok = self.send(d.hDC, m, &list, a..b, None);
            GlobalUnlock(d.hDevMode);
            DeleteDC(d.hDC);
            GlobalFree(d.hDevMode);
            GlobalFree(d.hDevNames);
            if !ok {
                warn(self.w, i18n::t("印刷できませんでした。"));
            }
            ok
        }
    }
    pub fn pdf(&mut self, all: bool) {
        let list = self.sheets_to_print(all);
        if list.is_empty() {
            return say(self.w, i18n::t("保存するデータがありません。"));
        }
        let name = format!("{}.pdf", std::path::Path::new(&self.b.file_name()).file_stem().map_or("Book1".into(), |s| s.to_string_lossy()));
        let Some((p, _)) = self.file_dlg(true, i18n::t("PDF として保存"), &[("PDF (*.pdf)", "*.pdf")], &name, "pdf") else { return };
        if self.pdf_to(&list, &p) {
            self.msg = i18n::t("PDF を保存しました").into();
            self.redraw();
        } else {
            warn(self.w, i18n::t("PDF を保存できませんでした。\nWindows の PDF 印刷機能（Print to PDF）が有効か、ファイルをほかのアプリで開いていないか確認してください。"));
        }
    }
    fn pdf_to(&self, list: &[(usize, Pages)], p: &str) -> bool {
        unsafe {
            let mut m: DEVMODEW = std::mem::zeroed();
            m.dmSize = std::mem::size_of::<DEVMODEW>() as u16;
            m.dmSpecVersion = 0x401;
            self.mode(&mut m, &self.b.sheets[list[0].0]);
            let dc = CreateDCW(wide("WINSPOOL").as_ptr(), wide("Microsoft Print to PDF").as_ptr(), null(), &m);
            if dc.is_null() {
                return false;
            }
            let n = list.iter().map(|x| x.1.count()).sum();
            let ok = self.send(dc, &mut m, list, 0..n, Some(p));
            DeleteDC(dc);
            ok
        }
    }
    unsafe fn send(&self, dc: HDC, m: *mut DEVMODEW, list: &[(usize, Pages)], range: std::ops::Range<usize>, file: Option<&str>) -> bool {
        let name = wide(&self.b.file_name());
        let out = file.map(wide);
        let mut di: DOCINFOW = std::mem::zeroed();
        di.cbSize = std::mem::size_of::<DOCINFOW>() as i32;
        di.lpszDocName = name.as_ptr();
        if let Some(o) = &out {
            di.lpszOutput = o.as_ptr();
        }
        if StartDocW(dc, &di) <= 0 {
            return false;
        }
        let total = list.iter().map(|x| x.1.count()).sum();
        let mut base = 0;
        for (si, p) in list {
            let s = &self.b.sheets[*si];
            if !m.is_null() {
                self.mode(&mut *m, s);
                ResetDCW(dc, m);
            }
            let d = GetDeviceCaps(dc, LOGPIXELSX as i32) as f32 / 96.0;
            let (ox, oy) = (GetDeviceCaps(dc, PHYSICALOFFSETX as i32), GetDeviceCaps(dc, PHYSICALOFFSETY as i32));
            for n in 0..p.count() {
                if !range.contains(&(base + n)) {
                    continue;
                }
                if StartPage(dc) <= 0 {
                    AbortDoc(dc);
                    return false;
                }
                draw_page(&self.b, s, p, n, base, total, G { dc }, d, -ox, -oy);
                EndPage(dc);
            }
            base += p.count();
        }
        EndDoc(dc) > 0
    }
    /// 確認用: 1ページを画像にする（.pdf なら全ページを PDF に）
    pub fn page_png(&mut self, path: &str, n: usize) {
        let list = self.sheets_to_print(false);
        let Some((si, p)) = list.first() else { return };
        if path.ends_with(".pdf") {
            if !self.pdf_to(&list, path) {
                eprintln!("PDF を保存できません");
            }
            return;
        }
        let (w, h) = (p.paper.0 as i32, p.paper.1 as i32);
        unsafe {
            let dc = GetDC(self.w);
            let b = Back::new(dc, w, h);
            b.g.fill(r(0, 0, w, h), 0xFFFFFF);
            draw_page(&self.b, &self.b.sheets[*si], p, n.min(p.count() - 1), 0, p.count(), b.g, 1.0, 0, 0);
            b.png(path);
            ReleaseDC(self.w, dc);
        }
    }
    fn page(&mut self, label: &str, f: impl Fn(&mut PageSetup)) {
        let v: Vec<usize> = if self.group.len() > 1 { self.group.iter().filter_map(|i| self.b.pos(*i)).collect() } else { vec![self.si()] };
        self.edit(label, |b| {
            v.iter().for_each(|i| f(Rc::make_mut(&mut b.sheet_mut(*i).page)));
            Ok(())
        });
    }
    pub fn exec_page(&mut self, id: &str, at: (i32, i32)) {
        let g = self.sel();
        let a = self.act();
        match id {
            "preview" => self.preview(),
            "pdf" => self.pdf(false),
            "pagesetup" => self.page_dlg(0),
            "titles" | "header" => self.page_dlg(if id == "titles" { 2 } else { 3 }),
            "margins" => {
                let v = [
                    ("0", i18n::t("標準（上下 1.91 cm、左右 1.78 cm）")),
                    ("1", i18n::t("広い（上下左右 2.54 cm）")),
                    ("2", i18n::t("狭い（上下 1.91 cm、左右 0.64 cm）")),
                    ("-", ""),
                    ("x", i18n::t("ユーザー設定の余白...")),
                ];
                match self.menu(&v, at).as_deref() {
                    Some("x") => self.page_dlg(1),
                    Some(k) => {
                        let m = [[0.7, 0.7, 0.75, 0.75, 0.3, 0.3], [1.0, 1.0, 1.0, 1.0, 0.5, 0.5], [0.25, 0.25, 0.75, 0.75, 0.3, 0.3]][k.parse::<usize>().unwrap_or(0)];
                        self.page(i18n::t("余白"), |p| p.margins = m);
                    }
                    None => {}
                }
            }
            "orient" => {
                let l = self.sh().page.landscape;
                if let Some(k) = self.menu(&[("0", if l { i18n::t("縦") } else { i18n::t("✓縦") }), ("1", if l { i18n::t("✓横") } else { i18n::t("横") })], at) {
                    self.page(i18n::t("印刷の向き"), |p| p.landscape = k == "1");
                }
            }
            "paper" => {
                let cur = self.sh().page.paper;
                let v: Vec<(String, String)> = PAPERS.iter().map(|p| (p.0.to_string(), karusheet::tf!("{0}{1}（{2} × {3} mm）", if p.0 == cur { "✓" } else { "" }, i18n::t(p.1), p.2, p.3))).collect();
                if let Some(k) = self.menu(&v, at).and_then(|k| k.parse().ok()) {
                    self.page(i18n::t("用紙サイズ"), |p| p.paper = k);
                }
            }
            "area" => match self.menu(&[("set", i18n::t("印刷範囲の設定")), ("clr", i18n::t("印刷範囲のクリア"))], at).as_deref() {
                Some("set") => self.page(i18n::t("印刷範囲"), |p| p.area = Some(g)),
                Some(_) => self.page(i18n::t("印刷範囲"), |p| p.area = None),
                None => {}
            },
            "break" => match self.menu(&[("add", i18n::t("改ページの挿入")), ("del", i18n::t("改ページの解除")), ("all", i18n::t("すべての改ページを解除"))], at).as_deref() {
                Some("add") if a == (0, 0) => warn(self.w, i18n::t("改ページを入れる位置（次のページの先頭になるセル）を選んでください。")),
                Some("add") => {
                    let (fr, fc) = (g.c1 == 0 && g.c2 == MAX_COL, g.r1 == 0 && g.r2 == MAX_ROW);
                    self.page(i18n::t("改ページの挿入"), |p| {
                        if a.0 > 0 && !fc && !p.row_breaks.contains(&a.0) {
                            p.row_breaks.push(a.0);
                            p.row_breaks.sort();
                        }
                        if a.1 > 0 && !fr && !p.col_breaks.contains(&a.1) {
                            p.col_breaks.push(a.1);
                            p.col_breaks.sort();
                        }
                    });
                    self.breaks = true;
                    self.redraw();
                }
                Some("del") => self.page(i18n::t("改ページの解除"), |p| {
                    p.row_breaks.retain(|r| *r != a.0);
                    p.col_breaks.retain(|c| *c != a.1);
                }),
                Some(_) => self.page(i18n::t("改ページの解除"), |p| {
                    p.row_breaks.clear();
                    p.col_breaks.clear();
                }),
                None => {}
            },
            "fitw" | "fitp" => {
                let f = (1, (id == "fitp") as u16);
                self.page(i18n::t("拡大縮小"), |p| p.fit = if p.fit == Some(f) { None } else { Some(f) });
            }
            "scale" => {
                let s = self.sh().page.scale;
                if let Some(n) = Form::new(i18n::t("拡大縮小印刷")).text(i18n::t("倍率 (10～400%)"), &s.to_string()).width(280, 130).show(self.w).and_then(|f| f.n(0)) {
                    self.page(i18n::t("拡大縮小"), |p| (p.scale, p.fit) = (n.clamp(10.0, 400.0) as u16, None));
                }
            }
            "pgrid" => self.page(i18n::t("枠線の印刷"), |p| p.grid = !p.grid),
            "phead" => self.page(i18n::t("見出しの印刷"), |p| p.headings = !p.headings),
            _ => {}
        }
    }
    fn page_dlg(&mut self, start: usize) {
        let p = self.sh().page.clone();
        let names: Vec<&str> = PAPERS.iter().map(|x| i18n::t(x.1)).collect();
        let cm = |v: f32| numfmt::general((v as f64 * 2.54 * 100.0).round() / 100.0);
        let fit = p.fit.unwrap_or((0, 0));
        let n = |v: u16| if v == 0 { String::new() } else { v.to_string() };
        let rows = p.title_rows.map_or(String::new(), |(a, b)| format!("${}:${}", a + 1, b + 1));
        let cols = p.title_cols.map_or(String::new(), |(a, b)| format!("${}:${}", col_name(a), col_name(b)));
        let Some(f) = Form::new(i18n::t("ページ設定"))
            .width(460, 180)
            .page(i18n::t("ページ"))
            .combo(i18n::t("印刷の向き"), &[i18n::t("縦"), i18n::t("横")], p.landscape as usize)
            .combo(i18n::t("用紙サイズ"), &names, PAPERS.iter().position(|x| x.0 == p.paper).unwrap_or(0))
            .combo(i18n::t("拡大縮小"), &[i18n::t("倍率を指定"), i18n::t("ページ数に合わせる")], p.fit.is_some() as usize)
            .text(i18n::t("倍率 (%)"), &p.scale.to_string())
            .text(i18n::t("横のページ数（空欄は自由）"), &n(fit.0))
            .text(i18n::t("縦のページ数（空欄は自由）"), &n(fit.1))
            .page(i18n::t("余白"))
            .text(i18n::t("左 (cm)"), &cm(p.margins[0]))
            .text(i18n::t("右 (cm)"), &cm(p.margins[1]))
            .text(i18n::t("上 (cm)"), &cm(p.margins[2]))
            .text(i18n::t("下 (cm)"), &cm(p.margins[3]))
            .text(i18n::t("ヘッダー (cm)"), &cm(p.margins[4]))
            .text(i18n::t("フッター (cm)"), &cm(p.margins[5]))
            .check(i18n::t("ページの中央に印刷する（水平）"), p.center_h)
            .check(i18n::t("ページの中央に印刷する（垂直）"), p.center_v)
            .page(i18n::t("シート"))
            .range(i18n::t("印刷範囲"), &p.area.map_or(String::new(), |g| g.abs_a1()))
            .range(i18n::t("タイトル行（例 $1:$1）"), &rows)
            .range(i18n::t("タイトル列（例 $A:$A）"), &cols)
            .check(i18n::t("枠線を印刷する"), p.grid)
            .check(i18n::t("行列番号を印刷する"), p.headings)
            .page(i18n::t("ヘッダー/フッター"))
            .text(i18n::t("ヘッダー"), &p.header)
            .text(i18n::t("フッター"), &p.footer)
            .note(i18n::t("&L 左  &C 中央  &R 右  &P ページ番号  &N 総ページ数\n&D 日付  &T 時刻  &F ファイル名  &A シート名\n例: &L&A&R&P / &N ページ"))
            .start(start)
            .show(self.w)
        else {
            return;
        };
        let mut q = (*p).clone();
        q.landscape = f.i(0) == 1;
        // 一覧にない用紙は、選び直さない限りそのまま残す
        if PAPERS.iter().any(|x| x.0 == p.paper) || f.i(1) > 0 {
            q.paper = PAPERS[f.i(1)].0;
        }
        q.scale = f.n(3).unwrap_or(100.0).clamp(10.0, 400.0) as u16;
        let pg = |i| f.n(i).unwrap_or(0.0).clamp(0.0, 999.0) as u16;
        q.fit = (f.i(2) == 1).then(|| (pg(4), pg(5)));
        for i in 0..6 {
            if let Some(v) = f.n(6 + i) {
                q.margins[i] = (v / 2.54).clamp(0.0, 10.0) as f32;
            }
        }
        (q.center_h, q.center_v) = (f.b(12), f.b(13));
        let get = |t: &str| if t.trim().is_empty() { Some(None) } else { self.ok(self.rng(t)).map(Some) };
        let (Some(ar), Some(tr), Some(tc)) = (get(f.s(14)), get(f.s(15)), get(f.s(16))) else { return };
        let id = self.sh().id;
        q.area = ar.map(|g| Range { sheet: id, ..g });
        q.title_rows = tr.map(|g| (g.r1, g.r2)).filter(|t| t.1 - t.0 < 1000);
        q.title_cols = tc.map(|g| (g.c1, g.c2)).filter(|t| t.1 - t.0 < 200);
        (q.grid, q.headings) = (f.b(17), f.b(18));
        (q.header, q.footer) = (f.s(19).into(), f.s(20).into());
        self.page(i18n::t("ページ設定"), |p| *p = q.clone());
    }
}
