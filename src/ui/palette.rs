//! やりたいこと検索。上の欄に言葉を打つと、合うコマンドを並べて、選ぶと実行する。
use super::dlg::UI_FONT;
use super::gfx::*;
use super::ribbon::{icon_font, items, ACCENT, HOVER, INK, LINE, SUB, TABS, TINT};
use super::*;
use karusheet::i18n;

#[derive(Clone)]
pub struct Cmd {
    pub id: &'static str,
    pub name: String,
    pub tip: &'static str,
    pub glyph: char,
    /// 置いてあるタブ（無ければ usize::MAX）
    pub tab: usize,
}

/// タブに無い、ファイルまわりのコマンド
const EXTRA: &[(&str, &str, char, &str)] = &[
    ("new", "新規", '\u{E8A5}', "空のブック (Ctrl+N)"),
    ("open", "開く", '\u{E8E5}', "ファイルを開く (Ctrl+O)"),
    ("save", "上書き保存", '\u{E74E}', "保存 (Ctrl+S)"),
    ("saveas", "名前を付けて保存", '\u{E792}', "形式を選んで保存 (F12)"),
    ("pdf", "PDF として保存", '\u{EA90}', "PDF ファイルに書き出す"),
    ("undo", "元に戻す", '\u{E7A7}', "Ctrl+Z"),
    ("redo", "やり直し", '\u{E7A6}', "Ctrl+Y"),
    ("full", "アイコン バーの表示", '\u{E740}', "Ctrl+F1"),
    ("outlinesym", "アウトライン記号の表示", '\u{E8FD}', "グループの + − を出す・しまう (Ctrl+8)"),
    ("hideobj", "図形とグラフの表示", '\u{E890}', "図形・グラフ・画像を出す・隠す (Ctrl+6)"),
    ("help", "キー操作の一覧", '\u{E897}', "よく使うキー"),
    ("licenses", "オープンソース ライセンス", '\u{E946}', "このアプリと含まれるソフトウェアのライセンス"),
];
/// メニュー・右クリック・キーからだけ届いていたコマンド。検索と AI からも使えるようにする（分類の番号つき）
#[rustfmt::skip]
const MENU: &[(&str, &str, usize, &str)] = &[
    ("inscells", "セルの挿入", 0, "セルを挿入してずらす (Ctrl++)"), ("insrow", "行の挿入", 0, "シートの行を挿入"), ("inscol", "列の挿入", 0, "シートの列を挿入"),
    ("delcells", "セルの削除", 0, "セルを削除してずらす (Ctrl+-)"), ("delrow", "行の削除", 0, "シートの行を削除"), ("delcol", "列の削除", 0, "シートの列を削除"),
    ("addsheet", "シートの挿入", 0, "新しいシート (Shift+F11)"), ("delsheet", "シートの削除", 0, "今のシートを削除"), ("copysheet", "シートのコピー", 0, "今のシートを複製"),
    ("renamesheet", "シート名の変更", 0, "シートの名前を変える"), ("movesheet", "シートの移動またはコピー", 0, "シートの順番を変える・複製する"), ("tabcolor", "シート見出しの色", 0, "シートの札の色"),
    ("hidesheet", "シートを表示しない", 0, "シートを隠す"), ("showsheet", "シートの再表示", 0, "隠したシートを出す"), ("allsheets", "すべてのシートを選択", 0, "作業グループにする"), ("ungroupsheets", "作業グループの解除", 0, "1 つのシートだけを選ぶ"),
    ("rowh", "行の高さ", 0, "行の高さを数で指定"), ("autorow", "行の高さの自動調整", 0, "中身に合わせる"), ("colw", "列の幅", 0, "列の幅を数で指定"), ("autocol", "列の幅の自動調整", 0, "中身に合わせる"), ("stdw", "既定の列幅", 0, "シートの標準の幅"),
    ("hiderow", "行を表示しない", 0, "行を隠す (Ctrl+9)"), ("showrow", "行の再表示", 0, "隠した行を出す (Ctrl+Shift+9)"), ("hidecol", "列を表示しない", 0, "列を隠す (Ctrl+0)"), ("showcol", "列の再表示", 0, "隠した列を出す (Ctrl+Shift+0)"),
    ("cells", "セルの書式設定", 0, "表示形式・配置・フォント・罫線・塗りつぶし・保護 (Ctrl+1)"),
    ("filldown", "下方向へコピー", 0, "Ctrl+D"), ("fillright", "右方向へコピー", 0, "Ctrl+R"), ("fillup", "上方向へコピー", 0, "上のセルへ"), ("fillleft", "左方向へコピー", 0, "左のセルへ"), ("series", "連続データの作成", 0, "増分と停止値を決めて埋める"),
    ("clearall", "すべてクリア", 0, "値・書式・メモ・リンク"), ("clearf", "書式のクリア", 0, "書式だけ消す"), ("clearc", "数式と値のクリア", 0, "Delete と同じ"), ("clearn", "メモのクリア", 0, "メモだけ消す"), ("clearl", "ハイパーリンクのクリア", 0, "リンクだけ消す"),
    ("pastev", "値の貼り付け", 0, "Ctrl+Shift+V"), ("pastesp", "形式を選択して貼り付け", 0, "値・書式・演算・行列の入れ替えなど"),
    ("find", "検索", 0, "Ctrl+F"), ("findnext", "次を検索", 0, "Shift+F4"), ("replace", "置換", 0, "Ctrl+H"), ("goto", "ジャンプ", 0, "番地や名前へ移動 (Ctrl+G)"), ("special", "条件を選択してジャンプ", 0, "空白・数式・定数・エラーなどを選ぶ"),
    ("borderbox", "外枠", 0, "Ctrl+Shift+6"), ("noborder", "罫線なし", 0, "Ctrl+Shift+7"), ("fdate", "日付の表示形式", 0, "yyyy/m/d (Ctrl+Shift+3)"), ("date", "今日の日付", 0, "Ctrl+;"), ("time", "今の時刻", 0, "Ctrl+:"),
    ("picklist", "ドロップダウン リストから選択", 0, "同じ列の値から選んで入れる"), ("region", "アクティブ セル領域の選択", 0, "Ctrl+Shift+*"), ("all", "すべて選択", 0, "Ctrl+A"), ("corner", "選択範囲の角へ移動", 0, "Ctrl+."),
    ("selprec", "参照元のセルを選択", 3, "Ctrl+["), ("seldep", "参照先のセルを選択", 3, "Ctrl+]"), ("pastename", "名前の貼り付け", 3, "F3"),
    ("fv", "選択したセルの値で絞り込む", 4, "フィルター"), ("fc", "選択したセルの色で絞り込む", 4, "フィルター"), ("tonum", "文字列を数値に変換", 4, "数字の文字列を数にする"), ("quick", "クイック分析", 4, "グラフ・合計・テーブルなど (Ctrl+Q)"),
    ("chartsheet", "新しいシートにグラフ", 1, "F11"),
    ("fbarbig", "数式バーの拡大・縮小", 6, "Ctrl+Shift+U"), ("fz:row", "先頭行の固定", 6, "1 行目を固定"), ("fz:col", "先頭列の固定", 6, "A 列を固定"),
    ("rot:r", "右へ 90 度回転", 8, "図形・画像"), ("rot:l", "左へ 90 度回転", 8, "図形・画像"), ("rot:n", "回転の角度を指定", 8, "図形・画像"), ("rot:0", "回転をなくす", 8, "図形・画像"),
    ("trange", "テーブルを範囲に変換", 9, "テーブルを普通のセルに戻す"),
    ("aipipe", "AI からの操作を受け付ける", 5, "karusheet.exe ai でこのウィンドウを操作できるようにする（この PC の自分だけ）"),
    ("lang", "言語 (Language)", 6, "画面の言語: 日本語 / English / Windows に合わせる"),
    ("prop", "ファイルの情報", usize::MAX, "場所・大きさ・シートの数"), ("close", "閉じる", usize::MAX, "Ctrl+W"),
];
/// 何も打っていないときに出すもの
const FIRST: &[&str] = &["sum", "sort", "filter", "table", "chart:0", "pivot", "cf", "freeze", "findmenu", "pdf"];

/// 漢字の名前を、読みや別の言い方でも探せるように
const YOMI: &[(&str, &str)] = &[
    ("sort", "ならべかえ そーと sort"),
    ("asc", "しょうじゅん ならべかえ ちいさいじゅん"),
    ("desc", "こうじゅん ならべかえ おおきいじゅん"),
    ("filter", "ふぃるたー しぼりこみ"),
    ("sum", "ごうけい さむ たす"),
    ("table", "てーぶる ひょう"),
    ("pivot", "ぴぼっと しゅうけい"),
    ("charts", "ぐらふ ちゃーと"),
    ("chart:0", "ぐらふ たてぼう ぼうぐらふ"),
    ("chart:2", "ぐらふ おれせん"),
    ("chart:4", "ぐらふ えん"),
    ("cf", "じょうけんつきしょしき いろ"),
    ("dv", "にゅうりょくきそく りすと ぷるだうん"),
    ("freeze", "こてい わく"),
    ("split", "ぶんかつ わける"),
    ("rotate", "かいてん まわす"),
    ("findmenu", "けんさく さがす ちかん"),
    ("replace", "ちかん おきかえ"),
    ("preview", "いんさつ ぷれびゅー"),
    ("pdf", "ぴーでぃーえふ"),
    ("licenses", "らいせんす ちょさくけん おーぷんそーす"),
    ("bold", "ふとじ"),
    ("italic", "しゃたい"),
    ("under", "かせん あんだーらいん"),
    ("border", "けいせん わく"),
    ("fill", "ぬりつぶし はいけい いろ"),
    ("color", "もじのいろ"),
    ("merge", "けつごう"),
    ("wrap", "おりかえし"),
    ("cells", "せるのしょしき ひょうじけいしき"),
    ("insrow", "ぎょう そうにゅう"),
    ("inscol", "れつ そうにゅう"),
    ("delrow", "ぎょう さくじょ"),
    ("delcol", "れつ さくじょ"),
    ("dedupe", "じゅうふく さくじょ"),
    ("split", "くぎりいち ぶんかつ"),
    ("flash", "ふらっしゅふぃる"),
    ("subtotal", "しょうけい"),
    ("group", "ぐるーぷ"),
    ("goal", "ごーるしーく"),
    ("image", "がぞう しゃしん"),
    ("shape", "ずけい"),
    ("note", "めも こめんと"),
    ("link", "りんく はいぱーりんく"),
    ("protect", "ほご ろっく"),
    ("zoom", "ずーむ かくだい ばいりつ"),
    ("names", "なまえ"),
    ("fx", "かんすう"),
    ("save", "ほぞん"),
    ("saveas", "なまえをつけてほぞん ほぞん"),
    ("open", "ひらく"),
    ("new", "しんき"),
    ("undo", "もとにもどす"),
    ("redo", "やりなおし"),
];
/// カタカナをひらがなに、英字を小文字にそろえる
fn norm(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            'ァ'..='ヶ' => char::from_u32(c as u32 - 0x60).unwrap_or(c),
            _ => c,
        })
        .collect::<String>()
        .to_lowercase()
}
/// 分類の名前（タブの順）
pub const CAT: &[&str] = &["書式・編集", "挿入", "印刷・ページ", "数式", "データ", "確認・保護", "表示", "グラフ", "図形", "テーブル", "ピボット"];
/// 一覧に一度に出す行数
const ROWS: usize = 12;

pub fn all() -> Vec<Cmd> {
    all_in(i18n::lang())
}
/// ボタンの 2 行の見出しを 1 行に（"Orien-\ntation" → "Orientation"）
fn one_line(s: &str, l: i18n::Lang) -> String {
    s.split('\n').fold(String::new(), |mut o, p| {
        if o.ends_with('-') {
            o.pop();
        } else if !o.is_empty() && l != i18n::Lang::Ja {
            o.push(' ');
        }
        o.push_str(p);
        o
    })
}
/// 指定した言語の名前と説明で、全コマンド（並びは言語によらず同じ）
pub fn all_in(l: i18n::Lang) -> Vec<Cmd> {
    let tr = |s: &'static str| i18n::t_in(l, s);
    let mut v: Vec<Cmd> = vec![];
    for t in 0..TABS.len() {
        for i in items(t).into_iter().flatten() {
            if v.iter().any(|c| c.id == i.id) {
                continue;
            }
            let (label, tip) = (tr(i.label), tr(i.tip));
            let name = if label.is_empty() || i.glyph == '\0' { tip.split(" (").next().unwrap_or(tip).to_string() } else { one_line(label, l) };
            v.push(Cmd { id: i.id, name, tip, glyph: if i.glyph == '\0' { '\u{E8EF}' } else { i.glyph }, tab: t });
        }
    }
    for (id, name, glyph, tip) in EXTRA {
        v.push(Cmd { id, name: tr(name).to_string(), tip: tr(tip), glyph: *glyph, tab: usize::MAX });
    }
    for (id, name, tab, tip) in MENU {
        if !v.iter().any(|c| c.id == *id) {
            v.push(Cmd { id, name: tr(name).to_string(), tip: tr(tip), glyph: '\u{E8EF}', tab: *tab });
        }
    }
    v
}

/// 打った言葉に合うコマンド。名前の頭に合うものを先に出す
/// ctx: 選んでいるものに合う分類 / cat: 分類から辿っているとき
pub fn search(q: &str, ctx: Option<usize>, cat: Option<usize>) -> Vec<Cmd> {
    let mut v = all();
    let q = norm(q.trim());
    if let Some(t) = cat {
        // その分類のコマンドを、タブにある順で
        let ids: Vec<&str> = items(t).into_iter().flatten().map(|i| i.id).collect();
        v.retain(|c| ids.contains(&c.id));
        v.sort_by_key(|c| ids.iter().position(|i| *i == c.id));
        v.dedup_by_key(|c| c.id);
        if q.is_empty() {
            return v;
        }
    } else if q.is_empty() {
        // 選んでいるものに合うもの（無ければよく使うもの）と、分類の入り口
        let mut out: Vec<Cmd> = match ctx {
            Some(t) => items(t).into_iter().flatten().filter_map(|i| v.iter().find(|c| c.id == i.id).cloned()).take(8).collect(),
            None => FIRST.iter().filter_map(|id| v.iter().find(|c| c.id == *id).cloned()).collect(),
        };
        out.extend((0..ribbon::FIXED).map(|t| Cmd { id: "cat", name: karusheet::tf!("{0}のコマンド", i18n::t(CAT[t])), tip: "", glyph: '\u{E8FD}', tab: t }));
        return out;
    }
    let words: Vec<&str> = q.split_whitespace().collect();
    let mut hit: Vec<(u8, usize, Cmd)> = vec![];
    // もう一方の言語の名前でも探せる（英語の画面で「ならべ」、日本語の画面で「sort」）
    let others: Vec<Vec<Cmd>> = i18n::LANGS.iter().filter(|x| x.0 != i18n::lang()).map(|x| all_in(x.0)).collect();
    for (k, c) in v.into_iter().enumerate() {
        let other: String = others.iter().filter_map(|o| o.get(k).filter(|x| x.id == c.id)).map(|x| format!(" {} {}", norm(&x.name), norm(x.tip))).collect();
        let name = norm(&c.name);
        let tab = CAT.get(c.tab).map_or("", |x| i18n::t(x));
        let yomi = YOMI.iter().find(|y| y.0 == c.id).map_or("", |y| y.1);
        let hay = format!("{name} {} {} {} {yomi}{other}", norm(c.tip), norm(tab), c.id);
        if !words.iter().all(|w| hay.contains(w)) {
            continue;
        }
        let rank = if name.starts_with(&q) || yomi.split(' ').next().is_some_and(|y| y.starts_with(&q)) {
            0
        } else if name.contains(&q) || yomi.contains(&q) || other.contains(&q) {
            1
        } else {
            2
        };
        hit.push((rank, k, c));
    }
    hit.sort_by_key(|h| (h.0, h.1));
    hit.into_iter().map(|h| h.2).take(40).collect()
}

impl App {
    /// 検索欄へ移る
    pub fn pal_open(&mut self) {
        if self.ed.is_some() && !self.leave() {
            return;
        }
        unsafe {
            SetFocus(self.cmd);
            SendMessageW(self.cmd, EM_SETSEL, 0, -1);
        }
        self.pal_update();
    }
    pub fn pal_update(&mut self) {
        // 数式バーの入力欄は一覧の上に出てしまうので、開いている間は隠して代わりに描く
        if !self.pal_on && self.fbar {
            unsafe { ShowWindow(self.bar, SW_HIDE) };
        }
        self.pal_on = true;
        let ctx = self.tabs().into_iter().find(|t| *t >= ribbon::FIXED);
        self.pal = search(&get_text(self.cmd), ctx, self.pal_cat);
        self.pal_sel = 0;
        self.redraw();
    }
    pub fn pal_close(&mut self) {
        if !self.pal_on {
            return;
        }
        self.pal_on = false;
        self.pal_cat = None;
        if self.fbar {
            unsafe { ShowWindow(self.bar, SW_SHOWNA) };
        }
        self.pal.clear();
        self.lock = true;
        set_text(self.cmd, "");
        self.lock = false;
        self.redraw();
    }
    /// 候補 k を実行する。置いてあるタブを開いて、場所も分かるようにする
    pub fn pal_run(&mut self, k: usize) {
        let Some(c) = self.pal.get(k).cloned() else { return };
        if c.id == "cat" {
            // 分類の中へ入る
            self.pal_cat = Some(c.tab);
            self.lock = true;
            set_text(self.cmd, "");
            self.lock = false;
            return self.pal_update();
        }
        self.pal_close();
        self.focus();
        if !self.fold && c.tab < TABS.len() && self.tabs().contains(&c.tab) && self.tab != c.tab {
            (self.tab, self.rscroll, self.rib, self.fold) = (c.tab, 0, None, false);
            self.layout();
            self.ribbon();
        }
        self.redraw();
        self.run(c.id);
    }
    /// 検索欄でのキー。扱ったら true
    pub fn pal_key(&mut self, k: u16) -> bool {
        match k {
            VK_DOWN | VK_UP if !self.pal.is_empty() => {
                let n = self.pal.len();
                self.pal_sel = if k == VK_DOWN { (self.pal_sel + 1) % n } else { (self.pal_sel + n - 1) % n };
                self.redraw();
            }
            VK_RETURN => self.pal_run(self.pal_sel),
            // 何も打っていないときの Backspace で、分類から戻る
            VK_BACK if self.pal_cat.is_some() && get_text(self.cmd).is_empty() => {
                self.pal_cat = None;
                self.pal_update();
            }
            VK_ESCAPE | VK_TAB => {
                self.pal_close();
                self.focus();
            }
            _ => return false,
        }
        true
    }
    /// 候補の一覧を、検索欄の下に描く
    pub fn paint_pal(&mut self, g: &G) {
        self.pal_rect = R::default();
        if self.pal.is_empty() || !self.pal_on {
            return;
        }
        let ds = self.s;
        let px = move |v: i32| (v as f32 * ds).round() as i32;
        let lh = px(36);
        let f = font(UI_FONT, px(13));
        let fs = font(UI_FONT, px(11));
        let n = self.pal.len().min(ROWS) as i32;
        let first = self.pal_sel.saturating_sub(ROWS - 1);
        let w = px(420).max(self.lay.find.w);
        let head = px(28);
        let q = r((self.lay.find.right() - w).max(px(4)), self.lay.find.bottom() + px(6), w, head + lh * n + px(8));
        self.pal_rect = q;
        // 影の代わりに薄い縁を重ねる
        g.round(r(q.x - 1, q.y + 1, q.w + 2, q.h + 2), px(10), 0xE6E7EA, 0xE6E7EA);
        g.round(q, px(10), 0xFFFFFF, LINE);
        let empty = get_text(self.cmd).trim().is_empty();
        let ctx = self.tabs().iter().any(|t| *t >= ribbon::FIXED);
        let t = match self.pal_cat {
            Some(c) => karusheet::tf!("{0}  ・ Backspace で戻る", i18n::t(CAT[c])),
            None if !empty => i18n::t("見つかったコマンド").into(),
            None if ctx => i18n::t("選んだものへのアクション・分類").into(),
            None => i18n::t("よく使うもの・分類").into(),
        };
        let t = t.as_str();
        g.text(r(q.x + px(14), q.y + px(4), q.w, head - px(4)), t, &fs, SUB, At::L);
        for (k, c) in self.pal.iter().enumerate().skip(first).take(ROWS) {
            let y = q.y + head + lh * (k - first) as i32;
            let row = r(q.x + px(6), y, q.w - px(12), lh);
            if k == self.pal_sel {
                g.round(row, px(7), TINT, TINT);
            }
            let ic = r(row.x + px(6), y + px(6), lh - px(12), lh - px(12));
            g.round(ic, px(6), if k == self.pal_sel { 0xFFFFFF } else { HOVER }, if k == self.pal_sel { 0xFFFFFF } else { HOVER });
            g.text(ic, &c.glyph.to_string(), &icon_font(px(13)), if k == self.pal_sel { ACCENT } else { INK }, At::C);
            let x = ic.right() + px(10);
            let nw = g.size(&c.name, &f).0;
            g.text(r(x, y, nw + px(4), lh), &c.name, &f, INK, At::L);
            let tab = if c.id == "cat" { i18n::t("分類") } else { CAT.get(c.tab).map_or(i18n::t("ファイル"), |x| i18n::t(x)) };
            let tw = g.size(tab, &fs).0 + px(14);
            let chip = r(row.right() - tw - px(6), y + (lh - px(20)) / 2, tw, px(20));
            g.round(chip, px(10), HOVER, HOVER);
            g.text(chip, tab, &fs, SUB, At::C);
            let tip = if c.tip.starts_with(&c.name) { c.tip[c.name.len()..].trim() } else { c.tip };
            g.text(r(x + nw + px(12), y, chip.x - x - nw - px(18), lh), tip, &fs, SUB, At::L);
        }
    }
    /// 幅が足りずにしまったコマンドの一覧
    pub fn more_menu(&mut self, q: R) {
        let v: Vec<(String, String)> = self.ribbon().hidden.iter().map(|i| (i.id.to_string(), i.tip.to_string())).collect();
        if let Some(id) = self.menu(&v, (q.x, q.bottom())) {
            self.run(&id);
        }
    }
    /// 一覧の上を押したとき。扱ったら true
    pub fn pal_click(&mut self, x: i32, y: i32) -> bool {
        let q = self.pal_rect;
        if !q.has(x, y) {
            return false;
        }
        let lh = self.px(36);
        let k = (y - q.y - self.px(28)).div_euclid(lh) as usize + (self.pal_sel.saturating_sub(ROWS - 1));
        if y - q.y >= self.px(28) && k < self.pal.len() {
            self.pal_run(k);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::search;
    fn ids(q: &str) -> Vec<&'static str> {
        search(q, None, None).into_iter().map(|c| c.id).collect()
    }
    #[test]
    fn finds_by_reading_and_kana() {
        let _g = super::super::TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        assert_eq!(ids("ならべ")[0], "sort");
        assert!(ids("ぐらふ").contains(&"charts"));
        assert!(ids("てーぶる").contains(&"table"));
        assert_eq!(ids("降順")[0], "desc");
        assert!(ids("pdf").contains(&"pdf"));
        assert!(ids("ふぃるたー").contains(&"filter"));
        assert!(ids("zzzz").is_empty());
        let first = ids("");
        assert_eq!(first[0], "sum");
        assert_eq!(first.iter().filter(|i| **i == "cat").count(), 7);
        // 分類の中は、その分類のコマンドだけ
        let data: Vec<_> = search("", None, Some(4)).into_iter().map(|c| c.id).collect();
        assert!(data.contains(&"sort") && !data.contains(&"bold"));
        // 選んだものに合うものが先に出る
        assert_eq!(search("", Some(7), None)[0].id, "ctype");
        // 日本語の画面でも英語の名前で探せる
        assert!(ids("descending").contains(&"desc"));
    }
    #[test]
    fn english_names_and_both_languages_search() {
        use karusheet::i18n;
        let _g = super::super::TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        i18n::set_lang(i18n::Lang::En);
        let sort = super::all().into_iter().find(|c| c.id == "sort").unwrap();
        let ok = !i18n::has_japanese(&sort.name) && ids("sort").contains(&"sort") && ids("ならべ")[0] == "sort" && ids("降順").contains(&"desc");
        let jp: Vec<String> = super::all().into_iter().filter(|c| i18n::has_japanese(&c.name) || i18n::has_japanese(c.tip)).map(|c| c.name).collect();
        i18n::set_lang(i18n::Lang::Ja);
        assert!(ok, "英語の画面での名前・検索");
        assert!(jp.is_empty(), "英語の名前に日本語: {jp:?}");
    }
}
