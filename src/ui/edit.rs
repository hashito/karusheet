//! セルの編集: 入力欄、数式バー、参照の指定、関数の候補。
use super::*;
use karusheet::formula::{cycle_abs, quote_sheet, Formula};
use karusheet::funcs;
use karusheet::i18n;
use karusheet::ops::{PasteOpt, What};

/// UTF-16 の位置と文字列の変換
fn cut(t: &str, n: usize) -> (String, String) {
    let w: Vec<u16> = t.encode_utf16().collect();
    let n = n.min(w.len());
    (String::from_utf16_lossy(&w[..n]), String::from_utf16_lossy(&w[n..]))
}
fn len(t: &str) -> usize {
    t.encode_utf16().count()
}
thread_local! {
    /// オートコンプリートで、文字が増えたかを見るための前の長さ
    static LAST: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}
#[derive(Clone, Copy, PartialEq)]
pub enum How {
    Normal,
    /// Ctrl+Enter: 選択範囲すべてに入れる
    Fill,
    /// Ctrl+Shift+Enter: 配列数式
    Array,
}

impl App {
    /// 今使っている入力欄（セルか数式バー）
    pub fn ed_box(&self) -> HWND {
        if self.pal_on {
            self.cmd
        } else if unsafe { GetFocus() } == self.bar {
            self.bar
        } else {
            self.edit
        }
    }
    pub fn ed_text(&self) -> String {
        get_text(self.ed_box())
    }
    /// 選択の始まりと終わり。EDIT の中の改行は2文字なので、1文字に直して数える
    pub fn caret(&self) -> (usize, usize) {
        let h = self.ed_box();
        let (mut a, mut b) = (0u32, 0u32);
        unsafe {
            SendMessageW(h, EM_GETSEL, &mut a as *mut _ as usize, &mut b as *mut _ as isize);
            let n = GetWindowTextLengthW(h);
            let mut v = vec![0u16; n as usize + 1];
            GetWindowTextW(h, v.as_mut_ptr(), n + 1);
            let f = |p: u32| p as usize - v.iter().take(p as usize).filter(|c| **c == 13).count();
            (f(a), f(b))
        }
    }
    pub fn set_caret(&self, a: usize, b: usize) {
        let t: Vec<u16> = self.ed_text().encode_utf16().collect();
        let f = |p: usize| p + t.iter().take(p).filter(|c| **c == 10).count();
        unsafe {
            SendMessageW(self.ed_box(), EM_SETSEL, f(a), f(b) as isize);
            SendMessageW(self.ed_box(), EM_SCROLLCARET, 0, 0);
        }
    }
    /// 編集欄の文字を入れ替え、もう一方にも写す
    pub fn set_ed(&mut self, t: &str, caret: usize) {
        self.lock = true;
        set_text(self.edit, t);
        set_text(self.bar, t);
        self.lock = false;
        self.set_caret(caret, caret);
        self.changed();
    }
    /// 編集を始める。text が None なら今の内容から
    pub fn begin(&mut self, text: Option<&str>, full: bool) -> bool {
        if self.ed.is_some() {
            return true;
        }
        let (rw, c) = self.act();
        let s = self.sh().clone();
        if s.protect.on && self.b.styles.get(s.style_at(rw, c)).locked {
            self.focus();
            warn(self.w, i18n::t("変更しようとしているセルは保護されています。\n変更するには、[校閲] タブの [シートの保護] で保護を解除してください。"));
            return false;
        }
        self.obj = None;
        let t = text.map_or_else(|| self.b.input_text(s.id, rw, c), String::from);
        self.reveal(rw, c);
        self.ed = Some(Ed { si: self.si(), r: rw, c, full, point: None });
        LAST.with(|l| l.set(len(&t)));
        self.clip_cancel();
        let st = self.b.styles.get(s.style_at(rw, c)).clone();
        let z = self.s * s.zoom as f32 / 100.0;
        unsafe { SendMessageW(self.edit, WM_SETFONT, cell_font(&Style { under: 0, strike: false, ..(*st).clone() }, z).handle() as usize, 0) };
        self.lock = true;
        set_text(self.edit, &t);
        if text.is_some() || self.ed_box() == self.edit {
            set_text(self.bar, &t);
        }
        self.lock = false;
        self.msg.clear();
        if self.ed_box() == self.edit {
            self.focus();
            self.set_caret(len(&t), len(&t));
        }
        self.changed();
        true
    }
    /// 文字が変わったとき
    fn changed(&mut self) {
        self.place_edit();
        self.complete();
        self.redraw();
    }
    pub fn on_ctl(&mut self, h: HWND, code: u32) {
        if self.lock {
            return;
        }
        match code {
            EN_CHANGE if h == self.edit || h == self.bar => {
                if self.ed.is_none() {
                    return;
                }
                let t = get_text(h);
                self.lock = true;
                set_text(if h == self.edit { self.bar } else { self.edit }, &t);
                self.lock = false;
                if let Some(e) = &mut self.ed {
                    e.point = None;
                }
                self.changed();
                if h == self.edit {
                    self.auto_text();
                }
            }
            EN_SETFOCUS if h == self.bar && self.ed.is_none() && !self.begin(None, true) => self.focus(),
            EN_CHANGE if h == self.cmd => self.pal_update(),
            EN_SETFOCUS if h == self.cmd && !self.pal_on => self.pal_update(),
            EN_KILLFOCUS if h == self.cmd => self.pal_close(),
            EN_SETFOCUS if h == self.name => {
                self.leave();
                unsafe { PostMessageW(self.name, EM_SETSEL, 0, -1) };
            }
            _ => {}
        }
    }
    /// 同じ列に入力済みの文字で、書きかけの文字を補う（Excel のオートコンプリート）
    fn auto_text(&mut self) {
        let t = self.ed_text();
        let n = len(&t);
        let grew = n > LAST.with(|l| l.replace(n));
        let Some((si, rw, c)) = self.ed.as_ref().map(|e| (e.si, e.r, e.c)) else { return };
        if !grew || t.is_empty() || t.starts_with(['=', '+', '-']) || t.contains('\n') || self.caret() != (n, n) || t.parse::<f64>().is_ok() {
            return;
        }
        // 上下に続いている範囲から探す
        let s = &self.b.sheets[si];
        let filled = |r: u32| s.get(r, c).is_some_and(|x| x.has_content());
        let (mut a, mut b) = (rw, rw);
        while a > 0 && filled(a - 1) && rw - a < 5000 {
            a -= 1;
        }
        while b < MAX_ROW && filled(b + 1) && b - rw < 5000 {
            b += 1;
        }
        let low = t.to_lowercase();
        let mut hit: Option<String> = None;
        for (r, x) in s.col_iter(c, a, b) {
            if r == rw {
                continue;
            }
            if let Value::Str(v) = &x.v {
                if v.to_lowercase().starts_with(&low) && len(v) > n {
                    match &hit {
                        Some(h) if h.to_lowercase() != v.to_lowercase() => return,
                        _ => hit = Some(v.to_string()),
                    }
                }
            }
        }
        if let Some(h) = hit {
            // 残りを選んだ状態で足す
            let rest: String = h.chars().skip(t.chars().count()).collect();
            self.lock = true;
            // 大文字・小文字は入力済みの値に合わせる（Excel と同じ）
            set_text(self.edit, &h);
            set_text(self.bar, &h);
            self.lock = false;
            self.set_caret(n, n + len(&rest));
            LAST.with(|l| l.set(n));
            self.place_edit();
        }
    }
    pub fn edit_colors(&mut self) -> Option<(Rgb, Rgb)> {
        let (si, rw, c) = self.ed.as_ref().map(|e| (e.si, e.r, e.c))?;
        let s = &self.b.sheets[si];
        let st = self.b.styles.get(s.style_at(rw, c));
        Some((if st.pattern == 1 && st.fill != AUTO { st.fill } else { 0xFFFFFF }, if st.color == AUTO { 0 } else { st.color }))
    }
    /// 入力欄をセルの位置に置く。編集していないときは見えない大きさにする
    pub fn place_edit(&mut self) {
        let a = self.act();
        let here = self.ed.as_ref().is_some_and(|e| e.si == self.b.active);
        let q = match &self.ed {
            Some(e) if here => {
                let (rw, c) = (e.r, e.c);
                let q = self.cell_rect(rw, c);
                let l = self.lay.cells;
                let s = self.sh().clone();
                let st = self.b.styles.get(s.style_at(rw, c)).clone();
                let f = cell_font(&st, self.s * s.zoom as f32 / 100.0);
                let t = get_text(self.edit);
                let room = (l.right() - q.x).max(40);
                let (w, h) = self.with_dc(|g, _| {
                    let lh = g.size("あ", &f).1;
                    let need = t.split('\n').map(|x| g.size(x, &f).0).max().unwrap_or(0) + lh;
                    let w = if st.wrap { q.w - 1 } else { need.max(q.w - 1).min(room) };
                    (w, (g.para_h(w - 6, &(t.clone() + " "), &f).max(lh) + 2).max(q.h - 1))
                });
                r(q.x, q.y, w.max(20), h.min((l.bottom() - q.y).max(q.h)))
            }
            Some(_) => r(-50, -50, 1, 1),
            None => {
                let q = self.cell_rect(a.0, a.1);
                let l = self.lay.grid;
                r(q.x.clamp(l.x, l.right()), q.y.clamp(l.y, l.bottom()), 1, 1)
            }
        };
        unsafe {
            SetWindowPos(self.edit, null_mut(), q.x, q.y, q.w, q.h, SWP_NOACTIVATE | SWP_NOZORDER);
            if here {
                // 文字がセルの表示と同じ位置に来るよう、内側の余白を合わせる
                let pad = self.px(2);
                let top = if q.h > 0 { ((self.cell_height_gap()).max(0)).min(q.h / 2) } else { 0 };
                SendMessageW(self.edit, EM_SETRECTNP, 0, &r(pad, top, q.w - pad * 2, q.h - top).win() as *const _ as isize);
            }
        }
    }
    /// 1行の文字を、セルの縦位置に合わせるための隙間
    fn cell_height_gap(&mut self) -> i32 {
        let Some((rw, c)) = self.ed.as_ref().map(|e| (e.r, e.c)) else { return 0 };
        if get_text(self.edit).contains('\n') {
            return 0;
        }
        let q = self.cell_rect(rw, c);
        let s = self.sh().clone();
        let st = self.b.styles.get(s.style_at(rw, c)).clone();
        let f = cell_font(&st, self.s * s.zoom as f32 / 100.0);
        let lh = self.with_dc(|g, _| g.size("あ", &f).1);
        match st.va {
            VA::Top => 0,
            VA::Bottom => q.h - lh - 1,
            _ => (q.h - 1 - lh) / 2,
        }
    }
    /// 候補などを出す基準の位置
    pub fn ed_rect(&mut self) -> Option<R> {
        self.ed.as_ref()?;
        if self.ed_box() == self.bar {
            let x = self.px(224);
            return Some(r(x, self.lay.fbar.y, 300, self.lay.fbar.h));
        }
        let mut q: RECT = unsafe { std::mem::zeroed() };
        unsafe {
            GetWindowRect(self.edit, &mut q);
            MapWindowPoints(null_mut(), self.w, &mut q as *mut _ as _, 2);
        }
        Some(r(q.left, q.top, q.right - q.left, q.bottom - q.top))
    }
    /// 編集していないとき、数式バーと名前ボックスを今のセルに合わせる
    pub fn sync_bar(&mut self) {
        if self.ed.is_some() {
            return;
        }
        let (rw, c) = self.act();
        let s = self.sh().clone();
        let st = self.b.styles.get(s.style_at(rw, c)).clone();
        let array = s.get(rw, c).and_then(|x| x.f.as_ref()).is_some_and(|f| f.cse.is_some());
        let t = if s.protect.on && st.hidden {
            String::new()
        } else if array {
            self.b.formula_text(s.id, rw, c).unwrap_or_default()
        } else {
            self.b.input_text(s.id, rw, c)
        };
        let g = self.sel();
        let name = match self.obj {
            Some(i) => karusheet::tf!("図形 {0}", i + 1),
            None => {
                let full = if s.merge_at(rw, c) == Some(g) || g.is_cell() { Range::cell(s.id, rw, c) } else { g };
                let want = format!("{}!{}", quote_sheet(&s.name), full.abs_a1());
                let hit = self.b.names.iter().find(|n| !n.hidden && n.scope.is_none_or(|i| i == s.id) && self.b.print(&n.f, 0, 0, false).eq_ignore_ascii_case(&want));
                match (hit, self.drag.clone()) {
                    (Some(n), _) => n.name.to_string(),
                    (_, Drag::Select(_)) if !g.is_cell() => format!("{}R x {}C", g.rows(), g.cols()),
                    _ => cell_name(rw, c),
                }
            }
        };
        self.lock = true;
        if get_text(self.bar) != t {
            set_text(self.bar, &t);
        }
        if get_text(self.name) != name {
            set_text(self.name, &name);
        }
        self.lock = false;
    }
    pub fn cancel(&mut self) {
        if let Some(e) = self.ed.take() {
            self.ac.clear();
            self.b.active = e.si;
            self.lock = true;
            set_text(self.edit, "");
            self.lock = false;
            self.focus();
            self.layout();
            self.moved();
        }
    }
    /// ほかの操作の前に編集を確定する。確定できなければ false
    pub fn leave(&mut self) -> bool {
        self.ed.is_none() || self.commit(How::Normal)
    }
    pub fn commit(&mut self, how: How) -> bool {
        let Some((si, rw, c)) = self.ed.as_ref().map(|e| (e.si, e.r, e.c)) else { return true };
        let mut t = self.ed_text();
        let id = self.b.sheets[si].id;
        self.ac.clear();
        let old = self.b.input_text(id, rw, c);
        let sels = self.sels();
        if t == old && how == How::Normal {
            self.cancel();
            return true;
        }
        // 閉じ忘れた括弧は補う
        if t.starts_with('=') && t.len() > 1 && self.b.parse(&t, rw, c).is_err() {
            if let Some(x) = [")", "))", ")))", "\"", "\")", "\"))"].iter().map(|x| format!("{t}{x}")).find(|x| self.b.parse(x, rw, c).is_ok()) {
                t = x;
            }
        }
        self.b.active = si;
        let before = self.sh().clone();
        let wrap = t.contains('\n');
        let targets: Vec<usize> = if self.group.len() > 1 { self.group.clone().iter().filter_map(|i| self.b.pos(*i)).collect() } else { vec![si] };
        let res = self.b.try_edit(i18n::t("入力"), |b| -> Result<(), String> {
            for si in targets {
                let id = b.sheets[si].id;
                let areas: Vec<Range> = if how == How::Fill { sels.iter().map(|g| Range { sheet: id, ..*g }).collect() } else { vec![Range::cell(id, rw, c)] };
                for g in &areas {
                    b.check_locked(si, *g)?;
                    if how != How::Array {
                        b.check_array(si, *g)?;
                    }
                }
                if let (How::Array, true) = (how, t.starts_with('=')) {
                    let g = Range { sheet: id, ..sels[sels.len() - 1] };
                    b.check_locked(si, g)?;
                    b.check_array(si, g)?;
                    let f = b.parse(&t, g.r1, g.c1)?;
                    let f = Rc::new(Formula { cse: Some((g.rows() as u32, g.cols() as u16)), ..(*f).clone() });
                    b.clear(si, g, true, false, false, false)?;
                    b.sheet_mut(si).cell_mut(g.r1, g.c1).f = Some(f);
                    return Ok(());
                }
                b.set_input(si, rw, c, &t)?;
                if wrap {
                    b.restyle(si, Range::cell(id, rw, c), &mut |s, _, _| s.wrap = true)?;
                }
                b.after_input(si, rw, c);
                if how == How::Fill {
                    let clip = b.copy(si, Range::cell(id, rw, c), false);
                    for g in areas {
                        b.paste(si, g, &clip, PasteOpt { what: What::Formulas, ..Default::default() })?;
                    }
                }
            }
            Ok(())
        });
        if let Err(e) = res {
            warn(self.w, &karusheet::tf!("入力した内容に問題があります。\n{0}", e));
            unsafe { SetFocus(self.ed_box()) };
            return false;
        }
        // 入力規則。規則に合わなければ取り消して聞く
        let s = self.sh().clone();
        if let Some(d) = self.b.dv_at(&s, rw, c).cloned() {
            if d.show_error && !self.b.dv_ok(&s, &d, rw, c) {
                let (title, m) = Book::dv_message(&d);
                let keep = match d.err_style {
                    0 => {
                        message(self.w, &m, &title, MB_RETRYCANCEL | MB_ICONERROR);
                        false
                    }
                    1 => ask(self.w, &karusheet::tf!("{0}\n\n続けますか?", m), false) == Some(true),
                    _ => {
                        say(self.w, &m);
                        true
                    }
                };
                if !keep {
                    self.b.do_undo();
                    self.b.redo.clear();
                    unsafe { SetFocus(self.ed_box()) };
                    self.set_caret(0, len(&t));
                    self.redraw();
                    return false;
                }
            }
        }
        self.ed = None;
        self.lock = true;
        set_text(self.edit, "");
        self.lock = false;
        self.focus();
        self.grow(rw, c);
        self.after(Some(before));
        true
    }

    /// 入れた数値や日付が収まらなければ、幅を決めていない列を広げる
    fn grow(&mut self, rw: u32, c: u16) {
        let s = self.sh().clone();
        let i = s.colinfo.get(&c).copied().unwrap_or_default();
        if i.hidden || (i.width.is_some() && !i.auto) || !matches!(s.val(rw, c), Value::Num(_)) || s.merge_at(rw, c).is_some() {
            return;
        }
        let st = self.b.styles.get(s.style_at(rw, c));
        if st.wrap || st.shrink || st.rot != 0 || &*st.fmt == "General" {
            return;
        }
        let (geo, stats) = self.geo();
        let w = self.with_dc(|g, b| Painter { b, s: &s, geo: &geo, g, stats: &stats, lw: 1.0, grid: false }.fit_col(c, Some((rw, rw))));
        if let Some(w) = w.filter(|w| *w > s.col_px(c)) {
            let si = self.si();
            let i = self.b.sheet_mut(si).col_mut(c);
            (i.width, i.auto) = (Some(px_width(w)), true);
        }
    }

    // ───── 参照の指定 ─────
    /// 今の位置にセルの参照を入れられるか
    pub fn can_point(&self) -> bool {
        let Some(e) = &self.ed else { return false };
        if e.point.is_some() {
            return true;
        }
        let t = self.ed_text();
        if !t.starts_with(['=', '+', '-']) {
            return false;
        }
        let (a, _) = self.caret();
        let (l, _) = cut(&t, a);
        // 文字列の中ではない
        l.matches('"').count() % 2 == 0 && l.trim_end().ends_with(['=', '(', ',', '+', '-', '*', '/', '^', '&', '<', '>', ':', ';', '{', '@', '#'])
    }
    /// a から b までの範囲を、編集欄に参照として書き込む
    pub fn point(&mut self, a: (u32, u16), b: (u32, u16)) {
        let Some(e) = &self.ed else { return };
        let (si, t) = (e.si, self.ed_text());
        let (from, to) = e.point.as_ref().map_or_else(|| self.caret(), |p| (p.from, p.to));
        let s = self.sh().clone();
        let g = s.expand(Range::new(s.id, a.0.min(b.0), a.1.min(b.1), a.0.max(b.0), a.1.max(b.1)));
        let mut x = if a == b && s.merge_at(a.0, a.1).is_some() { cell_name(g.r1, g.c1) } else { g.a1() };
        // テーブルの列全体なら構造化参照にする
        if let Some(t) = s.tables.iter().find(|t| t.data().c1 <= g.c1 && g.c2 <= t.data().c2 && (g.r1, g.r2) == (t.data().r1, t.data().r2) && g.r1 != g.r2) {
            let n = |c: u16| &t.cols[(c - t.range.c1) as usize].name;
            x = if (g.c1, g.c2) == (t.range.c1, t.range.c2) {
                t.name.to_string()
            } else if g.c1 == g.c2 {
                format!("{}[{}]", t.name, n(g.c1))
            } else {
                format!("{}[[{}]:[{}]]", t.name, n(g.c1), n(g.c2))
            };
        } else if self.b.active != si {
            x = format!("{}!{x}", quote_sheet(&s.name));
        }
        let (l, _) = cut(&t, from);
        let (_, rt) = cut(&t, to);
        let end = from + len(&x);
        self.set_ed(&format!("{l}{x}{rt}"), end);
        if let Some(e) = &mut self.ed {
            e.point = Some(Point { from, to: end, a, b });
        }
        self.ghost = Some(g);
        self.redraw();
    }
    /// 矢印キーで参照を動かす
    pub fn point_key(&mut self, dr: i32, dc: i32, shift: bool, ctrl: bool) {
        let Some(e) = &self.ed else { return };
        let (a, b) = e.point.as_ref().map_or(((e.r, e.c), (e.r, e.c)), |p| (p.a, p.b));
        let n = if ctrl { self.jump(b, dr, dc) } else { self.step(b, dr, dc) };
        self.point(if shift { a } else { n }, n);
        self.reveal(n.0, n.1);
        self.layout();
    }
    pub fn f4(&mut self) {
        let t = self.ed_text();
        let (a, b) = self.caret();
        // 範囲を選んでいるときは、両端の参照を順に変える
        let chars = |n: usize| cut(&t, n).0.chars().count();
        let Some((mut n, s, mut e)) = cycle_abs(&t, chars(b)) else { return };
        let before: String = n.chars().take(s).collect();
        let mut start = s;
        if before.ends_with(':') {
            if let Some((m, s2, e2)) = cycle_abs(&n, s - 1) {
                e += e2 - (s - 1);
                (n, start) = (m, s2);
            }
        }
        let u = |k: usize| len(&n.chars().take(k).collect::<String>());
        let (us, ue) = (u(start), u(e));
        let p = self.ed.as_ref().and_then(|e| e.point.clone());
        self.set_ed(&n, ue);
        if a != b {
            self.set_caret(us, ue);
        }
        if let (Some(p), Some(e)) = (p, &mut self.ed) {
            e.point = Some(Point { from: us, to: ue, ..p });
        }
    }

    // ───── 関数の候補と説明 ─────
    /// カーソルの直前で入力中の名前
    fn word(&self) -> Option<(usize, String)> {
        let t = self.ed_text();
        if !t.starts_with('=') {
            return None;
        }
        let (a, b) = self.caret();
        let (l, rt) = cut(&t, a);
        if a != b || l.matches('"').count() % 2 == 1 || rt.starts_with(|c: char| c.is_alphanumeric() || c == '(') {
            return None;
        }
        let w: String = l.chars().rev().take_while(|c| c.is_alphanumeric() || matches!(c, '.' | '_')).collect::<Vec<_>>().into_iter().rev().collect();
        (!w.is_empty() && !w.starts_with(|c: char| c.is_ascii_digit()) && !l.ends_with(['$', ']'])).then(|| (a - len(&w), w))
    }
    pub fn complete(&mut self) {
        self.ac.clear();
        self.ac_sel = 0;
        let Some((_, w)) = self.word().filter(|_| self.ed.as_ref().is_some_and(|e| e.point.is_none())) else { return };
        let k = w.to_uppercase();
        let id = self.sh().id;
        let mut v: Vec<(String, String)> = funcs::all().iter().filter(|f| f.name.starts_with(&k)).map(|f| (f.name.to_string(), f.sig().clone())).collect();
        v.sort();
        for n in self.b.names.iter().filter(|n| !n.hidden && n.scope.is_none_or(|i| i == id) && n.name.to_uppercase().starts_with(&k)) {
            v.push((n.name.to_string(), karusheet::tf!("名前: {0}", self.b.print(&n.f, 0, 0, false))));
        }
        for t in self.b.sheets.iter().flat_map(|s| s.tables.iter()).filter(|t| t.name.to_uppercase().starts_with(&k)) {
            v.push((t.name.to_string(), i18n::t("テーブル").into()));
        }
        if v.len() == 1 && v[0].0 == k && k.len() < 2 {
            v.clear();
        }
        v.truncate(60);
        self.ac = v;
    }
    /// 選んだ候補を入れる
    pub fn accept(&mut self) {
        let (Some((n, _)), Some((at, w))) = (self.ac.get(self.ac_sel).cloned(), self.word()) else { return };
        let t = self.ed_text();
        let x = if funcs::lookup(&n).is_some() { n + "(" } else { n };
        let end = at + len(&x);
        self.set_ed(&format!("{}{x}{}", cut(&t, at).0, cut(&t, at + len(&w)).1), end);
        self.ac.clear();
        self.redraw();
    }
    /// 書きかけの関数の引数の説明と、今の引数の番号
    pub fn arg_hint(&self) -> Option<(Vec<String>, usize)> {
        self.ed.as_ref()?;
        let t = self.ed_text();
        if !t.starts_with('=') {
            return None;
        }
        let (l, _) = cut(&t, self.caret().0);
        let (mut st, mut q, mut w): (Vec<(String, usize)>, bool, String) = (vec![], false, String::new());
        for c in l.chars() {
            match c {
                '"' => q = !q,
                _ if q => {}
                '(' => st.push((std::mem::take(&mut w), 0)),
                '{' => st.push((String::new(), 0)),
                ')' | '}' => {
                    st.pop();
                }
                ',' => {
                    if let Some(x) = st.last_mut() {
                        x.1 += 1;
                    }
                }
                _ => {}
            }
            if c.is_alphanumeric() || matches!(c, '.' | '_') {
                w.push(c);
            } else {
                w.clear();
            }
        }
        let (n, i) = st.iter().rev().find(|x| !x.0.is_empty())?;
        let f = &funcs::all()[funcs::lookup(&n.to_uppercase())? as usize];
        let sig = f.sig();
        let inner = sig[f.name.len() + 1..].trim_end_matches(')');
        let ps: Vec<&str> = inner.split(',').filter(|p| !p.is_empty()).collect();
        let mut v = vec![format!("{}(", f.name)];
        for (k, p) in ps.iter().enumerate() {
            v.push(format!("{}{p}", if k > 0 { ", " } else { "" }));
        }
        v.push(")".into());
        Some((v, (i + 1).min(ps.len().max(1))))
    }
}
