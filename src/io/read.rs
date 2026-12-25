//! xlsx の読み込み。
use super::chart;
use super::zip::Zip;
use super::PAD;
use crate::book::Book;
use crate::data::tint;
use crate::formula::*;
use crate::i18n;
use crate::numfmt;
use crate::sheet::*;
use crate::style::*;
use crate::value::*;
use crate::xml::{self, Attrs, Ev, Node, Reader};
use std::collections::BTreeMap;
use std::rc::Rc;

pub struct Rel {
    pub id: String,
    pub kind: String,
    pub target: String,
    pub external: bool,
}
pub fn rels(z: &Zip, part: &str) -> Vec<Rel> {
    let (dir, file) = part.rsplit_once('/').unwrap_or(("", part));
    let p = if dir.is_empty() { format!("_rels/{file}.rels") } else { format!("{dir}/_rels/{file}.rels") };
    let Some(n) = z.text(&p).and_then(|t| xml::parse(&t)) else { return vec![] };
    n.find("Relationships")
        .map(|n| {
            n.all("Relationship")
                .map(|r| {
                    let external = r.attr("TargetMode") == Some("External");
                    let t = r.attr("Target").unwrap_or("");
                    Rel {
                        id: r.attr("Id").unwrap_or("").into(),
                        kind: r.attr("Type").unwrap_or("").rsplit('/').next().unwrap_or("").into(),
                        target: if external { t.into() } else { resolve(dir, t) },
                        external,
                    }
                })
                .collect()
        })
        .unwrap_or_default()
}
fn resolve(dir: &str, t: &str) -> String {
    if let Some(t) = t.strip_prefix('/') {
        return t.into();
    }
    let mut v: Vec<&str> = dir.split('/').filter(|x| !x.is_empty()).collect();
    for p in t.split('/') {
        match p {
            ".." => {
                v.pop();
            }
            "." | "" => {}
            p => v.push(p),
        }
    }
    v.join("/")
}
pub fn rid(n: &Node) -> Option<&str> {
    n.attrs.iter().find(|a| a.0.ends_with(":id") || a.0.ends_with(":embed")).map(|a| &*a.1)
}

/// テーマの配色（xlsx の番号順）
pub struct Theme(pub [Rgb; 12]);
impl Default for Theme {
    fn default() -> Theme {
        Theme([0xFFFFFF, 0x000000, 0xE7E6E6, 0x44546A, 0x4472C4, 0xED7D31, 0xA5A5A5, 0xFFC000, 0x5B9BD5, 0x70AD47, 0x0563C1, 0x954F72])
    }
}
fn hex(s: &str) -> Option<Rgb> {
    s.is_ascii().then(|| u32::from_str_radix(&s[s.len().saturating_sub(6)..], 16).ok())?
}
impl Theme {
    fn load(z: &Zip, p: &str) -> Theme {
        let mut t = Theme::default();
        let Some(n) = z.text(p).and_then(|x| xml::parse(&x)) else { return t };
        let Some(s) = n.find("clrScheme") else { return t };
        for (k, i) in [("lt1", 0), ("dk1", 1), ("lt2", 2), ("dk2", 3), ("accent1", 4), ("accent2", 5), ("accent3", 6), ("accent4", 7), ("accent5", 8), ("accent6", 9), ("hlink", 10), ("folHlink", 11)]
        {
            if let Some(c) = s.kid(k).and_then(|x| x.kids.first()) {
                if let Some(v) = c.attr("lastClr").or(c.attr("val")).and_then(hex) {
                    t.0[i] = v;
                }
            }
        }
        t
    }
    /// スプレッドシート側の色指定
    pub fn color(&self, n: &Node) -> Option<Rgb> {
        let c = if let Some(v) = n.attr("rgb") {
            hex(v)?
        } else if let Some(i) = n.num::<usize>("theme") {
            *self.0.get(i)?
        } else if let Some(i) = n.num::<usize>("indexed") {
            *INDEXED.get(i)?
        } else {
            return None;
        };
        Some(n.num::<f64>("tint").map_or(c, |t| tint(c, t)))
    }
    /// DrawingML 側の色指定（solidFill などの中身）
    pub fn draw(&self, n: &Node) -> Option<Rgb> {
        let c = n.kids.iter().find(|k| k.name.ends_with("Clr"))?;
        let mut v = match &*c.name {
            "srgbClr" => hex(c.attr("val")?)?,
            "sysClr" => hex(c.attr("lastClr").unwrap_or("000000"))?,
            "schemeClr" => {
                const N: [&str; 12] = ["bg1", "tx1", "bg2", "tx2", "accent1", "accent2", "accent3", "accent4", "accent5", "accent6", "hlink", "folHlink"];
                const M: [&str; 4] = ["lt1", "dk1", "lt2", "dk2"];
                let k = c.attr("val")?;
                self.0[N.iter().position(|x| *x == k).or_else(|| M.iter().position(|x| *x == k))?]
            }
            _ => return None,
        };
        let get = |n: &str| c.kid(n).and_then(|x| x.num::<f64>("val")).map(|v| v / 100_000.0);
        if let Some(m) = get("lumMod") {
            v = match get("lumOff") {
                Some(_) => tint(v, 1.0 - m),
                None => tint(v, m - 1.0),
            };
        }
        Some(v)
    }
}

const BUILTIN: &[(u16, &str)] = &[
    (0, "General"),
    (1, "0"),
    (2, "0.00"),
    (3, "#,##0"),
    (4, "#,##0.00"),
    (5, "\"¥\"#,##0;\"¥\"-#,##0"),
    (6, "\"¥\"#,##0;[Red]\"¥\"-#,##0"),
    (7, "\"¥\"#,##0.00;\"¥\"-#,##0.00"),
    (8, "\"¥\"#,##0.00;[Red]\"¥\"-#,##0.00"),
    (9, "0%"),
    (10, "0.00%"),
    (11, "0.00E+00"),
    (12, "# ?/?"),
    (13, "# ??/??"),
    (14, "yyyy/m/d"),
    (15, "d-mmm-yy"),
    (16, "d-mmm"),
    (17, "mmm-yy"),
    (18, "h:mm AM/PM"),
    (19, "h:mm:ss AM/PM"),
    (20, "h:mm"),
    (21, "h:mm:ss"),
    (22, "yyyy/m/d h:mm"),
    (27, "[$-411]ge.m.d"),
    (28, "[$-411]ggge\"年\"m\"月\"d\"日\""),
    (29, "[$-411]ggge\"年\"m\"月\"d\"日\""),
    (30, "m/d/yy"),
    (31, "yyyy\"年\"m\"月\"d\"日\""),
    (32, "h\"時\"mm\"分\""),
    (33, "h\"時\"mm\"分\"ss\"秒\""),
    (34, "yyyy\"年\"m\"月\""),
    (35, "m\"月\"d\"日\""),
    (36, "[$-411]ge.m.d"),
    (37, "#,##0;-#,##0"),
    (38, "#,##0;[Red]-#,##0"),
    (39, "#,##0.00;-#,##0.00"),
    (40, "#,##0.00;[Red]-#,##0.00"),
    (41, "_ * #,##0_ ;_ * -#,##0_ ;_ * \"-\"_ ;_ @_ "),
    (42, "_ \"¥\"* #,##0_ ;_ \"¥\"* -#,##0_ ;_ \"¥\"* \"-\"_ ;_ @_ "),
    (43, "_ * #,##0.00_ ;_ * -#,##0.00_ ;_ * \"-\"??_ ;_ @_ "),
    (44, "_ \"¥\"* #,##0.00_ ;_ \"¥\"* -#,##0.00_ ;_ \"¥\"* \"-\"??_ ;_ @_ "),
    (45, "mm:ss"),
    (46, "[h]:mm:ss"),
    (47, "mm:ss.0"),
    (48, "##0.0E+0"),
    (49, "@"),
    (50, "[$-411]ge.m.d"),
    (51, "[$-411]ggge\"年\"m\"月\"d\"日\""),
    (52, "yyyy\"年\"m\"月\""),
    (53, "m\"月\"d\"日\""),
    (54, "[$-411]ggge\"年\"m\"月\"d\"日\""),
    (55, "yyyy\"年\"m\"月\""),
    (56, "m\"月\"d\"日\""),
    (57, "[$-411]ge.m.d"),
    (58, "[$-411]ggge\"年\"m\"月\"d\"日\""),
];
pub fn builtin_id(f: &str) -> Option<u16> {
    BUILTIN.iter().find(|x| x.1 == f && (x.0 < 23 || x.0 > 36) && x.0 < 50).map(|x| x.0)
}

struct Sty {
    xfs: Vec<u32>,
    dxfs: Vec<Dxf>,
}
fn on(n: &Node, k: &str) -> Option<bool> {
    n.kid(k).map(|x| !matches!(x.attr("val"), Some("0" | "false" | "none")))
}
fn styles(z: &Zip, p: &str, th: &Theme, b: &mut Book) -> Sty {
    let mut out = Sty { xfs: vec![0], dxfs: vec![] };
    let Some(doc) = z.text(p).and_then(|t| xml::parse(&t)) else { return out };
    let Some(n) = doc.find("styleSheet") else { return out };
    let mut fmts: BTreeMap<u16, Rc<str>> = BUILTIN.iter().map(|x| (x.0, x.1.into())).collect();
    for f in n.kid("numFmts").into_iter().flat_map(|x| x.all("numFmt")) {
        if let (Some(i), Some(c)) = (f.num("numFmtId"), f.attr("formatCode")) {
            fmts.insert(i, if c.eq_ignore_ascii_case("general") { "General".into() } else { c.into() });
        }
    }
    let font = |f: &Node| {
        let mut s = Style { va: VA::Bottom, ..Default::default() };
        if let Some(x) = f.kid("name").and_then(|x| x.attr("val")) {
            s.font = x.into();
        }
        if let Some(x) = f.kid("sz").and_then(|x| x.num::<f64>("val")) {
            s.size = (x * 100.0) as u32;
        }
        s.bold = on(f, "b").unwrap_or(false);
        s.italic = on(f, "i").unwrap_or(false);
        s.strike = on(f, "strike").unwrap_or(false);
        s.under = f.kid("u").map_or(0, |x| match x.attr("val") {
            Some("none") => 0,
            Some("double") => 2,
            Some("singleAccounting") => 3,
            Some("doubleAccounting") => 4,
            _ => 1,
        });
        s.script = f.kid("vertAlign").map_or(0, |x| match x.attr("val") {
            Some("superscript") => 1,
            Some("subscript") => 2,
            _ => 0,
        });
        // 既定の文字色（テーマの 1 番）は「自動」と同じ扱い
        s.color = f.kid("color").filter(|c| !(c.attr("theme") == Some("1") && c.attr("tint").is_none())).and_then(|c| th.color(c)).unwrap_or(AUTO);
        s
    };
    let list = |k: &str, i: &str| -> Vec<Node> { n.kid(k).map_or(vec![], |x| x.all(i).cloned().collect()) };
    let fonts: Vec<Style> = list("fonts", "font").iter().map(font).collect();
    let fills = list("fills", "fill");
    let borders = list("borders", "border");
    let line = |b: &Node, k: &[&str]| {
        k.iter().find_map(|k| b.kid(k)).map_or(Line::default(), |x| Line {
            kind: x.attr("style").and_then(|s| BORDER_NAMES.iter().position(|y| *y == s)).unwrap_or(0) as u8,
            color: x.kid("color").and_then(|c| th.color(c)).unwrap_or(0),
        })
    };
    let names: BTreeMap<u32, Rc<str>> = list("cellStyles", "cellStyle").iter().filter_map(|x| Some((x.num("xfId")?, x.attr("name")?.into()))).collect();
    let make = |x: &Node| {
        let mut s = x.num::<usize>("fontId").and_then(|i| fonts.get(i)).cloned().unwrap_or(Style { va: VA::Bottom, ..Default::default() });
        s.fmt = x.num::<u16>("numFmtId").and_then(|i| fmts.get(&i)).cloned().unwrap_or("General".into());
        if let Some(f) = x.num::<usize>("fillId").and_then(|i| fills.get(i)) {
            if let Some(p) = f.kid("patternFill") {
                s.pattern = p.attr("patternType").and_then(|t| PATTERNS.iter().position(|y| *y == t)).unwrap_or(0) as u8;
                let (fg, bg) = (p.kid("fgColor").and_then(|c| th.color(c)), p.kid("bgColor").filter(|c| c.attr("indexed") != Some("65")).and_then(|c| th.color(c)));
                if s.pattern == 1 {
                    s.fill = fg.unwrap_or(0xFFFFFF);
                } else if s.pattern > 1 {
                    s.fill = bg.unwrap_or(0xFFFFFF);
                    s.pat_color = fg.unwrap_or(0);
                }
            } else if let Some(g) = f.kid("gradientFill") {
                // グラデーションは先頭の色で塗る
                s.pattern = 1;
                s.fill = g.find("color").and_then(|c| th.color(c)).unwrap_or(0xFFFFFF);
            }
        }
        if let Some(b) = x.num::<usize>("borderId").and_then(|i| borders.get(i)) {
            s.border = [line(b, &["left", "start"]), line(b, &["top"]), line(b, &["right", "end"]), line(b, &["bottom"])];
            s.diag = line(b, &["diagonal"]);
            let f = |k: &str| matches!(b.attr(k), Some("1" | "true"));
            s.diag_dir = if s.diag.kind > 0 { f("diagonalUp") as u8 | (f("diagonalDown") as u8) << 1 } else { 0 };
        }
        if let Some(a) = x.kid("alignment") {
            s.ha = a.attr("horizontal").and_then(|h| HA_NAMES.iter().position(|y| *y == h)).map_or(HA::General, |i| HA_ALL[i]);
            s.va = a.attr("vertical").and_then(|h| VA_NAMES.iter().position(|y| *y == h)).map_or(VA::Bottom, |i| VA_ALL[i]);
            let f = |k: &str| matches!(a.attr(k), Some("1" | "true"));
            s.wrap = f("wrapText");
            s.shrink = f("shrinkToFit");
            s.indent = a.num("indent").unwrap_or(0);
            s.rot = a.num("textRotation").unwrap_or(0);
        }
        if let Some(p) = x.kid("protection") {
            s.locked = !matches!(p.attr("locked"), Some("0" | "false"));
            s.hidden = matches!(p.attr("hidden"), Some("1" | "true"));
        }
        s.quote = matches!(x.attr("quotePrefix"), Some("1" | "true"));
        if let Some(k) = x.num::<u32>("xfId").filter(|i| *i > 0).and_then(|i| names.get(&i)) {
            s.named = k.clone();
        }
        s
    };
    let xfs: Vec<Style> = list("cellXfs", "xf").iter().map(make).collect();
    if let Some(d) = xfs.first() {
        b.styles = Styles::with(d.clone());
        out.xfs = xfs.into_iter().map(|s| b.styles.add(s)).collect();
    }
    out.dxfs = list("dxfs", "dxf").iter().map(|d| dxf(d, th)).collect();
    out
}
fn dxf(d: &Node, th: &Theme) -> Dxf {
    let mut o = Dxf::default();
    if let Some(f) = d.kid("font") {
        o.color = f.kid("color").and_then(|c| th.color(c));
        o.bold = on(f, "b");
        o.italic = on(f, "i");
        o.strike = on(f, "strike");
        o.under = on(f, "u");
    }
    if let Some(p) = d.path("fill/patternFill") {
        o.fill = p.kid("bgColor").or(p.kid("fgColor")).and_then(|c| th.color(c));
    }
    if let Some(b) = d.kid("border") {
        o.border = b.kids.iter().find(|k| k.attr("style").is_some()).map(|k| k.kid("color").and_then(|c| th.color(c)).unwrap_or(0));
    }
    o.fmt = d.kid("numFmt").and_then(|x| x.attr("formatCode")).map(Into::into);
    o
}
/// 文字列要素。ふりがな（rPh）は読まない。戻り値の2つ目は部分書式があるか
fn rich(r: &mut Reader) -> (String, bool) {
    let mut o = String::new();
    let (mut d, mut skip, mut runs) = (1, 0, false);
    let mut t = false;
    loop {
        match r.next() {
            Ev::Open(n, _, _) => {
                d += 1;
                if skip == 0 && n == "rPh" {
                    skip = d;
                }
                runs |= n == "rPr";
                t = n == "t" && skip == 0;
            }
            Ev::Close(_) => {
                if skip == d {
                    skip = 0;
                }
                d -= 1;
                t = false;
                if d == 0 {
                    return (unx(o), runs);
                }
            }
            Ev::Text(x) if t => o.push_str(&x),
            Ev::Text(_) => {}
            Ev::Eof => return (unx(o), runs),
        }
    }
}
/// _x000D_ のような表記を戻す
fn unx(s: String) -> String {
    if !s.contains("_x") {
        return s.replace("\r\n", "\n");
    }
    let mut o = String::new();
    let mut r = &*s;
    while let Some(i) = r.find("_x") {
        o.push_str(&r[..i]);
        let h = r.get(i + 2..i + 6).and_then(|h| u32::from_str_radix(h, 16).ok());
        match (h.and_then(char::from_u32), r.as_bytes().get(i + 6)) {
            (Some(c), Some(b'_')) => {
                if c != '\r' {
                    o.push(c);
                }
                r = &r[i + 7..];
            }
            _ => {
                o.push_str("_x");
                r = &r[i + 2..];
            }
        }
    }
    o + r
}

/// ファイル上の関数名を日本語版の名前に直す
fn localize(t: &str) -> std::borrow::Cow<'_, str> {
    if t.contains("DOLLAR(") || t.contains("DBCS(") {
        t.replace("USDOLLAR(", "\u{1}(").replace("DOLLAR(", "YEN(").replace("\u{1}(", "DOLLAR(").replace("DBCS(", "JIS(").into()
    } else {
        t.into()
    }
}
fn formula(b: &Book, t: &str, r: u32, c: u16, legacy: bool) -> Rc<Formula> {
    let t = localize(t);
    match parse(&t, (r, c), &|n| b.sheet_by_name(n).map(|s| s.id)) {
        Ok(ast) => Rc::new(Formula { ast, opaque: None, legacy, cse: None }),
        Err(_) => Rc::new(Formula { ast: Expr::Err(Er::Name), opaque: Some(t.as_ref().into()), legacy, cse: None }),
    }
}
fn sqref(id: u16, s: &str) -> Vec<Range> {
    s.split_whitespace().filter_map(|x| Range::parse(id, x)).collect()
}

pub fn load(data: &[u8]) -> Result<Book, String> {
    let bad = || i18n::t("ファイルが壊れているか、対応していない形式です。").to_string();
    let z = Zip::open(data).ok_or_else(bad)?;
    let wb = rels(&z, "").into_iter().find(|r| r.kind == "officeDocument").map(|r| r.target).filter(|t| z.has(t)).unwrap_or("xl/workbook.xml".into());
    if !wb.ends_with(".xml") {
        return Err(i18n::t("この形式（.xlsb など）には対応していません。.xlsx 形式で保存し直してください。").into());
    }
    let doc = z.text(&wb).and_then(|t| xml::parse(&t)).ok_or_else(bad)?;
    let w = doc.find("workbook").ok_or_else(bad)?;
    let wr = rels(&z, &wb);
    let part = |k: &str| wr.iter().find(|r| r.kind == k).map(|r| r.target.clone());
    let mut b = Book::empty();
    for (k, t) in [
        ("vbaproject.bin", i18n::t("マクロ（VBA）")),
        ("externallink", i18n::t("ほかのブックへの参照")),
        ("slicer", i18n::t("スライサー")),
        ("timeline", i18n::t("タイムライン")),
        ("threadedcomment", i18n::t("スレッド形式のコメント（メモとして読み込み）")),
        ("/model/", i18n::t("データ モデル")),
        ("connections.xml", i18n::t("外部データ接続")),
        ("activex", i18n::t("ActiveX コントロール")),
        ("ctrlprop", i18n::t("フォーム コントロール")),
        ("diagrams/", i18n::t("図表（ダイアグラム）")),
    ] {
        if z.names().any(|n| n.contains(k)) {
            b.lossy.push(t.into());
        }
    }
    let th = part("theme").map_or(Theme::default(), |p| Theme::load(&z, &p));
    let sty = styles(&z, &part("styles").unwrap_or("xl/styles.xml".into()), &th, &mut b);
    let mut shared: Vec<Rc<str>> = vec![];
    if let Some(t) = part("sharedStrings").and_then(|p| z.text(&p)) {
        let mut r = Reader::new(&t);
        let mut runs = false;
        loop {
            match r.next() {
                Ev::Open("si", ..) => {
                    let (s, x) = rich(&mut r);
                    shared.push(s.into());
                    runs |= x;
                }
                Ev::Eof => break,
                _ => {}
            }
        }
        if runs {
            b.lossy.push(i18n::t("セルの中の一部の文字だけに付けた書式").into());
        }
    }
    let d1904 = w.kid("workbookPr").is_some_and(|p| matches!(p.attr("date1904"), Some("1" | "true")));
    if let Some(c) = w.kid("calcPr") {
        b.manual = c.attr("calcMode") == Some("manual");
        b.iterate = matches!(c.attr("iterate"), Some("1" | "true"));
        b.max_iter = c.num("iterateCount").unwrap_or(100);
        b.max_change = c.num("iterateDelta").unwrap_or(0.001);
    }
    b.locked = w.kid("workbookProtection").is_some_and(|p| matches!(p.attr("lockStructure"), Some("1" | "true")));
    // 数式がほかのシートを指せるよう、先に全シートを作る
    let mut parts = vec![];
    for s in w.kid("sheets").into_iter().flat_map(|s| s.all("sheet")) {
        let id = rid(s).unwrap_or("");
        let Some(r) = wr.iter().find(|r| r.id == id) else { continue };
        if r.kind != "worksheet" {
            b.lossy.push(crate::tf!("グラフ シートなど「{0}」", s.attr("name").unwrap_or("")));
            parts.push(None);
            continue;
        }
        let n = b.sheets.len();
        b.add_sheet(s.attr("name").unwrap_or("Sheet"), n);
        b.sheet_mut(n).state = match s.attr("state") {
            Some("hidden") => 1,
            Some("veryHidden") => 2,
            _ => 0,
        };
        parts.push(Some((n, r.target.clone())));
    }
    if b.sheets.is_empty() {
        return Err(i18n::t("表示できるワークシートがありません。").into());
    }
    let ids: Vec<Option<u16>> = parts.iter().map(|p| p.as_ref().map(|p| b.sheets[p.0].id)).collect();
    if let Some(v) = w.path("bookViews/workbookView") {
        let a = v.num::<usize>("activeTab").unwrap_or(0);
        b.active = parts.get(a).and_then(|p| p.as_ref()).map_or(0, |p| p.0);
    }
    if b.sheets[b.active].state != 0 {
        b.active = b.sheets.iter().position(|s| s.state == 0).unwrap_or(0);
    }
    let mut need = w.kid("calcPr").is_some_and(|c| matches!(c.attr("fullCalcOnLoad"), Some("1" | "true")));
    // 動的配列を示すセルのメタデータ番号
    let dynamic = part("sheetMetadata").and_then(|p| z.text(&p)).is_some_and(|t| t.contains("XLDAPR"));
    for (n, p) in parts.iter().flatten() {
        need |= sheet(&z, &mut b, *n, p, &shared, &sty, &th, d1904, dynamic)?;
    }
    for d in w.kid("definedNames").into_iter().flat_map(|s| s.all("definedName")) {
        let (Some(name), t) = (d.attr("name"), d.text.trim()) else { continue };
        let scope = d.num::<usize>("localSheetId").and_then(|i| ids.get(i).copied().flatten());
        if let (Some(k), Some(si)) = (name.strip_prefix("_xlnm."), scope.and_then(|i| b.pos(i))) {
            let id = b.sheets[si].id;
            let rs: Vec<Range> = split_areas(t).iter().filter_map(|a| Range::parse(id, &a.rsplit('!').next().unwrap_or("").replace('$', ""))).collect();
            let pg = Rc::make_mut(&mut b.sheet_mut(si).page);
            match k {
                "Print_Area" => pg.area = rs.first().copied(),
                "Print_Titles" => {
                    for r in rs {
                        if r.c1 == 0 && r.c2 == MAX_COL {
                            pg.title_rows = Some((r.r1, r.r2));
                        } else {
                            pg.title_cols = Some((r.c1, r.c2));
                        }
                    }
                }
                _ => {}
            }
            continue;
        }
        if name.starts_with("_xlnm.") || name.starts_with("_xlchart") || name.starts_with("_xleta") {
            continue;
        }
        let f = formula(&b, t, 0, 0, false);
        Rc::make_mut(&mut b.names).push(DefName { name: name.into(), scope, f, comment: d.attr("comment").unwrap_or("").into(), hidden: matches!(d.attr("hidden"), Some("1" | "true")) });
    }
    // かるシートで作ったピボットテーブル
    for r in rels(&z, &wb).iter().chain(&rels(&z, "")).filter(|r| r.kind == "customXml") {
        if let Some(n) = z.text(&r.target).and_then(|t| xml::parse(&t)) {
            if let Some(k) = n.find("karusheet") {
                pivots(&mut b, k);
            }
        }
    }
    b.lossy.dedup();
    if need {
        b.rebuild();
    } else {
        b.link_only();
    }
    b.modified = false;
    Ok(b)
}
fn split_areas(s: &str) -> Vec<String> {
    let (mut v, mut q) = (vec![String::new()], false);
    for c in s.chars() {
        if c == '\'' {
            q = !q;
        }
        if c == ',' && !q {
            v.push(String::new());
        } else {
            v.last_mut().unwrap().push(c);
        }
    }
    v
}

#[allow(clippy::too_many_arguments)]
fn sheet(z: &Zip, b: &mut Book, si: usize, path: &str, shared: &[Rc<str>], sty: &Sty, th: &Theme, d1904: bool, dynamic: bool) -> Result<bool, String> {
    let t = z.text(path).ok_or(i18n::t("ワークシートを読み込めません。ファイルが壊れている可能性があります。"))?;
    let rl = rels(z, path);
    let id = b.sheets[si].id;
    let mut need = false;
    let mut s = std::mem::replace(&mut b.sheets[si], Rc::new(Sheet::new(id, "")));
    // 数式の解釈に自分の名前が要るので、仮のシートにも付けておく
    Rc::make_mut(&mut b.sheets[si]).name = s.name.clone();
    let sh = Rc::make_mut(&mut s);
    let xf = |i: Option<usize>| i.and_then(|i| sty.xfs.get(i)).copied().unwrap_or(0);
    let mut r = Reader::new(&t);
    let mut hidden_rows = vec![];
    let mut ext: Vec<Node> = vec![];
    let mut cfs: Vec<(i32, CondFmt)> = vec![];
    let mut fit = false;
    let mut fit_to = (1, 1);
    loop {
        match r.next() {
            Ev::Eof => break,
            Ev::Open("worksheet" | "sheetViews", ..) => {}
            Ev::Open("sheetData", _, e) => {
                if !e {
                    need |= cells(&mut r, b, sh, shared, &xf, d1904, dynamic, &mut hidden_rows);
                }
            }
            Ev::Open(n, a, _) => {
                let x = r.node(n, a);
                match n {
                    "sheetPr" => {
                        sh.tab = x.kid("tabColor").and_then(|c| th.color(c));
                        if let Some(o) = x.kid("outlinePr") {
                            sh.sum_below = o.attr("summaryBelow") != Some("0");
                            sh.sum_right = o.attr("summaryRight") != Some("0");
                        }
                        fit = x.kid("pageSetUpPr").is_some_and(|p| matches!(p.attr("fitToPage"), Some("1" | "true")));
                    }
                    "sheetView" => {
                        sh.grid = x.attr("showGridLines") != Some("0");
                        sh.heads = x.attr("showRowColHeaders") != Some("0");
                        sh.zeros = x.attr("showZeros") != Some("0");
                        sh.formulas = x.attr("showFormulas") == Some("1");
                        sh.zoom = x.num("zoomScale").unwrap_or(100);
                        let cell = |n: &Node, k: &str| n.attr(k).and_then(parse_cell);
                        if let Some(t) = cell(&x, "topLeftCell") {
                            sh.top = t;
                        }
                        if let Some(p) = x.kid("pane").filter(|p| matches!(p.attr("state"), Some("frozen" | "frozenSplit"))) {
                            let t = cell(p, "topLeftCell").unwrap_or((0, 0));
                            sh.freeze = (p.num::<f64>("ySplit").unwrap_or(0.0) as u32, p.num::<f64>("xSplit").unwrap_or(0.0) as u16);
                            sh.top = (t.0.max(sh.freeze.0), t.1.max(sh.freeze.1));
                        }
                        if let Some(q) = x.all("selection").last() {
                            if let Some(g) = q.attr("sqref").and_then(|q| sqref(id, q).first().copied()) {
                                sh.cur = g;
                            }
                        }
                    }
                    "sheetFormatPr" => {
                        if let Some(h) = x.num("defaultRowHeight") {
                            sh.def_h = h;
                        }
                        if let Some(w) = x.num::<f32>("defaultColWidth") {
                            sh.def_w = (w - PAD).max(0.0);
                        }
                    }
                    "cols" => {
                        let mut budget = (MAX_COL as u32 + 1) * 4;
                        for c in x.all("col") {
                            let (lo, hi) = (c.num::<u16>("min").unwrap_or(1), c.num::<u16>("max").unwrap_or(1));
                            let f = |k: &str| matches!(c.attr(k), Some("1" | "true"));
                            let i = ColInfo {
                                width: c.num::<f32>("width").map(|w| ((w - PAD).max(0.0) * 100.0).round() / 100.0),
                                auto: !f("customWidth"),
                                hidden: f("hidden"),
                                level: c.num("outlineLevel").unwrap_or(0),
                                collapsed: f("collapsed"),
                                style: xf(c.num("style")),
                            };
                            for k in lo.max(1)..=hi.min(MAX_COL + 1) {
                                // 同じ列を何度も書く細工で固まらないように
                                if budget == 0 {
                                    break;
                                }
                                budget -= 1;
                                *sh.col_mut(k - 1) = i;
                            }
                        }
                    }
                    "mergeCells" => sh.merges = Rc::new(x.all("mergeCell").filter_map(|m| Range::parse(id, m.attr("ref")?)).collect()),
                    "sheetProtection" => {
                        sh.protect.on = matches!(x.attr("sheet"), Some("1" | "true"));
                        sh.protect.attrs = x.attrs.iter().filter(|a| a.0 != "sheet").cloned().collect();
                    }
                    "autoFilter" => sh.filter = filter(&x, id, sty),
                    "scenarios" => {
                        sh.scenarios = Rc::new(
                            x.all("scenario")
                                .map(|s| Scenario {
                                    name: s.attr("name").unwrap_or("").into(),
                                    cells: s.all("inputCells").filter_map(|c| parse_cell(c.attr("r")?).map(|k| (k.0, k.1, c.attr("val").unwrap_or("").into()))).collect(),
                                })
                                .collect(),
                        )
                    }
                    "conditionalFormatting" => {
                        let ranges = sqref(id, x.attr("sqref").unwrap_or(""));
                        if let Some(g) = ranges.first().copied() {
                            for c in x.all("cfRule") {
                                if let Some(rule) = rule(b, c, (g.r1, g.c1), th) {
                                    let d = c.num::<usize>("dxfId").and_then(|i| sty.dxfs.get(i)).cloned().unwrap_or_default();
                                    let p = c.num::<i32>("priority").unwrap_or(0);
                                    cfs.push((p, CondFmt { ranges: ranges.clone(), rule, dxf: d, stop: matches!(c.attr("stopIfTrue"), Some("1" | "true")) }));
                                }
                            }
                        }
                    }
                    "dataValidations" => {
                        for d in x.all("dataValidation") {
                            let ranges = sqref(id, d.attr("sqref").unwrap_or(""));
                            let f = |k: &str| d.kid(k).map(|x| x.text.clone());
                            Rc::make_mut(&mut sh.dv).extend(validation(b, d, ranges, f("formula1"), f("formula2")));
                        }
                    }
                    "hyperlinks" => {
                        for h in x.all("hyperlink") {
                            let Some(g) = h.attr("ref").and_then(|g| Range::parse(id, g)) else { continue };
                            let mut t = rid(h).and_then(|i| rl.iter().find(|r| r.id == i)).map_or(String::new(), |r| r.target.clone());
                            if let Some(l) = h.attr("location") {
                                t = format!("{t}#{l}");
                            }
                            Rc::make_mut(&mut sh.links).insert((g.r1, g.c1), t);
                        }
                    }
                    "printOptions" => {
                        let f = |k: &str| matches!(x.attr(k), Some("1" | "true"));
                        let p = Rc::make_mut(&mut sh.page);
                        (p.center_h, p.center_v, p.grid, p.headings) = (f("horizontalCentered"), f("verticalCentered"), f("gridLines"), f("headings"));
                    }
                    "pageMargins" => {
                        let p = Rc::make_mut(&mut sh.page);
                        for (m, k) in p.margins.iter_mut().zip(["left", "right", "top", "bottom", "header", "footer"]) {
                            *m = x.num(k).unwrap_or(*m);
                        }
                    }
                    "pageSetup" => {
                        let p = Rc::make_mut(&mut sh.page);
                        p.paper = x.num("paperSize").unwrap_or(9);
                        p.landscape = x.attr("orientation") == Some("landscape");
                        p.scale = x.num("scale").unwrap_or(100);
                        fit_to = (x.num("fitToWidth").unwrap_or(1), x.num("fitToHeight").unwrap_or(1));
                    }
                    "headerFooter" => {
                        let p = Rc::make_mut(&mut sh.page);
                        let f = |k: &str| x.kid(k).map_or(String::new(), |k| k.text.clone());
                        (p.header, p.footer) = (f("oddHeader"), f("oddFooter"));
                    }
                    "rowBreaks" => Rc::make_mut(&mut sh.page).row_breaks = x.all("brk").filter_map(|k| k.num("id")).collect(),
                    "colBreaks" => Rc::make_mut(&mut sh.page).col_breaks = x.all("brk").filter_map(|k| k.num("id")).collect(),
                    "extLst" => ext.push(x),
                    _ => {}
                }
            }
            _ => {}
        }
    }
    if fit {
        Rc::make_mut(&mut sh.page).fit = Some(fit_to);
    }
    cfs.sort_by_key(|x| x.0);
    sh.cf = Rc::new(cfs.into_iter().map(|x| x.1).collect());
    for x in &ext {
        extras(b, sh, x, th);
    }
    // フィルターで隠れた行と、手で隠した行を分ける
    let on = sh.filter.as_ref().filter(|f| !f.cols.is_empty()).map(|f| f.range);
    let mut areas: Vec<Range> = on.into_iter().collect();
    for rel in &rl {
        match &*rel.kind {
            "table" => {
                if let Some(t) = z.text(&rel.target).and_then(|t| xml::parse(&t)).and_then(|n| table(b, n.find("table")?, id, sty)) {
                    if t.filter.as_ref().is_some_and(|f| !f.cols.is_empty()) {
                        areas.push(t.range);
                    }
                    sh.tables.push(Rc::new(t));
                }
            }
            "comments" => {
                if let Some(n) = z.text(&rel.target).and_then(|t| xml::parse(&t)) {
                    let au: Vec<String> = n.find("authors").map_or(vec![], |a| a.all("author").map(|x| x.text.clone()).collect());
                    for c in n.find("commentList").into_iter().flat_map(|l| l.all("comment")) {
                        let Some(k) = c.attr("ref").and_then(parse_cell) else { continue };
                        let text: String = c.kid("text").map_or(String::new(), |t| {
                            t.kids.iter().filter(|k| k.name != "rPh").map(|k| if k.name == "t" { k.text.clone() } else { k.kid("t").map_or(String::new(), |t| t.text.clone()) }).collect()
                        });
                        let author = c.num::<usize>("authorId").and_then(|i| au.get(i)).cloned().unwrap_or_default();
                        Rc::make_mut(&mut sh.notes).insert(k, Note { author, text: text.replace("\r\n", "\n"), show: false });
                    }
                }
            }
            "drawing" => drawing(z, b, sh, &rel.target, th),
            "pivotTable" => {
                if let Some(p) = native_pivot(z, b, &rel.target, id) {
                    sh.pivots.push(Rc::new(p));
                } else {
                    b.lossy.push(i18n::t("ピボットテーブルの定義（表示中の値は残ります）").into());
                }
            }
            _ => {}
        }
    }
    for r in hidden_rows {
        let f = areas.iter().any(|g| r > g.r1 && r <= g.r2);
        let i = sh.row_mut(r);
        i.filtered = f;
        i.hidden = !f;
    }
    b.sheets[si] = s;
    Ok(need)
}

#[allow(clippy::too_many_arguments)]
fn cells(rd: &mut Reader, b: &Book, sh: &mut Sheet, shared: &[Rc<str>], xf: &dyn Fn(Option<usize>) -> u32, d1904: bool, dynamic: bool, hidden: &mut Vec<u32>) -> bool {
    let mut need = false;
    let mut masters: BTreeMap<u32, Rc<Formula>> = BTreeMap::new();
    let (mut r, mut c) = (0u32, 0u16);
    let mut first = true;
    let mut arrays: Vec<Range> = vec![];
    loop {
        match rd.next() {
            Ev::Open("row", a, _) => {
                r = a.num::<u32>("r").map_or(if first { 0 } else { r + 1 }, |x| x.saturating_sub(1)).min(MAX_ROW);
                first = false;
                c = 0;
                row_info(a, sh, r, xf, hidden);
            }
            Ev::Open("c", a, empty) => {
                let (mut st, mut ty, mut cm) = (0, None, false);
                for (k, v) in a.iter() {
                    match k {
                        "r" => {
                            if let Some(p) = parse_cell(&v) {
                                (r, c) = p;
                            }
                        }
                        "s" => st = xf(v.parse().ok()),
                        "t" => ty = Some(v),
                        "cm" => cm = dynamic && v != "0",
                        _ => {}
                    }
                }
                let mut x = Cell { s: st, ..Default::default() };
                let mut has_v = false;
                if !empty {
                    loop {
                        match rd.next() {
                            Ev::Open("v", ..) => {
                                let t = rd.text();
                                has_v = true;
                                x.v = match ty.as_deref() {
                                    Some("s") => t.trim().parse::<usize>().ok().and_then(|i| shared.get(i)).map_or(Value::Empty, |s| Value::Str(s.clone())),
                                    Some("str") => Value::from(unx(t)),
                                    Some("b") => Value::Bool(t.trim() == "1"),
                                    Some("e") => Value::Err(Er::parse(t.trim()).unwrap_or(Er::Value)),
                                    Some("d") => numfmt::parse_number(&t.replace('T', " ").replace('-', "/")).map_or(Value::from(t.as_str()), |n| Value::Num(n.0)),
                                    _ => t.trim().parse::<f64>().map_or(Value::Empty, Value::Num),
                                };
                            }
                            Ev::Open("is", ..) => {
                                has_v = true;
                                x.v = rich(rd).0.into();
                            }
                            Ev::Open("f", a, _) => {
                                let (kind, si) = (a.get("t"), a.num::<u32>("si"));
                                let g = a.get("ref").and_then(|g| Range::parse(sh.id, &g));
                                let t = unx(rd.text());
                                match kind.as_deref() {
                                    Some("shared") if t.trim().is_empty() => {
                                        // 相対位置で持っているので、元の式をそのまま共有できる
                                        x.f = si.and_then(|i| masters.get(&i)).cloned();
                                    }
                                    // What-If のデータテーブル: 結果の範囲と入力セルを覚えて、開いたあと計算し直す
                                    Some("dataTable") => {
                                        let cell = |k: &str| a.get(k).and_then(|t| parse_cell(&t));
                                        if let (Some(g), Some(r1)) = (g, cell("r1")) {
                                            let two = matches!(a.get("dt2D").as_deref(), Some("1" | "true"));
                                            let row = matches!(a.get("dtr").as_deref(), Some("1" | "true"));
                                            let (row_in, col_in) = if two {
                                                (Some(r1), cell("r2"))
                                            } else if row {
                                                (Some(r1), None)
                                            } else {
                                                (None, Some(r1))
                                            };
                                            if g.r1 > 0 && g.c1 > 0 && (row_in.is_some() || col_in.is_some()) {
                                                let g = Range::new(sh.id, g.r1 - 1, g.c1 - 1, g.r2, g.c2);
                                                Rc::make_mut(&mut sh.dtables).push(DataTable { g, row_in, col_in });
                                            }
                                        }
                                    }
                                    Some("array") => {
                                        let mut f = formula(b, &t, r, c, false);
                                        // 細工された巨大な範囲で、メモリを使い切らないように
                                        let g = g.filter(|g| g.rows() as u64 * g.cols() as u64 <= 5_000_000);
                                        let dim = g.map_or((1, 1), |g| (g.rows() as u32, g.cols() as u16));
                                        if !cm {
                                            Rc::make_mut(&mut f).cse = Some(dim);
                                        }
                                        if dim != (1, 1) {
                                            sh.spills.insert((r, c), dim);
                                            if arrays.len() < 10_000 {
                                                arrays.extend(g);
                                            }
                                        }
                                        x.f = Some(f);
                                    }
                                    _ if !t.trim().is_empty() => {
                                        let f = formula(b, &t, r, c, true);
                                        if let Some(i) = si {
                                            masters.insert(i, f.clone());
                                        }
                                        x.f = Some(f);
                                    }
                                    _ => {}
                                }
                            }
                            Ev::Open(..) => {
                                rd.text();
                            }
                            Ev::Close(_) | Ev::Eof => break,
                            _ => {}
                        }
                    }
                } else {
                    rd.next();
                }
                need |= x.f.is_some() && !has_v;
                if d1904 {
                    if let Value::Num(n) = &mut x.v {
                        if numfmt::is_date(&b.styles.get(x.s).fmt) && *n >= 1.0 {
                            *n += 1462.0;
                        }
                    }
                }
                if x.f.is_none() && arrays.iter().any(|g| g.has(r, c)) {
                    x.spill = true;
                }
                if x.f.is_some() || !x.v.is_empty() || x.s != 0 || sh.style_at(r, c) != 0 {
                    sh.put(r, c, x);
                }
                c = c.saturating_add(1).min(MAX_COL);
            }
            Ev::Close("sheetData") | Ev::Eof => return need,
            _ => {}
        }
    }
}
fn row_info(a: Attrs, sh: &mut Sheet, r: u32, xf: &dyn Fn(Option<usize>) -> u32, hidden: &mut Vec<u32>) {
    let mut i = RowInfo::default();
    let yes = |v: &str| v == "1" || v == "true";
    let (mut st, mut cf) = (None, false);
    for (k, v) in a.iter() {
        match k {
            "ht" => i.height = v.parse().ok(),
            "customHeight" => i.custom = yes(&v),
            "hidden" => {
                if yes(&v) {
                    hidden.push(r);
                }
            }
            "outlineLevel" => i.level = v.parse().unwrap_or(0),
            "collapsed" => i.collapsed = yes(&v),
            "s" => st = v.parse().ok(),
            "customFormat" => cf = yes(&v),
            _ => {}
        }
    }
    if cf {
        i.style = xf(st);
    }
    if i.height == Some(sh.def_h) && !i.custom {
        i.height = None;
    }
    if i != RowInfo::default() {
        *sh.row_mut(r) = i;
    }
}
fn cfvo(b: &Book, n: &Node, at: (u32, u16)) -> Cfvo {
    let v = n.attr("val").map(String::from).or_else(|| n.kid("f").map(|f| f.text.clone())).unwrap_or_default();
    let num = v.parse::<f64>();
    match (n.attr("type").unwrap_or("num"), num) {
        ("min" | "autoMin", _) => Cfvo::Min,
        ("max" | "autoMax", _) => Cfvo::Max,
        ("percent", Ok(x)) => Cfvo::Percent(x),
        ("percentile", Ok(x)) => Cfvo::Percentile(x),
        ("num", Ok(x)) => Cfvo::Num(x),
        _ => Cfvo::Formula(formula(b, &v, at.0, at.1, false)),
    }
}
fn rule(b: &Book, c: &Node, at: (u32, u16), th: &Theme) -> Option<Rule> {
    let f: Vec<Rc<Formula>> = c.all("formula").map(|x| formula(b, &x.text, at.0, at.1, false)).collect();
    let yes = |k: &str| matches!(c.attr(k), Some("1" | "true"));
    let text = || c.attr("text").unwrap_or("").to_string();
    Some(match c.attr("type")? {
        "cellIs" => Rule::CellIs(OPS.iter().position(|o| Some(*o) == c.attr("operator"))? as u8, f.first()?.clone(), f.get(1).cloned()),
        "expression" => Rule::Expr(f.first()?.clone()),
        "containsText" => Rule::Text(0, text()),
        "notContainsText" => Rule::Text(1, text()),
        "beginsWith" => Rule::Text(2, text()),
        "endsWith" => Rule::Text(3, text()),
        "timePeriod" => Rule::Time(TIME_PERIODS.iter().position(|o| Some(*o) == c.attr("timePeriod"))? as u8),
        "top10" => Rule::Top { n: c.num("rank").unwrap_or(10), pct: yes("percent"), bottom: yes("bottom") },
        "aboveAverage" => Rule::Avg { below: c.attr("aboveAverage") == Some("0"), equal: yes("equalAverage") },
        "duplicateValues" => Rule::Dup(true),
        "uniqueValues" => Rule::Dup(false),
        "containsBlanks" => Rule::Blanks(true),
        "notContainsBlanks" => Rule::Blanks(false),
        "containsErrors" => Rule::Errors(true),
        "notContainsErrors" => Rule::Errors(false),
        "colorScale" => {
            let s = c.kid("colorScale")?;
            Rule::Scale(s.all("cfvo").map(|x| cfvo(b, x, at)).zip(s.all("color").map(|x| th.color(x).unwrap_or(0xFFFFFF))).collect())
        }
        "dataBar" => {
            let s = c.kid("dataBar")?;
            let v: Vec<Cfvo> = s.all("cfvo").map(|x| cfvo(b, x, at)).collect();
            Rule::Bar { min: v.first()?.clone(), max: v.get(1)?.clone(), color: s.kid("color").and_then(|x| th.color(x)).unwrap_or(0x638EC6), solid: false, only: s.attr("showValue") == Some("0") }
        }
        "iconSet" => {
            let s = c.kid("iconSet")?;
            let set = s.attr("iconSet").unwrap_or("3TrafficLights1");
            Rule::Icons {
                set: ICONS.iter().position(|x| *x == set)? as u8,
                th: s.all("cfvo").map(|x| cfvo(b, x, at)).collect(),
                reverse: s.attr("reverse") == Some("1"),
                only: s.attr("showValue") == Some("0"),
            }
        }
        _ => return None,
    })
}
fn validation(b: &Book, d: &Node, ranges: Vec<Range>, f1: Option<String>, f2: Option<String>) -> Option<Validation> {
    let at = ranges.first().map(|g| (g.r1, g.c1))?;
    let yes = |k: &str| matches!(d.attr(k), Some("1" | "true"));
    let s = |k: &str| unx(d.attr(k).unwrap_or("").into());
    let f = |t: Option<String>| t.filter(|t| !t.trim().is_empty()).map(|t| formula(b, &t, at.0, at.1, false));
    Some(Validation {
        ranges,
        kind: DV_KINDS.iter().position(|k| Some(*k) == d.attr("type")).unwrap_or(0) as u8,
        op: OPS.iter().position(|k| Some(*k) == d.attr("operator")).unwrap_or(0) as u8,
        f1: f(f1),
        f2: f(f2),
        blank: yes("allowBlank"),
        dropdown: !yes("showDropDown"),
        prompt: (s("promptTitle"), s("prompt")),
        error: (s("errorTitle"), s("error")),
        show_prompt: yes("showInputMessage"),
        show_error: yes("showErrorMessage"),
        err_style: match d.attr("errorStyle") {
            Some("warning") => 1,
            Some("information") => 2,
            _ => 0,
        },
    })
}
fn filter(x: &Node, id: u16, sty: &Sty) -> Option<AutoFilter> {
    let range = Range::parse(id, x.attr("ref")?)?;
    let mut cols = BTreeMap::new();
    for c in x.all("filterColumn") {
        let Some(k) = c.num::<u16>("colId") else { continue };
        let yes = |n: &Node, k: &str| matches!(n.attr(k), Some("1" | "true"));
        let f = if let Some(f) = c.kid("filters") {
            if f.kid("dateGroupItem").is_some() {
                continue;
            }
            FilterCol::Values(f.all("filter").filter_map(|x| x.attr("val").map(String::from)).collect(), yes(f, "blank"))
        } else if let Some(f) = c.kid("customFilters") {
            let l = f.all("customFilter").map(|x| (OPS.iter().position(|o| Some(*o) == x.attr("operator")).unwrap_or(2) as u8, x.attr("val").unwrap_or("").to_string())).collect();
            FilterCol::Custom(l, yes(f, "and"))
        } else if let Some(f) = c.kid("top10") {
            FilterCol::Top(f.num("val").unwrap_or(10.0), yes(f, "percent"), f.attr("top") == Some("0"))
        } else if let Some(f) = c.kid("dynamicFilter") {
            match f.attr("type") {
                Some("aboveAverage") => FilterCol::Avg(true),
                Some("belowAverage") => FilterCol::Avg(false),
                _ => continue,
            }
        } else if let Some(f) = c.kid("colorFilter") {
            let fill = f.attr("cellColor") != Some("0");
            let Some(d) = f.num::<usize>("dxfId").and_then(|i| sty.dxfs.get(i)) else { continue };
            let Some(v) = (if fill { d.fill } else { d.color.or(d.fill) }) else { continue };
            FilterCol::Color(v, fill)
        } else {
            continue;
        };
        cols.insert(k, f);
    }
    Some(AutoFilter { range, cols })
}
fn table(b: &Book, x: &Node, id: u16, sty: &Sty) -> Option<Table> {
    let range = Range::parse(id, x.attr("ref")?)?;
    let st = x.kid("tableStyleInfo");
    let yes = |k: &str| st.is_some_and(|s| matches!(s.attr(k), Some("1" | "true")));
    let header = x.attr("headerRowCount") != Some("0");
    Some(Table {
        id: x.num("id").unwrap_or(1),
        name: x.attr("displayName").or(x.attr("name"))?.into(),
        range,
        header,
        totals: x.num::<u32>("totalsRowCount").unwrap_or(0) > 0,
        cols: x
            .kid("tableColumns")?
            .all("tableColumn")
            .map(|c| TCol {
                name: unx(c.attr("name").unwrap_or("").into()).into(),
                total: TOTAL_FN.iter().position(|f| Some(*f) == c.attr("totalsRowFunction")).unwrap_or(0) as u8,
                label: c.attr("totalsRowLabel").unwrap_or("").into(),
                calc: c.kid("calculatedColumnFormula").map(|f| formula(b, &f.text, range.r1 + 1, range.c1, true)),
            })
            .collect(),
        style: st.and_then(|s| s.attr("name")).unwrap_or("").into(),
        banded: yes("showRowStripes"),
        first_col: yes("showFirstColumn"),
        last_col: yes("showLastColumn"),
        filter: x.kid("autoFilter").and_then(|f| filter(f, id, sty)),
    })
}
/// スパークラインと、別シートを参照する入力規則（拡張領域にある）
fn extras(b: &Book, sh: &mut Sheet, x: &Node, th: &Theme) {
    let id = sh.id;
    for e in x.all("ext") {
        for g in e.kid("sparklineGroups").into_iter().flat_map(|g| g.all("sparklineGroup")) {
            let kind = match g.attr("type") {
                Some("column") => 1,
                Some("stacked") => 2,
                _ => 0,
            };
            let color = g.kid("colorSeries").and_then(|c| th.color(c)).unwrap_or(0x376092);
            for s in g.kid("sparklines").into_iter().flat_map(|s| s.all("sparkline")) {
                let Some(at) = s.kid("sqref").and_then(|q| parse_cell(q.text.trim())) else { continue };
                let Some(src) = s.kid("f").and_then(|f| src_ref(b, id, f.text.trim())) else { continue };
                Rc::make_mut(&mut sh.sparks).push(Spark { r: at.0, c: at.1, src, kind, color, markers: g.attr("markers") == Some("1") });
            }
        }
        // 塗りつぶし（単色）のデータバー
        for f in e.kid("conditionalFormattings").into_iter().flat_map(|g| g.all("conditionalFormatting")) {
            let rs = sqref(id, f.kid("sqref").map_or("", |q| &q.text));
            if f.find("dataBar").is_some_and(|d| d.attr("gradient") == Some("0")) && sh.cf.iter().any(|c| c.ranges == rs) {
                for c in Rc::make_mut(&mut sh.cf).iter_mut().filter(|c| c.ranges == rs) {
                    if let Rule::Bar { solid, .. } = &mut c.rule {
                        *solid = true;
                    }
                }
            }
        }
        for d in e.kid("dataValidations").into_iter().flat_map(|g| g.all("dataValidation")) {
            let ranges = sqref(id, d.kid("sqref").map_or("", |q| &q.text));
            let f = |k: &str| d.kid(k).map(|x| x.deep_text());
            Rc::make_mut(&mut sh.dv).extend(validation(b, d, ranges, f("formula1"), f("formula2")));
        }
    }
}
/// 'シート'!$A$1:$B$2 を範囲にする
pub fn src_ref(b: &Book, own: u16, t: &str) -> Option<Range> {
    let t = t.trim().trim_start_matches('(').trim_end_matches(')');
    let (id, a) = match t.rsplit_once('!') {
        Some((s, a)) => (b.sheet_by_name(&s.trim_matches('\'').replace("''", "'"))?.id, a),
        None => (own, t),
    };
    Range::parse(id, &a.replace('$', "")).or_else(|| {
        let d = b.find_name(a, own)?;
        match b.eval_raw(&d.f, own, 0, 0) {
            Value::Ref(g) => Some(g),
            _ => None,
        }
    })
}
const EMU: f32 = 9525.0;
fn drawing(z: &Zip, b: &mut Book, sh: &mut Sheet, path: &str, th: &Theme) {
    let Some(doc) = z.text(path).and_then(|t| xml::parse(&t)) else { return };
    let Some(w) = doc.find("wsDr") else { return };
    let rl = rels(z, path);
    let pos = |n: &Node| -> (u16, f32, u32, f32) {
        let g = |k: &str| n.kid(k).and_then(|x| x.text.trim().parse::<f64>().ok()).unwrap_or(0.0);
        (g("col") as u16, g("colOff") as f32 / EMU, g("row") as u32, g("rowOff") as f32 / EMU)
    };
    for a in &w.kids {
        let (c, dx, r, dy) = a.kid("from").map_or((0, 0.0, 0, 0.0), &pos);
        let size = |n: &Node| (n.num::<f32>("cx").unwrap_or(0.0) / EMU, n.num::<f32>("cy").unwrap_or(0.0) / EMU);
        let (w, h) = if let Some(t) = a.kid("to") {
            let (c2, dx2, r2, dy2) = pos(t);
            let w: f32 = (c..c2).map(|c| sh.col_px(c)).sum::<f32>() - dx + dx2;
            let h: f32 = (r..r2.min(r.saturating_add(5000))).map(|r| sh.row_px(r)).sum::<f32>() - dy + dy2;
            (w, h)
        } else {
            a.kid("ext").map_or((300.0, 200.0), size)
        };
        // 新しい形式のグラフは AlternateContent の中にある
        let body = a.kid("AlternateContent").and_then(|x| x.kid("Choice")).unwrap_or(a);
        let mut kinds = vec![];
        object(z, b, sh.id, body, &rl, th, &mut kinds);
        if let Some(g) = body.kid("grpSp") {
            b.lossy.push(i18n::t("図形のグループ化（1つずつの図形になります）").into());
            object(z, b, sh.id, g, &rl, th, &mut kinds);
        }
        for (kind, alt, rot) in kinds {
            sh.objs.push(Rc::new(Obj {
                r: r.min(MAX_ROW),
                c: c.min(MAX_COL),
                dx,
                dy,
                w: w.max(4.0),
                h: h.max(if matches!(&kind, ObjKind::Shape(s) if s.geom == 5) { 0.0 } else { 4.0 }),
                kind,
                alt,
                rot,
            }));
        }
    }
}
fn object(z: &Zip, b: &Book, id: u16, a: &Node, rl: &[Rel], th: &Theme, out: &mut Vec<(ObjKind, String, f32)>) {
    let part = |i: &str| rl.iter().find(|r| r.id == i && !r.external);
    for n in &a.kids {
        let alt = n.find("cNvPr").and_then(|x| x.attr("descr")).unwrap_or("").to_string();
        // 回転は 1/60000 度
        let rot = n.kid("spPr").and_then(|p| p.kid("xfrm")).and_then(|x| x.num::<f32>("rot")).map_or(0.0, |v| (v / 60000.0).rem_euclid(360.0));
        match &*n.name {
            "pic" => {
                let Some(r) = n.find("blip").and_then(rid).and_then(part) else { continue };
                let ext = match r.target.rsplit('.').next().unwrap_or("").to_lowercase().as_str() {
                    "png" => "png",
                    "jpg" | "jpeg" => "jpeg",
                    "gif" => "gif",
                    "bmp" => "bmp",
                    _ => continue,
                };
                if let Some(d) = z.get(&r.target) {
                    out.push((ObjKind::Image(Rc::new(d), ext), alt, rot));
                }
            }
            "graphicFrame" => {
                let Some(r) = n.find("graphicData").and_then(|g| g.kids.iter().find_map(rid)).and_then(part) else { continue };
                if let Some(c) = z.text(&r.target).and_then(|t| xml::parse(&t)).and_then(|d| chart::read(b, id, &d, th)) {
                    out.push((ObjKind::Chart(c), alt, 0.0));
                }
            }
            "sp" | "cxnSp" => {
                let Some(p) = n.kid("spPr") else { continue };
                let geom = p.kid("prstGeom").and_then(|g| g.attr("prst")).unwrap_or("rect");
                let tb = n.find("cNvSpPr").is_some_and(|x| x.attr("txBox") == Some("1"));
                let g = match geom {
                    _ if tb => 11,
                    "straightConnector1" => 5,
                    g => SHAPES.iter().position(|x| x.0 == g).unwrap_or(0),
                };
                let style = |k: &str| n.kid("style").and_then(|s| s.kid(k)).filter(|x| x.attr("idx") != Some("0")).and_then(|x| th.draw(x));
                let ln = p.kid("ln");
                let text = n.kid("txBody").map_or(String::new(), |t| t.all("p").map(|p| p.all("r").map(|r| r.kid("t").map_or("", |t| &t.text)).collect::<String>()).collect::<Vec<_>>().join("\n"));
                let rp = n.kid("txBody").and_then(|t| t.find("rPr"));
                out.push((
                    ObjKind::Shape(Shape {
                        geom: g as u8,
                        fill: if p.kid("noFill").is_some() { None } else { p.kid("solidFill").and_then(|f| th.draw(f)).or_else(|| style("fillRef")) },
                        line: if ln.is_some_and(|l| l.kid("noFill").is_some()) { None } else { ln.and_then(|l| l.kid("solidFill")).and_then(|f| th.draw(f)).or_else(|| style("lnRef")) },
                        width: ln.and_then(|l| l.num::<f32>("w")).map_or(1.0, |w| w / 12700.0),
                        text,
                        size: rp.and_then(|r| r.num("sz")).unwrap_or(1100),
                        color: rp.and_then(|r| r.kid("solidFill")).and_then(|f| th.draw(f)).or_else(|| n.kid("style").and_then(|s| s.kid("fontRef")).and_then(|x| th.draw(x))).unwrap_or(0),
                    }),
                    alt,
                    rot,
                ));
            }
            _ => {}
        }
    }
}
fn native_pivot(z: &Zip, b: &Book, path: &str, id: u16) -> Option<Pivot> {
    let doc = xml::parse(&z.text(path)?)?;
    let p = doc.find("pivotTableDefinition")?;
    let cache = rels(z, path).into_iter().find(|r| r.kind == "pivotCacheDefinition")?;
    let cd = xml::parse(&z.text(&cache.target)?)?;
    let s = cd.find("worksheetSource")?;
    let src = match (s.attr("ref"), s.attr("name")) {
        (Some(g), _) => Range::parse(b.sheet_by_name(s.attr("sheet")?)?.id, g)?,
        (None, Some(n)) => b.table(n).map(|t| Range { r2: t.data().r2, ..t.range }).or_else(|| src_ref(b, id, n))?,
        _ => return None,
    };
    // 集計フィールドは、式を持つキャッシュのフィールド
    let calc: Vec<(String, String)> =
        cd.find("cacheFields").map_or(vec![], |c| c.all("cacheField").filter_map(|f| Some((f.attr("name")?.to_string(), format!("={}", f.attr("formula")?.trim_start_matches('='))))).collect());
    let out = Range::parse(id, p.kid("location")?.attr("ref")?)?;
    let idx = |k: &str| p.kid(k).map_or(vec![], |f| f.all("field").filter_map(|x| x.num::<i32>("x")).filter(|i| *i >= 0).map(|i| i as usize).collect::<Vec<_>>());
    let pages: Vec<(usize, Option<Vec<String>>)> = p.kid("pageFields").map_or(vec![], |f| f.all("pageField").filter_map(|x| Some((x.num("fld")?, None))).collect());
    const F: [&str; 11] = ["sum", "count", "average", "max", "min", "product", "countNums", "stdDev", "stdDevp", "var", "varp"];
    let vals = p.kid("dataFields")?.all("dataField").filter_map(|d| Some((d.num("fld")?, F.iter().position(|f| Some(*f) == d.attr("subtotal")).unwrap_or(0) as u8, 0))).collect();
    let top = out.r1.saturating_sub(if pages.is_empty() { 0 } else { pages.len() as u32 + 1 });
    Some(Pivot {
        name: p.attr("name").unwrap_or("").into(),
        src,
        at: (top, out.c1),
        rows: idx("rowFields"),
        cols: idx("colFields"),
        vals,
        filters: pages,
        out: Some(Range { r1: top, ..out }),
        group: Default::default(),
        calc,
    })
}
fn pivots(b: &mut Book, k: &Node) {
    let nums = |s: &str| s.split(',').filter_map(|x| x.parse().ok()).collect::<Vec<usize>>();
    for p in k.all("pivot") {
        let a = |k: &str| p.attr(k).unwrap_or("");
        let Some(si) = b.sheet_by_name(a("sheet")).and_then(|s| b.pos(s.id)) else { continue };
        let id = b.sheets[si].id;
        let (Some(src), Some(at)) = (src_ref(b, id, a("src")), parse_cell(a("at"))) else { continue };
        let v = Pivot {
            name: a("name").into(),
            src,
            at,
            rows: nums(a("rows")),
            cols: nums(a("cols")),
            vals: p.all("val").map(|v| (v.num("f").unwrap_or(0), v.num::<u8>("agg").unwrap_or(0).min(10), v.num("show").unwrap_or(0))).collect(),
            filters: p.all("filter").map(|f| (f.num("f").unwrap_or(0), (f.attr("all") != Some("1")).then(|| f.all("item").map(|i| i.text.clone()).collect()))).collect(),
            out: Range::parse(id, a("out")),
            group: p.all("group").filter_map(|g| Some((g.num("f")?, g.num("by")?))).collect(),
            calc: p.all("calc").map(|c| (c.attr("name").unwrap_or("").to_string(), c.attr("f").unwrap_or("").to_string())).collect(),
        };
        b.sheet_mut(si).pivots.push(Rc::new(v));
    }
}
