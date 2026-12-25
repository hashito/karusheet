//! ファイルの操作、クリップボード、自動回復、画面の確認用の操作。
use super::*;
use karusheet::i18n;
use karusheet::io;
use karusheet::ops::{Fill, PasteOpt, What};
use std::cell::{Cell, RefCell};
use std::fmt::Write;
use std::path::{Path, PathBuf};
use windows_sys::Win32::System::DataExchange::*;
use windows_sys::Win32::System::Memory::*;
use windows_sys::Win32::System::Ole::{CF_BITMAP, CF_DIB, CF_UNICODETEXT};
use windows_sys::Win32::UI::Controls::Dialogs::*;

thread_local! {
    /// コピーした図形
    static OBJ: RefCell<Option<(Obj, u32)>> = const { RefCell::new(None) };
    /// 最後に控えを取ったときのシート
    static SAVED: RefCell<Vec<Rc<Sheet>>> = const { RefCell::new(vec![]) };
    static SJIS: Cell<bool> = const { Cell::new(false) };
}
/// アプリ内で見られるようにする、このアプリと同梱ライブラリのライセンス
const LICENSE: &str = include_str!("../../LICENSE");
const NOTICES: &str = include_str!("../../THIRD-PARTY-NOTICES.txt");
fn home() -> Option<PathBuf> {
    let p = PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("karusheet");
    std::fs::create_dir_all(&p).ok()?;
    Some(p)
}
fn recent() -> Vec<String> {
    home().and_then(|p| std::fs::read_to_string(p.join("recent.txt")).ok()).map_or(vec![], |t| t.lines().filter(|l| !l.is_empty()).map(String::from).collect())
}
fn spawn(args: &[&str]) {
    if super::ai::unsupported(i18n::t("新しいウィンドウは AI からは開きません。open で同じウィンドウに開きます")) {
        return;
    }
    if let Ok(e) = std::env::current_exe() {
        let _ = std::process::Command::new(e).args(args).spawn();
    }
}
fn alive(pid: u32) -> bool {
    use windows_sys::Win32::System::Threading::*;
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return false;
        }
        let mut c = 0;
        GetExitCodeProcess(h, &mut c);
        CloseHandle(h);
        c == 259
    }
}

impl App {
    pub fn exec4(&mut self, id: &str, at: (i32, i32)) {
        match id {
            "new" | "newwin" => spawn(&["--new"]),
            "open" => {
                let f = [(i18n::t("スプレッドシート (*.xlsx;*.xlsm;*.csv;*.tsv;*.txt)"), "*.xlsx;*.xlsm;*.xltx;*.csv;*.tsv;*.txt"), (i18n::t("すべてのファイル"), "*.*")];
                if let Some((p, _)) = self.file_dlg(false, i18n::t("開く"), &f, "", "") {
                    self.open_path(&p);
                }
            }
            "import" => {
                let Some((p, _)) =
                    self.file_dlg(false, i18n::t("テキスト・CSV の取り込み"), &[(i18n::t("テキスト (*.csv;*.tsv;*.txt)"), "*.csv;*.tsv;*.txt"), (i18n::t("すべてのファイル"), "*.*")], "", "")
                else {
                    return;
                };
                let d = match std::fs::read(&p) {
                    Ok(d) => d,
                    Err(e) => return warn(self.w, &karusheet::tf!("ファイルを開けません。\n{0}", e)),
                };
                let text = io::csv::decode(&d);
                let head: String = text.lines().take(5).collect::<Vec<_>>().join("\n");
                let n = |c| head.matches(c).count();
                let k = if n('\t') > n(',') {
                    1
                } else if n(';') > n(',') {
                    2
                } else {
                    0
                };
                let Some(f) = Form::new(i18n::t("テキストの取り込み"))
                    .combo(i18n::t("区切り記号"), &[i18n::t("カンマ"), i18n::t("タブ"), i18n::t("セミコロン"), i18n::t("スペース")], k)
                    .combo(i18n::t("データの種類"), &[i18n::t("自動で判断する"), i18n::t("すべて文字列として取り込む（先頭の 0 を残す）")], 0)
                    .combo(i18n::t("取り込み先"), &[i18n::t("新しいシート"), i18n::t("今選んでいるセルから")], 0)
                    .width(480, 120)
                    .live(|v| io::csv::parse(&head, [',', '\t', ';', ' '][v.i(0).min(3)]).iter().map(|r| r.join(i18n::t(" ｜ "))).collect::<Vec<_>>().join("\n"))
                    .show(self.w)
                else {
                    return;
                };
                let mut rows = io::csv::parse(&text, [',', '\t', ';', ' '][f.i(0)]);
                if f.i(1) == 1 {
                    rows.iter_mut().flatten().filter(|x| !x.is_empty()).for_each(|x| x.insert(0, '\''));
                }
                let (si, a, new) = (self.si(), self.act(), f.i(2) == 0);
                let at = if new { (0, 0) } else { a };
                let to = si + new as usize;
                self.edit(i18n::t("テキストの取り込み"), |b| {
                    if new {
                        b.insert_sheet(to)?;
                    }
                    b.paste_text(to, at.0, at.1, &rows)
                });
                self.show_sheet(to);
            }
            "save" => {
                self.save(false);
            }
            "saveas" => {
                self.save(true);
            }
            "close" => unsafe {
                PostMessageW(self.w, WM_CLOSE, 0, 0);
            },
            _ if id.starts_with("recent:") => {
                let v = recent();
                if let Some(p) = id[7..].parse::<usize>().ok().and_then(|i| v.get(i)) {
                    self.open_path(p);
                }
            }
            "prop" => {
                let p = self.b.path.as_ref().map_or(i18n::t("（まだ保存していません）").into(), |p| p.to_string_lossy().to_string());
                let n = self.b.path.as_ref().and_then(|p| std::fs::metadata(p).ok()).map_or(String::new(), |m| karusheet::tf!("\nサイズ: {0} KB", m.len().div_ceil(1024)));
                say(self.w, &karusheet::tf!("場所: {0}{1}\nシート: {2}", p, n, self.b.sheets.len()));
            }
            "quick" => self.quick_menu(at),
            "aipipe" => {
                let on = !super::ai::enabled();
                super::ai::set_enabled(on);
                if on {
                    super::ai::serve(self.w);
                } else {
                    super::ai::stop();
                }
                self.msg = if on { i18n::t("AI からの操作を受け付けます") } else { i18n::t("AI からの操作を受け付けません") }.into();
                self.redraw();
            }
            "lang" => {
                let cur = super::ai::lang_setting();
                let v: Vec<(String, String)> =
                    [("ja", "日本語"), ("en", "English"), ("auto", i18n::t("Windows に合わせる"))].iter().map(|(k, n)| (k.to_string(), format!("{}{n}", if *k == cur { "✓ " } else { "" }))).collect();
                let Some(k) = self.menu(&v, at) else { return };
                super::ai::set_setting("lang", &k);
                super::ai::apply_lang(None);
                self.moved();
                self.title();
                self.msg = i18n::t("画面の言語を切り替えました").into();
                self.redraw();
            }
            "licenses" => {
                let t = karusheet::tf!("かるシート {0}\n{1}\n\n{2}", env!("CARGO_PKG_VERSION"), LICENSE.trim(), NOTICES.trim_start_matches('\u{feff}'));
                Form::new(i18n::t("オープンソース ライセンス")).note(i18n::t("このアプリと、含まれているソフトウェアのライセンスです。")).view(&t, 24).width(640, 0).ok(i18n::t("閉じる")).show(self.w);
            }
            _ => self.exec_page(id, at),
        }
    }
    pub fn file_menu(&mut self, q: R) {
        if !self.leave() {
            return;
        }
        let mut v: Vec<(String, String)> = [
            ("new", i18n::t("新規　Ctrl+N")),
            ("open", i18n::t("開く...　Ctrl+O")),
            ("-", ""),
            ("save", i18n::t("上書き保存　Ctrl+S")),
            ("saveas", i18n::t("名前を付けて保存...　F12")),
            ("pdf", i18n::t("PDF として保存...")),
            ("-", ""),
            ("preview", i18n::t("印刷プレビューと印刷...　Ctrl+P")),
            ("pagesetup", i18n::t("ページ設定...")),
            ("-", ""),
        ]
        .iter()
        .map(|x| (x.0.into(), x.1.into()))
        .collect();
        let rc = recent();
        if !rc.is_empty() {
            v.push((">".into(), i18n::t("最近使ったファイル").into()));
            v.extend(rc.iter().take(15).enumerate().map(|(i, p)| (format!("recent:{i}"), p.clone())));
            v.push(("<".into(), String::new()));
        }
        v.extend(
            [("prop", i18n::t("ファイルの情報")), ("help", i18n::t("ヘルプ　F1")), ("licenses", i18n::t("オープンソース ライセンス")), ("-", ""), ("close", i18n::t("閉じる　Ctrl+W"))]
                .iter()
                .map(|x| (x.0.into(), x.1.into())),
        );
        if let Some(k) = self.menu(&v, (q.x, q.bottom())) {
            self.run(&k);
        }
    }
    /// ファイルを選ぶ。戻り値は (場所, 選んだ種類の番号)
    pub fn file_dlg(&self, save: bool, title: &str, filter: &[(&str, &str)], name: &str, ext: &str) -> Option<(String, usize)> {
        if let Some(p) = super::ai::path(save, title, filter) {
            return p;
        }
        if let Some(a) = answer() {
            return (!a.is_empty() && a != "ok").then_some((a, 0));
        }
        let mut f: Vec<u16> = vec![];
        for (a, b) in filter {
            f.extend(wide(a));
            f.extend(wide(b));
        }
        f.push(0);
        let mut buf = vec![0u16; 4096];
        for (i, c) in name.encode_utf16().take(4000).enumerate() {
            buf[i] = c;
        }
        let (title, ext, dir) = (wide(title), wide(ext), wide(&self.b.dir()));
        unsafe {
            let mut o: OPENFILENAMEW = std::mem::zeroed();
            o.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
            o.hwndOwner = self.w;
            o.lpstrFilter = f.as_ptr();
            o.nFilterIndex = 1;
            o.lpstrFile = buf.as_mut_ptr();
            o.nMaxFile = buf.len() as u32;
            o.lpstrTitle = title.as_ptr();
            if dir.len() > 1 {
                o.lpstrInitialDir = dir.as_ptr();
            }
            if ext.len() > 1 {
                o.lpstrDefExt = ext.as_ptr();
            }
            o.Flags = OFN_EXPLORER | OFN_HIDEREADONLY | OFN_NOCHANGEDIR | if save { OFN_OVERWRITEPROMPT | OFN_PATHMUSTEXIST } else { OFN_FILEMUSTEXIST };
            let modal = super::ai::modal(i18n::t("ファイルの選択"));
            let ok = if save { GetSaveFileNameW(&mut o) } else { GetOpenFileNameW(&mut o) };
            drop(modal);
            self.focus();
            (ok != 0).then(|| (String::from_utf16_lossy(&buf[..buf.iter().position(|c| *c == 0).unwrap_or(0)]), o.nFilterIndex as usize - 1))
        }
    }
    pub fn open_path(&mut self, p: &str) {
        if !self.leave() {
            return;
        }
        // 何か開いているときは、別のウィンドウにする
        let blank = self.b.path.is_none() && !self.b.modified && self.b.undo.is_empty();
        if !blank {
            return spawn(&[p]);
        }
        let full = std::path::absolute(p).unwrap_or_else(|_| p.into());
        unsafe { SetCursor(LoadCursorW(null_mut(), IDC_WAIT)) };
        match io::open(&full) {
            Ok(b) => {
                self.set_book(b);
                self.save_recent(Some(&full.to_string_lossy()));
                if !self.b.lossy.is_empty() {
                    self.msg = karusheet::tf!("保存すると失われる内容があります: {0}", self.b.lossy.join("、"));
                }
                self.redraw();
            }
            Err(e) => warn(self.w, &e),
        }
    }
    pub fn set_book(&mut self, b: Book) {
        self.b = b;
        self.vs.clear();
        self.group.clear();
        self.watch.clear();
        self.arrows.clear();
        self.marks.clear();
        self.clip = None;
        self.obj = None;
        self.tab_first = 0;
        if self.sh().state != 0 {
            self.b.active = self.b.sheets.iter().position(|s| s.state == 0).unwrap_or(0);
        }
        SAVED.with(|s| *s.borrow_mut() = self.b.sheets.clone());
        self.layout();
        self.moved();
        self.title();
    }
    pub fn save_recent(&mut self, p: Option<&str>) {
        let (Some(p), Some(h)) = (p, home()) else { return };
        let mut v = recent();
        v.retain(|x| !x.eq_ignore_ascii_case(p));
        v.insert(0, p.into());
        v.truncate(20);
        let _ = std::fs::write(h.join("recent.txt"), v.join("\n"));
    }
    pub fn save(&mut self, ask_name: bool) -> bool {
        if !self.leave() {
            return false;
        }
        let mut p = self.b.path.clone().filter(|_| !ask_name);
        let ext = |p: &Path| p.extension().map_or(String::new(), |e| e.to_string_lossy().to_lowercase());
        // マクロ入りの形式は書けないので、別の名前で保存する
        if p.as_ref().is_some_and(|p| !matches!(&*ext(p), "xlsx" | "csv" | "tsv" | "txt")) {
            p = None;
        }
        if p.is_none() {
            let name = format!("{}.xlsx", Path::new(&self.b.file_name()).file_stem().map_or("Book1".into(), |s| s.to_string_lossy()));
            let f = [(i18n::t("ブック (*.xlsx)"), "*.xlsx"), ("CSV UTF-8 (*.csv)", "*.csv"), (i18n::t("CSV シフト JIS (*.csv)"), "*.csv"), (i18n::t("タブ区切りテキスト (*.txt)"), "*.txt")];
            let Some((s, k)) = self.file_dlg(true, i18n::t("名前を付けて保存"), &f, &name, "xlsx") else { return false };
            let mut s = PathBuf::from(s);
            // 種類を選んだら、拡張子もそれに合わせる
            let want = ["xlsx", "csv", "csv", "txt"][k.min(3)];
            if !matches!(&*ext(&s), "xlsx" | "csv" | "tsv" | "txt") || (k > 0 && ext(&s) == "xlsx") {
                s.set_extension(want);
                if s.exists() && ask(self.w, &karusheet::tf!("{0} は既にあります。置き換えますか?", s.display()), false) != Some(true) {
                    return false;
                }
            }
            SJIS.with(|x| x.set(k == 2));
            p = Some(s);
        }
        let Some(p) = p else { return false };
        let text = ext(&p) != "xlsx";
        if text && (ask_name || self.b.path.as_ref() != Some(&p)) && self.b.sheets.len() > 1 {
            say(self.w, i18n::t("この形式では、今表示しているシートの値だけが保存されます。"));
        }
        // 読み込みで落ちた要素があるファイルへの上書きは、一度だけ確かめる
        if !text && !self.b.lossy.is_empty() && self.b.path.as_ref() == Some(&p) {
            let t =
                karusheet::tf!("このファイルには、かるシートでは保存できない内容があります。上書きすると失われます。\n\n・{0}\n\n上書きしますか?（いいえ: 別の名前で保存）", self.b.lossy.join("\n・"));
            match ask(self.w, &t, true) {
                Some(true) => {}
                Some(false) => return self.save(true),
                None => return false,
            }
        }
        self.store_view();
        unsafe { SetCursor(LoadCursorW(null_mut(), IDC_WAIT)) };
        match io::save(&mut self.b, &p, SJIS.with(|x| x.get())) {
            Ok(()) => {
                if !text {
                    self.b.lossy.clear();
                }
                self.drop_backup();
                SAVED.with(|s| *s.borrow_mut() = self.b.sheets.clone());
                self.save_recent(Some(&p.to_string_lossy()));
                self.title();
                self.msg = i18n::t("保存しました").into();
                self.redraw();
                true
            }
            Err(e) => {
                warn(self.w, &e);
                false
            }
        }
    }
    /// 選択と表示位置をシートに書き戻す（ファイルに残すため）
    fn store_view(&mut self) {
        for i in 0..self.b.sheets.len() {
            if let Some(v) = self.vs.get(&self.b.sheets[i].id).cloned() {
                let g = v.sel[v.sel.len() - 1];
                if self.b.sheets[i].cur != g || self.b.sheets[i].top != v.top {
                    let s = self.b.sheet_mut(i);
                    (s.cur, s.top) = (g, v.top);
                }
            }
        }
    }
    pub fn may_close(&mut self) -> bool {
        if DEPTH.with(|d| d.get()) > 0 || !self.leave() {
            return false;
        }
        if !self.b.modified {
            return true;
        }
        match ask(self.w, &karusheet::tf!("{0} への変更を保存しますか?", self.b.file_name()), true) {
            Some(true) => self.save(false),
            Some(false) => true,
            None => false,
        }
    }

    // ───── 自動回復 ─────
    fn backup_path() -> Option<PathBuf> {
        home().map(|h| h.join(format!("backup-{}.xlsx", std::process::id())))
    }
    pub fn backup(&mut self) {
        let same = SAVED.with(|s| {
            let s = s.borrow();
            s.len() == self.b.sheets.len() && s.iter().zip(&self.b.sheets).all(|(a, b)| Rc::ptr_eq(a, b))
        });
        if !self.b.modified || same || self.ed.is_some() || self.drag != Drag::None || DEPTH.with(|d| d.get()) > 0 {
            return;
        }
        if let (Some(p), Ok(d)) = (App::backup_path(), io::write::save(&self.b)) {
            let _ = std::fs::write(p.with_extension("txt"), self.b.file_name());
            if io::write_file(&p, &d).is_ok() {
                SAVED.with(|s| *s.borrow_mut() = self.b.sheets.clone());
            }
        }
    }
    pub fn drop_backup(&self) {
        if let Some(p) = App::backup_path().filter(|p| p.exists()) {
            let _ = std::fs::remove_file(p.with_extension("txt"));
            let _ = std::fs::remove_file(p);
        }
    }
    /// 前回、保存せずに終わったブックが残っていれば開くか聞く
    pub fn offer_recover(&mut self) {
        let Some(d) = home().and_then(|h| std::fs::read_dir(h).ok()) else { return };
        for p in d.flatten().map(|e| e.path()) {
            let n = p.file_name().map_or(String::new(), |n| n.to_string_lossy().to_string());
            let Some(pid) = n.strip_prefix("backup-").and_then(|x| x.strip_suffix(".xlsx")).and_then(|x| x.parse::<u32>().ok()) else { continue };
            if alive(pid) {
                continue;
            }
            let name = std::fs::read_to_string(p.with_extension("txt")).unwrap_or("Book1".into());
            let k = ask(self.w, &karusheet::tf!("前回、保存せずに終わったブックが残っています: {0}\n\n開きますか?\n（いいえ: この控えを削除します。キャンセル: 次の起動でまた聞きます）", name), true);
            let gone = match k {
                Some(true) => match io::open(&p) {
                    Ok(mut b) => {
                        b.path = None;
                        b.modified = true;
                        self.set_book(b);
                        // 開いた内容の控えを、自分の名前で取り直す
                        SAVED.with(|s| s.borrow_mut().clear());
                        self.backup();
                        App::backup_path().is_some_and(|p| p.exists())
                    }
                    Err(e) => {
                        warn(self.w, &e);
                        false
                    }
                },
                Some(false) => true,
                None => false,
            };
            if gone {
                let _ = std::fs::remove_file(p.with_extension("txt"));
                let _ = std::fs::remove_file(&p);
            }
            return;
        }
    }

    // ───── クリップボード ─────
    pub fn copy(&mut self, cut: bool) {
        if let Some(i) = self.obj {
            let o = (*self.sh().objs[i]).clone();
            let b = self.obj_image(i);
            unsafe {
                if OpenClipboard(self.w) == 0 {
                    return warn(self.w, i18n::t("クリップボードを使えません。もう一度試してください。"));
                }
                EmptyClipboard();
                let h = b.take();
                if SetClipboardData(CF_BITMAP as u32, h as _).is_null() {
                    DeleteObject(h);
                }
                CloseClipboard();
            }
            OBJ.with(|x| *x.borrow_mut() = Some((o, unsafe { GetClipboardSequenceNumber() })));
            if cut {
                self.run("delobj");
            }
            return;
        }
        let sel = self.sels();
        let si = self.si();
        let mut g = sel[sel.len() - 1];
        if sel.len() > 1 {
            // 同じ行（列）にそろった範囲なら、まとめて1つの表としてコピーする
            return self.copy_many(&sel);
        }
        if cut {
            if let Err(e) = self.b.check_locked(si, g).and_then(|_| self.b.check_array(si, g)) {
                return warn(self.w, &e);
            }
        }
        let c = self.b.copy(si, g, cut);
        g = self.b.clip_used(si, g);
        let rows: Vec<u32> = c.rows.iter().copied().filter(|r| *r <= g.r2).collect();
        let cols: Vec<u16> = (g.c1..=g.c2).collect();
        if !self.put_clip(&rows, &cols) {
            return;
        }
        self.clip = Some((c, unsafe { GetClipboardSequenceNumber() }));
        self.msg = if cut { i18n::t("貼り付け先を選んで Ctrl+V を押してください") } else { "" }.into();
        unsafe { SetTimer(self.w, TIMER_ANT, 120, None) };
        self.redraw();
    }
    fn copy_many(&mut self, sel: &[Range]) {
        let si = self.si();
        let v: Vec<Range> = sel.iter().map(|g| self.b.clip_used(si, *g)).collect();
        let (mut rows, mut cols): (Vec<u32>, Vec<u16>) = (vec![], vec![]);
        if v.iter().all(|g| (g.r1, g.r2) == (v[0].r1, v[0].r2)) {
            rows.extend(v[0].r1..=v[0].r2);
            cols.extend(v.iter().flat_map(|g| g.c1..=g.c2));
        } else if v.iter().all(|g| (g.c1, g.c2) == (v[0].c1, v[0].c2)) {
            cols.extend(v[0].c1..=v[0].c2);
            rows.extend(v.iter().flat_map(|g| g.r1..=g.r2));
        } else {
            return warn(self.w, i18n::t("離れた範囲は、行か列がそろっているときだけコピーできます。"));
        }
        rows.sort();
        cols.sort();
        rows.dedup();
        cols.dedup();
        if self.put_clip(&rows, &cols) {
            self.clip = None;
            self.msg = i18n::t("離れた範囲を値としてコピーしました").into();
            self.redraw();
        }
    }
    /// 文字と HTML をクリップボードに置く
    fn put_clip(&mut self, rows: &[u32], cols: &[u16]) -> bool {
        let s = self.sh().clone();
        if rows.len() * cols.len() > 5_000_000 {
            warn(self.w, i18n::t("範囲が大きすぎてコピーできません。"));
            return false;
        }
        let mut t = String::new();
        for r in rows {
            for (i, c) in cols.iter().enumerate() {
                if i > 0 {
                    t.push('\t');
                }
                t += &io::csv::quote(&self.b.shown(&s, *r, *c).replace('\n', "\r\n"), '\t');
            }
            t += "\r\n";
        }
        // 書式つきの表（大きい範囲では作らない）
        let html = (rows.len() * cols.len() <= 100_000).then(|| {
            let mut h = String::from("<table border=0 cellspacing=0 style='border-collapse:collapse'>");
            for r in rows {
                h += "<tr>";
                for c in cols {
                    let m = s.merge_at(*r, *c);
                    if m.is_some_and(|m| (m.r1, m.c1) != (*r, *c)) {
                        continue;
                    }
                    let st = self.b.styles.get(s.style_at(*r, *c));
                    let mut css = format!("font-family:'{}';font-size:{}pt", st.font, st.size as f32 / 100.0);
                    for (on, x) in [(st.bold, ";font-weight:bold"), (st.italic, ";font-style:italic"), (st.under > 0, ";text-decoration:underline"), (st.wrap, ";white-space:normal")] {
                        if on {
                            css += x;
                        }
                    }
                    if st.color != AUTO {
                        let _ = write!(css, ";color:#{:06X}", st.color);
                    }
                    if st.pattern > 0 && st.fill != AUTO {
                        let _ = write!(css, ";background:#{:06X}", st.fill);
                    }
                    let num = matches!(s.val(*r, *c), Value::Num(_));
                    let al = match st.ha {
                        HA::Center => "center",
                        HA::Right => "right",
                        HA::General if num => "right",
                        _ => "left",
                    };
                    let _ = write!(css, ";text-align:{al}");
                    for (k, n) in ["left", "top", "right", "bottom"].iter().enumerate() {
                        if st.border[k].kind > 0 {
                            let _ = write!(css, ";border-{n}:1px solid #{:06X}", st.border[k].color & 0xFFFFFF);
                        }
                    }
                    let span = m.map_or(String::new(), |m| format!(" rowspan={} colspan={}", m.rows(), m.cols()));
                    let x = self.b.shown(&s, *r, *c).replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('\n', "<br>");
                    let _ = write!(h, "<td{span} style=\"{css}\">{x}</td>");
                }
                h += "</tr>";
            }
            h + "</table>"
        });
        unsafe {
            if OpenClipboard(self.w) == 0 {
                warn(self.w, i18n::t("クリップボードを使えません。ほかのアプリが使っているかもしれません。もう一度試してください。"));
                return false;
            }
            EmptyClipboard();
            let w = wide(&t);
            set_data(CF_UNICODETEXT as u32, std::slice::from_raw_parts(w.as_ptr() as *const u8, w.len() * 2));
            if let Some(h) = html {
                let pre = "<html><body><!--StartFragment-->";
                let post = "<!--EndFragment--></body></html>";
                const HEAD: usize = 105;
                let (a, b) = (HEAD + pre.len(), HEAD + pre.len() + h.len());
                let head = format!("Version:0.9\r\nStartHTML:{HEAD:010}\r\nEndHTML:{:010}\r\nStartFragment:{a:010}\r\nEndFragment:{b:010}\r\n", b + post.len());
                debug_assert_eq!(head.len(), HEAD);
                let all = format!("{head}{pre}{h}{post}\0");
                set_data(RegisterClipboardFormatW(wide("HTML Format").as_ptr()), all.as_bytes());
            }
            CloseClipboard();
        }
        true
    }
    /// ほかのアプリがコピーしたら、こちらのコピー元の印を消す
    pub fn clip_check(&mut self) {
        let n = unsafe { GetClipboardSequenceNumber() };
        if self.clip.as_ref().is_some_and(|c| c.1 != n) {
            self.clip_cancel();
        }
    }
    pub fn clip_cancel(&mut self) {
        if self.clip.take().is_some() {
            unsafe { KillTimer(self.w, TIMER_ANT) };
            self.redraw();
        }
    }
    pub fn paste_by(&mut self, k: &str) {
        let w = |what| PasteOpt { what, ..Default::default() };
        let o = match k {
            "v" => w(What::Values),
            "vf" => w(What::ValuesFmt),
            "f" => w(What::Formulas),
            "ff" => w(What::FormulasFmt),
            "fmt" => w(What::Formats),
            "nb" => w(What::NoBorder),
            "w" => w(What::Widths),
            "t" => PasteOpt { transpose: true, ..Default::default() },
            "link" => PasteOpt { link: true, ..Default::default() },
            _ => {
                let v = [
                    i18n::t("すべて"),
                    i18n::t("数式"),
                    i18n::t("値"),
                    i18n::t("書式"),
                    i18n::t("メモ"),
                    i18n::t("入力規則"),
                    i18n::t("罫線を除くすべて"),
                    i18n::t("列幅"),
                    i18n::t("数式と数値の書式"),
                    i18n::t("値と数値の書式"),
                ];
                let all = [What::All, What::Formulas, What::Values, What::Formats, What::Notes, What::Validation, What::NoBorder, What::Widths, What::FormulasFmt, What::ValuesFmt];
                let Some(f) = Form::new(i18n::t("形式を選択して貼り付け"))
                    .list(i18n::t("貼り付け"), &v, 0, 10)
                    .combo(i18n::t("演算"), &[i18n::t("しない"), i18n::t("加算"), i18n::t("減算"), i18n::t("乗算"), i18n::t("除算")], 0)
                    .check(i18n::t("空白セルを無視する"), false)
                    .check(i18n::t("行/列の入れ替え"), false)
                    .button(i18n::t("リンク貼り付け"))
                    .show(self.w)
                else {
                    return;
                };
                PasteOpt { what: all[f.i(0)], op: f.i(1) as u8, skip_blank: f.b(2), transpose: f.b(3), link: f.btn == 1 }
            }
        };
        self.paste(o);
    }
    pub fn paste(&mut self, o: PasteOpt) {
        let si = self.si();
        let g = self.sel();
        if let Some((c, _)) = self.clip.clone() {
            if c.cut && (o.what != What::All || o.op > 0 || o.link || o.transpose) {
                return warn(self.w, i18n::t("切り取ったセルは、そのまま貼り付けることしかできません。"));
            }
            let full = c.cut && c.src.id == g.sheet && {
                let d = Range { r2: g.r1 + (c.g.r2 - c.g.r1), c2: g.c1 + (c.g.c2 - c.g.c1), ..g };
                self.sh().iter(d).any(|(r, k, x)| x.has_content() && !c.g.has(r, k))
            };
            if full && ask(self.w, i18n::t("貼り付け先に既にデータがあります。置き換えますか?"), false) != Some(true) {
                return;
            }
            if let Some(d) = self.edit(i18n::t("貼り付け"), |b| b.paste(si, g, &c, o)) {
                if c.cut {
                    self.clip_cancel();
                }
                self.select(d);
            }
            return;
        }
        if let Some(x) = OBJ.with(|x| x.borrow().clone()).filter(|x| x.1 == unsafe { GetClipboardSequenceNumber() }).map(|x| x.0) {
            let a = self.act();
            self.edit(i18n::t("貼り付け"), |b| {
                b.sheet_mut(si).objs.push(Rc::new(Obj { r: a.0, c: a.1, dx: 0.0, dy: 0.0, ..x }));
                Ok(())
            });
            self.obj = Some(self.sh().objs.len() - 1);
            return self.moved();
        }
        let (text, image) = self.read_clip();
        if let Some(t) = text.filter(|t| !t.is_empty()) {
            let mut rows = io::csv::parse(&t, '\t');
            if o.transpose {
                let n = rows.iter().map(|r| r.len()).max().unwrap_or(0);
                rows = (0..n).map(|c| rows.iter().map(|r| r.get(c).cloned().unwrap_or_default()).collect()).collect();
            }
            // 1つの値は、選んだ範囲すべてに入れる
            let fill = rows.len() == 1 && rows[0].len() == 1 && !g.is_cell();
            let d = self.edit(i18n::t("貼り付け"), |b| {
                b.check_locked(si, if fill { g } else { Range { r2: (g.r1 + rows.len() as u32 - 1).min(MAX_ROW), ..Range::cell(g.sheet, g.r1, g.c1) } })?;
                let d = b.paste_text(si, g.r1, g.c1, &rows)?;
                if fill {
                    b.fill(si, d, g, Fill::Copy)?;
                    return Ok(g);
                }
                Ok(d)
            });
            if let Some(d) = d {
                self.select(d);
            }
        } else if let Some(d) = image {
            self.add_image(d);
        } else {
            self.msg = i18n::t("貼り付けられるデータがありません").into();
            self.redraw();
        }
    }
    fn read_clip(&self) -> (Option<String>, Option<Vec<u8>>) {
        unsafe {
            if OpenClipboard(self.w) == 0 {
                return (None, None);
            }
            let h = GetClipboardData(CF_UNICODETEXT as u32);
            let text = (!h.is_null()).then(|| {
                let p = GlobalLock(h) as *const u16;
                let n = GlobalSize(h) / 2;
                let v = if p.is_null() { &[][..] } else { std::slice::from_raw_parts(p, n) };
                let s = String::from_utf16_lossy(&v[..v.iter().position(|c| *c == 0).unwrap_or(n.min(v.len()))]);
                GlobalUnlock(h);
                s
            });
            let mut image = None;
            if text.is_none() {
                let h = GetClipboardData(RegisterClipboardFormatW(wide("PNG").as_ptr()));
                if !h.is_null() {
                    let p = GlobalLock(h) as *const u8;
                    if !p.is_null() {
                        image = Some(std::slice::from_raw_parts(p, GlobalSize(h)).to_vec());
                    }
                    GlobalUnlock(h);
                } else if IsClipboardFormatAvailable(CF_DIB as u32) != 0 {
                    // ビットマップは PNG に直してから持つ
                    let h = GetClipboardData(CF_BITMAP as u32);
                    let mut b: BITMAP = std::mem::zeroed();
                    if !h.is_null() && GetObjectW(h, std::mem::size_of::<BITMAP>() as i32, &mut b as *mut _ as _) > 0 {
                        let dc = GetDC(self.w);
                        let k = Back::new(dc, b.bmWidth, b.bmHeight);
                        let m = CreateCompatibleDC(dc);
                        let old = SelectObject(m, h);
                        BitBlt(k.g.dc, 0, 0, b.bmWidth, b.bmHeight, m, 0, 0, SRCCOPY);
                        SelectObject(m, old);
                        DeleteDC(m);
                        ReleaseDC(self.w, dc);
                        let p = std::env::temp_dir().join(format!("karusheet-{}.png", std::process::id()));
                        if k.png(&p.to_string_lossy()) {
                            image = std::fs::read(&p).ok();
                        }
                        let _ = std::fs::remove_file(&p);
                    }
                }
            }
            CloseClipboard();
            (text, image)
        }
    }
    /// オートフィルの後、やり方を変えるための案内
    pub fn fill_options(&mut self, _src: Range, _dst: Range) {
        FILL.with(|f| f.set(Some((_src, _dst))));
        self.msg = i18n::t("Ctrl+Q でオートフィルの方法（コピー・連続・書式のみなど）を変えられます").into();
        self.redraw();
    }
    /// Ctrl+Q: 直前のオートフィルの変更、またはよく使う分析
    fn quick_menu(&mut self, at: (i32, i32)) {
        let last = FILL.with(|f| f.take()).filter(|f| f.1 == self.sel() && self.b.undo.last().is_some_and(|u| u.label == i18n::t("オートフィル")));
        if let Some((src, dst)) = last {
            let v = [
                ("0", i18n::t("セルのコピー")),
                ("1", i18n::t("連続データ")),
                ("2", i18n::t("書式のみコピー（フィル）")),
                ("3", i18n::t("書式なしコピー（フィル）")),
                ("4", i18n::t("連続データ（週日単位）")),
                ("5", i18n::t("連続データ（月単位）")),
                ("6", i18n::t("連続データ（年単位）")),
            ];
            if let Some(k) = self.menu(&v, at).and_then(|k| k.parse::<usize>().ok()) {
                let m = [Fill::Copy, Fill::Series, Fill::Formats, Fill::NoFormats, Fill::Weekdays, Fill::Months, Fill::Years][k];
                self.undo(false);
                let si = self.si();
                if self.edit(i18n::t("オートフィル"), |b| b.fill(si, src, dst, m)).is_some() {
                    self.select(dst);
                    FILL.with(|f| f.set(Some((src, dst))));
                }
            }
            return;
        }
        if let Some(k) = self.menu(
            &[
                ("cf", i18n::t("条件付き書式")),
                ("chart:0", i18n::t("縦棒グラフ")),
                ("chart:2", i18n::t("折れ線グラフ")),
                ("sum", i18n::t("合計")),
                ("table", i18n::t("テーブル")),
                ("pivot", i18n::t("ピボットテーブル")),
                ("spark:0", i18n::t("スパークライン")),
            ],
            at,
        ) {
            self.run(&k);
        }
    }

    /// 画面を PNG に写す（隠したウィンドウでも描ける）
    pub fn shot_png(&mut self, path: &str) -> bool {
        self.back = None;
        let dc = unsafe { GetDC(self.w) };
        self.paint(dc);
        let mut ok = false;
        // 入力欄は別のウィンドウなので、重ねて写す
        if let Some(b) = &self.back {
            for h in [self.name, self.bar, self.edit, self.cmd] {
                if unsafe { GetWindowLongW(h, GWL_STYLE) } as u32 & WS_VISIBLE == 0 {
                    continue;
                }
                let mut q: RECT = unsafe { std::mem::zeroed() };
                unsafe {
                    GetWindowRect(h, &mut q);
                    MapWindowPoints(null_mut(), self.w, &mut q as *mut _ as _, 2);
                    let (w, hh) = (q.right - q.left, q.bottom - q.top);
                    if w > 1 {
                        let k = Back::new(dc, w, hh);
                        SendMessageW(h, WM_PRINT, k.g.dc as usize, (PRF_CLIENT | PRF_ERASEBKGND) as isize);
                        BitBlt(b.g.dc, q.left, q.top, w, hh, k.g.dc, 0, 0, SRCCOPY);
                    }
                }
            }
            ok = b.png(path);
        }
        unsafe { ReleaseDC(self.w, dc) };
        ok
    }

    // ───── 画面の確認 ─────
    /// 改行か ;; で区切った操作を順に行う
    pub fn script(&mut self, t: &str) {
        let t = std::fs::read_to_string(t).unwrap_or_else(|_| t.replace(";;", "\n"));
        for l in t.lines().map(|l| l.trim()).filter(|l| !l.is_empty()) {
            let (c, a) = l.split_once(' ').unwrap_or((l, ""));
            match c {
                "size" => {
                    let v: Vec<i32> = a.split(' ').filter_map(|x| x.parse().ok()).collect();
                    unsafe { SetWindowPos(self.w, null_mut(), 0, 0, v[0], v[1], SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOMOVE) };
                }
                "scale" => {
                    self.s = a.parse().unwrap_or(1.0);
                    self.fonts();
                }
                "sel" => self.goto_text(a, false),
                "put" => {
                    let (r, v) = a.split_once(' ').unwrap_or((a, ""));
                    self.goto_text(r, false);
                    self.put_text(&v.replace("\\n", "\n"));
                }
                "type" => {
                    self.begin(Some(a), false);
                }
                "commit" => {
                    self.leave();
                }
                "tab" => {
                    (self.tab, self.rib) = (a.parse().unwrap_or(0), None);
                }
                "obj" => {
                    self.obj = a.parse().ok();
                    self.moved();
                }
                // 実際のキー入力と同じ経路を通す
                "key" => {
                    for k in a.split(' ') {
                        let mut st = [0u8; 256];
                        let mut vk = 0;
                        for x in k.split('+') {
                            match x {
                                "ctrl" => st[VK_CONTROL as usize] = 0x80,
                                "shift" => st[VK_SHIFT as usize] = 0x80,
                                "alt" => st[VK_MENU as usize] = 0x80,
                                _ => {
                                    vk = match x {
                                        "enter" => VK_RETURN,
                                        "tab" => VK_TAB,
                                        "esc" => VK_ESCAPE,
                                        "del" => VK_DELETE,
                                        "back" => VK_BACK,
                                        "up" => VK_UP,
                                        "down" => VK_DOWN,
                                        "left" => VK_LEFT,
                                        "right" => VK_RIGHT,
                                        "home" => VK_HOME,
                                        "end" => VK_END,
                                        "pgdn" => VK_NEXT,
                                        "pgup" => VK_PRIOR,
                                        "space" => VK_SPACE,
                                        "plus" => VK_OEM_PLUS,
                                        "semi" => VK_OEM_1,
                                        _ if x.len() > 1 => VK_F1 - 1 + x[1..].parse::<u16>().unwrap_or(1),
                                        _ => x.as_bytes()[0].to_ascii_uppercase() as u16,
                                    }
                                }
                            }
                        }
                        unsafe {
                            SetKeyboardState(st.as_ptr());
                            let alt = st[VK_MENU as usize] > 0;
                            let m = MSG { hwnd: self.ed_box(), message: if alt { WM_SYSKEYDOWN } else { WM_KEYDOWN }, wParam: vk as usize, lParam: 1, time: 0, pt: POINT { x: 0, y: 0 } };
                            if !self.pre(&m) {
                                DispatchMessageW(&m);
                            }
                            SetKeyboardState([0u8; 256].as_ptr());
                        }
                    }
                }
                "chars" => {
                    for c in a.encode_utf16() {
                        let m = MSG { hwnd: self.ed_box(), message: WM_CHAR, wParam: c as usize, lParam: 1, time: 0, pt: POINT { x: 0, y: 0 } };
                        if !self.pre(&m) {
                            unsafe { DispatchMessageW(&m) };
                        }
                    }
                }
                // 番地 [番地]: クリック、またはドラッグ（種類 fill, move, right, dbl）
                // wheel セル 回数（正で上、負で下）
                "wheel" => {
                    let v: Vec<&str> = a.split(' ').collect();
                    if let (Some(g), Some(n)) = (v.first().and_then(|t| self.refs(t)), v.get(1).and_then(|n| n.parse::<i32>().ok())) {
                        let q = self.rect_of(&g[0]);
                        let mut p = POINT { x: q.x + q.w / 2, y: q.y + q.h / 2 };
                        unsafe { ClientToScreen(self.w, &mut p) };
                        self.on_wheel(n * 120, false, false, false, p.x, p.y);
                    }
                }
                "mouse" => {
                    let v: Vec<&str> = a.split(' ').collect();
                    let g: Vec<Range> = v[1..].iter().filter_map(|t| self.refs(t)).map(|g| g[0]).collect();
                    let q: Vec<R> = g.iter().map(|g| self.rect_of(g)).collect();
                    let c = |q: &R| (q.x + q.w / 2, q.y + q.h / 2);
                    let (f, t) = match v[0] {
                        "fill" => ((q[0].right() - 1, q[0].bottom() - 1), c(&q[1])),
                        "move" => ((q[0].x + q[0].w / 2, q[0].y), (q[1].x + q[1].w / 2, q[1].y + q[1].h / 2)),
                        _ => (c(&q[0]), c(&q[q.len() - 1])),
                    };
                    let lp = |p: (i32, i32)| (p.1 << 16 | p.0) as isize;
                    unsafe {
                        match v[0] {
                            "right" => {
                                SendMessageW(self.w, WM_RBUTTONDOWN, 2, lp(f));
                                SendMessageW(self.w, WM_RBUTTONUP, 0, lp(f));
                            }
                            "dbl" => {
                                SendMessageW(self.w, WM_LBUTTONDBLCLK, 1, lp(f));
                                SendMessageW(self.w, WM_LBUTTONUP, 0, lp(f));
                            }
                            _ => {
                                SendMessageW(self.w, WM_LBUTTONDOWN, 1, lp(f));
                                if f != t {
                                    SendMessageW(self.w, WM_MOUSEMOVE, 1, lp(((f.0 + t.0) / 2, (f.1 + t.1) / 2)));
                                    SendMessageW(self.w, WM_MOUSEMOVE, 1, lp(t));
                                }
                                SendMessageW(self.w, WM_LBUTTONUP, 0, lp(t));
                            }
                        }
                    }
                }
                "where" => {
                    let a = self.act();
                    println!("  {} 選択 {} 編集中 {}", cell_name(a.0, a.1), self.sels().iter().map(|g| g.a1()).collect::<Vec<_>>().join(","), self.ed.as_ref().map_or("-".into(), |_| self.ed_text()));
                }
                "say" => println!("# {a}"),
                "objpng" => {
                    if let Some(i) = self.obj {
                        self.obj_image(i).png(a);
                    }
                }
                "shape" => self.demo_shape(a.parse().unwrap_or(0)),
                // 「run 名前 :: 答え / 答え」で、ダイアログに答えながら実行する
                "run" => {
                    let (id, v) = a.split_once(" :: ").unwrap_or((a, ""));
                    println!("{id}");
                    set_answers(v);
                    self.run(id);
                    if self.ed.is_some() {
                        self.cancel();
                    }
                }
                "open" => self.open_path(a),
                "ans" => set_answers(a),
                "cell" => {
                    let g = self.refs(a).map(|g| g[0]);
                    if let Some(g) = g {
                        let s = self.sh().clone();
                        for r in g.r1..=g.r2 {
                            println!("  {}: {}", r + 1, (g.c1..=g.c2).map(|c| self.b.shown(&s, r, c)).collect::<Vec<_>>().join(" | "));
                        }
                    }
                }
                // ダイアログを開き、写してから閉じる
                "dlg" => {
                    let (p, id) = a.split_once(' ').unwrap_or((a, "cells"));
                    clear_answers();
                    SHOT.with(|s| *s.borrow_mut() = p.into());
                    unsafe { SetTimer(self.w, 77, 700, Some(shoot)) };
                    self.run(id);
                }
                "page" => {
                    let (p, n) = a.split_once(' ').unwrap_or((a, "0"));
                    self.page_png(p, n.parse().unwrap_or(0));
                }
                "save" => {
                    let _ = io::save(&mut self.b, Path::new(a), false).map_err(|e| eprintln!("{e}"));
                }
                "shot" => {
                    if !self.shot_png(a) {
                        eprintln!("保存できません: {a}");
                    }
                }
                _ => eprintln!("不明な操作: {l}"),
            }
        }
    }
}
thread_local! {
    static FILL: Cell<Option<(Range, Range)>> = const { Cell::new(None) };
    static SHOT: RefCell<String> = const { RefCell::new(String::new()) };
}
unsafe extern "system" fn shoot(w: HWND, _: u32, id: usize, _: u32) {
    KillTimer(w, id);
    for c in ["karu_dlg", "karu_print"] {
        let d = FindWindowW(wide(c).as_ptr(), null());
        if d.is_null() {
            continue;
        }
        let mut q: RECT = std::mem::zeroed();
        GetWindowRect(d, &mut q);
        let dc = GetDC(d);
        let b = Back::new(dc, q.right - q.left, q.bottom - q.top);
        windows_sys::Win32::Storage::Xps::PrintWindow(d, b.g.dc, 2);
        SHOT.with(|s| b.png(&s.borrow()));
        ReleaseDC(d, dc);
        PostMessageW(d, WM_CLOSE, 0, 0);
        return;
    }
}
unsafe fn set_data(f: u32, d: &[u8]) {
    let h = GlobalAlloc(GMEM_MOVEABLE, d.len());
    let p = GlobalLock(h) as *mut u8;
    if !p.is_null() {
        std::ptr::copy_nonoverlapping(d.as_ptr(), p, d.len());
        GlobalUnlock(h);
        if SetClipboardData(f, h).is_null() {
            GlobalFree(h);
        }
    }
}
