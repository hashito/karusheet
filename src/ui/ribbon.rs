//! 上部のタブとボタン。並びを表で持ち、配置・描画・当たり判定をまとめて行う。
use super::dlg::UI_FONT;
use super::gfx::*;
use karusheet::i18n;
use karusheet::style::Rgb;

pub struct It {
    pub id: &'static str,
    pub label: &'static str,
    /// 記号フォントの文字。'\0' なら label を文字のまま描く
    pub glyph: char,
    pub tip: &'static str,
    /// 右に ▼ を付けて、別の動作（id + "▼"）にする
    pub split: bool,
    /// 入力欄の幅（フォント名など）
    pub combo: i32,
}
pub enum Col {
    Big(It),
    Rows(&'static [&'static [It]]),
    Sep,
}
const fn it(id: &'static str, label: &'static str, glyph: char, tip: &'static str) -> It {
    It { id, label, glyph, tip, split: false, combo: 0 }
}
const fn sp(id: &'static str, label: &'static str, glyph: char, tip: &'static str) -> It {
    It { id, label, glyph, tip, split: true, combo: 0 }
}
const fn cb(id: &'static str, w: i32, tip: &'static str) -> It {
    It { id, label: "", glyph: '\0', tip, split: false, combo: w }
}
use Col::*;
#[rustfmt::skip]
pub const TABS: &[(&str, &[Col])] = &[
    ("ホーム", &[
        Big(sp("paste", "貼り付け", '\u{E77F}', "貼り付け (Ctrl+V)")),
        Rows(&[&[it("cut", "切り取り", '\u{E8C6}', "切り取り (Ctrl+X)")], &[it("copy", "コピー", '\u{E8C8}', "コピー (Ctrl+C)")], &[it("painter", "書式コピー", '\u{E771}', "書式のコピー/貼り付け（ダブルクリックで連続）")]]),
        Sep,
        Rows(&[
            &[cb("font", 124, "フォント"), cb("size", 50, "フォント サイズ"), it("bigger", "", '\u{E8E8}', "フォント サイズの拡大"), it("smaller", "", '\u{E8E7}', "フォント サイズの縮小")],
            &[it("bold", "", '\u{E8DD}', "太字 (Ctrl+B)"), it("italic", "", '\u{E8DB}', "斜体 (Ctrl+I)"), sp("under", "", '\u{E8DC}', "下線 (Ctrl+U)"), it("strike", "", '\u{EDE0}', "取り消し線 (Ctrl+5)"), sp("border", "", '\u{E80A}', "罫線"), sp("fill", "", '\u{E771}', "塗りつぶしの色"), sp("color", "", '\u{E8D3}', "フォントの色")],
        ]),
        Sep,
        Rows(&[
            &[it("top", "", '\u{E74A}', "上揃え"), it("middle", "", '\u{E738}', "上下中央揃え"), it("bottom", "", '\u{E74B}', "下揃え"), it("rot", "", '\u{E7AD}', "文字の方向"), it("wrap", "折り返し", '\u{E751}', "折り返して全体を表示する")],
            &[it("left", "", '\u{E8E4}', "左揃え"), it("center", "", '\u{E8E3}', "中央揃え"), it("right", "", '\u{E8E2}', "右揃え"), it("outdent", "", '\u{E76B}', "インデントを減らす"), it("indent", "", '\u{E76C}', "インデントを増やす"), sp("merge", "結合", '\u{E799}', "セルを結合して中央揃え")],
        ]),
        Sep,
        Rows(&[
            &[cb("fmt", 118, "表示形式")],
            &[it("yen", "¥", '\0', "通貨表示形式"), it("percent", "%", '\0', "パーセント スタイル"), it("comma", ",", '\0', "桁区切りスタイル"), it("decup", ".00", '\0', "小数点以下の表示桁数を増やす"), it("decdown", ".0", '\0', "小数点以下の表示桁数を減らす")],
        ]),
        Sep,
        Rows(&[&[it("cf", "条件付き書式", '\u{E790}', "条件付き書式")], &[it("table", "テーブル", '\u{E80A}', "テーブルとして書式設定 (Ctrl+T)")], &[it("styles", "セルのスタイル", '\u{E8D2}', "セルのスタイル")]]),
        Sep,
        Rows(&[&[it("insert", "挿入", '\u{E710}', "セル・行・列・シートの挿入")], &[it("delete", "削除", '\u{E738}', "セル・行・列・シートの削除")], &[it("format", "書式", '\u{E713}', "行の高さ・列の幅・表示・保護など")]]),
        Sep,
        Rows(&[&[sp("sum", "オート SUM", '\u{E8EF}', "合計 (Alt+=)")], &[it("fillmenu", "フィル", '\u{E74B}', "下・右へコピー、連続データ")], &[it("clear", "クリア", '\u{E75C}', "書式・内容・メモのクリア")]]),
        Rows(&[&[it("sortmenu", "並べ替えとフィルター", '\u{E71C}', "並べ替えとフィルター")], &[it("findmenu", "検索と選択", '\u{E721}', "検索・置換・ジャンプ")]]),
    ]),
    ("挿入", &[
        Big(it("pivot", "ピボット\nテーブル", '\u{F0E2}', "ピボットテーブルの挿入")), Big(it("table", "テーブル", '\u{E80A}', "テーブルの挿入 (Ctrl+T)")), Sep,
        Big(it("image", "画像", '\u{E8B9}', "画像の挿入")), Big(it("shape", "図形", '\u{E97C}', "図形の挿入")), Big(it("textbox", "テキスト\nボックス", '\u{E8D2}', "テキスト ボックスの挿入")), Sep,
        Big(it("chart:0", "縦棒", '\u{E9D2}', "縦棒グラフ")), Big(it("chart:2", "折れ線", '\u{E9D9}', "折れ線グラフ")), Big(it("chart:4", "円", '\u{EB05}', "円グラフ")), Big(it("charts", "すべての\nグラフ", '\u{E9F9}', "グラフの種類を選んで挿入")), Sep,
        Rows(&[&[it("spark:0", "折れ線スパークライン", '\u{E9D9}', "折れ線スパークライン")], &[it("spark:1", "縦棒スパークライン", '\u{E9D2}', "縦棒スパークライン")], &[it("spark:2", "勝敗スパークライン", '\u{E738}', "勝敗スパークライン")]]), Sep,
        Big(it("link", "リンク", '\u{E71B}', "ハイパーリンク (Ctrl+K)")), Big(it("note", "メモ", '\u{E90A}', "メモの挿入と編集 (Shift+F2)")), Big(it("header", "ヘッダーと\nフッター", '\u{E7C3}', "ヘッダーとフッター")), Big(it("symbol", "記号と\n特殊文字", '\u{ED58}', "記号と特殊文字")),
    ]),
    ("ページ レイアウト", &[
        Big(it("margins", "余白", '\u{E7C3}', "余白")), Big(it("orient", "印刷の\n向き", '\u{E7AD}', "縦向き・横向き")), Big(it("paper", "サイズ", '\u{E8A5}', "用紙サイズ")), Big(it("area", "印刷範囲", '\u{E749}', "印刷範囲の設定・解除")), Big(it("break", "改ページ", '\u{E8A4}', "改ページの挿入・解除")), Big(it("titles", "印刷\nタイトル", '\u{E8FD}', "各ページに繰り返す行と列")), Sep,
        Rows(&[&[it("fitw", "横を1ページに収める", '\u{E740}', "横幅を1ページに合わせる")], &[it("fitp", "全体を1ページに収める", '\u{E9A6}', "シート全体を1ページに合わせる")], &[it("scale", "拡大縮小印刷", '\u{E71E}', "印刷の倍率")]]), Sep,
        Rows(&[&[it("pgrid", "枠線を印刷", '\u{E80A}', "枠線を印刷する")], &[it("phead", "見出しを印刷", '\u{E8FD}', "行列番号を印刷する")]]), Sep,
        Rows(&[&[it("front", "最前面へ移動", '\u{E74A}', "選んだ図形を最前面へ")], &[it("back", "最背面へ移動", '\u{E74B}', "選んだ図形を最背面へ")]]), Sep,
        Big(it("pagesetup", "ページ\n設定", '\u{E713}', "ページ設定")), Big(it("preview", "印刷\nプレビュー", '\u{E749}', "印刷プレビュー (Ctrl+P)")),
    ]),
    ("数式", &[
        Big(it("fx", "関数の\n挿入", '\u{E8EF}', "関数の挿入 (Shift+F3)")), Big(sp("sum", "オート\nSUM", '\u{E948}', "合計 (Alt+=)")), Sep,
        Rows(&[&[it("fn:財務", "財務", '\u{E8C7}', "財務関数")], &[it("fn:論理", "論理", '\u{E9D5}', "論理関数")], &[it("fn:文字列", "文字列操作", '\u{E8D2}', "文字列操作関数")]]),
        Rows(&[&[it("fn:日付/時刻", "日付/時刻", '\u{E787}', "日付/時刻関数")], &[it("fn:検索/行列", "検索/行列", '\u{E721}', "検索/行列関数")], &[it("fn:数学/三角", "数学/三角", '\u{E8EF}', "数学/三角関数")]]),
        Rows(&[&[it("fn:統計", "統計", '\u{E9D2}', "統計関数")], &[it("fn:エンジニアリング", "エンジニアリング", '\u{E90F}', "エンジニアリング関数")], &[it("fn:情報", "情報・その他", '\u{E946}', "情報関数・データベース関数")]]), Sep,
        Big(it("names", "名前の\n管理", '\u{E8EC}', "名前の管理 (Ctrl+F3)")),
        Rows(&[&[it("defname", "名前の定義", '\u{E710}', "名前の定義")], &[it("namesfrom", "選択範囲から作成", '\u{E8FD}', "見出しから名前を作る")]]), Sep,
        Rows(&[&[it("prec", "参照元のトレース", '\u{E72B}', "参照元のトレース")], &[it("dep", "参照先のトレース", '\u{E72A}', "参照先のトレース")], &[it("noarrow", "矢印の削除", '\u{E894}', "トレース矢印の削除")]]),
        Rows(&[&[it("showf", "数式の表示", '\u{E7B3}', "数式の表示 (Ctrl+Shift+@)")], &[it("check", "エラー チェック", '\u{E783}', "エラー チェック")], &[it("evalf", "数式の検証", '\u{E9D9}', "数式を順に計算して見る")]]),
        Big(it("watch", "ウォッチ\nウィンドウ", '\u{E7B3}', "離れたセルの値を見張る")), Sep,
        Rows(&[&[it("calc", "再計算実行", '\u{E72C}', "再計算 (F9)")], &[it("calcopt", "計算方法の設定", '\u{E713}', "自動・手動・反復計算")]]),
    ]),
    ("データ", &[
        Big(it("import", "テキスト/CSV\nから", '\u{E8E5}', "テキスト・CSV の取り込み")), Sep,
        Rows(&[&[it("asc", "昇順", '\u{E74A}', "昇順に並べ替え")], &[it("desc", "降順", '\u{E74B}', "降順に並べ替え")]]),
        Big(it("sort", "並べ替え", '\u{E8CB}', "条件を決めて並べ替え")), Big(it("filter", "フィルター", '\u{E71C}', "フィルター (Ctrl+Shift+L)")),
        Rows(&[&[it("unfilter", "クリア", '\u{E894}', "フィルターの条件をクリア")], &[it("refilter", "再適用", '\u{E72C}', "フィルターを適用し直す")], &[it("advfilter", "詳細設定", '\u{E713}', "条件範囲を使う抽出")]]), Sep,
        Big(it("split", "区切り\n位置", '\u{E8FD}', "1つの列を複数に分ける")),
        Rows(&[&[it("flash", "フラッシュ フィル", '\u{E945}', "例にならって入力 (Ctrl+E)")], &[it("dedupe", "重複の削除", '\u{E74D}', "重複の削除")], &[it("dv", "データの入力規則", '\u{E73E}', "データの入力規則")]]),
        Rows(&[&[it("consolidate", "統合", '\u{E8F1}', "複数の範囲を1つに集計")], &[it("circle", "無効データのマーク", '\u{EA3A}', "入力規則に合わないセルを赤で囲む")]]), Sep,
        Rows(&[&[it("goal", "ゴール シーク", '\u{E7C1}', "結果から入力値を逆算")], &[it("scenario", "シナリオの管理", '\u{E8F1}', "値の組み合わせを切り替え")], &[it("datatable", "データ テーブル", '\u{E80A}', "入力を変えた結果の一覧")]]),
        Big(it("forecast", "予測\nシート", '\u{E9D2}', "時系列の予測")), Sep,
        Rows(&[&[it("group", "グループ化", '\u{E710}', "グループ化 (Alt+Shift+→)")], &[it("ungroup", "グループ解除", '\u{E738}', "グループ解除 (Alt+Shift+←)")], &[it("subtotal", "小計", '\u{E8EF}', "項目ごとに小計を入れる")]]),
        Rows(&[&[it("refresh", "すべて更新", '\u{E72C}', "ピボットテーブルの更新 (Alt+F5)")]]),
    ]),
    ("校閲", &[
        Big(it("stats", "ブックの\n統計情報", '\u{E9D2}', "セルや数式の数")), Big(it("access", "互換性\nチェック", '\u{E9D5}', "保存で失われる機能を調べる")), Sep,
        Big(it("note", "メモの\n編集", '\u{E90A}', "メモの挿入と編集 (Shift+F2)")), Rows(&[&[it("delnote", "メモの削除", '\u{E74D}', "メモの削除")], &[it("prevnote", "前へ", '\u{E72B}', "前のメモ")], &[it("nextnote", "次へ", '\u{E72A}', "次のメモ")]]), Rows(&[&[it("shownotes", "すべてのメモの表示", '\u{E7B3}', "すべてのメモの表示")]]), Sep,
        Big(it("protect", "シートの\n保護", '\u{E72E}', "シートの保護・解除")), Big(it("protectbook", "ブックの\n保護", '\u{E8D7}', "シート構成の保護・解除")), Big(it("lock", "セルの\nロック", '\u{E785}', "保護したときに編集できないセルにする")),
    ]),
    ("表示", &[
        Rows(&[&[it("gridlines", "目盛線", '\u{E80A}', "目盛線の表示")], &[it("headings", "見出し", '\u{E8FD}', "行列番号の表示")], &[it("fbar", "数式バー", '\u{E8EF}', "数式バーの表示")]]),
        Rows(&[&[it("zeros", "ゼロ値", '\u{EA3A}', "0 の値を表示する")], &[it("pagebreaks", "改ページ プレビュー", '\u{E8A4}', "ページの区切りを線で示す")]]), Sep,
        Big(it("zoom", "ズーム", '\u{E71E}', "表示倍率")), Big(it("zoom100", "100%", '\u{E8A3}', "100% 表示")), Big(it("zoomsel", "選択範囲に\n合わせる", '\u{E9A6}', "選択範囲に合わせて拡大")), Sep,
        Big(sp("freeze", "ウィンドウ\n枠の固定", '\u{E718}', "選んだセルの上と左を固定")), Big(it("split", "分割", '\u{E8A1}', "選んだセルの上と左で画面を分け、別々にスクロール")), Big(it("newwin", "新しい\nウィンドウ", '\u{E78B}', "空のブックを別のウィンドウで開く")), Big(it("full", "全画面", '\u{E740}', "リボンをたたむ (Ctrl+F1)")),
    ]),
    ("グラフ", &[
        Big(it("ctype", "種類の\n変更", '\u{E9D2}', "グラフの種類の変更")), Big(it("cdata", "データの\n選択", '\u{E80A}', "系列と項目の範囲")), Big(it("cswap", "行/列の\n切り替え", '\u{E8AB}', "行/列の切り替え")), Sep,
        Big(it("cedit", "グラフの\n書式", '\u{E713}', "タイトル・軸・凡例など")), Big(it("cseries", "系列の\n書式", '\u{E790}', "色・第2軸・近似曲線・複合グラフ")), Sep,
        Rows(&[&[it("clabels", "データ ラベル", '\u{E8EC}', "値の表示")], &[it("clegend", "凡例", '\u{E8FD}', "凡例の表示")], &[it("cgrid", "目盛線", '\u{E80A}', "目盛線の表示")]]), Sep,
        Big(it("cimage", "画像として\n保存", '\u{E74E}', "PNG 画像として保存")), Big(it("cmove", "シートへ\n移動", '\u{E8DE}', "別のシートへ移動")), Big(it("delobj", "削除", '\u{E74D}', "削除 (Delete)")),
    ]),
    ("図形", &[
        Big(it("stext", "文字の\n編集", '\u{E70F}', "図形の中の文字")), Big(it("sfill", "塗り", '\u{E771}', "図形の塗りつぶし")), Big(it("sline", "枠線", '\u{E76D}', "図形の枠線の色")), Big(it("sedit", "サイズと\n書式", '\u{E713}', "大きさ・線の太さ・代替テキスト")), Sep,
        Rows(&[&[it("front", "最前面へ移動", '\u{E74A}', "最前面へ")], &[it("back", "最背面へ移動", '\u{E74B}', "最背面へ")]]), Big(sp("rotate", "回転", '\u{E7AD}', "右へ 90 度（▼で角度の指定）")), Big(it("delobj", "削除", '\u{E74D}', "削除 (Delete)")),
    ]),
    ("テーブル", &[
        Big(it("tname", "テーブル名", '\u{E8EC}', "テーブル名の変更")), Big(it("tresize", "サイズ\n変更", '\u{E740}', "テーブルの範囲の変更")), Big(it("tstyle", "スタイル", '\u{E790}', "テーブル スタイル")), Sep,
        Rows(&[&[it("ttotal", "集計行", '\u{E8EF}', "集計行の表示")], &[it("tband", "縞模様", '\u{E8FD}', "縞模様の表示")], &[it("tfilter", "フィルター ボタン", '\u{E71C}', "フィルター ボタンの表示")]]),
        Rows(&[&[it("tfirst", "最初の列を強調", '\u{E8DD}', "最初の列を太字に")], &[it("tlast", "最後の列を強調", '\u{E8DD}', "最後の列を太字に")]]), Sep,
        Big(it("dedupe", "重複の\n削除", '\u{E74D}', "重複の削除")), Big(it("pivot", "ピボットで\n集計", '\u{F0E2}', "ピボットテーブルで集計")), Big(it("trange", "範囲に\n変換", '\u{E8AB}', "ふつうの範囲に戻す")),
    ]),
    ("ピボット", &[
        Big(it("pfields", "フィールド\nの設定", '\u{E713}', "行・列・値の配置")), Big(it("pfilter", "絞り込み", '\u{E71C}', "表示する項目")), Big(it("pgroup", "日付の\nグループ化", '\u{E787}', "年・四半期・月でまとめる")), Big(it("pcalc", "集計\nフィールド", '\u{E8EF}', "フィールドどうしを計算した値を足す")), Sep,
        Big(it("refresh", "更新", '\u{E72C}', "元のデータから作り直す")), Big(it("pdetail", "明細の\n表示", '\u{E8FD}', "選んだ値のもとになった行")), Big(it("pchart", "ピボット\nグラフ", '\u{E9D2}', "集計結果をグラフにする")), Big(it("pdel", "削除", '\u{E74D}', "ピボットテーブルの削除")),
    ]),
];
/// 先頭からこの数は常に出すタブ
pub const FIXED: usize = 7;
pub const CHART_TAB: usize = 7;
pub const SHAPE_TAB: usize = 8;
pub const TABLE_TAB: usize = 9;
pub const PIVOT_TAB: usize = 10;

/// 差し色（藍）
pub const ACCENT: Rgb = 0x4F5BD5;
/// 差し色のごく薄い地
pub const TINT: Rgb = 0xECEEFB;
/// 文字
pub const INK: Rgb = 0x2B2F36;
/// 控えめな文字
pub const SUB: Rgb = 0x8A9099;
/// 押せるものの上に乗ったとき
pub const HOVER: Rgb = 0xF2F3F5;
/// 区切りの細い線
pub const LINE: Rgb = 0xECEDF0;

/// 入りきらないコマンドをまとめるボタン
pub static MORE: It = it("more", "", '\u{E712}', "その他のコマンド");
/// 幅が足りないとき、先にしまうもの（しまう順）
const LOW: &[&str] =
    &["cut", "copy", "bigger", "smaller", "strike", "top", "bottom", "rot", "outdent", "indent", "decup", "decdown", "comma", "styles", "fillmenu", "middle", "painter", "format", "clear"];

pub struct Btn {
    pub q: R,
    pub it: &'static It,
    /// ▼ の部分
    pub drop: R,
}
pub struct Ribbon {
    pub btns: Vec<Btn>,
    seps: Vec<i32>,
    pub width: i32,
    pub tabs: Vec<(R, usize)>,
    /// 幅が足りずに「…」へしまったもの
    pub hidden: Vec<&'static It>,
}
pub fn icon_font(px: i32) -> Font {
    thread_local!(static N: &'static str = {
        // Windows 11 は Fluent、10 は MDL2
        let p = std::env::var("WINDIR").unwrap_or("C:\\Windows".into()) + "\\Fonts\\SegoeIcons.ttf";
        if std::path::Path::new(&p).exists() { "Segoe Fluent Icons" } else { "Segoe MDL2 Assets" }
    });
    font(N.with(|n| *n), px)
}
/// タブにある順の、すべてのボタン（区切りは None）
pub fn items(tab: usize) -> Vec<Option<&'static It>> {
    let mut v = vec![];
    for c in TABS[tab].1 {
        match c {
            Sep => v.push(None),
            Big(i) => v.push(Some(i)),
            Rows(rows) => v.extend(rows.iter().flat_map(|r| r.iter()).map(Some)),
        }
    }
    v
}
impl Ribbon {
    /// tabs: 出すタブ / cur: 開いているタブ / y: ボタンの行の上端 / room: 使える幅
    pub fn layout(g: &G, s: f32, tabs: &[usize], cur: usize, x0: i32, y: i32, h: i32, room: i32) -> Ribbon {
        let px = |v: i32| (v as f32 * s).round() as i32;
        let f = font(UI_FONT, px(13)).bold();
        let ft = font(UI_FONT, px(13));
        let mut t = vec![];
        let mut x = x0;
        for i in tabs {
            let w = g.size(i18n::t(TABS[*i].0), &ft).0 + px(22);
            t.push((r(x, px(8), w, y - px(16)), *i));
            x += w + px(2);
        }
        let bw = px(32);
        let wd = |i: &It| {
            if i.combo > 0 {
                px(i.combo)
            } else if i.glyph == '\0' {
                g.size(i18n::t(i.label), &f).0 + px(16)
            } else {
                bw + if i.split { px(12) } else { 0 }
            }
        };
        let mut all = items(cur);
        let width = |v: &[Option<&It>]| v.iter().map(|i| i.map_or(px(13), |i| wd(i) + px(1))).sum::<i32>();
        let avail = room - px(16) - bw - px(8);
        let mut hidden: Vec<&'static It> = vec![];
        // 優先度の低いものから、次に後ろからしまう
        for id in LOW {
            if width(&all) <= avail {
                break;
            }
            if let Some(k) = all.iter().position(|i| i.is_some_and(|i| i.id == *id)) {
                hidden.push(all.remove(k).unwrap());
            }
        }
        while width(&all) > avail && !all.is_empty() {
            if let Some(i) = all.pop().unwrap() {
                hidden.push(i);
            }
        }
        // 区切りが続いたり端に残ったりしないように
        let mut v: Vec<Option<&'static It>> = vec![];
        for i in all {
            if i.is_none() && v.last().is_none_or(|l| l.is_none()) {
                continue;
            }
            v.push(i);
        }
        while v.last().is_some_and(|l| l.is_none()) {
            v.pop();
        }
        let order = items(cur);
        hidden.sort_by_key(|i| order.iter().position(|o| o.is_some_and(|o| std::ptr::eq(o, *i))));
        let mut b = vec![];
        let mut seps = vec![];
        let mut x = px(12);
        let (top, hh) = (y + (h - px(32)) / 2, px(32));
        for i in v {
            match i {
                None => {
                    seps.push(x + px(6));
                    x += px(13);
                }
                Some(i) => {
                    let w = wd(i);
                    let q = r(x, top, w, hh);
                    let drop = if i.split { r(q.right() - px(13), top, px(13), hh) } else { R::default() };
                    b.push(Btn { q, it: i, drop });
                    x += w + px(1);
                }
            }
        }
        if !hidden.is_empty() {
            b.push(Btn { q: r(x + px(6), top, bw, hh), it: &MORE, drop: R::default() });
            x += bw + px(6);
        }
        Ribbon { btns: b, seps, width: x, tabs: t, hidden }
    }
    #[allow(clippy::too_many_arguments)]
    pub fn paint(&self, g: &G, s: f32, cur: usize, y: i32, h: i32, hot: Option<&str>, on: &dyn Fn(&str) -> bool, text: &dyn Fn(&str) -> String, bar: &dyn Fn(&str) -> Option<Rgb>) {
        let px = |v: i32| (v as f32 * s).round() as i32;
        let f = font(UI_FONT, px(12));
        let ft = font(UI_FONT, px(13));
        for (q, i) in &self.tabs {
            let sel = *i == cur && h > 0;
            if sel {
                g.round(*q, q.h / 2, TINT, TINT);
            } else if hot == Some(TABS[*i].0) {
                g.round(*q, q.h / 2, HOVER, HOVER);
            }
            g.text(*q, i18n::t(TABS[*i].0), &if sel { ft.clone().bold() } else { ft.clone() }, if sel || *i >= FIXED { ACCENT } else { INK }, At::C);
        }
        if h == 0 {
            return;
        }
        for x in &self.seps {
            g.fill(r(*x, y + h / 2 - px(8), 1, px(16)), LINE);
        }
        let gi = icon_font(px(15));
        for b in &self.btns {
            let i = b.it;
            let q = b.q;
            let hover = hot.is_some_and(|h| h.trim_end_matches('▼') == i.id);
            if i.combo > 0 {
                let q = r(q.x, q.y + px(2), q.w, q.h - px(4));
                g.round(q, px(6), if hover { 0xE9EAED } else { HOVER }, if hover { 0xE9EAED } else { HOVER });
                g.text(r(q.x + px(9), q.y, q.w - px(24), q.h), &text(i.id), &f, INK, At::L);
                g.text(r(q.right() - px(18), q.y, px(12), q.h), "\u{E70D}", &icon_font(px(8)), SUB, At::C);
                continue;
            }
            if on(i.id) {
                g.round(q, px(6), TINT, TINT);
            } else if hover {
                g.round(q, px(6), HOVER, HOVER);
            }
            if hover && i.split && hot.is_some_and(|h| h.ends_with('▼')) {
                g.round(b.drop, px(6), 0xE4E6EA, 0xE4E6EA);
            }
            let ink = if on(i.id) { ACCENT } else { INK };
            let w = q.w - if i.split { px(12) } else { 0 };
            if i.glyph == '\0' {
                g.text(r(q.x, q.y, w, q.h), i18n::t(i.label), &font(UI_FONT, px(13)).bold(), ink, At::C);
            } else {
                let up = if bar(i.id).is_some() { px(3) } else { 0 };
                g.text(r(q.x, q.y - up, w, q.h), &i.glyph.to_string(), &gi, ink, At::C);
                if let Some(c) = bar(i.id) {
                    g.round(r(q.x + (w - px(16)) / 2, q.bottom() - px(8), px(16), px(3)), px(1), c, if c == 0xFFFFFF { 0xD0D0D0 } else { c });
                }
            }
            if i.split {
                g.text(b.drop, "\u{E70D}", &icon_font(px(7)), SUB, At::C);
            }
        }
    }
    /// 当たったボタン。▼ の上なら末尾に ▼ を付けて返す
    pub fn hit(&self, x: i32, y: i32) -> Option<(String, &'static It, R)> {
        let b = self.btns.iter().find(|b| b.q.has(x, y))?;
        let d = b.it.split && b.drop.has(x, y);
        Some((format!("{}{}", b.it.id, if d { "▼" } else { "" }), b.it, b.q))
    }
    pub fn rect(&self, id: &str) -> Option<R> {
        self.btns.iter().find(|b| b.it.id == id).map(|b| b.q)
    }
}
