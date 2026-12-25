//! AI からの操作（かる AI 操作・プロトコル 1）。
//!
//! - 入口は 3 つ: `karusheet.exe ai <method> [JSON]`（起動中のウィンドウへ）、`--headless`（画面なし）、
//!   名前付きパイプ `\\.\pipe\karu.karusheet.<pid>`（1 行 1 リクエストの JSON）。
//! - コマンドは、やりたいこと検索と同じ台帳（palette::all とリボンの ▼）だけを使う。AI 専用の裏口は作らない。
//! - AI の実行中はダイアログ・メニュー・確認を出さず、`args` から答える（dlg.rs の ai_fill など）。
//!   足りない値は `missing_args` と `need` で返す。画面を出しそうになったら modal() が panic して検出する。
use super::palette::CAT;
use super::ribbon::{items, CHART_TAB, PIVOT_TAB, SHAPE_TAB, TABLE_TAB, TABS};
use super::*;
use karusheet::book::Snap;
use karusheet::i18n;
use karusheet::json::{obj, s, Json};
use std::cell::{Cell, RefCell};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

pub const PROTOCOL: u32 = 1;
pub const APP_ID: &str = "karusheet";
pub const HELP: &str = include_str!("../../docs/ai.md");
/// パイプのスレッドから UI のスレッドへ要求を渡すメッセージ
pub const WM_AI: u32 = WM_APP + 7;
pub const TIMER_AI_CLOSE: usize = 9;
/// 1 回の実行でダイアログを開いてよい回数（入力を受け付けずに開き直し続けるのを止める）
const MAX_DIALOGS: u32 = 30;

/// AI の要求を実行している間の状態
#[derive(Default)]
pub struct Ctx {
    pub args: Vec<(String, Json)>,
    /// コマンドの引数を調べるだけ（ダイアログの項目を書き留めて取り消す）
    pub probe: bool,
    pub need: Vec<Json>,
    pub schema: Vec<Json>,
    pub invalid: Vec<String>,
    pub msgs: Vec<String>,
    pub warns: Vec<String>,
    pub unsupported: Option<String>,
    used: Vec<String>,
    seq: Vec<(String, usize)>,
    dialogs: u32,
    /// 答えたダイアログの題名。管理画面のように開き直すものは、2 回目で閉じる
    pub answered: Vec<String>,
}
impl Ctx {
    /// 名前の値。使った印を付ける
    pub fn arg(&mut self, k: &str) -> Option<Json> {
        let v = self.args.iter().find(|x| x.0 == k).map(|x| x.1.clone())?;
        if !self.used.iter().any(|u| u == k) {
            self.used.push(k.into());
        }
        Some(v)
    }
    /// 同じ種類の問いが何度も来るもの（choice・confirm など）。配列なら先頭から順に使う
    pub fn arg_seq(&mut self, k: &str) -> Option<Json> {
        match self.arg(k)? {
            Json::Arr(v) => {
                let i = match self.seq.iter_mut().find(|x| x.0 == k) {
                    Some(x) => {
                        x.1 += 1;
                        x.1 - 1
                    }
                    None => {
                        self.seq.push((k.into(), 1));
                        0
                    }
                };
                v.get(i).cloned()
            }
            v => Some(v),
        }
    }
    /// 引数の説明を書き留める（同じ名前は 1 つだけ）
    pub fn describe(&mut self, d: Json) {
        let n = d.str("name").unwrap_or("").to_string();
        if !self.schema.iter().any(|x| x.str("name") == Some(&n)) {
            self.schema.push(d);
        }
    }
    pub fn missing(&mut self, d: Json) {
        let n = d.str("name").unwrap_or("").to_string();
        if !self.need.iter().any(|x| x.str("name") == Some(&n)) {
            self.need.push(d);
        }
    }
    /// ダイアログを 1 つ開いた。多すぎたら false
    pub fn count_dialog(&mut self) -> bool {
        self.dialogs += 1;
        if self.dialogs > MAX_DIALOGS {
            if self.invalid.is_empty() {
                self.invalid.push(i18n::t("同じ問いが繰り返されました。args の値が受け付けられていません").into());
            }
            return false;
        }
        true
    }
}
thread_local! {
    static CTX: RefCell<Option<Ctx>> = const { RefCell::new(None) };
    /// 人の操作で、ダイアログやメニューを開いている数
    static BUSY: Cell<u32> = const { Cell::new(0) };
    static HEADLESS: Cell<bool> = const { Cell::new(false) };
    static CLOSED: Cell<bool> = const { Cell::new(false) };
}
pub fn active() -> bool {
    CTX.with(|c| c.borrow().is_some())
}
pub fn headless() -> bool {
    HEADLESS.with(|h| h.get())
}
/// AI の実行中なら f を呼ぶ
pub fn with<R>(f: impl FnOnce(&mut Ctx) -> R) -> Option<R> {
    CTX.with(|c| c.borrow_mut().as_mut().map(f))
}
/// モーダルな画面の入口に置く。AI の実行中に来たら panic（テストと catch_unwind で検出する）
pub struct Modal;
pub fn modal(what: &str) -> Modal {
    if active() {
        panic!("AI の実行中に画面（{what}）を出そうとしました");
    }
    BUSY.with(|b| b.set(b.get() + 1));
    Modal
}
impl Drop for Modal {
    fn drop(&mut self) {
        BUSY.with(|b| b.set(b.get().saturating_sub(1)));
    }
}
pub fn ui_busy() -> bool {
    BUSY.with(|b| b.get()) > 0 || DEPTH.with(|d| d.get()) > 0
}
/// AI からはできない操作。AI の実行中なら理由を残して true
pub fn unsupported(why: &str) -> bool {
    with(|c| {
        c.unsupported.get_or_insert_with(|| why.into());
    })
    .is_some()
}

// ───── 画面の部品からの問い合わせ（AI の実行中だけ Some を返す） ─────

/// 選択肢の番号。数・同じ文字・大文字小文字や「...」の違いを無視した文字で選べる
pub fn pick(ch: &[String], a: &Json) -> Option<usize> {
    if let Json::Num(n) = a {
        let i = *n as usize;
        return (n.fract() == 0.0 && *n >= 0.0 && i < ch.len()).then_some(i);
    }
    let t = a.text();
    let norm = |x: &str| x.trim().trim_end_matches("...").trim_end_matches('…').trim().to_lowercase();
    // 画面の言語と違う言語の見出しでも選べる
    let key = |x: &str| norm(i18n::key_any(x.trim()));
    ch.iter().position(|c| *c == t).or_else(|| ch.iter().position(|c| norm(c) == norm(&t))).or_else(|| ch.iter().position(|c| key(c) == key(&t)))
}
fn choice_desc(name: &str, ids: &[String], labels: &[String]) -> Json {
    let mut d = obj(vec![("name", s(name)), ("type", s("choice")), ("required", true.into()), ("choices", ids.to_vec().into())]);
    if ids != labels {
        d.set("labels", labels.to_vec().into());
    }
    d
}
/// メニュー: (id, 見出し) から 1 つ。外側 None = AI ではない、内側 None = 取り消し
pub fn choose<A: AsRef<str>, B: AsRef<str>>(v: &[(A, B)]) -> Option<Option<String>> {
    with(|c| {
        let it: Vec<(String, String)> = v
            .iter()
            .map(|x| (x.0.as_ref().to_string(), x.1.as_ref().trim_start_matches('✓').split('　').next().unwrap_or("").to_string()))
            .filter(|x| !matches!(x.0.as_str(), "-" | ">" | "<" | ""))
            .collect();
        let ids: Vec<String> = it.iter().map(|x| x.0.clone()).collect();
        let labels: Vec<String> = it.iter().map(|x| x.1.clone()).collect();
        let d = choice_desc("choice", &ids, &labels);
        if c.probe || !c.count_dialog() {
            c.describe(d);
            return None;
        }
        let Some(a) = c.arg_seq("choice") else {
            c.missing(d);
            return None;
        };
        match pick(&ids, &a).or_else(|| pick(&labels, &a)) {
            Some(i) => Some(ids[i].clone()),
            None => {
                c.invalid.push(karusheet::tf!("choice: 「{0}」は選べません。選べるもの: {1}", a.text(), ids.join(", ")));
                None
            }
        }
    })
}
/// 一覧から 1 つ（pop::list）
pub fn pick_row(labels: &[String]) -> Option<Option<usize>> {
    with(|c| {
        let d = choice_desc("choice", labels, labels);
        if c.probe || !c.count_dialog() {
            c.describe(d);
            return None;
        }
        let Some(a) = c.arg_seq("choice") else {
            c.missing(d);
            return None;
        };
        let k = pick(labels, &a);
        if k.is_none() {
            c.invalid.push(karusheet::tf!("choice: 「{0}」は選べません", a.text()));
        }
        k
    })
}
/// "#RRGGBB" / "RRGGBB" / 標準の色の名前 / null・"none"・"auto"（なし・自動）
pub fn parse_color(a: &Json) -> Result<Option<Rgb>, String> {
    if let Json::Num(n) = a {
        return Ok(Some(*n as u32 & 0xFFFFFF));
    }
    let t = a.text();
    let t = t.trim();
    if matches!(t.to_lowercase().as_str(), "" | "none" | "auto" | "null" | "なし" | "自動") {
        return Ok(None);
    }
    if let Some(c) = dlg::STD_COLORS.iter().find(|c| c.0 == t || i18n::t(c.0).eq_ignore_ascii_case(t)) {
        return Ok(Some(c.1));
    }
    let h = t.trim_start_matches('#');
    match (h.len(), u32::from_str_radix(h, 16)) {
        (6, Ok(v)) => Ok(Some(v)),
        _ => Err(karusheet::tf!("色「{0}」が読めません。#RRGGBB の形か、{1} のどれかで指定してください", t, dlg::STD_COLORS.iter().map(|c| i18n::t(c.0)).collect::<Vec<_>>().join(" / "))),
    }
}
pub fn hex(c: Option<Rgb>) -> Json {
    c.filter(|c| *c != AUTO).map_or(Json::Null, |c| s(format!("#{c:06X}")))
}
/// 色を選ぶ（pop::palette・choose_color）。外側 None = AI ではない、Some(None) = 取り消し、Some(Some(None)) = なし・自動
pub fn color() -> Option<Option<Option<Rgb>>> {
    with(|c| {
        let d = obj(vec![("name", s("color")), ("type", s("color")), ("required", true.into())]);
        if c.probe || !c.count_dialog() {
            c.describe(d);
            return None;
        }
        let Some(a) = c.arg_seq("color") else {
            c.missing(d);
            return None;
        };
        match parse_color(&a) {
            Ok(v) => Some(v),
            Err(e) => {
                c.invalid.push(format!("color: {e}"));
                None
            }
        }
    })
}
/// ファイルを選ぶ。保存先が既にあれば overwrite: true が要る。format で種類（filter の番号）を選べる
pub fn path(save: bool, title: &str, filter: &[(&str, &str)]) -> Option<Option<(String, usize)>> {
    with(|c| {
        let kinds: Vec<String> = filter.iter().map(|f| f.0.to_string()).collect();
        let mut d = obj(vec![("name", s("path")), ("type", s("path")), ("required", true.into()), ("dialog", s(title)), ("kinds", kinds.clone().into())]);
        if save {
            d.set("save", true.into());
            c.describe(obj(vec![("name", s("overwrite")), ("type", s("bool")), ("default", false.into())]));
        }
        if c.probe || !c.count_dialog() {
            c.describe(d);
            return None;
        }
        let Some(p) = c.arg_seq("path").map(|p| p.text()).filter(|p| !p.trim().is_empty()) else {
            c.missing(d);
            return None;
        };
        let full = std::path::absolute(&p).unwrap_or_else(|_| PathBuf::from(&p));
        if save && full.exists() && !c.arg("overwrite").is_some_and(|o| o.truthy()) {
            c.missing(obj(vec![
                ("name", s("overwrite")),
                ("type", s("bool")),
                ("required", true.into()),
                ("message", s(karusheet::tf!("{0} は既にあります。上書きするなら overwrite: true", full.display()))),
            ]));
            return None;
        }
        // 種類: format の文字を含むもの（csv-sjis はシフト JIS）
        let k = c.arg("format").map(|f| f.text().to_lowercase()).and_then(|f| {
            let key = if f.contains("sjis") || f.contains("shift") { i18n::t("シフト").to_string() } else { f };
            kinds.iter().position(|x| x.to_lowercase().contains(&key))
        });
        Some((full.to_string_lossy().into_owned(), k.unwrap_or(0)))
    })
}
/// メッセージ。お知らせは書き留めて OK、はい/いいえは confirm で答える
pub fn message(t: &str, flags: u32) -> Option<i32> {
    with(|c| {
        if flags & 0xF == MB_OK {
            if flags & MB_ICONWARNING != 0 || flags & MB_ICONERROR != 0 {
                c.warns.push(t.into());
            } else {
                c.msgs.push(t.into());
            }
            return IDOK;
        }
        let d = obj(vec![("name", s("confirm")), ("type", s("bool")), ("required", true.into()), ("message", s(t))]);
        if c.probe || !c.count_dialog() {
            c.describe(d);
            return IDCANCEL;
        }
        match c.arg_seq("confirm") {
            None => {
                c.missing(d);
                IDCANCEL
            }
            Some(Json::Str(x)) if x == "cancel" => IDCANCEL,
            Some(v) if v.truthy() => IDYES,
            Some(_) => IDNO,
        }
    })
}

// ───── 台帳 ─────

pub struct Entry {
    pub id: String,
    pub name: String,
    pub tip: String,
    pub tab: usize,
}
/// やりたいこと検索の全コマンドと、リボンの ▼（選択肢を出す方）
pub fn registry() -> Vec<Entry> {
    let mut v: Vec<Entry> = palette::all().into_iter().map(|c| Entry { id: c.id.into(), name: c.name, tip: c.tip.into(), tab: c.tab }).collect();
    for t in 0..TABS.len() {
        for i in items(t).into_iter().flatten().filter(|i| i.split) {
            let id = format!("{}▼", i.id);
            if v.iter().any(|e| e.id == id) {
                continue;
            }
            let base = v.iter().find(|e| e.id == i.id).map_or(i18n::t(i.tip).to_string(), |e| e.name.clone());
            v.push(Entry { id, name: karusheet::tf!("{0}（選択肢から）", base), tip: i18n::t(i.tip).into(), tab: t });
        }
    }
    v
}
/// 選んでいる必要があるもの
fn requires(tab: usize) -> Option<&'static str> {
    match tab {
        CHART_TAB => Some("chart"),
        SHAPE_TAB => Some("shape"),
        TABLE_TAB => Some("table"),
        PIVOT_TAB => Some("pivot"),
        _ => None,
    }
}
/// 調べるために試しに実行しないもの（クリップボードやファイル・設定に触れる）と、その引数
fn fixed_args(id: &str) -> Option<Vec<Json>> {
    let p = |req: bool| obj(vec![("name", s("path")), ("type", s("path")), ("required", req.into())]);
    let b = |n: &str| obj(vec![("name", s(n)), ("type", s("bool")), ("default", false.into())]);
    let fmt = obj(vec![("name", s("format")), ("type", s("choice")), ("choices", vec!["xlsx", "csv", "csv-sjis", "txt"].into())]);
    Some(match id {
        "copy" | "cut" | "paste" | "pastev" | "aipipe" => vec![],
        "painter" => vec![obj(vec![("name", s("target")), ("type", s("range")), ("required", true.into()), ("message", s(i18n::t("書式を貼る範囲（選んでいる範囲の書式をコピーする）")))])],
        "pastesp" => vec![obj(vec![("name", s("…")), ("type", s("dialog")), ("note", s(i18n::t("「形式を選択して貼り付け」ダイアログの項目名を args に")))])],
        "open" => vec![p(true), b("discard")],
        "save" => vec![p(false), b("overwrite"), fmt, b("confirm")],
        "saveas" => vec![p(true), b("overwrite"), fmt, b("confirm")],
        "close" | "new" | "newwin" => vec![b("discard")],
        _ => return None,
    })
}
/// 画面専用で、AI からは使えないもの
fn ui_only(id: &str) -> Option<&'static str> {
    match id {
        "palette" => Some(i18n::t("やりたいこと検索の欄を開くだけの操作です。commands で一覧を取れます")),
        "preview" => Some(i18n::t("印刷プレビューは画面専用です。PDF は export（format: pdf）で保存できます")),
        _ => None,
    }
}
fn err(code: &str, msg: impl Into<String>) -> Json {
    obj(vec![("code", s(code)), ("message", s(msg))])
}
/// 'シート 1'!A1 のように、必要ならシート名を囲む
pub fn qualified(name: &str, a1: &str) -> String {
    if name.chars().all(|c| c.is_alphanumeric() || c == '_') && !name.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        format!("{name}!{a1}")
    } else {
        format!("'{}'!{a1}", name.replace('\'', "''"))
    }
}
fn value_json(v: &Value) -> Json {
    match v {
        Value::Empty | Value::Missing => Json::Null,
        Value::Num(n) => Json::Num(*n),
        Value::Bool(b) => Json::Bool(*b),
        Value::Str(t) => s(&**t),
        Value::Err(e) => obj(vec![("error", s(e.text()))]),
        v => s(v.show()),
    }
}
fn style_json(st: &Style) -> Json {
    let d = Style::default();
    let mut o = vec![];
    if *st.fmt != *d.fmt {
        o.push(("numfmt", s(&*st.fmt)));
    }
    if *st.font != *d.font {
        o.push(("font", s(&*st.font)));
    }
    if st.size != d.size {
        o.push(("size", Json::Num(st.size as f64 / 100.0)));
    }
    for (k, on) in [("bold", st.bold), ("italic", st.italic), ("strike", st.strike), ("wrap", st.wrap)] {
        if on {
            o.push((k, true.into()));
        }
    }
    if st.under > 0 {
        o.push(("underline", Json::Num(st.under as f64)));
    }
    if st.color != AUTO {
        o.push(("color", hex(Some(st.color))));
    }
    if st.pattern > 0 && st.fill != AUTO {
        o.push(("fill", hex(Some(st.fill))));
    }
    if st.ha != d.ha {
        o.push(("align", s(HA_NAMES[HA_ALL.iter().position(|x| *x == st.ha).unwrap_or(0)])));
    }
    if st.va != d.va {
        o.push(("valign", s(VA_NAMES[VA_ALL.iter().position(|x| *x == st.va).unwrap_or(0)])));
    }
    if st.border.iter().any(|l| l.kind > 0) {
        o.push(("border", st.border.iter().map(|l| s(BORDER_NAMES[l.kind as usize % BORDER_NAMES.len()])).collect::<Vec<_>>().into()));
    }
    if o.is_empty() {
        Json::Null
    } else {
        obj(o)
    }
}
/// write の format を書式に当てる
fn apply_format(b: &mut Book, si: usize, g: Range, f: &Json) -> Result<(), String> {
    let known = ["numfmt", "font", "size", "bold", "italic", "strike", "underline", "wrap", "color", "fill", "align", "valign", "border"];
    if let Json::Obj(o) = f {
        if let Some(k) = o.iter().find(|x| !known.contains(&x.0.as_str())) {
            return Err(karusheet::tf!("format の「{0}」は使えません。使えるもの: {1}", k.0, known.join(", ")));
        }
    } else {
        return Err(i18n::t("format はオブジェクトで指定してください").into());
    }
    let num: Option<Rc<str>> = f.str("numfmt").map(Rc::from);
    let font: Option<Rc<str>> = f.str("font").map(Rc::from);
    let size = match f.get("size") {
        Some(v) => Some(v.as_f64().filter(|n| (1.0..=409.0).contains(n)).ok_or(i18n::t("size は 1〜409 のポイント数です"))?),
        None => None,
    };
    let flag = |k: &str| f.get(k).map(|v| v.truthy());
    let (bold, italic, strike, wrap) = (flag("bold"), flag("italic"), flag("strike"), flag("wrap"));
    let under = f.get("underline").map(|v| if let Json::Num(n) = v { (*n as u8).min(4) } else { v.truthy() as u8 });
    let color = f.get("color").map(parse_color).transpose()?;
    let fill = f.get("fill").map(parse_color).transpose()?;
    let pos = |k: &str, names: &[&str]| -> Result<Option<usize>, String> {
        match f.str(k) {
            Some(t) => names.iter().position(|n| n.eq_ignore_ascii_case(t)).map(Some).ok_or(karusheet::tf!("{0} は {1} のどれかです", k, names.join(" / "))),
            None => Ok(None),
        }
    };
    let ha = pos("align", &HA_NAMES)?.map(|i| HA_ALL[i]);
    let va = pos("valign", &VA_NAMES)?.map(|i| VA_ALL[i]);
    b.restyle(si, g, &mut |st, _, _| {
        if let Some(x) = &num {
            st.fmt = x.clone();
        }
        if let Some(x) = &font {
            st.font = x.clone();
        }
        if let Some(x) = size {
            st.size = (x * 100.0).round() as u32;
        }
        if let Some(x) = bold {
            st.bold = x;
        }
        if let Some(x) = italic {
            st.italic = x;
        }
        if let Some(x) = strike {
            st.strike = x;
        }
        if let Some(x) = wrap {
            st.wrap = x;
        }
        if let Some(x) = under {
            st.under = x;
        }
        if let Some(x) = color {
            st.color = x.unwrap_or(AUTO);
        }
        if let Some(x) = fill {
            (st.pattern, st.fill) = (x.is_some() as u8, x.unwrap_or(AUTO));
        }
        if let Some(x) = ha {
            st.ha = x;
        }
        if let Some(x) = va {
            st.va = x;
        }
    })?;
    if let Some(t) = f.str("border") {
        let named = [
            ("all", i18n::t("格子")),
            ("outline", i18n::t("外枠")),
            ("thick-outline", i18n::t("太い外枠")),
            ("none", i18n::t("枠なし")),
            ("bottom", i18n::t("下罫線")),
            ("top", i18n::t("上罫線")),
            ("left", i18n::t("左罫線")),
            ("right", i18n::t("右罫線")),
            ("double-bottom", i18n::t("下二重罫線")),
        ];
        let t = named.iter().find(|n| n.0.eq_ignore_ascii_case(t)).map_or(t, |n| n.1);
        let Some((_, w, k)) = cmd::BORDERS.iter().find(|x| x.0 == t || i18n::t(x.0).eq_ignore_ascii_case(t)) else {
            return Err(karusheet::tf!(
                "border は {0} か、{1} のどれかです",
                named.iter().map(|n| n.0).collect::<Vec<_>>().join(" / "),
                cmd::BORDERS.iter().map(|x| i18n::t(x.0)).collect::<Vec<_>>().join(" / ")
            ));
        };
        b.borders(si, g, *w, Line { kind: *k, color: 0 })?;
    }
    Ok(())
}

/// 試しに実行する前の状態（引数を調べた後に戻す）
struct Keep {
    snap: Snap,
    undo: usize,
    redo: Vec<Snap>,
    modified: bool,
    path: Option<PathBuf>,
    lossy: Vec<String>,
    flags: (bool, bool, u32, f64, bool),
    vs: HashMap<u16, Vs>,
    obj: Option<usize>,
    group: Vec<u16>,
    view: (bool, bool, i32, bool, bool, bool),
    last: (Option<Rgb>, Option<Rgb>, u8, String),
    brush: Option<(Clip, bool)>,
    clip: Option<(Clip, u32)>,
    draw_shape: Option<u8>,
    find: FindOpt,
    replace: String,
    watch: Vec<Key>,
    arrows: Vec<(Key, Range)>,
    marks: Vec<(u16, u32, u16)>,
    tab: usize,
}

impl App {
    fn keep(&self) -> Keep {
        let b = &self.b;
        Keep {
            snap: b.snap(""),
            undo: b.undo.len(),
            redo: b.redo.clone(),
            modified: b.modified,
            path: b.path.clone(),
            lossy: b.lossy.clone(),
            flags: (b.manual, b.iterate, b.max_iter, b.max_change, b.locked),
            vs: self.vs.clone(),
            obj: self.obj,
            group: self.group.clone(),
            view: (self.fold, self.fbar, self.fbar_lines, self.breaks, self.no_outline, self.no_objs),
            last: (self.last_fill, self.last_color, self.last_border, self.last_cmd.clone()),
            brush: self.brush.clone(),
            clip: self.clip.clone(),
            draw_shape: self.draw_shape,
            find: self.find.clone(),
            replace: self.replace.clone(),
            watch: self.watch.clone(),
            arrows: self.arrows.clone(),
            marks: self.marks.clone(),
            tab: self.tab,
        }
    }
    fn restore(&mut self, k: Keep) {
        if self.ed.is_some() {
            self.cancel();
        }
        let b = &mut self.b;
        let changed = !(Rc::ptr_eq(&b.names, &k.snap.names) && b.sheets.len() == k.snap.sheets.len() && b.sheets.iter().zip(&k.snap.sheets).all(|(a, c)| Rc::ptr_eq(a, c)));
        b.sheets = k.snap.sheets;
        b.names = k.snap.names;
        b.active = k.snap.active;
        b.undo.truncate(k.undo);
        b.redo = k.redo;
        b.modified = k.modified;
        b.path = k.path;
        b.lossy = k.lossy;
        (b.manual, b.iterate, b.max_iter, b.max_change, b.locked) = k.flags;
        if changed {
            // 値は控えたシートのまま使い、依存関係だけ作り直す
            b.link_only();
        }
        self.vs = k.vs;
        self.obj = k.obj;
        self.group = k.group;
        (self.fold, self.fbar, self.fbar_lines, self.breaks, self.no_outline, self.no_objs) = k.view;
        (self.last_fill, self.last_color, self.last_border, self.last_cmd) = k.last;
        self.brush = k.brush;
        self.clip = k.clip;
        self.draw_shape = k.draw_shape;
        self.find = k.find;
        self.replace = k.replace;
        self.watch = k.watch;
        self.arrows = k.arrows;
        self.marks = k.marks;
        self.tab = k.tab;
        (self.cache, self.rib, self.back) = (None, None, None);
        self.layout();
        self.moved();
        self.title();
    }

    /// 1 行の要求を受けて、1 行の返事を作る
    pub fn ai_line(&mut self, line: &str) -> String {
        let req = match Json::parse(line) {
            Ok(r @ Json::Obj(_)) => r,
            Ok(_) => {
                return obj(vec![("id", Json::Null), ("ok", false.into()), ("error", err("bad_request", i18n::t("要求は {\"id\":1,\"method\":\"...\",\"params\":{...}} の形のオブジェクトです")))])
                    .dump()
            }
            Err(e) => return obj(vec![("id", Json::Null), ("ok", false.into()), ("error", err("bad_request", e))]).dump(),
        };
        let id = req.get("id").cloned().unwrap_or(Json::Null);
        let method = req.str("method").unwrap_or("").to_string();
        let params = req.get("params").cloned().unwrap_or(Json::Obj(vec![]));
        match self.ai_call(&method, &params) {
            Ok(r) => obj(vec![("id", id), ("ok", true.into()), ("result", r)]),
            Err(e) => obj(vec![("id", id), ("ok", false.into()), ("error", e)]),
        }
        .dump()
    }
    /// メソッドを実行する。どのメソッドも AI の実行中として扱い、画面を出さない
    /// params.lang（"ja" / "en"）があれば、その要求の間だけ言語を切り替える（name・tip・message がその言語に）
    pub fn ai_call(&mut self, method: &str, p: &Json) -> Result<Json, Json> {
        let prev = i18n::lang();
        let want = p.get("lang").and_then(|l| l.as_str()).map(|l| i18n::from_code(l).ok_or(l));
        if let Some(Err(l)) = want {
            return Err(err("invalid_args", karusheet::tf!("lang は {0} のどれかです（{1} は使えません）", i18n::LANGS.iter().map(|x| x.1).collect::<Vec<_>>().join(" / "), l)));
        }
        if let Some(Ok(l)) = want {
            i18n::set_lang(l);
        }
        let r = self.ai_call_in(method, p);
        i18n::set_lang(prev);
        r
    }
    fn ai_call_in(&mut self, method: &str, p: &Json) -> Result<Json, Json> {
        if !matches!(p, Json::Obj(_)) {
            return Err(err("bad_request", i18n::t("params はオブジェクトです")));
        }
        if active() {
            return Err(err("busy", i18n::t("ほかの要求を実行中です")));
        }
        let args = match (method, p.get("args")) {
            ("run", Some(Json::Obj(a))) => a.clone(),
            ("run", Some(Json::Null) | None) => vec![],
            ("run", Some(_)) => return Err(err("bad_request", i18n::t("args はオブジェクトです"))),
            (_, _) => match p {
                Json::Obj(a) => a.clone(),
                _ => vec![],
            },
        };
        CTX.with(|c| *c.borrow_mut() = Some(Ctx { args, ..Default::default() }));
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.ai_method(method, p)));
        let c = CTX.with(|c| c.borrow_mut().take()).unwrap_or_default();
        let mut r = match r {
            Ok(r) => r,
            Err(e) => {
                let m = e.downcast_ref::<String>().cloned().or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default();
                return Err(err(if m.contains("画面") { "modal_blocked" } else { "internal" }, m));
            }
        };
        if let Some(u) = c.unsupported {
            return Err(err("unsupported", u));
        }
        if !c.invalid.is_empty() {
            return Err(err("invalid_args", c.invalid.join("\n")));
        }
        if !c.need.is_empty() {
            let names: Vec<String> = c.need.iter().filter_map(|n| n.str("name").map(String::from)).collect();
            let mut e = err("missing_args", karusheet::tf!("値が足りません: {0}", names.join(", ")));
            e.set("need", Json::Arr(c.need));
            return Err(e);
        }
        let ignored: Vec<String> = if method == "run" { c.args.iter().map(|a| a.0.clone()).filter(|a| !c.used.contains(a)).collect() } else { vec![] };
        if let Ok(Json::Obj(o)) = &mut r {
            if !c.msgs.is_empty() {
                o.push(("messages".into(), c.msgs.into()));
            }
            if !c.warns.is_empty() {
                o.push(("warnings".into(), c.warns.into()));
            }
            if !ignored.is_empty() {
                o.push(("ignored".into(), ignored.into()));
            }
        } else if let Err(e) = &mut r {
            if !c.warns.is_empty() && e.str("code") == Some("failed") {
                let m = format!("{}\n{}", e.str("message").unwrap_or(""), c.warns.join("\n"));
                e.set("message", s(m.trim()));
            }
        }
        r
    }
    fn ai_method(&mut self, method: &str, p: &Json) -> Result<Json, Json> {
        // 人が編集中のセルは確定してから
        if self.ed.is_some() && !self.leave() {
            self.cancel();
        }
        if self.pal_on {
            self.pal_close();
        }
        match method {
            "hello" => Ok(obj(vec![
                ("app", s(APP_ID)),
                ("name", s(i18n::t("かるシート"))),
                ("version", s(env!("CARGO_PKG_VERSION"))),
                ("protocol", Json::Num(PROTOCOL as f64)),
                ("lang", s(i18n::code(i18n::lang()))),
                ("pid", Json::Num(std::process::id() as f64)),
                ("headless", headless().into()),
            ])),
            "help" => Ok(obj(vec![("text", s(HELP))])),
            "commands" => Ok(self.ai_commands(p.str("query"), p.get("args").is_none_or(|a| a.truthy()))),
            "run" => {
                let id = p.str("id").ok_or_else(|| err("bad_request", i18n::t("run には id が要ります（commands で一覧を取れます）")))?.to_string();
                self.ai_run(&id)
            }
            "state" => Ok(self.ai_state()),
            "select" => self.ai_select(p),
            "read" => self.ai_read(p),
            "write" => self.ai_write(p),
            "open" => self.ai_open(p),
            "save" => self.ai_save(p, false),
            "saveAs" => self.ai_save(p, true),
            "export" => self.ai_export(p),
            "undo" | "redo" => {
                let redo = method == "redo";
                let had = if redo { self.b.redo.len() } else { self.b.undo.len() };
                if had == 0 {
                    return Err(err("failed", if redo { i18n::t("やり直せる操作がありません") } else { i18n::t("元に戻せる操作がありません") }));
                }
                self.undo(redo);
                Ok(obj(vec![("done", s(std::mem::take(&mut self.msg))), ("state", self.ai_state())]))
            }
            "screenshot" => {
                let path = p.str("path").map(String::from).unwrap_or_else(|| {
                    let n = SHOTS.with(|c| {
                        c.set(c.get() + 1);
                        c.get()
                    });
                    std::env::temp_dir().join(format!("karusheet-{}-{n}.png", std::process::id())).to_string_lossy().into_owned()
                });
                let full = std::path::absolute(&path).unwrap_or_else(|_| PathBuf::from(&path));
                if self.shot_png(&full.to_string_lossy()) {
                    Ok(obj(vec![("path", s(full.to_string_lossy()))]))
                } else {
                    Err(err("failed", karusheet::tf!("画像を保存できません: {0}", full.display())))
                }
            }
            "close" => self.ai_close(p),
            "" => Err(err("bad_request", i18n::t("method がありません"))),
            m => Err(err(
                "unknown_method",
                karusheet::tf!("「{0}」というメソッドはありません。hello, commands, run, state, select, read, write, open, save, saveAs, export, undo, redo, screenshot, close, help", m),
            )),
        }
    }

    // ───── commands / run ─────

    fn ai_commands(&mut self, query: Option<&str>, probe: bool) -> Json {
        let mut reg = registry();
        if let Some(q) = query.filter(|q| !q.trim().is_empty()) {
            let hit: Vec<&str> = palette::search(q, None, None).into_iter().map(|c| c.id).collect();
            let ql = q.to_lowercase();
            reg.retain(|e| hit.contains(&e.id.as_str()) || e.id.to_lowercase().contains(&ql) || e.name.contains(q));
        }
        let st = self.style();
        let sh = self.sh().clone();
        let mut out = vec![];
        for e in reg {
            let (args, why) = match (ui_only(&e.id), fixed_args(&e.id)) {
                (Some(w), _) => (vec![], Some(w.to_string())),
                (_, Some(a)) => (a, None),
                _ if probe => self.ai_probe(&e.id),
                _ => (vec![], None),
            };
            let mut o = vec![
                ("id", s(&e.id)),
                ("name", s(&e.name)),
                ("group", s(CAT.get(e.tab).map_or(i18n::t("ファイル"), |x| i18n::t(x)))),
                ("tip", s(&e.tip)),
                ("enabled", why.is_none().into()),
                ("args", Json::Arr(args)),
            ];
            if let Some(r) = requires(e.tab) {
                o.push(("requires", s(r)));
            }
            if self.is_on(e.id.trim_end_matches('▼'), &st, &sh) {
                o.push(("on", true.into()));
            }
            if let Some(w) = why {
                o.push(("note", s(w)));
            }
            out.push(obj(o));
        }
        Json::Arr(out)
    }
    /// コマンドを試しに実行して、ダイアログ・メニューの項目を引数の説明にする。実行した結果は戻す
    fn ai_probe(&mut self, id: &str) -> (Vec<Json>, Option<String>) {
        let saved = CTX.with(|c| c.borrow_mut().replace(Ctx { probe: true, ..Default::default() }));
        let k = self.keep();
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.run(id)));
        let c = CTX.with(|c| std::mem::replace(&mut *c.borrow_mut(), saved)).unwrap_or_default();
        self.restore(k);
        let mut why = c.unsupported;
        if r.is_err() && why.is_none() {
            why = Some(i18n::t("実行中に画面を出そうとしました").into());
        }
        let mut a = c.schema;
        // 図形は範囲をドラッグする代わりに大きさを受け取る
        if matches!(id, "shape" | "textbox") {
            for (n, d) in [("width", 140.0), ("height", if id == "shape" { 80.0 } else { 40.0 })] {
                a.push(obj(vec![("name", s(n)), ("type", s("number")), ("default", d.into()), ("required", false.into())]));
            }
        }
        (a, why)
    }
    fn ai_run(&mut self, id: &str) -> Result<Json, Json> {
        let reg = registry();
        if !reg.iter().any(|e| e.id == id) {
            return Err(err("unknown_command", karusheet::tf!("「{0}」というコマンドはありません。commands で一覧を取れます", id)));
        }
        if let Some(w) = ui_only(id) {
            return Err(err("unsupported", w));
        }
        let arg = |k: &str| with(|c| c.arg(k)).flatten();
        match id {
            "open" => {
                let mut p = Json::Obj(vec![]);
                for k in ["path", "discard"] {
                    if let Some(v) = arg(k) {
                        p.set(k, v);
                    }
                }
                if p.get("path").is_none() {
                    with(|c| c.missing(obj(vec![("name", s("path")), ("type", s("path")), ("required", true.into())])));
                    return Ok(Json::Null);
                }
                return self.ai_open(&p);
            }
            "close" => return self.ai_close(&obj(vec![("discard", arg("discard").unwrap_or(false.into()))])),
            "new" | "newwin" => {
                if self.b.modified && !arg("discard").is_some_and(|d| d.truthy()) {
                    return Err(err("unsaved_changes", i18n::t("保存していない変更があります。捨てるなら discard: true")));
                }
                self.set_book(Book::new());
                return Ok(obj(vec![("id", s(id)), ("state", self.ai_state())]));
            }
            "aipipe" if headless() => return Err(err("unsupported", i18n::t("設定の切り替えは画面のかるシートで行います"))),
            _ => {}
        }
        let before = (self.b.undo.len(), self.b.modified);
        self.run(id);
        // 入力の途中で止まるものは確定させる（合計・関数の挿入など）
        if self.ed.is_some() && !self.leave() {
            self.cancel();
        }
        // 図形を描く範囲のドラッグを待つもの: 選んだ範囲の右に置く
        if let Some(k) = self.draw_shape.take() {
            let n = |key: &str, d: f32| arg(key).and_then(|v| v.as_f64()).map_or(d, |v| v as f32);
            let (w, h) = (n("width", 140.0), n("height", if k == 11 { 40.0 } else { 80.0 }));
            self.add_obj(ObjKind::Shape(cmd::new_shape(k)), None, w.max(4.0), h.max(4.0));
        }
        // 書式のコピー: 貼る先を target で受け取る
        if let Some((c, _)) = self.brush.take() {
            match arg("target").and_then(|t| self.refs(&t.text())) {
                Some(g) => {
                    let mut g = g[0];
                    if g.is_cell() {
                        (g.r2, g.c2) = ((g.r1 + c.g.r2 - c.g.r1).min(MAX_ROW), (g.c1 + c.g.c2 - c.g.c1).min(MAX_COL));
                    }
                    let si = self.b.pos(g.sheet).unwrap_or(self.si());
                    self.edit(i18n::t("書式のコピー"), |b| b.paste(si, g, &c, karusheet::ops::PasteOpt { what: karusheet::ops::What::Formats, ..Default::default() }));
                }
                None => {
                    with(|x| x.missing(obj(vec![("name", s("target")), ("type", s("range")), ("required", true.into()), ("message", s(i18n::t("書式を貼る範囲")))])));
                }
            }
        }
        Ok(obj(vec![("id", s(id)), ("changed", (before != (self.b.undo.len(), self.b.modified)).into()), ("state", self.ai_state())]))
    }

    // ───── state / select / read / write ─────

    fn sel_text(&mut self) -> String {
        let name = self.sh().name.clone();
        let v: Vec<String> = self.sels().iter().map(|g| g.a1()).collect();
        qualified(&name, &v.join(","))
    }
    pub fn ai_state(&mut self) -> Json {
        let s_ = self.sh().clone();
        let a = self.act();
        let obj_kind = self.obj.and_then(|i| s_.objs.get(i)).map(|o| match o.kind {
            ObjKind::Chart(_) => "chart",
            _ => "shape",
        });
        obj(vec![
            ("file", self.b.path.as_ref().map(|p| p.to_string_lossy().into_owned()).into()),
            ("title", s(self.b.file_name())),
            ("dirty", self.b.modified.into()),
            ("sheet", s(&s_.name)),
            ("sheets", Json::Arr(self.b.sheets.iter().map(|x| obj(vec![("name", s(&x.name)), ("hidden", (x.state != 0).into()), ("objects", x.objs.len().into())])).collect())),
            ("selection", s(self.sel_text())),
            ("active", s(cell_name(a.0, a.1))),
            ("object", self.obj.map_or(Json::Null, |i| obj(vec![("index", i.into()), ("kind", s(obj_kind.unwrap_or("")))]))),
            ("used", s_.used().map_or(Json::Null, |u| s(Range::new(s_.id, 0, 0, u.0, u.1).a1()))),
            (
                "view",
                obj(vec![
                    ("formulas", s_.formulas.into()),
                    ("gridlines", s_.grid.into()),
                    ("headings", s_.heads.into()),
                    ("freeze", s_.freeze.0.max(s_.freeze.1 as u32).gt(&0).then(|| cell_name(s_.freeze.0, s_.freeze.1)).into()),
                    ("iconBar", (!self.fold).into()),
                ]),
            ),
            ("zoom", Json::Num(s_.zoom as f64)),
            ("canUndo", (!self.b.undo.is_empty()).into()),
            ("canRedo", (!self.b.redo.is_empty()).into()),
            ("undoLabel", self.b.undo.last().map(|u| u.label.clone()).into()),
        ])
    }
    /// A1 形式の範囲。省略したら selection か used
    fn target(&mut self, p: &Json, def_used: bool) -> Result<Vec<Range>, Json> {
        if let Some(sh) = p.str("sheet") {
            let Some(i) = self.b.sheets.iter().position(|x| x.name == sh) else { return Err(err("not_found", karusheet::tf!("シート「{0}」がありません", sh))) };
            if i != self.si() {
                self.show_sheet(i);
            }
        }
        match p.str("target").map(str::trim).filter(|t| !t.is_empty()) {
            Some(t) => self.refs(t).ok_or_else(|| err("invalid_args", karusheet::tf!("範囲「{0}」が読めません。Sheet1!A1:C10 のように書きます", t))),
            None if def_used => {
                let s_ = self.sh().clone();
                let u = s_.used().unwrap_or((0, 0));
                Ok(vec![Range::new(s_.id, 0, 0, u.0, u.1)])
            }
            None => Ok(self.sels()),
        }
    }
    fn ai_select(&mut self, p: &Json) -> Result<Json, Json> {
        if let Some(n) = p.get("object") {
            let i = n
                .as_f64()
                .map(|v| v as usize)
                .filter(|i| *i < self.sh().objs.len())
                .ok_or_else(|| err("not_found", karusheet::tf!("このシートの図形・グラフは {0} 個です（0 から数える）", self.sh().objs.len())))?;
            self.obj = Some(i);
            self.moved();
            return Ok(self.ai_state());
        }
        let g = self.target(p, false)?;
        let si = self.b.pos(g[0].sheet).unwrap_or(self.si());
        if si != self.si() {
            self.show_sheet(si);
        }
        if self.b.sheets[si].state != 0 {
            return Err(err("failed", i18n::t("表示していないシートは選べません")));
        }
        let first = g[0];
        self.select(first);
        if g.len() > 1 {
            let v = self.v();
            v.sel = g.iter().map(|x| Range { sheet: first.sheet, ..*x }).collect();
        }
        self.reveal(first.r1, first.c1);
        self.layout();
        self.moved();
        Ok(self.ai_state())
    }
    fn ai_read(&mut self, p: &Json) -> Result<Json, Json> {
        let gs = self.target(p, p.get("target").is_none())?;
        let with_fmt = p.get("format").is_none_or(|f| f.truthy());
        let mut out = vec![];
        let mut total = 0u64;
        for g in gs {
            let Some(sh) = self.b.sheet(g.sheet).map(|x| Rc::new(x.clone())) else { continue };
            // シート全体などの大きな範囲は、使っているところまで
            let u = sh.used().unwrap_or((0, 0));
            let (r2, c2) = (g.r2.min(u.0.max(g.r1)), g.c2.min(u.1.max(g.c1)));
            total += (r2 - g.r1 + 1) as u64 * (c2 - g.c1 + 1) as u64;
            if total > 100_000 {
                return Err(err("too_large", i18n::t("一度に読めるのは 10 万セルまでです。範囲を分けてください")));
            }
            let (mut vals, mut forms, mut texts, mut fmts) = (vec![], vec![], vec![], vec![]);
            for r in g.r1..=r2 {
                let (mut v, mut f, mut t, mut m) = (vec![], vec![], vec![], vec![]);
                for c in g.c1..=c2 {
                    let cell = sh.get(r, c);
                    v.push(cell.map_or(Json::Null, |x| value_json(&x.v)));
                    f.push(self.b.formula_text(sh.id, r, c).into());
                    t.push(s(self.b.shown(&sh, r, c)));
                    if with_fmt {
                        m.push(style_json(self.b.styles.get(sh.style_at(r, c))));
                    }
                }
                vals.push(Json::Arr(v));
                forms.push(Json::Arr(f));
                texts.push(Json::Arr(t));
                fmts.push(Json::Arr(m));
            }
            let mut o = vec![("target", s(qualified(&sh.name, &Range { r2, c2, ..g }.a1()))), ("values", Json::Arr(vals)), ("formulas", Json::Arr(forms)), ("text", Json::Arr(texts))];
            if with_fmt {
                o.push(("formats", Json::Arr(fmts)));
            }
            out.push(obj(o));
        }
        Ok(if out.len() == 1 { out.pop().unwrap() } else { obj(vec![("areas", Json::Arr(out))]) })
    }
    fn ai_write(&mut self, p: &Json) -> Result<Json, Json> {
        let g = self.target(p, false)?[0];
        let si = self.b.pos(g.sheet).ok_or_else(|| err("not_found", i18n::t("シートがありません")))?;
        // 値: 2 次元配列・1 次元（1 行）・1 つの値（範囲すべて）
        let rows: Option<Vec<Vec<Json>>> = match p.get("values") {
            None => None,
            Some(Json::Arr(v)) if v.iter().all(|r| matches!(r, Json::Arr(_))) => Some(v.iter().map(|r| r.as_arr().unwrap_or(&[]).to_vec()).collect()),
            Some(Json::Arr(v)) => Some(vec![v.clone()]),
            Some(x) => {
                let x = x.clone();
                Some((g.r1..=g.r2.min(g.r1 + 9999)).map(|_| (g.c1..=g.c2.min(g.c1 + 999)).map(|_| x.clone()).collect()).collect())
            }
        };
        let fill_one = !matches!(p.get("values"), None | Some(Json::Arr(_)));
        let fmt = p.get("format").cloned();
        if rows.is_none() && fmt.is_none() {
            return Err(err("bad_request", i18n::t("write には values か format が要ります")));
        }
        let n = rows.as_ref().map_or(0, |r| r.iter().map(|x| x.len()).sum::<usize>());
        if n > 200_000 {
            return Err(err("too_large", i18n::t("一度に書けるのは 20 万セルまでです")));
        }
        let (h, w) = rows.as_ref().map_or((g.rows() as u32, g.cols() as u16), |r| (r.len() as u32, r.iter().map(|x| x.len()).max().unwrap_or(0) as u16));
        let area = if rows.is_some() && !fill_one { Range { r2: (g.r1 + h.max(1) - 1).min(MAX_ROW), c2: (g.c1 + w.max(1) - 1).min(MAX_COL), ..g } } else { g };
        let before = self.sh().clone();
        let res = self.b.try_edit(i18n::t("書き込み (AI)"), |b| -> Result<(), String> {
            b.check_locked(si, area)?;
            b.check_array(si, area)?;
            if let Some(rows) = &rows {
                // 1 つの数式を範囲に入れるときは、Ctrl+Enter と同じく相対参照をずらす
                let base = match (fill_one, rows.first().and_then(|r| r.first())) {
                    (true, Some(Json::Str(t))) if t.starts_with('=') => Some(b.parse(t, area.r1, area.c1)?),
                    _ => None,
                };
                for (i, row) in rows.iter().enumerate() {
                    for (j, v) in row.iter().enumerate() {
                        let (r, c) = (area.r1 + i as u32, area.c1 + j as u16);
                        if r > MAX_ROW || c > MAX_COL {
                            continue;
                        }
                        let t = match &base {
                            Some(f) => format!("={}", b.print(f, r, c, false)),
                            None => v.text(),
                        };
                        b.set_input(si, r, c, &t).map_err(|e| format!("{}: {e}", cell_name(r, c)))?;
                    }
                }
            }
            if let Some(f) = &fmt {
                apply_format(b, si, area, f)?;
            }
            Ok(())
        });
        match res {
            Ok(()) => {
                self.after(Some(before));
                Ok(obj(vec![("target", s(qualified(&self.b.sheets[si].name, &area.a1()))), ("cells", n.into()), ("state", self.ai_state())]))
            }
            Err(e) => {
                self.after(None);
                Err(err("failed", e))
            }
        }
    }

    // ───── ファイル ─────

    fn ai_open(&mut self, p: &Json) -> Result<Json, Json> {
        let path = p.str("path").ok_or_else(|| err("bad_request", i18n::t("open には path が要ります")))?;
        if self.b.modified && !p.bool("discard") {
            return Err(err("unsaved_changes", i18n::t("保存していない変更があります。捨てるなら discard: true")));
        }
        let full = std::path::absolute(path).unwrap_or_else(|_| PathBuf::from(path));
        match karusheet::io::open(&full) {
            Ok(b) => {
                self.set_book(b);
                let mut o = obj(vec![("file", s(full.to_string_lossy())), ("state", self.ai_state())]);
                if !self.b.lossy.is_empty() {
                    o.set("lossy", self.b.lossy.clone().into());
                }
                Ok(o)
            }
            Err(e) => Err(err("failed", e)),
        }
    }
    fn ai_save(&mut self, p: &Json, as_new: bool) -> Result<Json, Json> {
        let path = p.str("path");
        if as_new && path.is_none() {
            return Err(err("missing_args", i18n::t("saveAs には path が要ります")));
        }
        // ダイアログの代わりに path・overwrite・format・confirm を使う
        let ask_name = path.is_some() || self.b.path.is_none();
        if self.b.path.is_none() && path.is_none() {
            with(|c| c.missing(obj(vec![("name", s("path")), ("type", s("path")), ("required", true.into()), ("message", s(i18n::t("まだ保存していないブックです")))])));
            return Ok(Json::Null);
        }
        let ok = self.save(ask_name);
        if !ok {
            if with(|c| !c.need.is_empty() || !c.invalid.is_empty()).unwrap_or(false) {
                return Ok(Json::Null);
            }
            return Err(err("failed", i18n::t("保存できませんでした")));
        }
        Ok(obj(vec![("file", self.b.path.as_ref().map(|p| p.to_string_lossy().into_owned()).into()), ("state", self.ai_state())]))
    }
    fn ai_export(&mut self, p: &Json) -> Result<Json, Json> {
        let path = p.str("path").ok_or_else(|| err("bad_request", i18n::t("export には path が要ります")))?;
        let full = std::path::absolute(path).unwrap_or_else(|_| PathBuf::from(path));
        let ext = full.extension().map_or(String::new(), |e| e.to_string_lossy().to_lowercase());
        let fmt = p.str("format").map(|f| f.to_lowercase()).unwrap_or(ext.clone());
        if full.exists() && !p.bool("overwrite") {
            return Err(err("missing_args", karusheet::tf!("{0} は既にあります。上書きするなら overwrite: true", full.display())));
        }
        match fmt.as_str() {
            "pdf" => {
                // PDF として保存（ダイアログの代わりに path）
                self.pdf(p.bool("all"));
                if !full.exists() {
                    return Err(err("failed", i18n::t("PDF を保存できませんでした")));
                }
            }
            "xlsx" | "csv" | "csv-sjis" | "tsv" | "txt" => {
                let mut target = full.clone();
                if ext != fmt.trim_end_matches("-sjis") && fmt != "txt" {
                    target.set_extension(fmt.trim_end_matches("-sjis"));
                }
                let (path0, mod0) = (self.b.path.clone(), self.b.modified);
                let r = karusheet::io::save(&mut self.b, &target, fmt == "csv-sjis");
                (self.b.path, self.b.modified) = (path0, mod0);
                r.map_err(|e| err("failed", e))?;
                return Ok(obj(vec![("path", s(target.to_string_lossy()))]));
            }
            f => return Err(err("invalid_args", karusheet::tf!("format「{0}」には対応していません。pdf / xlsx / csv / csv-sjis / tsv / txt", f))),
        }
        Ok(obj(vec![("path", s(full.to_string_lossy()))]))
    }
    fn ai_close(&mut self, p: &Json) -> Result<Json, Json> {
        if self.b.modified && !p.bool("discard") {
            return Err(err("unsaved_changes", i18n::t("保存していない変更があります。保存するか、捨てるなら discard: true")));
        }
        self.b.modified = false;
        if headless() {
            CLOSED.with(|c| c.set(true));
        } else {
            // 返事を送ってから閉じる
            unsafe { SetTimer(self.w, TIMER_AI_CLOSE, 300, None) };
        }
        Ok(obj(vec![("closed", true.into())]))
    }
}
thread_local! {
    static SHOTS: Cell<u32> = const { Cell::new(0) };
}

// ───── 設定 ─────

fn settings_path() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("karusheet").join("settings.txt"))
}
/// 設定ファイル（キー=値 の行）の値
pub fn setting(key: &str) -> Option<String> {
    let t = settings_path().and_then(|p| std::fs::read_to_string(p).ok())?;
    t.lines().find_map(|l| l.trim().strip_prefix(key).and_then(|r| r.strip_prefix('=')).map(|v| v.trim().to_string()))
}
pub fn set_setting(key: &str, val: &str) {
    let Some(p) = settings_path() else { return };
    let t = std::fs::read_to_string(&p).unwrap_or_default();
    let mut v: Vec<String> = t.lines().filter(|l| !l.trim().strip_prefix(key).is_some_and(|r| r.starts_with('='))).map(String::from).collect();
    v.push(format!("{key}={val}"));
    if let Some(d) = p.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let _ = std::fs::write(p, v.join("\n") + "\n");
}
/// 「AI からの操作を受け付ける」（既定はオン）
pub fn enabled() -> bool {
    setting("ai_pipe").as_deref() != Some("0")
}
pub fn set_enabled(on: bool) {
    set_setting("ai_pipe", if on { "1" } else { "0" });
}
/// 画面の言語の設定: "ja" / "en" / "auto"（Windows の表示言語に合わせる。既定）
pub fn lang_setting() -> String {
    setting("lang").filter(|v| v == "auto" || i18n::from_code(v).is_some()).unwrap_or_else(|| "auto".into())
}
/// 設定（と --lang の指定）から言語を決める
pub fn apply_lang(over: Option<&str>) {
    let s = over.map(String::from).unwrap_or_else(lang_setting);
    let l = i18n::from_code(&s).unwrap_or_else(|| {
        // Windows の表示言語が日本語なら日本語、それ以外は英語
        let id = unsafe { windows_sys::Win32::Globalization::GetUserDefaultUILanguage() };
        if id & 0x3FF == 0x11 {
            i18n::Lang::Ja
        } else {
            i18n::Lang::En
        }
    });
    i18n::set_lang(l);
}

// ───── 名前付きパイプ（起動中のウィンドウ側） ─────

static STOP: AtomicBool = AtomicBool::new(false);
static RUNNING: AtomicBool = AtomicBool::new(false);
pub fn pipe_name(pid: u32) -> String {
    format!(r"\\.\pipe\karu.{APP_ID}.{pid}")
}
struct Job {
    line: String,
    out: String,
}
/// UI のスレッドで: パイプから届いた 1 行を実行する
pub unsafe fn on_message(a: &mut App, lp: LPARAM) -> LRESULT {
    let j = &mut *(lp as *mut Job);
    j.out = if ui_busy() || a.drag != Drag::None {
        obj(vec![("id", Json::Null), ("ok", false.into()), ("error", err("busy", i18n::t("画面でダイアログやメニューを開いています。閉じてからもう一度送ってください")))]).dump()
    } else {
        a.ai_line(&j.line)
    };
    1
}
/// 今のユーザーだけが開けるセキュリティ記述子
struct UserOnly {
    sa: windows_sys::Win32::Security::SECURITY_ATTRIBUTES,
    _sd: Box<windows_sys::Win32::Security::SECURITY_DESCRIPTOR>,
    _acl: Vec<u64>,
    _tok: Vec<u64>,
}
unsafe fn user_only() -> Option<UserOnly> {
    use windows_sys::Win32::Security::*;
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
    let mut tok: HANDLE = null_mut();
    if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut tok) == 0 {
        return None;
    }
    let mut n = 0u32;
    GetTokenInformation(tok, TokenUser, null_mut(), 0, &mut n);
    let mut buf = vec![0u64; (n as usize).div_ceil(8) + 1];
    let ok = GetTokenInformation(tok, TokenUser, buf.as_mut_ptr() as _, n, &mut n);
    CloseHandle(tok);
    if ok == 0 {
        return None;
    }
    let sid = (*(buf.as_ptr() as *const TOKEN_USER)).User.Sid;
    let len = std::mem::size_of::<ACL>() + std::mem::size_of::<ACCESS_ALLOWED_ACE>() + GetLengthSid(sid) as usize;
    let mut acl = vec![0u64; len.div_ceil(8) + 1];
    if InitializeAcl(acl.as_mut_ptr() as *mut ACL, (acl.len() * 8) as u32, ACL_REVISION) == 0 || AddAccessAllowedAce(acl.as_mut_ptr() as *mut ACL, ACL_REVISION, GENERIC_ALL, sid) == 0 {
        return None;
    }
    let mut sd: Box<SECURITY_DESCRIPTOR> = Box::new(std::mem::zeroed());
    let psd = &mut *sd as *mut SECURITY_DESCRIPTOR as *mut core::ffi::c_void;
    if InitializeSecurityDescriptor(psd, 1) == 0 || SetSecurityDescriptorDacl(psd, 1, acl.as_ptr() as *const ACL, 0) == 0 {
        return None;
    }
    let sa = SECURITY_ATTRIBUTES { nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: psd, bInheritHandle: 0 };
    Some(UserOnly { sa, _sd: sd, _acl: acl, _tok: buf })
}
/// パイプを開いて待つスレッドを始める（設定がオンのとき）
pub fn serve(w: HWND) {
    if headless() || !enabled() || RUNNING.swap(true, Ordering::SeqCst) {
        return;
    }
    STOP.store(false, Ordering::SeqCst);
    let hw = w as usize;
    std::thread::spawn(move || {
        unsafe { serve_loop(hw) };
        RUNNING.store(false, Ordering::SeqCst);
    });
}
/// 待っているパイプを閉じる
pub fn stop() {
    if !RUNNING.load(Ordering::SeqCst) {
        return;
    }
    STOP.store(true, Ordering::SeqCst);
    // 接続待ちを解くために、自分でつないで閉じる
    let _ = std::fs::OpenOptions::new().read(true).write(true).open(pipe_name(std::process::id()));
}
unsafe fn serve_loop(hw: usize) {
    use std::os::windows::io::FromRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_DUPLEX};
    use windows_sys::Win32::System::Pipes::*;
    let Some(sec) = user_only() else { return };
    let name = wide(&pipe_name(std::process::id()));
    while !STOP.load(Ordering::SeqCst) {
        // 同じ名前を先に作られていたら使わない（なりすまし防止）。ネットワーク越しは断る
        let h = CreateNamedPipeW(name.as_ptr(), PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_TYPE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS, 1, 1 << 16, 1 << 16, 0, &sec.sa);
        if h == INVALID_HANDLE_VALUE {
            return;
        }
        if ConnectNamedPipe(h, null_mut()) == 0 && GetLastError() != ERROR_PIPE_CONNECTED {
            CloseHandle(h);
            continue;
        }
        let f = std::fs::File::from_raw_handle(h as _);
        if STOP.load(Ordering::SeqCst) {
            break;
        }
        let mut wr = match f.try_clone() {
            Ok(x) => x,
            Err(_) => continue,
        };
        let rd = BufReader::new(f);
        for line in rd.lines() {
            let Ok(line) = line else { break };
            if line.trim().is_empty() {
                continue;
            }
            let mut j = Job { line, out: String::new() };
            if SendMessageW(hw as HWND, WM_AI, 0, &mut j as *mut Job as isize) == 0 {
                j.out = obj(vec![("id", Json::Null), ("ok", false.into()), ("error", err("busy", i18n::t("画面が応答しません")))]).dump();
            }
            if writeln!(wr, "{}", j.out).is_err() || wr.flush().is_err() {
                break;
            }
        }
    }
}

// ───── コマンドライン ─────

/// 窓のアプリなので、コンソールから呼ばれたら親のコンソールに出す
fn attach_console() {
    use windows_sys::Win32::System::Console::*;
    unsafe {
        let h = GetStdHandle(STD_OUTPUT_HANDLE);
        if h.is_null() || h == INVALID_HANDLE_VALUE {
            AttachConsole(ATTACH_PARENT_PROCESS);
        }
    }
}
fn out(line: &str) {
    let mut o = std::io::stdout().lock();
    let _ = writeln!(o, "{line}");
    let _ = o.flush();
}
fn fail(code: &str, msg: &str) -> i32 {
    out(&obj(vec![("id", Json::Null), ("ok", false.into()), ("error", err(code, msg))]).dump());
    2
}
/// params: JSON の文字、@ファイル、- で標準入力
fn read_params(a: Option<&String>) -> Result<Json, String> {
    let Some(t) = a else { return Ok(Json::Obj(vec![])) };
    let text = if t == "-" {
        let mut s = String::new();
        std::io::stdin().read_to_string(&mut s).map_err(|e| e.to_string())?;
        s
    } else if let Some(p) = t.strip_prefix('@') {
        std::fs::read_to_string(p).map_err(|e| karusheet::tf!("{0} を読めません: {1}", p, e))?
    } else {
        t.clone()
    };
    match Json::parse(&text)? {
        v @ Json::Obj(_) => Ok(v),
        // run だけは id を直接書ける: ai run bold
        Json::Str(id) => Ok(obj(vec![("id", s(id))])),
        _ => Err(i18n::t("params は {...} のオブジェクトです").into()),
    }
}
/// `karusheet.exe ai ...` の入口。戻り値は終了コード
pub fn cli(args: &[String]) -> i32 {
    attach_console();
    let (mut launch, mut head, mut file, mut script, mut pid) = (false, false, None, None, None);
    let mut rest = vec![];
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--launch" => launch = true,
            "--headless" => head = true,
            "--file" => {
                i += 1;
                file = args.get(i).cloned();
            }
            "--script" => {
                i += 1;
                script = args.get(i).cloned();
            }
            "--pid" => {
                i += 1;
                pid = args.get(i).and_then(|p| p.parse::<u32>().ok());
            }
            a => rest.push(a.to_string()),
        }
        i += 1;
    }
    let method = rest.first().cloned().unwrap_or_default();
    if (method.is_empty() && script.is_none()) || method == "help" || method == "--help" {
        out(HELP);
        return 0;
    }
    let params = match read_params(rest.get(1)) {
        Ok(p) => p,
        Err(e) => return fail("bad_request", &e),
    };
    if head || script.is_some() {
        return run_headless(file, script, &method, params);
    }
    client(launch, pid, file, &method, params)
}
/// 画面を出さずに実行する。ウィンドウは作るが表示しない（描画・幅の計算に使う）
fn run_headless(file: Option<String>, script: Option<String>, method: &str, params: Json) -> i32 {
    HEADLESS.with(|h| h.set(true));
    let a = super::create(true);
    let mut steps: Vec<(String, Json)> = vec![];
    if let Some(f) = file {
        steps.push(("open".into(), obj(vec![("path", s(f))])));
    }
    if let Some(sc) = script {
        let t = match std::fs::read_to_string(&sc) {
            Ok(t) => t,
            Err(e) => return fail("bad_request", &karusheet::tf!("{0} を読めません: {1}", sc, e)),
        };
        let v = match Json::parse(&t) {
            Ok(Json::Arr(v)) => v,
            Ok(_) => return fail("bad_request", i18n::t("--script のファイルは [{\"method\":...,\"params\":{...}}, ...] の配列です")),
            Err(e) => return fail("bad_request", &e),
        };
        for x in v {
            match x {
                Json::Arr(p) => steps.push((p.first().map_or(String::new(), |m| m.text()), p.get(1).cloned().unwrap_or(Json::Obj(vec![])))),
                o => steps.push((o.str("method").unwrap_or("").to_string(), o.get("params").cloned().unwrap_or(Json::Obj(vec![])))),
            }
        }
    }
    if !method.is_empty() {
        steps.push((method.to_string(), params));
    }
    let mut code = 0;
    for (k, (m, p)) in steps.into_iter().enumerate() {
        let r = obj(vec![("id", Json::Num(k as f64 + 1.0)), ("method", s(&m)), ("params", p)]);
        let line = a.ai_line(&r.dump());
        out(&line);
        if Json::parse(&line).is_ok_and(|v| v.get("ok") != Some(&Json::Bool(true))) {
            code = 1;
            break;
        }
        if CLOSED.with(|c| c.get()) {
            break;
        }
    }
    code
}
/// 起動中のかるシートのパイプ (pid, 名前)
fn find_pipes() -> Vec<(u32, String)> {
    let pre = format!("karu.{APP_ID}.");
    let Ok(d) = std::fs::read_dir(r"\\.\pipe\") else { return vec![] };
    d.flatten().filter_map(|e| e.file_name().to_string_lossy().strip_prefix(&pre).and_then(|p| p.parse().ok())).map(|p| (p, pipe_name(p))).collect()
}
fn client(launch: bool, pid: Option<u32>, file: Option<String>, method: &str, params: Json) -> i32 {
    let mut found: Vec<(u32, String)> = find_pipes().into_iter().filter(|p| pid.is_none_or(|x| x == p.0)).collect();
    if found.is_empty() && launch {
        let Ok(exe) = std::env::current_exe() else { return fail("failed", i18n::t("自分の場所が分かりません")) };
        let mut c = std::process::Command::new(exe);
        if let Some(f) = &file {
            c.arg(f);
        }
        let child = match c.spawn() {
            Ok(c) => c,
            Err(e) => return fail("failed", &karusheet::tf!("起動できません: {0}", e)),
        };
        let want = child.id();
        for _ in 0..150 {
            std::thread::sleep(std::time::Duration::from_millis(100));
            found = find_pipes().into_iter().filter(|p| p.0 == want).collect();
            if !found.is_empty() {
                break;
            }
        }
    }
    match found.len() {
        0 => {
            return fail(
                "not_running",
                i18n::t("起動中のかるシートが見つかりません。--launch で起動するか、--headless で画面なしで実行します。設定の「AI からの操作を受け付ける」がオフのときも見つかりません"),
            )
        }
        1 => {}
        _ => return fail("ambiguous", &karusheet::tf!("かるシートが複数起動しています。--pid で選んでください: {0}", found.iter().map(|p| p.0.to_string()).collect::<Vec<_>>().join(", "))),
    }
    let name = &found[0].1;
    let mut f = None;
    for _ in 0..50 {
        match std::fs::OpenOptions::new().read(true).write(true).open(name) {
            Ok(x) => {
                f = Some(x);
                break;
            }
            Err(_) => {
                let w = wide(name);
                unsafe { windows_sys::Win32::System::Pipes::WaitNamedPipeW(w.as_ptr(), 200) };
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
        }
    }
    let Some(mut f) = f else { return fail("busy", i18n::t("かるシートにつなげません（ほかの要求を処理中かもしれません）")) };
    let req = obj(vec![("id", Json::Num(1.0)), ("method", s(method)), ("params", params)]);
    if writeln!(f, "{}", req.dump()).is_err() {
        return fail("failed", i18n::t("送れませんでした"));
    }
    let mut line = String::new();
    if BufReader::new(&mut f).read_line(&mut line).is_err() || line.trim().is_empty() {
        return fail("failed", i18n::t("返事がありません"));
    }
    out(line.trim_end());
    if Json::parse(&line).is_ok_and(|v| v.get("ok") == Some(&Json::Bool(true))) {
        0
    } else {
        1
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// ウィンドウとアプリの状態は 1 つなので、テストを順に走らせる
    fn on_ui_thread(f: impl FnOnce() + Send + 'static) {
        let _g = super::super::TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        std::thread::Builder::new().stack_size(64 << 20).spawn(f).unwrap().join().unwrap();
    }
    fn call(a: &mut App, m: &str, p: &str) -> Result<Json, Json> {
        a.ai_call(m, &Json::parse(p).unwrap())
    }
    /// 毎回まっさらなブックに表を入れて、範囲を選ぶ
    fn fresh(a: &mut App) {
        a.set_book(Book::new());
        call(a, "write", r#"{"target":"A1","values":[["品名","4月","5月"],["りんご",10,12],["みかん",7,9],["ぶどう",3,5]]}"#).unwrap();
        call(a, "select", r#"{"target":"A1:C4"}"#).unwrap();
    }
    /// 選んでいる必要があるものを用意する
    fn prepare(a: &mut App, req: Option<&str>) {
        match req {
            Some("chart") => {
                call(a, "run", r#"{"id":"chart:0"}"#).unwrap();
                a.obj = Some(a.sh().objs.len() - 1);
            }
            Some("shape") => {
                a.demo_shape(0);
                a.obj = Some(a.sh().objs.len() - 1);
            }
            Some("table") => {
                call(a, "run", r#"{"id":"table"}"#).unwrap();
                call(a, "select", r#"{"target":"B2"}"#).unwrap();
            }
            Some("pivot") => {
                let _ = call(a, "run", r#"{"id":"pivot"}"#);
            }
            _ => {}
        }
    }
    /// クリップボードに触れるものは、テストでは実行しない
    const SKIP: &[&str] = &["copy", "cut", "paste", "pastev", "pastesp", "paste▼"];

    /// 英語の画面: 台帳の名前・説明、全コマンドの問い（ダイアログの題名・見出し・選択肢・メッセージ）と結果に日本語が残っていない。
    /// ユーザーのデータ（ここでは英語で入れる）・フォント名・書式の値は除く
    #[test]
    fn english_ui_has_no_japanese() {
        on_ui_thread(|| {
            HEADLESS.with(|h| h.set(true));
            i18n::set_lang(i18n::Lang::En);
            let a = super::super::create(true);
            let data = |a: &mut App| {
                a.set_book(Book::new());
                call(a, "write", r#"{"target":"A1","values":[["Item","Apr","May"],["Apple",10,12],["Orange",7,9],["Grape",3,5]]}"#).unwrap();
                call(a, "select", r#"{"target":"A1:C4"}"#).unwrap();
            };
            data(a);
            // フォント名や書式コードなど、言語によらない値
            const DATA: &[&str] = &[
                "游ゴシック",
                "游明朝",
                "ＭＳ Ｐゴシック",
                "ＭＳ ゴシック",
                "ＭＳ 明朝",
                "ＭＳ Ｐ明朝",
                "メイリオ",
                "BIZ UDPゴシック",
                "BIZ UDゴシック",
                "UD デジタル 教科書体 N-R",
                "日本語",
                "年",
                "月",
                "日",
                "￥",
                "令和",
                "平成",
                "ggge",
            ];
            // id（言語によらない識別子）と、フォント名・記号・ユーザー設定リスト（データ）の選択肢は除く
            fn clean(j: &Json) -> Json {
                match j {
                    Json::Obj(o) => {
                        let data = o.iter().any(|(k, v)| {
                            (k == "name" && matches!(v.as_str(), Some("font" | "choice" | "character")) && o.iter().any(|x| x.0 == "choices" && x.1.dump().contains("Arial")))
                                || (k == "name" && v.as_str() == Some("character"))
                                || (k == "choices" && v.dump().contains("Sun, Mon, Tue"))
                        });
                        Json::Obj(o.iter().filter(|(k, _)| k != "id" && !(data && k == "choices")).map(|(k, v)| (k.clone(), clean(v))).collect())
                    }
                    Json::Arr(v) => Json::Arr(v.iter().map(clean).collect()),
                    x => x.clone(),
                }
            }
            let jp = |j: &Json| -> Option<String> {
                let mut t = clean(j).dump();
                for d in DATA {
                    t = t.replace(d, "");
                }
                // \uXXXX でなく生の文字で出る
                i18n::has_japanese(&t).then_some(t)
            };
            let mut bad = vec![];
            let list = match call(a, "commands", r#"{"args":false}"#).unwrap() {
                Json::Arr(v) => v,
                _ => panic!(),
            };
            for c in &list {
                if let Some(t) = jp(c) {
                    bad.push(format!("commands: {t}"));
                }
            }
            for c in &list {
                let id = c.str("id").unwrap().to_string();
                if SKIP.contains(&id.as_str()) || id == "lang" {
                    continue;
                }
                data(a);
                prepare(a, c.str("requires"));
                let (args, _) = a.ai_probe(&id);
                for x in &args {
                    if let Some(t) = jp(x) {
                        bad.push(format!("{id} args: {t}"));
                    }
                }
                data(a);
                prepare(a, c.str("requires"));
                let r = call(a, "run", &obj(vec![("id", s(&id))]).dump());
                let j = match r {
                    Ok(mut j) => {
                        // state はユーザーのデータ（シート名など）なので除く
                        if let Json::Obj(o) = &mut j {
                            o.retain(|x| x.0 != "state");
                        }
                        j
                    }
                    Err(e) => e,
                };
                if let Some(t) = jp(&j) {
                    bad.push(format!("{id} run: {t}"));
                }
            }
            // メッセージ（エラー）も英語
            let e = call(a, "read", r#"{"target":"NoSuchSheet!A1"}"#).unwrap_err();
            if let Some(t) = jp(&e) {
                bad.push(format!("read error: {t}"));
            }
            i18n::set_lang(i18n::Lang::Ja);
            assert!(bad.is_empty(), "{} 件:\n{}", bad.len(), bad.join("\n"));
        });
    }

    #[test]
    fn every_command_has_args_or_runs_without_them_and_never_opens_ui() {
        on_ui_thread(|| {
            HEADLESS.with(|h| h.set(true));
            let a = super::super::create(true);
            fresh(a);
            let list = match call(a, "commands", "{}").unwrap() {
                Json::Arr(v) => v,
                _ => panic!(),
            };
            assert!(list.len() > 250, "台帳のコマンドが少なすぎる: {}", list.len());
            let mut bad = vec![];
            let mut tally: std::collections::BTreeMap<String, usize> = Default::default();
            for c in &list {
                let id = c.str("id").unwrap().to_string();
                if SKIP.contains(&id.as_str()) {
                    continue;
                }
                fresh(a);
                prepare(a, c.str("requires"));
                // commands と同じ状態で引数を調べ直す（選んでいるものに合わせる）
                let args = a.ai_probe(&id).0;
                let fixed = fixed_args(&id).unwrap_or_default();
                let r = call(a, "run", &obj(vec![("id", s(&id))]).dump());
                let code = r.as_ref().err().and_then(|e| e.str("code")).unwrap_or("ok").to_string();
                eprintln!("{id}\t{code}\t{}", r.as_ref().err().map_or(String::new(), |e| e.str("message").unwrap_or("").replace('\n', " ")));
                *tally.entry(code).or_insert(0) += 1;
                match &r {
                    Ok(_) => {}
                    Err(e) => match e.str("code").unwrap_or("") {
                        "missing_args" => {
                            if args.is_empty() && fixed.is_empty() && c.get("args").and_then(|x| x.as_arr()).is_none_or(|x| x.is_empty()) {
                                bad.push(format!("{id}: 引数が要るのに説明が無い {}", e.dump()));
                            }
                        }
                        "unsupported" | "unsaved_changes" | "invalid_args" | "failed" => {}
                        _ => bad.push(format!("{id}: {}", e.dump())),
                    },
                }
                // AI の実行が終わったら、画面の部品は何も開いていない
                assert!(!active() && !ui_busy(), "{id} の後に AI の状態が残っている");
            }
            eprintln!("{tally:?}");
            assert!(bad.is_empty(), "{}", bad.join("\n"));
            // 実行できたものと、引数を求めたものが十分ある（何もせずに通っていない）
            assert!(tally.get("ok").copied().unwrap_or(0) > 120 && tally.get("missing_args").copied().unwrap_or(0) > 20, "{tally:?}");
        });
    }

    #[test]
    fn modal_hook_panics_in_ai_mode() {
        on_ui_thread(|| {
            CTX.with(|c| *c.borrow_mut() = Some(Ctx::default()));
            let r = std::panic::catch_unwind(|| {
                let _m = modal("テスト");
            });
            CTX.with(|c| *c.borrow_mut() = None);
            assert!(r.is_err());
        });
    }

    #[test]
    fn write_formula_read_save_reopen() {
        on_ui_thread(|| {
            HEADLESS.with(|h| h.set(true));
            let a = super::super::create(true);
            a.set_book(Book::new());
            call(a, "write", r#"{"target":"Sheet1!A1:B3","values":[["数","倍"],[2,3],[4,5]]}"#).unwrap();
            call(a, "write", r##"{"target":"C2:C3","values":"=A2*B2","format":{"bold":true,"fill":"#FFFF00"}}"##).unwrap();
            let r = call(a, "read", r#"{"target":"C2:C3"}"#).unwrap();
            assert_eq!(r.get("values").unwrap().dump(), "[[6],[20]]");
            assert_eq!(r.get("formulas").unwrap().dump(), "[[\"=A2*B2\"],[\"=A3*B3\"]]");
            assert_eq!(r.get("formats").unwrap().as_arr().unwrap()[0].as_arr().unwrap()[0].str("fill"), Some("#FFFF00"));
            // 1 回の write は 1 回の元に戻すで戻る
            call(a, "undo", "{}").unwrap();
            assert_eq!(call(a, "read", r#"{"target":"C2"}"#).unwrap().get("values").unwrap().dump(), "[[null]]");
            call(a, "redo", "{}").unwrap();
            let dir = std::env::temp_dir().join(format!("karusheet-ai-test-{}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            let p = dir.join("売上.xlsx");
            let _ = std::fs::remove_file(&p);
            let ps = p.to_string_lossy().replace('\\', "\\\\");
            call(a, "saveAs", &format!(r#"{{"path":"{ps}"}}"#)).unwrap();
            // 既にあるファイルには overwrite が要る
            let e = call(a, "saveAs", &format!(r#"{{"path":"{ps}"}}"#)).unwrap_err();
            assert_eq!(e.str("code"), Some("missing_args"));
            call(a, "write", r#"{"target":"A2","values":[[100]]}"#).unwrap();
            assert_eq!(call(a, "open", &format!(r#"{{"path":"{ps}"}}"#)).unwrap_err().str("code"), Some("unsaved_changes"));
            call(a, "open", &format!(r#"{{"path":"{ps}","discard":true}}"#)).unwrap();
            let r = call(a, "read", r#"{"target":"A1:C3"}"#).unwrap();
            assert_eq!(r.get("values").unwrap().dump(), "[[\"数\",\"倍\",null],[2,3,6],[4,5,20]]");
            assert_eq!(call(a, "state", "{}").unwrap().get("dirty"), Some(&Json::Bool(false)));
            // ダイアログを使うコマンド: commands が返す項目名で値を渡す
            let args = a.ai_probe("renamesheet").0;
            let name = args.iter().find(|x| x.str("type") == Some("string")).and_then(|x| x.str("name")).unwrap().to_string();
            assert_eq!(name, "sheetName", "args の名前は英語の識別子");
            call(a, "run", &obj(vec![("id", s("renamesheet")), ("args", obj(vec![(&name, s("売上"))]))]).dump()).unwrap();
            assert_eq!(a.sh().name, "売上");
            // メニュー: choice で選ぶ
            call(a, "run", r#"{"id":"insert","args":{"choice":"insrow"}}"#).unwrap();
            let _ = std::fs::remove_dir_all(&dir);
        });
    }
}
