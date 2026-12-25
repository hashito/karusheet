//! セルの書式。同じ書式は1つにまとめて番号で参照する。
use crate::value::Map;
use std::rc::Rc;

/// 0xRRGGBB
pub type Rgb = u32;
pub const AUTO: Rgb = 0xFF00_0000;

#[rustfmt::skip]
pub const INDEXED: [u32; 64] = [
    0x000000,0xFFFFFF,0xFF0000,0x00FF00,0x0000FF,0xFFFF00,0xFF00FF,0x00FFFF,
    0x000000,0xFFFFFF,0xFF0000,0x00FF00,0x0000FF,0xFFFF00,0xFF00FF,0x00FFFF,
    0x800000,0x008000,0x000080,0x808000,0x800080,0x008080,0xC0C0C0,0x808080,
    0x9999FF,0x993366,0xFFFFCC,0xCCFFFF,0x660066,0xFF8080,0x0066CC,0xCCCCFF,
    0x000080,0xFF00FF,0xFFFF00,0x00FFFF,0x800080,0x800000,0x008080,0x0000FF,
    0x00CCFF,0xCCFFFF,0xCCFFCC,0xFFFF99,0x99CCFF,0xFF99CC,0xCC99FF,0xFFCC99,
    0x3366FF,0x33CCCC,0x99CC00,0xFFCC00,0xFF9900,0xFF6600,0x666699,0x969696,
    0x003366,0x339966,0x003300,0x333300,0x993300,0x993366,0x333399,0x333333,
];

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub enum HA {
    #[default]
    General,
    Left,
    Center,
    Right,
    Fill,
    Justify,
    CenterAcross,
    Distributed,
}
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub enum VA {
    Top,
    Center,
    #[default]
    Bottom,
    Justify,
    Distributed,
}
pub const HA_NAMES: [&str; 8] = ["general", "left", "center", "right", "fill", "justify", "centerContinuous", "distributed"];
pub const HA_ALL: [HA; 8] = [HA::General, HA::Left, HA::Center, HA::Right, HA::Fill, HA::Justify, HA::CenterAcross, HA::Distributed];
pub const VA_NAMES: [&str; 5] = ["top", "center", "bottom", "justify", "distributed"];
pub const VA_ALL: [VA; 5] = [VA::Top, VA::Center, VA::Bottom, VA::Justify, VA::Distributed];
pub const BORDER_NAMES: [&str; 14] =
    ["none", "thin", "medium", "dashed", "dotted", "thick", "double", "hair", "mediumDashed", "dashDot", "mediumDashDot", "dashDotDot", "mediumDashDotDot", "slantDashDot"];
pub const PATTERNS: [&str; 19] = [
    "none",
    "solid",
    "darkGray",
    "mediumGray",
    "lightGray",
    "gray125",
    "gray0625",
    "darkHorizontal",
    "darkVertical",
    "darkDown",
    "darkUp",
    "darkGrid",
    "darkTrellis",
    "lightHorizontal",
    "lightVertical",
    "lightDown",
    "lightUp",
    "lightGrid",
    "lightTrellis",
];

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub struct Line {
    /// BORDER_NAMES の番号。0 はなし
    pub kind: u8,
    pub color: Rgb,
}

#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct Style {
    pub font: Rc<str>,
    /// 1/100 ポイント
    pub size: u32,
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    /// 0なし 1下線 2二重 3会計 4会計二重
    pub under: u8,
    /// 0なし 1上付き 2下付き
    pub script: u8,
    pub color: Rgb,
    /// PATTERNS の番号
    pub pattern: u8,
    pub fill: Rgb,
    pub pat_color: Rgb,
    /// 左 上 右 下
    pub border: [Line; 4],
    pub diag: Line,
    /// 1=右上がり 2=右下がり
    pub diag_dir: u8,
    pub ha: HA,
    pub va: VA,
    pub wrap: bool,
    pub shrink: bool,
    pub indent: u8,
    /// 0-180（91以上は下向き）、255 は縦書き
    pub rot: u8,
    pub fmt: Rc<str>,
    pub locked: bool,
    pub hidden: bool,
    /// 先頭の ' （文字列として入力）
    pub quote: bool,
    /// セルのスタイル名（標準・良い・悪いなど）
    pub named: Rc<str>,
}
impl Default for Style {
    fn default() -> Style {
        Style {
            font: "游ゴシック".into(),
            size: 1100,
            bold: false,
            italic: false,
            strike: false,
            under: 0,
            script: 0,
            color: AUTO,
            pattern: 0,
            fill: AUTO,
            pat_color: AUTO,
            border: Default::default(),
            diag: Default::default(),
            diag_dir: 0,
            ha: HA::General,
            va: VA::Center,
            wrap: false,
            shrink: false,
            indent: 0,
            rot: 0,
            fmt: "General".into(),
            locked: true,
            hidden: false,
            quote: false,
            named: "".into(),
        }
    }
}

/// 書式の番号表。追加のみなので、元に戻す操作でも番号は変わらない。
pub struct Styles {
    pub list: Vec<Rc<Style>>,
    index: Map<Rc<Style>, u32>,
}
impl Default for Styles {
    fn default() -> Self {
        Styles::with(Style::default())
    }
}
impl Styles {
    pub fn with(d: Style) -> Styles {
        let d = Rc::new(d);
        let mut index = Map::default();
        index.insert(d.clone(), 0);
        Styles { list: vec![d], index }
    }
    pub fn get(&self, i: u32) -> &Rc<Style> {
        self.list.get(i as usize).unwrap_or(&self.list[0])
    }
    pub fn add(&mut self, s: Style) -> u32 {
        if let Some(i) = self.index.get(&s) {
            return *i;
        }
        let s = Rc::new(s);
        self.list.push(s.clone());
        self.index.insert(s, self.list.len() as u32 - 1);
        self.list.len() as u32 - 1
    }
}

/// セルのスタイル（ホーム > スタイル）: 名前, 文字色, 塗り, 太字, サイズ(0=そのまま), 表示形式
#[rustfmt::skip]
pub const PRESETS: &[(&str, Rgb, Rgb, bool, u32, &str)] = &[
    ("標準", AUTO, AUTO, false, 0, ""), ("良い", 0x006100, 0xC6EFCE, false, 0, ""), ("悪い", 0x9C0006, 0xFFC7CE, false, 0, ""),
    ("どちらでもない", 0x9C5700, 0xFFEB9C, false, 0, ""), ("入力", 0x3F3F76, 0xFFCC99, false, 0, ""), ("出力", 0x3F3F3F, 0xF2F2F2, true, 0, ""),
    ("計算", 0xFA7D00, 0xF2F2F2, true, 0, ""), ("メモ", AUTO, 0xFFFFCC, false, 0, ""), ("チェック セル", 0xFFFFFF, 0xA5A5A5, true, 0, ""),
    ("警告文", 0xFF0000, AUTO, false, 0, ""), ("説明文", 0x7F7F7F, AUTO, false, 0, ""), ("タイトル", 0x44546A, AUTO, false, 1800, ""),
    ("見出し 1", 0x44546A, AUTO, true, 1500, ""), ("見出し 2", 0x44546A, AUTO, true, 1300, ""), ("見出し 3", 0x44546A, AUTO, true, 1100, ""),
    ("集計", AUTO, AUTO, true, 0, ""), ("桁区切り", AUTO, AUTO, false, 0, "#,##0"), ("通貨", AUTO, AUTO, false, 0, "\"¥\"#,##0"),
    ("パーセント", AUTO, AUTO, false, 0, "0%"), ("アクセント 1", 0xFFFFFF, 0x4472C4, false, 0, ""), ("アクセント 2", 0xFFFFFF, 0xED7D31, false, 0, ""),
    ("アクセント 3", 0xFFFFFF, 0xA5A5A5, false, 0, ""), ("アクセント 4", 0xFFFFFF, 0xFFC000, false, 0, ""), ("アクセント 5", 0xFFFFFF, 0x5B9BD5, false, 0, ""),
    ("アクセント 6", 0xFFFFFF, 0x70AD47, false, 0, ""),
];
