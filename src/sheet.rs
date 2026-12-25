//! シートのデータ構造。
//! セルは「列 → 256行ごとの塊」に分けて持ち、塊は Rc で共有する。
//! 元に戻す用の控えは Rc の複製だけで済み、変更した塊だけが複製される。
use crate::formula::{Expr, Formula};
use crate::style::Rgb;
use crate::value::*;
use std::collections::BTreeMap;
use std::rc::Rc;

#[derive(Clone, Debug, Default)]
pub struct Cell {
    pub v: Value,
    pub f: Option<Rc<Formula>>,
    pub s: u32,
    pub(crate) off: u8,
    /// 他のセルの数式があふれて入った値
    pub spill: bool,
}
impl Cell {
    /// 利用者が入れた内容があるか
    pub fn has_content(&self) -> bool {
        self.f.is_some() || (!self.spill && !matches!(self.v, Value::Empty))
    }
}
type Chunk = Vec<Cell>;
pub type Col = BTreeMap<u32, Rc<Chunk>>;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RowInfo {
    /// ポイント。None は自動
    pub height: Option<f32>,
    pub hidden: bool,
    pub filtered: bool,
    pub level: u8,
    pub collapsed: bool,
    pub style: u32,
    /// 高さを手で決めた
    pub custom: bool,
}
impl RowInfo {
    pub fn off(&self) -> bool {
        self.hidden || self.filtered
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ColInfo {
    /// 文字数。None は標準幅
    pub width: Option<f32>,
    /// 中身に合わせて自動で決めた幅（長い数値が入れば広げてよい）
    pub auto: bool,
    pub hidden: bool,
    pub level: u8,
    pub collapsed: bool,
    pub style: u32,
}

// ───────── 条件付き書式・入力規則 ─────────
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Dxf {
    pub color: Option<Rgb>,
    pub fill: Option<Rgb>,
    pub bold: Option<bool>,
    pub italic: Option<bool>,
    pub strike: Option<bool>,
    pub under: Option<bool>,
    pub border: Option<Rgb>,
    pub fmt: Option<Rc<str>>,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Cfvo {
    Min,
    Max,
    Num(f64),
    Percent(f64),
    Percentile(f64),
    Formula(Rc<Formula>),
}
#[derive(Clone, Debug, PartialEq)]
pub enum Rule {
    /// 演算子は OPS の番号
    CellIs(u8, Rc<Formula>, Option<Rc<Formula>>),
    Expr(Rc<Formula>),
    /// 0含む 1含まない 2始まる 3終わる
    Text(u8, String),
    /// TIME_PERIODS の番号
    Time(u8),
    Top {
        n: u32,
        pct: bool,
        bottom: bool,
    },
    Avg {
        below: bool,
        equal: bool,
    },
    Dup(bool),
    Blanks(bool),
    Errors(bool),
    Scale(Vec<(Cfvo, Rgb)>),
    Bar {
        min: Cfvo,
        max: Cfvo,
        color: Rgb,
        solid: bool,
        only: bool,
    },
    Icons {
        set: u8,
        th: Vec<Cfvo>,
        reverse: bool,
        only: bool,
    },
}
pub const OPS: [&str; 8] = ["between", "notBetween", "equal", "notEqual", "greaterThan", "lessThan", "greaterThanOrEqual", "lessThanOrEqual"];
pub const OPS_JA: [&str; 8] = ["次の値の間", "次の値の間以外", "次の値に等しい", "次の値に等しくない", "次の値より大きい", "次の値より小さい", "次の値以上", "次の値以下"];
pub const TIME_PERIODS: [&str; 10] = ["yesterday", "today", "tomorrow", "last7Days", "lastWeek", "thisWeek", "nextWeek", "lastMonth", "thisMonth", "nextMonth"];
pub const TIME_JA: [&str; 10] = ["昨日", "今日", "明日", "過去7日間", "先週", "今週", "来週", "先月", "今月", "来月"];
pub const ICONS: [&str; 17] = [
    "3Arrows",
    "3ArrowsGray",
    "3Flags",
    "3TrafficLights1",
    "3TrafficLights2",
    "3Signs",
    "3Symbols",
    "3Symbols2",
    "4Arrows",
    "4ArrowsGray",
    "4RedToBlack",
    "4Rating",
    "4TrafficLights",
    "5Arrows",
    "5ArrowsGray",
    "5Rating",
    "5Quarters",
];
#[derive(Clone, Debug, PartialEq)]
pub struct CondFmt {
    pub ranges: Vec<Range>,
    pub rule: Rule,
    pub dxf: Dxf,
    pub stop: bool,
}
#[derive(Clone, Debug, Default)]
pub struct Validation {
    pub ranges: Vec<Range>,
    /// 0すべて 1整数 2小数 3リスト 4日付 5時刻 6文字列長 7ユーザー設定
    pub kind: u8,
    pub op: u8,
    pub f1: Option<Rc<Formula>>,
    pub f2: Option<Rc<Formula>>,
    pub blank: bool,
    pub dropdown: bool,
    pub prompt: (String, String),
    pub error: (String, String),
    pub show_prompt: bool,
    pub show_error: bool,
    /// 0停止 1注意 2情報
    pub err_style: u8,
}
pub const DV_KINDS: [&str; 8] = ["none", "whole", "decimal", "list", "date", "time", "textLength", "custom"];

// ───────── 図形・グラフ ─────────
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum CK {
    #[default]
    Column,
    Bar,
    Line,
    Area,
    Pie,
    Doughnut,
    Scatter,
    Bubble,
    Radar,
    Stock,
    Histogram,
    Pareto,
    Waterfall,
    Funnel,
    Treemap,
    Sunburst,
    BoxWhisker,
}
impl CK {
    pub const ALL: [(CK, &'static str); 17] = [
        (CK::Column, "縦棒"),
        (CK::Bar, "横棒"),
        (CK::Line, "折れ線"),
        (CK::Area, "面"),
        (CK::Pie, "円"),
        (CK::Doughnut, "ドーナツ"),
        (CK::Scatter, "散布図"),
        (CK::Bubble, "バブル"),
        (CK::Radar, "レーダー"),
        (CK::Stock, "株価"),
        (CK::Histogram, "ヒストグラム"),
        (CK::Pareto, "パレート図"),
        (CK::Waterfall, "ウォーターフォール"),
        (CK::Funnel, "じょうご"),
        (CK::Treemap, "ツリーマップ"),
        (CK::Sunburst, "サンバースト"),
        (CK::BoxWhisker, "箱ひげ図"),
    ];
    /// Excel 2016 以降の新形式（chartEx）で保存する種類
    pub fn is_ex(self) -> bool {
        matches!(self, CK::Histogram | CK::Pareto | CK::Waterfall | CK::Funnel | CK::Treemap | CK::Sunburst | CK::BoxWhisker)
    }
}
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Src {
    #[default]
    None,
    Ref(Range),
    Text(String),
}
#[derive(Clone, Debug, Default)]
pub struct Series {
    pub name: Src,
    pub cats: Src,
    pub vals: Src,
    pub sizes: Src,
    pub color: Option<Rgb>,
    /// 複合グラフでの種類
    pub kind: Option<CK>,
    pub secondary: bool,
    /// 0なし 1線形 2指数 3対数 4多項式 5累乗 6移動平均
    pub trend: u8,
}
#[derive(Clone, Debug)]
pub struct Chart {
    pub kind: CK,
    /// 0なし 1積み上げ 2 100%積み上げ
    pub stack: u8,
    pub title: String,
    pub xtitle: String,
    pub ytitle: String,
    /// 0なし 1右 2下 3上 4左
    pub legend: u8,
    pub labels: bool,
    pub grid: bool,
    pub markers: bool,
    pub lines: bool,
    pub smooth: bool,
    pub filled: bool,
    pub log: bool,
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub series: Vec<Series>,
}
impl Default for Chart {
    fn default() -> Self {
        Chart {
            kind: CK::Column,
            stack: 0,
            title: String::new(),
            xtitle: String::new(),
            ytitle: String::new(),
            legend: 2,
            labels: false,
            grid: true,
            markers: false,
            lines: true,
            smooth: false,
            filled: false,
            log: false,
            min: None,
            max: None,
            series: vec![],
        }
    }
}
/// 図形の形と xlsx での名前
pub const SHAPES: [(&str, &str); 12] = [
    ("rect", "四角形"),
    ("roundRect", "角丸四角形"),
    ("ellipse", "楕円"),
    ("triangle", "三角形"),
    ("diamond", "ひし形"),
    ("line", "直線"),
    ("rightArrow", "右矢印"),
    ("leftArrow", "左矢印"),
    ("star5", "星"),
    ("hexagon", "六角形"),
    ("wedgeRectCallout", "吹き出し"),
    ("textBox", "テキスト ボックス"),
];
#[derive(Clone, Debug)]
pub struct Shape {
    pub geom: u8,
    pub fill: Option<Rgb>,
    pub line: Option<Rgb>,
    pub width: f32,
    pub text: String,
    pub size: u32,
    pub color: Rgb,
}
#[derive(Clone, Debug)]
pub enum ObjKind {
    Chart(Chart),
    Image(Rc<Vec<u8>>, &'static str),
    Shape(Shape),
}
/// 左上のセルとずれ（px, 100%時）、大きさ
#[derive(Clone, Debug)]
pub struct Obj {
    pub r: u32,
    pub c: u16,
    pub dx: f32,
    pub dy: f32,
    pub w: f32,
    pub h: f32,
    pub kind: ObjKind,
    pub alt: String,
    /// 回転（度、時計回り）。図形と画像だけ
    pub rot: f32,
}
#[derive(Clone, Debug)]
pub struct Spark {
    pub r: u32,
    pub c: u16,
    pub src: Range,
    /// 0折れ線 1縦棒 2勝敗
    pub kind: u8,
    pub color: Rgb,
    pub markers: bool,
}

// ───────── フィルター・テーブル・ピボット ─────────
#[derive(Clone, Debug, PartialEq)]
pub enum FilterCol {
    Values(Vec<String>, bool),
    /// (演算子, 値) の組。and で結ぶか
    Custom(Vec<(u8, String)>, bool),
    Top(f64, bool, bool),
    /// 平均より上 / 下
    Avg(bool),
    /// 色, 塗りつぶしか文字か
    Color(Rgb, bool),
}
#[derive(Clone, Debug, PartialEq)]
pub struct AutoFilter {
    pub range: Range,
    pub cols: BTreeMap<u16, FilterCol>,
}
#[derive(Clone, Debug, Default)]
pub struct TCol {
    pub name: Rc<str>,
    /// SUBTOTAL の種類（0=なし, 1平均 2個数 3数値 4最大 5最小 6標準偏差 7合計 8分散）
    pub total: u8,
    pub label: String,
    pub calc: Option<Rc<Formula>>,
}
pub const TOTAL_FN: [&str; 9] = ["none", "average", "count", "countNums", "max", "min", "stdDev", "sum", "var"];
#[derive(Clone, Debug)]
pub struct Table {
    pub id: u32,
    pub name: Rc<str>,
    pub range: Range,
    pub header: bool,
    pub totals: bool,
    pub cols: Vec<TCol>,
    pub style: String,
    pub banded: bool,
    pub first_col: bool,
    pub last_col: bool,
    pub filter: Option<AutoFilter>,
}
impl Table {
    pub fn data(&self) -> Range {
        let mut r = self.range;
        r.r1 += self.header as u32;
        r.r2 = r.r2.saturating_sub(self.totals as u32).max(r.r1);
        r
    }
    /// 見出しの基調色
    pub fn color(&self) -> Rgb {
        const C: [Rgb; 7] = [0x000000, 0x4472C4, 0xED7D31, 0xA5A5A5, 0xFFC000, 0x5B9BD5, 0x70AD47];
        let n: usize = self.style.trim_start_matches(|c: char| !c.is_ascii_digit()).parse().unwrap_or(2);
        C[(n.max(1) - 1) % 7]
    }
}
pub const AGG: [&str; 11] = ["合計", "個数", "平均", "最大", "最小", "積", "数値の個数", "標本標準偏差", "標準偏差", "標本分散", "分散"];
#[derive(Clone, Debug)]
pub struct Pivot {
    pub name: String,
    pub src: Range,
    pub at: (u32, u16),
    pub rows: Vec<usize>,
    pub cols: Vec<usize>,
    /// (列, 集計方法, 計算の種類 0なし 1総計に対する比率 2行 3列)
    pub vals: Vec<(usize, u8, u8)>,
    pub filters: Vec<(usize, Option<Vec<String>>)>,
    pub out: Option<Range>,
    /// 日付をまとめる単位（列 → 1年 2四半期 3月）
    pub group: BTreeMap<usize, u8>,
    /// 集計フィールド（名前, 式 例: =売上/数量）。値の番号は元の列の数の後ろに続く
    pub calc: Vec<(String, String)>,
}

#[derive(Clone, Debug)]
pub struct PageSetup {
    pub paper: u16,
    pub landscape: bool,
    pub scale: u16,
    pub fit: Option<(u16, u16)>,
    /// 左 右 上 下 ヘッダー フッター（インチ）
    pub margins: [f32; 6],
    pub center_h: bool,
    pub center_v: bool,
    pub header: String,
    pub footer: String,
    pub area: Option<Range>,
    pub title_rows: Option<(u32, u32)>,
    pub title_cols: Option<(u16, u16)>,
    pub grid: bool,
    pub headings: bool,
    pub row_breaks: Vec<u32>,
    pub col_breaks: Vec<u16>,
}
impl Default for PageSetup {
    fn default() -> Self {
        PageSetup {
            paper: 9,
            landscape: false,
            scale: 100,
            fit: None,
            margins: [0.7, 0.7, 0.75, 0.75, 0.3, 0.3],
            center_h: false,
            center_v: false,
            header: String::new(),
            footer: String::new(),
            area: None,
            title_rows: None,
            title_cols: None,
            grid: false,
            headings: false,
            row_breaks: vec![],
            col_breaks: vec![],
        }
    }
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Protect {
    pub on: bool,
    /// xlsx の属性（hashValue など）をそのまま持つ
    pub attrs: Vec<(String, String)>,
}
/// What-If のデータ テーブル。g の左端と上端が入力値、左上（1 変数では上端の行か左端の列）が式。
/// 入力が変わるたびに計算し直す
#[derive(Clone, Debug, PartialEq)]
pub struct DataTable {
    pub g: Range,
    pub row_in: Option<(u32, u16)>,
    pub col_in: Option<(u32, u16)>,
}
#[derive(Clone, Debug)]
pub struct Scenario {
    pub name: String,
    pub cells: Vec<(u32, u16, String)>,
}
#[derive(Clone, Debug, Default)]
pub struct Note {
    pub author: String,
    pub text: String,
    pub show: bool,
}

#[derive(Clone, Debug)]
pub struct Sheet {
    pub id: u16,
    pub name: String,
    pub cols: Vec<Rc<Col>>,
    pub rows: Rc<BTreeMap<u32, RowInfo>>,
    pub colinfo: Rc<BTreeMap<u16, ColInfo>>,
    pub def_h: f32,
    pub def_w: f32,
    pub merges: Rc<Vec<Range>>,
    pub cf: Rc<Vec<CondFmt>>,
    pub dv: Rc<Vec<Validation>>,
    pub links: Rc<BTreeMap<(u32, u16), String>>,
    pub notes: Rc<BTreeMap<(u32, u16), Note>>,
    pub objs: Vec<Rc<Obj>>,
    pub sparks: Rc<Vec<Spark>>,
    pub tables: Vec<Rc<Table>>,
    pub pivots: Vec<Rc<Pivot>>,
    pub scenarios: Rc<Vec<Scenario>>,
    pub dtables: Rc<Vec<DataTable>>,
    pub filter: Option<AutoFilter>,
    pub spills: BTreeMap<(u32, u16), (u32, u16)>,
    /// 固定する行数・列数
    pub freeze: (u32, u16),
    pub zoom: u16,
    pub grid: bool,
    pub heads: bool,
    pub formulas: bool,
    pub zeros: bool,
    pub tab: Option<Rgb>,
    /// 0表示 1非表示 2完全非表示
    pub state: u8,
    pub protect: Protect,
    pub page: Rc<PageSetup>,
    /// 開いたときのカーソルと左上
    pub cur: Range,
    pub top: (u32, u16),
    /// 集計行が明細の下・右か
    pub sum_below: bool,
    pub sum_right: bool,
}

impl Sheet {
    pub fn new(id: u16, name: &str) -> Sheet {
        Sheet {
            id,
            name: name.into(),
            cols: vec![],
            rows: Default::default(),
            colinfo: Default::default(),
            def_h: 18.75,
            def_w: 8.38,
            merges: Default::default(),
            cf: Default::default(),
            dv: Default::default(),
            links: Default::default(),
            notes: Default::default(),
            objs: vec![],
            sparks: Default::default(),
            tables: vec![],
            pivots: vec![],
            scenarios: Default::default(),
            dtables: Default::default(),
            filter: None,
            spills: Default::default(),
            freeze: (0, 0),
            zoom: 100,
            grid: true,
            heads: true,
            formulas: false,
            zeros: true,
            tab: None,
            state: 0,
            protect: Default::default(),
            page: Default::default(),
            cur: Range::cell(id, 0, 0),
            top: (0, 0),
            sum_below: true,
            sum_right: true,
        }
    }
    /// 100% 表示での列幅（px）
    pub fn col_px(&self, c: u16) -> f32 {
        match self.colinfo.get(&c) {
            Some(i) if i.hidden => 0.0,
            i => width_px(i.and_then(|i| i.width).unwrap_or(self.def_w)),
        }
    }
    pub fn row_px(&self, r: u32) -> f32 {
        match self.rows.get(&r) {
            Some(i) if i.off() => 0.0,
            i => (i.and_then(|i| i.height).unwrap_or(self.def_h) * 4.0 / 3.0).round(),
        }
    }
    pub fn get(&self, r: u32, c: u16) -> Option<&Cell> {
        let ch = self.cols.get(c as usize)?.get(&(r >> 8))?;
        let o = (r & 255) as u8;
        // 詰まった塊なら添字で直接当たる
        if let Some(x) = ch.get(o as usize) {
            if x.off == o {
                return Some(x);
            }
        }
        ch.binary_search_by_key(&o, |x| x.off).ok().map(|i| &ch[i])
    }
    pub fn val(&self, r: u32, c: u16) -> Value {
        self.get(r, c).map_or(Value::Empty, |x| x.v.clone())
    }
    pub fn cell_mut(&mut self, r: u32, c: u16) -> &mut Cell {
        while self.cols.len() <= c as usize {
            self.cols.push(Default::default());
        }
        let ch = Rc::make_mut(Rc::make_mut(&mut self.cols[c as usize]).entry(r >> 8).or_default());
        let o = (r & 255) as u8;
        let i = match ch.last() {
            Some(l) if l.off < o => Err(ch.len()),
            None => Err(0),
            _ => ch.binary_search_by_key(&o, |x| x.off),
        };
        match i {
            Ok(i) => &mut ch[i],
            Err(i) => {
                ch.insert(i, Cell { off: o, ..Default::default() });
                &mut ch[i]
            }
        }
    }
    pub fn put(&mut self, r: u32, c: u16, mut x: Cell) {
        let d = self.cell_mut(r, c);
        x.off = d.off;
        *d = x;
    }
    pub fn remove(&mut self, r: u32, c: u16) -> Option<Cell> {
        self.get(r, c)?;
        let col = Rc::make_mut(&mut self.cols[c as usize]);
        let ch = Rc::make_mut(col.get_mut(&(r >> 8))?);
        let i = ch.binary_search_by_key(&((r & 255) as u8), |x| x.off).ok()?;
        let x = ch.remove(i);
        if ch.is_empty() {
            col.remove(&(r >> 8));
        }
        Some(x)
    }
    /// 列の中のセルを上から順に
    pub fn col_iter(&self, c: u16, r1: u32, r2: u32) -> impl DoubleEndedIterator<Item = (u32, &Cell)> {
        let col: &Col = match self.cols.get(c as usize) {
            Some(x) => x,
            None => empty_col(),
        };
        col.range(r1 >> 8..=(r2 >> 8).max(r1 >> 8)).flat_map(|(k, ch)| ch.iter().map(move |x| ((k << 8) | x.off as u32, x))).filter(move |(r, _)| *r >= r1 && *r <= r2)
    }
    /// 範囲内のセル（列ごと・行順）
    pub fn iter(&self, g: Range) -> impl Iterator<Item = (u32, u16, &Cell)> {
        let end = (g.c2 as usize + 1).min(self.cols.len());
        (g.c1 as usize..end.max(g.c1 as usize)).flat_map(move |c| self.col_iter(c as u16, g.r1, g.r2).map(move |(r, x)| (r, c as u16, x)))
    }
    pub fn all(&self) -> Range {
        Range { sheet: self.id, r1: 0, c1: 0, r2: MAX_ROW, c2: MAX_COL }
    }
    /// 使っている最後の行と列（書式だけのセルも含む）
    pub fn used(&self) -> Option<(u32, u16)> {
        let mut m: Option<(u32, u16)> = None;
        for (c, col) in self.cols.iter().enumerate() {
            if let Some((k, ch)) = col.last_key_value() {
                let r = (k << 8) | ch.last().map_or(0, |x| x.off as u32);
                m = Some((m.map_or(0, |x| x.0).max(r), c as u16));
            }
        }
        m
    }
    /// 値のあるセルだけの最後の行と列
    pub fn used_content(&self) -> Option<(u32, u16)> {
        let mut m: Option<(u32, u16)> = None;
        for c in 0..self.cols.len() as u16 {
            if let Some((r, _)) = self.col_iter(c, 0, MAX_ROW).rev().find(|(_, x)| x.f.is_some() || !x.v.is_empty()) {
                m = Some((m.map_or(0, |x| x.0).max(r), c));
            }
        }
        m
    }
    pub fn style_at(&self, r: u32, c: u16) -> u32 {
        if let Some(x) = self.get(r, c) {
            return x.s;
        }
        match self.rows.get(&r) {
            Some(i) if i.style > 0 => i.style,
            _ => self.colinfo.get(&c).map_or(0, |i| i.style),
        }
    }
    pub fn row_hidden(&self, r: u32) -> bool {
        self.rows.get(&r).is_some_and(|i| i.off())
    }
    pub fn col_hidden(&self, c: u16) -> bool {
        self.colinfo.get(&c).is_some_and(|i| i.hidden)
    }
    pub fn row_mut(&mut self, r: u32) -> &mut RowInfo {
        Rc::make_mut(&mut self.rows).entry(r).or_default()
    }
    pub fn col_mut(&mut self, c: u16) -> &mut ColInfo {
        Rc::make_mut(&mut self.colinfo).entry(c).or_default()
    }
    pub fn merge_at(&self, r: u32, c: u16) -> Option<Range> {
        self.merges.iter().find(|m| m.has(r, c)).copied()
    }
    /// 結合セルにかかる範囲を、結合全体が入るまで広げる
    pub fn expand(&self, mut g: Range) -> Range {
        loop {
            let mut n = g;
            for m in self.merges.iter() {
                if n.intersect(m).is_some() {
                    n = n.union(m);
                }
            }
            if n == g {
                return g;
            }
            g = n;
        }
    }
    /// 空白で囲まれたひとかたまりの範囲（Ctrl+Shift+*）
    pub fn region(&self, r: u32, c: u16) -> Range {
        let full = |r: u32, c: u16| self.get(r, c).is_some_and(|x| x.f.is_some() || !x.v.is_empty());
        let mut g = Range::cell(self.id, r, c);
        loop {
            let mut n = g;
            let (ca, cb) = (g.c1.saturating_sub(1), (g.c2 + 1).min(MAX_COL));
            let (ra, rb) = (g.r1.saturating_sub(1), (g.r2 + 1).min(MAX_ROW));
            if g.r1 > 0 && (ca..=cb).any(|c| full(ra, c)) {
                n.r1 = ra;
            }
            if g.r2 < MAX_ROW && (ca..=cb).any(|c| full(rb, c)) {
                n.r2 = rb;
            }
            let any = |c: u16| self.col_iter(c, ra, rb).any(|(_, x)| x.f.is_some() || !x.v.is_empty());
            if g.c1 > 0 && any(ca) {
                n.c1 = ca;
            }
            if g.c2 < MAX_COL && any(cb) {
                n.c2 = cb;
            }
            if n == g {
                break;
            }
            g = n;
        }
        // 自分自身が空白で隣だけがデータのときに余分な行・列を含めない
        while g.r1 < g.r2 && (g.c1..=g.c2).all(|c| !full(g.r1, c)) {
            g.r1 += 1;
        }
        while g.r1 < g.r2 && (g.c1..=g.c2).all(|c| !full(g.r2, c)) {
            g.r2 -= 1;
        }
        while g.c1 < g.c2 && !self.col_iter(g.c1, g.r1, g.r2).any(|(_, x)| !x.v.is_empty() || x.f.is_some()) {
            g.c1 += 1;
        }
        while g.c1 < g.c2 && !self.col_iter(g.c2, g.r1, g.r2).any(|(_, x)| !x.v.is_empty() || x.f.is_some()) {
            g.c2 -= 1;
        }
        g
    }
    pub fn table_at(&self, r: u32, c: u16) -> Option<&Rc<Table>> {
        self.tables.iter().find(|t| t.range.has(r, c))
    }
    /// あふれた値の元になった数式セルと範囲
    pub fn spill_anchor(&self, r: u32, c: u16) -> Option<Range> {
        self.spills.iter().map(|((ar, ac), (h, w))| Range::new(self.id, *ar, *ac, ar + h - 1, ac + w - 1)).find(|g| g.has(r, c))
    }
}

/// 列幅（標準フォントの数字の文字数）→ px
pub fn width_px(w: f32) -> f32 {
    if w < 1.0 {
        (w * 13.0).round()
    } else {
        (w * 8.0 + 5.0).round()
    }
}
pub fn px_width(px: f32) -> f32 {
    (if px < 13.0 { px / 13.0 } else { (px - 5.0) / 8.0 } * 100.0).round() / 100.0
}
/// 行順に並んだセルから列を作る
pub fn build_col(cells: impl Iterator<Item = (u32, Cell)>) -> Rc<Col> {
    let mut col = Col::new();
    let (mut key, mut ch) = (u32::MAX, Chunk::new());
    for (r, mut x) in cells {
        if r >> 8 != key {
            if !ch.is_empty() {
                col.insert(key, Rc::new(std::mem::take(&mut ch)));
            }
            key = r >> 8;
        }
        x.off = (r & 255) as u8;
        ch.push(x);
    }
    if !ch.is_empty() {
        ch.shrink_to_fit();
        col.insert(key, Rc::new(ch));
    }
    Rc::new(col)
}

fn empty_col() -> &'static Col {
    thread_local!(static E: &'static Col = Box::leak(Box::default()));
    E.with(|x| *x)
}

#[derive(Clone, Debug)]
pub struct DefName {
    pub name: Rc<str>,
    pub scope: Option<u16>,
    pub f: Rc<Formula>,
    pub comment: String,
    pub hidden: bool,
}

pub fn plain(ast: Expr) -> Rc<Formula> {
    Rc::new(Formula { ast, opaque: None, legacy: false, cse: None })
}
