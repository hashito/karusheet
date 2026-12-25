//! xlsx の書き出し。
use super::read::builtin_id;
use super::{chart, zip, NS_MAIN, NS_REL, PAD};
use crate::book::Book;
use crate::formula::*;
use crate::funcs;
use crate::numfmt;
use crate::sheet::*;
use crate::style::*;
use crate::value::*;
use crate::xml::esc;
use std::collections::HashMap;
use std::fmt::Write;
use std::rc::Rc;

const DOC: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n";
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const EMU: f32 = 9525.0;

/// セルの文字列。_x0041_ のような並びは読み戻しで化けないよう逃がす
fn xesc(s: &str) -> String {
    if s.contains("_x") {
        let mut o = String::new();
        let mut r = s;
        while let Some(i) = r.find("_x") {
            o.push_str(&r[..i]);
            let b = r.as_bytes();
            let code = b.len() > i + 6 && b[i + 6] == b'_' && b[i + 2..i + 6].iter().all(u8::is_ascii_hexdigit);
            o.push_str(if code { "_x005F_x" } else { "_x" });
            r = &r[i + 2..];
        }
        esc(&(o + r))
    } else {
        esc(s)
    }
}
fn cell_text(s: &str) -> String {
    let t = xesc(s);
    let sp = s.starts_with(char::is_whitespace) || s.ends_with(char::is_whitespace) || s.contains(['\n', '\t']) || s.contains("  ");
    format!("<t{}>{t}</t>", if sp { " xml:space=\"preserve\"" } else { "" })
}
const ARRAY_FN: &[&str] = &[
    "TRANSPOSE",
    "MMULT",
    "MINVERSE",
    "MUNIT",
    "FREQUENCY",
    "LINEST",
    "LOGEST",
    "TREND",
    "GROWTH",
    "MODE.MULT",
    "UNIQUE",
    "SEQUENCE",
    "RANDARRAY",
    "SORTBY",
    "FILTER",
    "SORT",
    "VSTACK",
    "HSTACK",
    "TOROW",
    "TOCOL",
    "WRAPROWS",
    "WRAPCOLS",
    "TAKE",
    "DROP",
    "CHOOSEROWS",
    "CHOOSECOLS",
    "EXPAND",
    "TEXTSPLIT",
    "MAP",
    "REDUCE",
    "SCAN",
    "MAKEARRAY",
    "BYROW",
    "BYCOL",
    "LET",
    "LAMBDA",
    "GROUPBY",
    "PIVOTBY",
    "REGEXEXTRACT",
];
/// 配列になりうる式か
fn multi(e: &Expr) -> bool {
    match e {
        Expr::Range(..) | Expr::Array(_) | Expr::Spill(_) | Expr::Colon(..) | Expr::Name(..) | Expr::Call(..) => true,
        Expr::Table { part, c2, .. } => part & T_THIS == 0 || c2.is_some(),
        Expr::Paren(a) | Expr::Neg(a) | Expr::Plus(a) | Expr::Pct(a) => multi(a),
        Expr::Bin(_, a, b) => multi(a) || multi(b),
        Expr::Func(f, a) => {
            let d = &funcs::all()[*f as usize];
            ARRAY_FN.contains(&d.name)
                || a.iter().enumerate().any(|(i, x)| matches!(d.kind(i), b'n' | b's' | b'b') && multi(x))
                || (matches!(d.name, "IF" | "IFERROR" | "IFNA" | "CHOOSE" | "SWITCH" | "IFS") && a.iter().any(multi))
        }
        _ => false,
    }
}
/// 動的配列の数式として保存すべきか（そうでないと Excel が暗黙の共通部分を取る）
fn dynamic(e: &Expr) -> bool {
    let mut d = multi(e);
    e.walk(&mut |x| {
        d |= match x {
            Expr::Bin(_, a, b) => multi(a) || multi(b),
            Expr::Neg(a) | Expr::Pct(a) => multi(a),
            Expr::Func(..) => !matches!(x, Expr::Func(f, _) if funcs::all()[*f as usize].name == "SUMPRODUCT") && multi(x),
            Expr::Call(..) | Expr::Spill(_) => true,
            _ => false,
        }
    });
    d
}

struct W<'a> {
    b: &'a Book,
    z: zip::Writer,
    sst: HashMap<Rc<str>, u32>,
    strs: Vec<Rc<str>>,
    count: usize,
    dxfs: Vec<String>,
    types: String,
    dynamic: bool,
    charts: usize,
    chartex: usize,
    draws: usize,
    media: HashMap<*const Vec<u8>, String>,
    tables: usize,
    notes: usize,
}
fn rel_xml(v: &[(String, &str, String, bool)]) -> String {
    let mut o = format!("{DOC}<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">");
    for (id, ty, t, ext) in v {
        let ty = if ty.contains("://") { ty.to_string() } else { format!("{REL}/{ty}") };
        let _ = write!(o, "<Relationship Id=\"{id}\" Type=\"{ty}\" Target=\"{}\"{}/>", esc(t), if *ext { " TargetMode=\"External\"" } else { "" });
    }
    o + "</Relationships>"
}
fn color(tag: &str, c: Rgb) -> String {
    if c == AUTO {
        format!("<{tag} auto=\"1\"/>")
    } else {
        format!("<{tag} rgb=\"FF{:06X}\"/>", c & 0xFFFFFF)
    }
}
fn sq(v: &[Range]) -> String {
    v.iter().map(|g| g.a1()).collect::<Vec<_>>().join(" ")
}
fn flag(o: &mut String, k: &str, v: bool) {
    if v {
        let _ = write!(o, " {k}=\"1\"");
    }
}

pub fn save(b: &Book) -> Result<Vec<u8>, String> {
    let mut w = W {
        b,
        z: Default::default(),
        sst: Default::default(),
        strs: vec![],
        count: 0,
        dxfs: vec![],
        types: String::new(),
        dynamic: false,
        charts: 0,
        chartex: 0,
        draws: 0,
        media: Default::default(),
        tables: 0,
        notes: 0,
    };
    let mut wr = vec![];
    for i in 0..b.sheets.len() {
        w.sheet(i);
        wr.push((format!("rId{}", i + 1), "worksheet", format!("worksheets/sheet{}.xml", i + 1), false));
    }
    let n = b.sheets.len();
    wr.push((format!("rId{}", n + 1), "styles", "styles.xml".into(), false));
    wr.push((format!("rId{}", n + 2), "sharedStrings", "sharedStrings.xml".into(), false));
    wr.push((format!("rId{}", n + 3), "theme", "theme/theme1.xml".into(), false));
    if w.dynamic {
        wr.push((format!("rId{}", n + 4), "sheetMetadata", "metadata.xml".into(), false));
        w.part("xl/metadata.xml", "application/vnd.openxmlformats-officedocument.spreadsheetml.sheetMetadata+xml", format!("{DOC}<metadata xmlns=\"{NS_MAIN}\" xmlns:xda=\"http://schemas.microsoft.com/office/spreadsheetml/2017/dynamicarray\"><metadataTypes count=\"1\"><metadataType name=\"XLDAPR\" minSupportedVersion=\"120000\" copy=\"1\" pasteAll=\"1\" pasteValues=\"1\" merge=\"1\" splitFirst=\"1\" rowColShift=\"1\" clearFormats=\"1\" clearComments=\"1\" assign=\"1\" coerce=\"1\" cellMeta=\"1\"/></metadataTypes><futureMetadata name=\"XLDAPR\" count=\"1\"><bk><extLst><ext uri=\"{{bdbb8cdc-fa1e-496e-a857-3c3f30c029c3}}\"><xda:dynamicArrayProperties fDynamic=\"1\" fCollapsed=\"0\"/></ext></extLst></bk></futureMetadata><cellMetadata count=\"1\"><bk><rc t=\"1\" v=\"0\"/></bk></cellMetadata></metadata>"));
    }
    if b.sheets.iter().any(|s| !s.pivots.is_empty()) {
        wr.push((format!("rId{}", n + 5), "customXml", "../customXml/item1.xml".into(), false));
        let x = w.pivots();
        w.z.add("customXml/item1.xml", x.as_bytes());
    }
    w.workbook();
    w.z.add("xl/_rels/workbook.xml.rels", rel_xml(&wr).as_bytes());
    let s = w.styles();
    w.part("xl/styles.xml", "application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml", s);
    let mut s = format!("{DOC}<sst xmlns=\"{NS_MAIN}\" count=\"{}\" uniqueCount=\"{}\">", w.count, w.strs.len());
    for t in &w.strs {
        s += "<si>";
        s += &cell_text(t);
        s += "</si>";
    }
    w.part("xl/sharedStrings.xml", "application/vnd.openxmlformats-officedocument.spreadsheetml.sharedStrings+xml", s + "</sst>");
    w.part("xl/theme/theme1.xml", "application/vnd.openxmlformats-officedocument.theme+xml", theme());
    w.part(
        "docProps/app.xml",
        "application/vnd.openxmlformats-officedocument.extended-properties+xml",
        format!("{DOC}<Properties xmlns=\"http://schemas.openxmlformats.org/officeDocument/2006/extended-properties\"><Application>Karu Sheet</Application></Properties>"),
    );
    w.z.add("_rels/.rels", rel_xml(&[("rId1".into(), "officeDocument", "xl/workbook.xml".into(), false), ("rId2".into(), "extended-properties", "docProps/app.xml".into(), false)]).as_bytes());
    let t = format!("{DOC}<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"xml\" ContentType=\"application/xml\"/><Default Extension=\"png\" ContentType=\"image/png\"/><Default Extension=\"jpeg\" ContentType=\"image/jpeg\"/><Default Extension=\"gif\" ContentType=\"image/gif\"/><Default Extension=\"bmp\" ContentType=\"image/bmp\"/><Default Extension=\"vml\" ContentType=\"application/vnd.openxmlformats-officedocument.vmlDrawing\"/>{}</Types>", w.types);
    w.z.add("[Content_Types].xml", t.as_bytes());
    Ok(w.z.finish())
}

impl W<'_> {
    fn part(&mut self, name: &str, ty: &str, data: String) {
        let _ = write!(self.types, "<Override PartName=\"/{name}\" ContentType=\"{ty}\"/>");
        self.z.add(name, data.as_bytes());
    }
    fn fml(&self, f: &Formula, at: (u32, u16)) -> String {
        xesc(&self.b.print(f, at.0, at.1, true))
    }
    fn str_id(&mut self, s: &Rc<str>) -> u32 {
        self.count += 1;
        if let Some(i) = self.sst.get(s) {
            return *i;
        }
        let i = self.strs.len() as u32;
        self.sst.insert(s.clone(), i);
        self.strs.push(s.clone());
        i
    }
    fn dxf(&mut self, d: &Dxf) -> Option<usize> {
        if *d == Dxf::default() {
            return None;
        }
        let mut o = String::from("<dxf>");
        if d.color.is_some() || d.bold.is_some() || d.italic.is_some() || d.strike.is_some() || d.under.is_some() {
            o += "<font>";
            for (k, v) in [("b", d.bold), ("i", d.italic), ("strike", d.strike)] {
                if let Some(v) = v {
                    let _ = write!(o, "<{k} val=\"{}\"/>", v as u8);
                }
            }
            if let Some(v) = d.under {
                o += if v { "<u/>" } else { "<u val=\"none\"/>" };
            }
            if let Some(c) = d.color {
                o += &color("color", c);
            }
            o += "</font>";
        }
        if let Some(f) = &d.fmt {
            let _ = write!(o, "<numFmt numFmtId=\"{}\" formatCode=\"{}\"/>", 300 + self.dxfs.len(), esc(f));
        }
        if let Some(c) = d.fill {
            let _ = write!(o, "<fill><patternFill patternType=\"solid\">{}{}</patternFill></fill>", color("fgColor", c), color("bgColor", c));
        }
        if let Some(c) = d.border {
            let l = color("color", c);
            let _ = write!(o, "<border><left style=\"thin\">{l}</left><right style=\"thin\">{l}</right><top style=\"thin\">{l}</top><bottom style=\"thin\">{l}</bottom></border>");
        }
        o += "</dxf>";
        Some(self.dxfs.iter().position(|x| *x == o).unwrap_or_else(|| {
            self.dxfs.push(o);
            self.dxfs.len() - 1
        }))
    }

    fn workbook(&mut self) {
        let b = self.b;
        let mut o = format!("{DOC}<workbook xmlns=\"{NS_MAIN}\" xmlns:r=\"{NS_REL}\"><workbookPr defaultThemeVersion=\"166925\"/>");
        if b.locked {
            o += "<workbookProtection lockStructure=\"1\"/>";
        }
        let _ = write!(o, "<bookViews><workbookView xWindow=\"0\" yWindow=\"0\" windowWidth=\"28800\" windowHeight=\"15000\" activeTab=\"{}\"/></bookViews><sheets>", b.active);
        for (i, s) in b.sheets.iter().enumerate() {
            let _ = write!(o, "<sheet name=\"{}\" sheetId=\"{}\"{} r:id=\"rId{}\"/>", esc(&s.name), i + 1, ["", " state=\"hidden\"", " state=\"veryHidden\""][s.state as usize], i + 1);
        }
        o += "</sheets>";
        let mut names: Vec<(String, String)> = vec![];
        for d in b.names.iter().filter(|d| d.f.opaque.is_none()) {
            let sc = d.scope.and_then(|i| b.pos(i)).map_or(String::new(), |i| format!(" localSheetId=\"{i}\""));
            let mut a = format!("name=\"{}\"{sc}", esc(&d.name));
            flag(&mut a, "hidden", d.hidden);
            if !d.comment.is_empty() {
                let _ = write!(a, " comment=\"{}\"", esc(&d.comment));
            }
            names.push((a, self.fml(&d.f, (0, 0))));
        }
        for (i, s) in b.sheets.iter().enumerate() {
            let q = quote_sheet(&s.name);
            let loc = |n: &str| format!("name=\"_xlnm.{n}\" localSheetId=\"{i}\"");
            if let Some(a) = &s.page.area {
                names.push((loc("Print_Area"), esc(&format!("{q}!{}", a.abs_a1()))));
            }
            let t: Vec<String> =
                s.page.title_cols.map(|(a, b)| format!("{q}!${}:${}", col_name(a), col_name(b))).into_iter().chain(s.page.title_rows.map(|(a, b)| format!("{q}!${}:${}", a + 1, b + 1))).collect();
            if !t.is_empty() {
                names.push((loc("Print_Titles"), esc(&t.join(","))));
            }
            if let Some(f) = &s.filter {
                names.push((loc("_FilterDatabase") + " hidden=\"1\"", esc(&format!("{q}!{}", f.range.abs_a1()))));
            }
        }
        if !names.is_empty() {
            names.sort();
            o += "<definedNames>";
            for (a, f) in names {
                let _ = write!(o, "<definedName {a}>{f}</definedName>");
            }
            o += "</definedNames>";
        }
        o += "<calcPr calcId=\"191029\"";
        if b.manual {
            o += " calcMode=\"manual\"";
        }
        if b.iterate {
            let _ = write!(o, " iterate=\"1\" iterateCount=\"{}\" iterateDelta=\"{}\"", b.max_iter, b.max_change);
        }
        self.part("xl/workbook.xml", "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml", o + "/></workbook>");
    }

    fn styles(&mut self) -> String {
        let (mut fonts, mut fills, mut borders): (Vec<String>, Vec<String>, Vec<String>) =
            (vec![], vec!["<fill><patternFill patternType=\"none\"/></fill>".into(), "<fill><patternFill patternType=\"gray125\"/></fill>".into()], vec![]);
        let mut fmts: Vec<String> = vec![];
        let mut xfs = String::new();
        let mut named: Vec<(Rc<str>, String)> = vec![];
        fn id(v: &mut Vec<String>, x: String) -> usize {
            v.iter().position(|y| *y == x).unwrap_or_else(|| {
                v.push(x);
                v.len() - 1
            })
        }
        for (i, s) in self.b.styles.list.iter().enumerate() {
            let mut f = String::from("<font>");
            for (k, v) in [("b", s.bold), ("i", s.italic), ("strike", s.strike)] {
                if v {
                    let _ = write!(f, "<{k}/>");
                }
            }
            f += ["", "<u/>", "<u val=\"double\"/>", "<u val=\"singleAccounting\"/>", "<u val=\"doubleAccounting\"/>"][s.under as usize % 5];
            f += ["", "<vertAlign val=\"superscript\"/>", "<vertAlign val=\"subscript\"/>"][s.script as usize % 3];
            let c = if s.color == AUTO { "<color theme=\"1\"/>".into() } else { color("color", s.color) };
            let _ = write!(f, "<sz val=\"{}\"/>{c}<name val=\"{}\"/></font>", s.size as f64 / 100.0, esc(&s.font));
            let fi = id(&mut fonts, f);
            let fl = match s.pattern {
                0 => 0,
                1 => id(
                    &mut fills,
                    format!("<fill><patternFill patternType=\"solid\">{}<bgColor indexed=\"64\"/></patternFill></fill>", color("fgColor", if s.fill == AUTO { 0xFFFFFF } else { s.fill })),
                ),
                p => id(
                    &mut fills,
                    format!(
                        "<fill><patternFill patternType=\"{}\">{}{}</patternFill></fill>",
                        PATTERNS[p as usize],
                        color("fgColor", s.pat_color),
                        color("bgColor", if s.fill == AUTO { 0xFFFFFF } else { s.fill })
                    ),
                ),
            };
            let l = |k: &str, l: &Line| if l.kind == 0 { format!("<{k}/>") } else { format!("<{k} style=\"{}\">{}</{k}>", BORDER_NAMES[l.kind as usize], color("color", l.color)) };
            let d = format!("{}{}", if s.diag_dir & 1 != 0 { " diagonalUp=\"1\"" } else { "" }, if s.diag_dir & 2 != 0 { " diagonalDown=\"1\"" } else { "" });
            let bo = id(
                &mut borders,
                format!("<border{d}>{}{}{}{}{}</border>", l("left", &s.border[0]), l("right", &s.border[2]), l("top", &s.border[1]), l("bottom", &s.border[3]), l("diagonal", &s.diag)),
            );
            let nf = builtin_id(&s.fmt).map_or_else(|| 176 + id(&mut fmts, s.fmt.to_string()), |i| i as usize);
            let base = format!("numFmtId=\"{nf}\" fontId=\"{fi}\" fillId=\"{fl}\" borderId=\"{bo}\"");
            let xid = if s.named.is_empty() || &*s.named == "標準" || &*s.named == "Normal" {
                0
            } else {
                named.iter().position(|n| n.0 == s.named).unwrap_or_else(|| {
                    named.push((s.named.clone(), base.clone()));
                    named.len() - 1
                }) + 1
            };
            let _ = write!(xfs, "<xf {base} xfId=\"{xid}\" applyNumberFormat=\"{}\" applyFont=\"1\" applyFill=\"1\" applyBorder=\"1\" applyAlignment=\"1\"", (nf != 0) as u8);
            flag(&mut xfs, "quotePrefix", s.quote);
            if !s.locked || s.hidden {
                xfs += " applyProtection=\"1\"";
            }
            xfs += "><alignment";
            if s.ha != HA::General {
                let _ = write!(xfs, " horizontal=\"{}\"", HA_NAMES[s.ha as usize]);
            }
            if s.va != VA::Bottom {
                let _ = write!(xfs, " vertical=\"{}\"", VA_NAMES[s.va as usize]);
            }
            if s.rot != 0 {
                let _ = write!(xfs, " textRotation=\"{}\"", s.rot);
            }
            flag(&mut xfs, "wrapText", s.wrap);
            if s.indent > 0 {
                let _ = write!(xfs, " indent=\"{}\"", s.indent);
            }
            flag(&mut xfs, "shrinkToFit", s.shrink);
            xfs += "/>";
            if !s.locked || s.hidden {
                let _ = write!(xfs, "<protection locked=\"{}\" hidden=\"{}\"/>", s.locked as u8, s.hidden as u8);
            }
            xfs += "</xf>";
            let _ = i;
        }
        let mut o = format!("{DOC}<styleSheet xmlns=\"{NS_MAIN}\">");
        if !fmts.is_empty() {
            let _ = write!(o, "<numFmts count=\"{}\">", fmts.len());
            for (i, f) in fmts.iter().enumerate() {
                let _ = write!(o, "<numFmt numFmtId=\"{}\" formatCode=\"{}\"/>", 176 + i, esc(f));
            }
            o += "</numFmts>";
        }
        for (k, v) in [("fonts", &fonts), ("fills", &fills), ("borders", &borders)] {
            let _ = write!(o, "<{k} count=\"{}\">{}</{k}>", v.len(), v.concat());
        }
        let _ = write!(o, "<cellStyleXfs count=\"{}\"><xf numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"0\"/>", named.len() + 1);
        for (_, x) in &named {
            let _ = write!(o, "<xf {x}/>");
        }
        let _ =
            write!(o, "</cellStyleXfs><cellXfs count=\"{}\">{xfs}</cellXfs><cellStyles count=\"{}\"><cellStyle name=\"標準\" xfId=\"0\" builtinId=\"0\"/>", self.b.styles.list.len(), named.len() + 1);
        for (i, (n, _)) in named.iter().enumerate() {
            let _ = write!(o, "<cellStyle name=\"{}\" xfId=\"{}\"/>", esc(n), i + 1);
        }
        let _ = write!(
            o,
            "</cellStyles><dxfs count=\"{}\">{}</dxfs><tableStyles count=\"0\" defaultTableStyle=\"TableStyleMedium2\" defaultPivotStyle=\"PivotStyleLight16\"/></styleSheet>",
            self.dxfs.len(),
            self.dxfs.concat()
        );
        o
    }

    fn sheet(&mut self, si: usize) {
        let b = self.b;
        let s = &b.sheets[si];
        let mut rl: Vec<(String, &str, String, bool)> = vec![];
        let mut o = format!("{DOC}<worksheet xmlns=\"{NS_MAIN}\" xmlns:r=\"{NS_REL}\" xmlns:x14=\"http://schemas.microsoft.com/office/spreadsheetml/2009/9/main\" xmlns:xm=\"http://schemas.microsoft.com/office/excel/2006/main\"><sheetPr");
        flag(&mut o, "filterMode", s.filter.as_ref().is_some_and(|f| !f.cols.is_empty()));
        o += ">";
        if let Some(c) = s.tab {
            o += &color("tabColor", c);
        }
        let _ = write!(o, "<outlinePr summaryBelow=\"{}\" summaryRight=\"{}\"/>", s.sum_below as u8, s.sum_right as u8);
        if s.page.fit.is_some() {
            o += "<pageSetUpPr fitToPage=\"1\"/>";
        }
        let u = s.used().unwrap_or((0, 0));
        let _ = write!(o, "</sheetPr><dimension ref=\"{}\"/><sheetViews><sheetView", Range::new(s.id, 0, 0, u.0, u.1).a1());
        flag(&mut o, "showFormulas", s.formulas);
        for (k, v) in [("showGridLines", s.grid), ("showRowColHeaders", s.heads), ("showZeros", s.zeros)] {
            if !v {
                let _ = write!(o, " {k}=\"0\"");
            }
        }
        flag(&mut o, "tabSelected", si == b.active);
        if s.top != (0, 0) && s.freeze == (0, 0) {
            let _ = write!(o, " topLeftCell=\"{}\"", cell_name(s.top.0, s.top.1));
        }
        let _ = write!(o, " zoomScale=\"{0}\" zoomScaleNormal=\"{0}\" workbookViewId=\"0\">", s.zoom.clamp(10, 400));
        let mut pane = String::new();
        if s.freeze != (0, 0) {
            let p = match s.freeze {
                (0, _) => "topRight",
                (_, 0) => "bottomLeft",
                _ => "bottomRight",
            };
            o += "<pane";
            if s.freeze.1 > 0 {
                let _ = write!(o, " xSplit=\"{}\"", s.freeze.1);
            }
            if s.freeze.0 > 0 {
                let _ = write!(o, " ySplit=\"{}\"", s.freeze.0);
            }
            let _ = write!(o, " topLeftCell=\"{}\" activePane=\"{p}\" state=\"frozen\"/>", cell_name(s.top.0.max(s.freeze.0), s.top.1.max(s.freeze.1)));
            pane = format!(" pane=\"{p}\"");
        }
        let _ = write!(o, "<selection{pane} activeCell=\"{}\" sqref=\"{}\"/></sheetView></sheetViews>", cell_name(s.cur.r1, s.cur.c1), s.cur.a1());
        let lv = |m: Option<u8>| m.unwrap_or(0);
        let _ = write!(o, "<sheetFormatPr defaultColWidth=\"{}\" defaultRowHeight=\"{}\"", s.def_w + PAD, s.def_h);
        flag(&mut o, "customHeight", s.def_h != 18.75);
        let (rl_, cl_) = (lv(s.rows.values().map(|r| r.level).max()), lv(s.colinfo.values().map(|r| r.level).max()));
        if rl_ > 0 {
            let _ = write!(o, " outlineLevelRow=\"{rl_}\"");
        }
        if cl_ > 0 {
            let _ = write!(o, " outlineLevelCol=\"{cl_}\"");
        }
        o += "/>";
        if !s.colinfo.is_empty() {
            o += "<cols>";
            let mut it = s.colinfo.iter().peekable();
            while let Some((a, i)) = it.next() {
                let mut e = *a;
                while let Some((n, j)) = it.peek() {
                    if **n != e + 1 || *j != i {
                        break;
                    }
                    e += 1;
                    it.next();
                }
                let _ = write!(o, "<col min=\"{}\" max=\"{}\" width=\"{}\"", a + 1, e + 1, i.width.unwrap_or(s.def_w) + PAD);
                if i.style > 0 {
                    let _ = write!(o, " style=\"{}\"", i.style);
                }
                flag(&mut o, "hidden", i.hidden);
                flag(&mut o, "bestFit", i.width.is_some() && i.auto);
                flag(&mut o, "customWidth", i.width.is_some() && !i.auto);
                if i.level > 0 {
                    let _ = write!(o, " outlineLevel=\"{}\"", i.level);
                }
                flag(&mut o, "collapsed", i.collapsed);
                o += "/>";
            }
            o += "</cols>";
        }
        self.cells(s, &mut o);
        if s.protect.on {
            o += "<sheetProtection sheet=\"1\"";
            let keep = ["objects", "scenarios"];
            for (k, v) in &s.protect.attrs {
                let _ = write!(o, " {k}=\"{}\"", esc(v));
            }
            for k in keep.iter().filter(|k| !s.protect.attrs.iter().any(|a| a.0 == **k)) {
                let _ = write!(o, " {k}=\"1\"");
            }
            o += "/>";
        }
        if !s.scenarios.is_empty() {
            o += "<scenarios current=\"0\">";
            for x in s.scenarios.iter() {
                let _ = write!(o, "<scenario name=\"{}\" locked=\"1\" count=\"{}\">", esc(&x.name), x.cells.len());
                for (r, c, v) in &x.cells {
                    let _ = write!(o, "<inputCells r=\"{}\" val=\"{}\"/>", cell_name(*r, *c), esc(v));
                }
                o += "</scenario>";
            }
            o += "</scenarios>";
        }
        if let Some(f) = &s.filter {
            o += &self.filter(f);
        }
        if !s.merges.is_empty() {
            let _ = write!(o, "<mergeCells count=\"{}\">", s.merges.len());
            for m in s.merges.iter() {
                let _ = write!(o, "<mergeCell ref=\"{}\"/>", m.a1());
            }
            o += "</mergeCells>";
        }
        let mut bars = String::new();
        for (i, c) in s.cf.iter().enumerate() {
            self.cond(i, c, &mut o, &mut bars);
        }
        let dv: Vec<&Validation> = s.dv.iter().filter(|d| !d.ranges.is_empty()).collect();
        if !dv.is_empty() {
            let _ = write!(o, "<dataValidations count=\"{}\">", dv.len());
            for d in dv {
                let at = (d.ranges[0].r1, d.ranges[0].c1);
                o += "<dataValidation";
                if d.kind > 0 {
                    let _ = write!(o, " type=\"{}\"", DV_KINDS[d.kind as usize]);
                }
                if d.op > 0 {
                    let _ = write!(o, " operator=\"{}\"", OPS[d.op as usize]);
                }
                if d.err_style > 0 {
                    let _ = write!(o, " errorStyle=\"{}\"", ["stop", "warning", "information"][d.err_style as usize]);
                }
                flag(&mut o, "allowBlank", d.blank);
                flag(&mut o, "showDropDown", !d.dropdown);
                flag(&mut o, "showInputMessage", d.show_prompt);
                flag(&mut o, "showErrorMessage", d.show_error);
                for (k, v) in [("errorTitle", &d.error.0), ("error", &d.error.1), ("promptTitle", &d.prompt.0), ("prompt", &d.prompt.1)] {
                    if !v.is_empty() {
                        let _ = write!(o, " {k}=\"{}\"", esc(v));
                    }
                }
                let _ = write!(o, " sqref=\"{}\">", sq(&d.ranges));
                for (k, f) in [("formula1", &d.f1), ("formula2", &d.f2)] {
                    if let Some(f) = f {
                        let _ = write!(o, "<{k}>{}</{k}>", self.fml(f, at));
                    }
                }
                o += "</dataValidation>";
            }
            o += "</dataValidations>";
        }
        if !s.links.is_empty() {
            o += "<hyperlinks>";
            for ((r, c), t) in s.links.iter() {
                let n = cell_name(*r, *c);
                if let Some(l) = t.strip_prefix('#') {
                    let _ = write!(o, "<hyperlink ref=\"{n}\" location=\"{}\"/>", esc(l));
                } else {
                    let id = format!("rId{}", rl.len() + 1);
                    let _ = write!(o, "<hyperlink ref=\"{n}\" r:id=\"{id}\"/>");
                    rl.push((id, "hyperlink", t.clone(), true));
                }
            }
            o += "</hyperlinks>";
        }
        let p = &s.page;
        if p.center_h || p.center_v || p.grid || p.headings {
            o += "<printOptions";
            for (k, v) in [("horizontalCentered", p.center_h), ("verticalCentered", p.center_v), ("headings", p.headings), ("gridLines", p.grid)] {
                flag(&mut o, k, v);
            }
            o += "/>";
        }
        let m = p.margins;
        let _ = write!(o, "<pageMargins left=\"{}\" right=\"{}\" top=\"{}\" bottom=\"{}\" header=\"{}\" footer=\"{}\"/><pageSetup paperSize=\"{}\"", m[0], m[1], m[2], m[3], m[4], m[5], p.paper);
        match p.fit {
            Some((w, h)) => {
                let _ = write!(o, " fitToWidth=\"{w}\" fitToHeight=\"{h}\"");
            }
            None if p.scale != 100 => {
                let _ = write!(o, " scale=\"{}\"", p.scale.clamp(10, 400));
            }
            _ => {}
        }
        let _ = write!(o, " orientation=\"{}\"/>", if p.landscape { "landscape" } else { "portrait" });
        if !p.header.is_empty() || !p.footer.is_empty() {
            let _ = write!(o, "<headerFooter><oddHeader>{}</oddHeader><oddFooter>{}</oddFooter></headerFooter>", esc(&p.header), esc(&p.footer));
        }
        let brk = |o: &mut String, k: &str, v: Vec<u32>, max: u32| {
            if !v.is_empty() {
                let _ = write!(o, "<{k} count=\"{0}\" manualBreakCount=\"{0}\">", v.len());
                for i in v {
                    let _ = write!(o, "<brk id=\"{i}\" max=\"{max}\" man=\"1\"/>");
                }
                let _ = write!(o, "</{k}>");
            }
        };
        brk(&mut o, "rowBreaks", p.row_breaks.clone(), MAX_COL as u32);
        brk(&mut o, "colBreaks", p.col_breaks.iter().map(|c| *c as u32).collect(), MAX_ROW);
        if !s.objs.is_empty() {
            let d = self.drawing(s);
            let id = format!("rId{}", rl.len() + 1);
            let _ = write!(o, "<drawing r:id=\"{id}\"/>");
            rl.push((id, "drawing", format!("../drawings/drawing{d}.xml"), false));
        }
        if !s.notes.is_empty() {
            let n = self.comments(s);
            let id = format!("rId{}", rl.len() + 1);
            let _ = write!(o, "<legacyDrawing r:id=\"{id}\"/>");
            rl.push((id, "vmlDrawing", format!("../drawings/vmlDrawing{n}.vml"), false));
            rl.push((format!("rId{}", rl.len() + 1), "comments", format!("../comments{n}.xml"), false));
        }
        if !s.tables.is_empty() {
            let _ = write!(o, "<tableParts count=\"{}\">", s.tables.len());
            for t in &s.tables {
                let n = self.table(t);
                let id = format!("rId{}", rl.len() + 1);
                let _ = write!(o, "<tablePart r:id=\"{id}\"/>");
                rl.push((id, "table", format!("../tables/table{n}.xml"), false));
            }
            o += "</tableParts>";
        }
        if !bars.is_empty() || !s.sparks.is_empty() {
            o += "<extLst>";
            if !bars.is_empty() {
                let _ = write!(o, "<ext uri=\"{{78C0D931-6437-407d-A8EE-F0AAD7539E65}}\"><x14:conditionalFormattings>{bars}</x14:conditionalFormattings></ext>");
            }
            if !s.sparks.is_empty() {
                o += "<ext uri=\"{05C60535-1F16-4fd2-B633-F4F36F0B64E0}\"><x14:sparklineGroups>";
                let mut groups: Vec<((u8, Rgb, bool), Vec<&Spark>)> = vec![];
                for k in s.sparks.iter() {
                    let key = (k.kind, k.color, k.markers);
                    match groups.iter_mut().find(|g| g.0 == key) {
                        Some(g) => g.1.push(k),
                        None => groups.push((key, vec![k])),
                    }
                }
                for ((kind, c, mark), v) in groups {
                    let _ = write!(o, "<x14:sparklineGroup{} displayEmptyCellsAs=\"gap\"", ["", " type=\"column\"", " type=\"stacked\""][kind as usize % 3]);
                    flag(&mut o, "markers", mark);
                    flag(&mut o, "negative", kind == 2);
                    let _ = write!(o, ">{}{}{}<x14:sparklines>", color("x14:colorSeries", c), color("x14:colorNegative", 0xD00000), color("x14:colorMarkers", c));
                    for k in v {
                        let _ = write!(o, "<x14:sparkline><xm:f>{}</xm:f><xm:sqref>{}</xm:sqref></x14:sparkline>", esc(&chart::full_ref(b, &k.src).replace('$', "")), cell_name(k.r, k.c));
                    }
                    o += "</x14:sparklines></x14:sparklineGroup>";
                }
                o += "</x14:sparklineGroups></ext>";
            }
            o += "</extLst>";
        }
        o += "</worksheet>";
        self.part(&format!("xl/worksheets/sheet{}.xml", si + 1), "application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml", o);
        if !rl.is_empty() {
            self.z.add(&format!("xl/worksheets/_rels/sheet{}.xml.rels", si + 1), rel_xml(&rl).as_bytes());
        }
    }

    fn cells(&mut self, s: &Sheet, o: &mut String) {
        let b = self.b;
        *o += "<sheetData>";
        let mut blocks: Vec<u32> = s.cols.iter().flat_map(|c| c.keys().copied()).chain(s.rows.keys().map(|r| r >> 8)).collect();
        blocks.sort_unstable();
        blocks.dedup();
        for k in blocks {
            let mut rows: Vec<Vec<(u16, &Cell)>> = vec![vec![]; 256];
            for (c, col) in s.cols.iter().enumerate() {
                for x in col.get(&k).into_iter().flat_map(|c| c.iter()) {
                    rows[x.off as usize].push((c as u16, x));
                }
            }
            for (i, row) in rows.iter().enumerate() {
                let r = (k << 8) | i as u32;
                let inf = s.rows.get(&r);
                if row.is_empty() && inf.is_none() {
                    continue;
                }
                let _ = write!(o, "<row r=\"{}\"", r + 1);
                if let Some(i) = inf {
                    if i.style > 0 {
                        let _ = write!(o, " s=\"{}\" customFormat=\"1\"", i.style);
                    }
                    if let Some(h) = i.height {
                        let _ = write!(o, " ht=\"{h}\"");
                    }
                    flag(o, "hidden", i.off());
                    flag(o, "customHeight", i.custom && i.height.is_some());
                    if i.level > 0 {
                        let _ = write!(o, " outlineLevel=\"{}\"", i.level);
                    }
                    flag(o, "collapsed", i.collapsed);
                }
                *o += ">";
                for &(c, x) in row {
                    let _ = write!(o, "<c r=\"{}{}\"", col_name(c), r + 1);
                    if x.s > 0 {
                        let _ = write!(o, " s=\"{}\"", x.s);
                    }
                    let mut f = String::new();
                    // データ テーブルは結果の左上に、範囲と入力セルを書く（値は各セルに残す）
                    if let Some(t) = s.dtables.iter().find(|t| (t.g.r1 + 1, t.g.c1 + 1) == (r, c)) {
                        let res = Range::new(s.id, t.g.r1 + 1, t.g.c1 + 1, t.g.r2, t.g.c2).a1();
                        let k = |x: (u32, u16)| cell_name(x.0, x.1);
                        f = match (t.row_in, t.col_in) {
                            (Some(a), Some(b)) => format!("<f t=\"dataTable\" ref=\"{res}\" dt2D=\"1\" dtr=\"1\" r1=\"{}\" r2=\"{}\"/>", k(a), k(b)),
                            (Some(a), None) => format!("<f t=\"dataTable\" ref=\"{res}\" dt2D=\"0\" dtr=\"1\" r1=\"{}\"/>", k(a)),
                            (None, Some(b)) => format!("<f t=\"dataTable\" ref=\"{res}\" dt2D=\"0\" dtr=\"0\" r1=\"{}\"/>", k(b)),
                            _ => String::new(),
                        };
                    }
                    // 解釈できなかった式（ほかのブックの参照など）は値だけ残す
                    if let Some(g) = x.f.as_ref().filter(|f| f.opaque.is_none()) {
                        let t = self.fml(g, (r, c));
                        let dim = s.spills.get(&(r, c)).copied();
                        let area = |(h, w): (u32, u16)| Range::new(s.id, r, c, r + h - 1, c + w - 1).a1();
                        if let Some(d) = g.cse {
                            f = format!("<f t=\"array\" ref=\"{}\">{t}</f>", area(d));
                        } else if !g.legacy && (dim.is_some() || dynamic(&g.ast)) {
                            self.dynamic = true;
                            *o += " cm=\"1\"";
                            f = format!("<f t=\"array\" ref=\"{}\">{t}</f>", area(dim.unwrap_or((1, 1))));
                        } else {
                            f = format!("<f>{t}</f>");
                        }
                    }
                    let _ = match &x.v {
                        Value::Num(n) if n.is_finite() => write!(o, ">{f}<v>{}</v></c>", numfmt::full(*n)),
                        Value::Bool(v) => write!(o, " t=\"b\">{f}<v>{}</v></c>", *v as u8),
                        Value::Err(e) => write!(o, " t=\"e\">{f}<v>{}</v></c>", e.text()),
                        Value::Str(t) if !f.is_empty() => write!(o, " t=\"str\">{f}<v>{}</v></c>", xesc(t)),
                        Value::Str(t) => {
                            let i = self.str_id(t);
                            write!(o, " t=\"s\"><v>{i}</v></c>")
                        }
                        _ if f.is_empty() => write!(o, "/>"),
                        _ => write!(o, ">{f}<v>0</v></c>"),
                    };
                }
                *o += "</row>";
            }
        }
        let _ = b;
        *o += "</sheetData>";
    }
    fn filter(&mut self, f: &AutoFilter) -> String {
        let mut o = format!("<autoFilter ref=\"{}\">", f.range.a1());
        for (k, c) in &f.cols {
            let _ = write!(o, "<filterColumn colId=\"{k}\">");
            let _ = match c {
                FilterCol::Values(l, blank) => {
                    o += "<filters";
                    flag(&mut o, "blank", *blank);
                    o += ">";
                    for v in l {
                        let _ = write!(o, "<filter val=\"{}\"/>", esc(v));
                    }
                    write!(o, "</filters>")
                }
                FilterCol::Custom(l, and) => {
                    o += "<customFilters";
                    flag(&mut o, "and", *and);
                    o += ">";
                    for (op, v) in l {
                        let _ = write!(o, "<customFilter operator=\"{}\" val=\"{}\"/>", OPS[(*op as usize).max(2)], esc(v));
                    }
                    write!(o, "</customFilters>")
                }
                FilterCol::Top(n, pct, bottom) => write!(o, "<top10 top=\"{}\" percent=\"{}\" val=\"{n}\"/>", !bottom as u8, *pct as u8),
                FilterCol::Avg(a) => write!(o, "<dynamicFilter type=\"{}\"/>", if *a { "aboveAverage" } else { "belowAverage" }),
                FilterCol::Color(c, fill) => {
                    let i = self.dxf(&Dxf { fill: Some(*c), ..Default::default() }).unwrap_or(0);
                    write!(o, "<colorFilter dxfId=\"{i}\"{}/>", if *fill { "" } else { " cellColor=\"0\"" })
                }
            };
            o += "</filterColumn>";
        }
        o + "</autoFilter>"
    }
    fn cond(&mut self, i: usize, c: &CondFmt, o: &mut String, bars: &mut String) {
        let Some(g) = c.ranges.first() else { return };
        let at = (g.r1, g.c1);
        let a = cell_name(g.r1, g.c1);
        let d = self.dxf(&c.dxf).map_or(String::new(), |d| format!(" dxfId=\"{d}\""));
        let stop = if c.stop { " stopIfTrue=\"1\"" } else { "" };
        let common = format!("{d} priority=\"{}\"{stop}", i + 1);
        let vo = |v: &Cfvo| match v {
            Cfvo::Min => "<cfvo type=\"min\"/>".to_string(),
            Cfvo::Max => "<cfvo type=\"max\"/>".into(),
            Cfvo::Num(n) => format!("<cfvo type=\"num\" val=\"{}\"/>", numfmt::full(*n)),
            Cfvo::Percent(n) => format!("<cfvo type=\"percent\" val=\"{}\"/>", numfmt::full(*n)),
            Cfvo::Percentile(n) => format!("<cfvo type=\"percentile\" val=\"{}\"/>", numfmt::full(*n)),
            Cfvo::Formula(f) => format!("<cfvo type=\"formula\" val=\"{}\"/>", self.fml(f, at)),
        };
        let q = |t: &str| t.replace('"', "\"\"");
        let f1 = |f: String| format!("<formula>{}</formula>", esc(&f));
        let r = match &c.rule {
            Rule::CellIs(op, x, y) => {
                let y = y.as_ref().filter(|_| *op < 2).map_or(String::new(), |y| format!("<formula>{}</formula>", self.fml(y, at)));
                format!("<cfRule type=\"cellIs\"{common} operator=\"{}\"><formula>{}</formula>{y}", OPS[*op as usize], self.fml(x, at))
            }
            Rule::Expr(x) => format!("<cfRule type=\"expression\"{common}><formula>{}</formula>", self.fml(x, at)),
            Rule::Text(k, t) => {
                let n = t.chars().count();
                let (ty, op, f) = match k {
                    0 => ("containsText", "containsText", format!("NOT(ISERROR(SEARCH(\"{}\",{a})))", q(t))),
                    1 => ("notContainsText", "notContains", format!("ISERROR(SEARCH(\"{}\",{a}))", q(t))),
                    2 => ("beginsWith", "beginsWith", format!("LEFT({a},{n})=\"{}\"", q(t))),
                    _ => ("endsWith", "endsWith", format!("RIGHT({a},{n})=\"{}\"", q(t))),
                };
                format!("<cfRule type=\"{ty}\"{common} operator=\"{op}\" text=\"{}\">{}", esc(t), f1(f))
            }
            Rule::Time(k) => {
                let m = |n: i32| format!("AND(MONTH({a})=MONTH(EDATE(TODAY(),{n})),YEAR({a})=YEAR(EDATE(TODAY(),{n})))");
                let w = |n: i32| format!("AND({a}-WEEKDAY({a})=TODAY()-WEEKDAY(TODAY())+{n})");
                let f = match k {
                    0 => format!("FLOOR({a},1)=TODAY()-1"),
                    1 => format!("FLOOR({a},1)=TODAY()"),
                    2 => format!("FLOOR({a},1)=TODAY()+1"),
                    3 => format!("AND(TODAY()-FLOOR({a},1)<=6,FLOOR({a},1)<=TODAY())"),
                    4 => w(-7),
                    5 => w(0),
                    6 => w(7),
                    7 => m(-1),
                    8 => m(0),
                    _ => m(1),
                };
                format!("<cfRule type=\"timePeriod\"{common} timePeriod=\"{}\">{}", TIME_PERIODS[*k as usize], f1(f))
            }
            Rule::Top { n, pct, bottom } => format!("<cfRule type=\"top10\"{common} percent=\"{}\" bottom=\"{}\" rank=\"{n}\">", *pct as u8, *bottom as u8),
            Rule::Avg { below, equal } => format!("<cfRule type=\"aboveAverage\"{common} aboveAverage=\"{}\" equalAverage=\"{}\">", !below as u8, *equal as u8),
            Rule::Dup(d) => format!("<cfRule type=\"{}\"{common}>", if *d { "duplicateValues" } else { "uniqueValues" }),
            Rule::Blanks(t) => format!("<cfRule type=\"{}\"{common}>{}", if *t { "containsBlanks" } else { "notContainsBlanks" }, f1(format!("LEN(TRIM({a})){}0", if *t { "=" } else { ">" }))),
            Rule::Errors(t) => {
                format!("<cfRule type=\"{}\"{common}>{}", if *t { "containsErrors" } else { "notContainsErrors" }, f1(if *t { format!("ISERROR({a})") } else { format!("NOT(ISERROR({a}))") }))
            }
            Rule::Scale(p) => {
                format!("<cfRule type=\"colorScale\"{common}><colorScale>{}{}</colorScale>", p.iter().map(|x| vo(&x.0)).collect::<String>(), p.iter().map(|x| color("color", x.1)).collect::<String>())
            }
            Rule::Bar { min, max, color: col, solid, only } => {
                let id = format!("{{6B617275-0000-4000-8000-{:06X}{i:06X}}}", at.1);
                let x = |v: &Cfvo, auto: &str| match v {
                    Cfvo::Min | Cfvo::Max => format!("<x14:cfvo type=\"{auto}\"/>"),
                    Cfvo::Num(n) => format!("<x14:cfvo type=\"num\"><xm:f>{}</xm:f></x14:cfvo>", numfmt::full(*n)),
                    Cfvo::Percent(n) => format!("<x14:cfvo type=\"percent\"><xm:f>{}</xm:f></x14:cfvo>", numfmt::full(*n)),
                    Cfvo::Percentile(n) => format!("<x14:cfvo type=\"percentile\"><xm:f>{}</xm:f></x14:cfvo>", numfmt::full(*n)),
                    Cfvo::Formula(f) => format!("<x14:cfvo type=\"formula\"><xm:f>{}</xm:f></x14:cfvo>", self.fml(f, at)),
                };
                let _ = write!(bars, "<x14:conditionalFormatting><x14:cfRule type=\"dataBar\" id=\"{id}\"><x14:dataBar minLength=\"0\" maxLength=\"100\" gradient=\"{}\"{}>{}{}{}{}</x14:dataBar></x14:cfRule><xm:sqref>{}</xm:sqref></x14:conditionalFormatting>", !solid as u8, if *only { " showValue=\"0\"" } else { "" }, x(min, "autoMin"), x(max, "autoMax"), color("x14:negativeFillColor", 0xFF5050), color("x14:axisColor", 0), sq(&c.ranges));
                format!(
                    "<cfRule type=\"dataBar\"{common}><dataBar{}>{}{}{}</dataBar><extLst><ext uri=\"{{B025F937-C7B1-47D3-B67F-A62EFF666E3E}}\"><x14:id>{id}</x14:id></ext></extLst>",
                    if *only { " showValue=\"0\"" } else { "" },
                    vo(min),
                    vo(max),
                    color("color", *col)
                )
            }
            Rule::Icons { set, th, reverse, only } => {
                let mut h = format!("<cfRule type=\"iconSet\"{common}><iconSet iconSet=\"{}\"", ICONS[*set as usize]);
                flag(&mut h, "reverse", *reverse);
                if *only {
                    h += " showValue=\"0\"";
                }
                // 先頭のしきい値は使われないが、必ず割合 0 で書く決まり
                format!("{h}><cfvo type=\"percent\" val=\"0\"/>{}</iconSet>", th.iter().skip(1).map(vo).collect::<String>())
            }
        };
        let _ = write!(o, "<conditionalFormatting sqref=\"{}\">{r}</cfRule></conditionalFormatting>", sq(&c.ranges));
    }
    fn table(&mut self, t: &Table) -> usize {
        self.tables += 1;
        let n = self.tables;
        let mut o = format!("{DOC}<table xmlns=\"{NS_MAIN}\" id=\"{n}\" name=\"{0}\" displayName=\"{0}\" ref=\"{1}\"", esc(&t.name), t.range.a1());
        if !t.header {
            o += " headerRowCount=\"0\"";
        }
        o += if t.totals { " totalsRowCount=\"1\">" } else { " totalsRowShown=\"0\">" };
        if let Some(f) = t.filter.as_ref().filter(|_| t.header) {
            let r = Range { r2: t.data().r2, ..t.range };
            o += &self.filter(&AutoFilter { range: r, cols: f.cols.clone() });
        }
        let _ = write!(o, "<tableColumns count=\"{}\">", t.cols.len());
        for (i, c) in t.cols.iter().enumerate() {
            let _ = write!(o, "<tableColumn id=\"{}\" name=\"{}\"", i + 1, esc(&c.name).replace("&#10;", "_x000a_"));
            if t.totals && c.total > 0 {
                let _ = write!(o, " totalsRowFunction=\"{}\"", TOTAL_FN[c.total as usize]);
            } else if t.totals && !c.label.is_empty() {
                let _ = write!(o, " totalsRowLabel=\"{}\"", esc(&c.label));
            }
            match &c.calc {
                Some(f) if f.opaque.is_none() => {
                    let _ = write!(o, "><calculatedColumnFormula>{}</calculatedColumnFormula></tableColumn>", self.fml(f, (t.data().r1, t.range.c1 + i as u16)));
                }
                _ => o += "/>",
            }
        }
        o += "</tableColumns>";
        let _ = write!(
            o,
            "<tableStyleInfo{} showFirstColumn=\"{}\" showLastColumn=\"{}\" showRowStripes=\"{}\" showColumnStripes=\"0\"/></table>",
            if t.style.is_empty() { String::new() } else { format!(" name=\"{}\"", esc(&t.style)) },
            t.first_col as u8,
            t.last_col as u8,
            t.banded as u8
        );
        self.part(&format!("xl/tables/table{n}.xml"), "application/vnd.openxmlformats-officedocument.spreadsheetml.table+xml", o);
        n
    }
    fn comments(&mut self, s: &Sheet) -> usize {
        self.notes += 1;
        let n = self.notes;
        let mut au: Vec<&str> = vec![];
        let mut l = String::new();
        let mut v = String::from("<xml xmlns:v=\"urn:schemas-microsoft-com:vml\" xmlns:o=\"urn:schemas-microsoft-com:office:office\" xmlns:x=\"urn:schemas-microsoft-com:office:excel\"><o:shapelayout v:ext=\"edit\"><o:idmap v:ext=\"edit\" data=\"1\"/></o:shapelayout><v:shapetype id=\"_x0000_t202\" coordsize=\"21600,21600\" o:spt=\"202\" path=\"m,l,21600r21600,l21600,xe\"><v:stroke joinstyle=\"miter\"/><v:path gradientshapeok=\"t\" o:connecttype=\"rect\"/></v:shapetype>");
        for (i, ((r, c), x)) in s.notes.iter().enumerate() {
            let a = au.iter().position(|a| *a == x.author).unwrap_or_else(|| {
                au.push(&x.author);
                au.len() - 1
            });
            let _ = write!(
                l,
                "<comment ref=\"{}\" authorId=\"{a}\"><text><r><rPr><sz val=\"9\"/><color indexed=\"81\"/><rFont val=\"MS P ゴシック\"/></rPr>{}</r></text></comment>",
                cell_name(*r, *c),
                cell_text(&x.text)
            );
            let h = x.text.lines().count().clamp(3, 20) as u32;
            let _ = write!(v, "<v:shape id=\"_x0000_s{}\" type=\"#_x0000_t202\" style=\"position:absolute;margin-left:80pt;margin-top:5pt;width:108pt;height:60pt;z-index:{};visibility:{}\" fillcolor=\"#ffffe1\" o:insetmode=\"auto\"><v:fill color2=\"#ffffe1\"/><v:shadow color=\"black\" obscured=\"t\"/><v:path o:connecttype=\"none\"/><v:textbox style=\"mso-direction-alt:auto\"><div style=\"text-align:left\"></div></v:textbox><x:ClientData ObjectType=\"Note\"><x:MoveWithCells/><x:SizeWithCells/><x:Anchor>{}, 15, {}, 2, {}, 31, {}, 4</x:Anchor><x:AutoFill>False</x:AutoFill><x:Row>{r}</x:Row><x:Column>{c}</x:Column>{}</x:ClientData></v:shape>", 1025 + i, i + 1, if x.show { "visible" } else { "hidden" }, c + 1, r.saturating_sub(1), c + 3, r.saturating_sub(1) + h, if x.show { "<x:Visible/>" } else { "" });
        }
        let a: String = au.iter().map(|a| format!("<author>{}</author>", esc(a))).collect();
        self.part(
            &format!("xl/comments{n}.xml"),
            "application/vnd.openxmlformats-officedocument.spreadsheetml.comments+xml",
            format!("{DOC}<comments xmlns=\"{NS_MAIN}\"><authors>{a}</authors><commentList>{l}</commentList></comments>"),
        );
        self.z.add(&format!("xl/drawings/vmlDrawing{n}.vml"), (v + "</xml>").as_bytes());
        n
    }
    fn drawing(&mut self, s: &Sheet) -> usize {
        self.draws += 1;
        let n = self.draws;
        let mut rl: Vec<(String, &str, String, bool)> = vec![];
        let mut o = format!(
            "{DOC}<xdr:wsDr xmlns:xdr=\"http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing\" xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" xmlns:r=\"{NS_REL}\">"
        );
        for (i, x) in s.objs.iter().enumerate() {
            let e = |v: f32| (v.max(0.0) * EMU) as i64;
            let id = i + 2;
            let _ = write!(
                o,
                "<xdr:oneCellAnchor><xdr:from><xdr:col>{}</xdr:col><xdr:colOff>{}</xdr:colOff><xdr:row>{}</xdr:row><xdr:rowOff>{}</xdr:rowOff></xdr:from><xdr:ext cx=\"{}\" cy=\"{}\"/>",
                x.c,
                e(x.dx),
                x.r,
                e(x.dy),
                e(x.w),
                e(x.h)
            );
            let rot = if x.rot != 0.0 && !matches!(x.kind, ObjKind::Chart(_)) { format!(" rot=\"{}\"", (x.rot * 60000.0).round() as i64) } else { String::new() };
            let xf = format!("<a:xfrm{rot}><a:off x=\"0\" y=\"0\"/><a:ext cx=\"{}\" cy=\"{}\"/></a:xfrm>", e(x.w), e(x.h));
            let pr = |name: &str| format!("<xdr:cNvPr id=\"{id}\" name=\"{name} {}\"{}/>", id - 1, if x.alt.is_empty() { String::new() } else { format!(" descr=\"{}\"", esc(&x.alt)) });
            let rid = format!("rId{}", rl.len() + 1);
            let zero = "<xdr:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"0\" cy=\"0\"/></xdr:xfrm>";
            match &x.kind {
                ObjKind::Chart(c) if c.kind.is_ex() => {
                    self.chartex += 1;
                    let k = self.chartex;
                    self.part(&format!("xl/charts/chartEx{k}.xml"), "application/vnd.ms-office.chartex+xml", chart::write_ex(self.b, c));
                    // この2つの部品がないと Excel がブック全体を開けない
                    self.part(&format!("xl/charts/style{k}.xml"), "application/vnd.ms-office.chartstyle+xml", chart_style());
                    self.part(
                        &format!("xl/charts/colors{k}.xml"),
                        "application/vnd.ms-office.chartcolorstyle+xml",
                        format!(
                            "{DOC}<cs:colorStyle xmlns:cs=\"{NS_STYLE}\" xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" meth=\"cycle\" id=\"10\">{}<cs:variation/></cs:colorStyle>",
                            (1..7).map(|i| format!("<a:schemeClr val=\"accent{i}\"/>")).collect::<String>()
                        ),
                    );
                    let r = |id: &str, t: &str, f: &str| (id.to_string(), format!("http://schemas.microsoft.com/office/2011/relationships/{t}"), format!("{f}{k}.xml"));
                    let (r1, r2) = (r("rId1", "chartStyle", "style"), r("rId2", "chartColorStyle", "colors"));
                    self.z.add(&format!("xl/charts/_rels/chartEx{k}.xml.rels"), rel_xml(&[(r1.0, &r1.1, r1.2, false), (r2.0, &r2.1, r2.2, false)]).as_bytes());
                    rl.push((rid.clone(), "http://schemas.microsoft.com/office/2014/relationships/chartEx", format!("../charts/chartEx{k}.xml"), false));
                    let (req, ns) = if c.kind == CK::Funnel {
                        ("cx2", "http://schemas.microsoft.com/office/drawing/2015/10/21/chartex")
                    } else {
                        ("cx1", "http://schemas.microsoft.com/office/drawing/2015/9/8/chartex")
                    };
                    let _ = write!(o, "<mc:AlternateContent xmlns:mc=\"http://schemas.openxmlformats.org/markup-compatibility/2006\"><mc:Choice xmlns:{req}=\"{ns}\" Requires=\"{req}\"><xdr:graphicFrame macro=\"\"><xdr:nvGraphicFramePr>{}<xdr:cNvGraphicFramePr/></xdr:nvGraphicFramePr>{zero}<a:graphic><a:graphicData uri=\"http://schemas.microsoft.com/office/drawing/2014/chartex\"><cx:chart xmlns:cx=\"http://schemas.microsoft.com/office/drawing/2014/chartex\" r:id=\"{rid}\"/></a:graphicData></a:graphic></xdr:graphicFrame></mc:Choice><mc:Fallback><xdr:sp macro=\"\" textlink=\"\"><xdr:nvSpPr><xdr:cNvPr id=\"0\" name=\"\"/><xdr:cNvSpPr/></xdr:nvSpPr><xdr:spPr>{xf}<a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></xdr:spPr></xdr:sp></mc:Fallback></mc:AlternateContent>", pr("グラフ"));
                }
                ObjKind::Chart(c) => {
                    self.charts += 1;
                    let k = self.charts;
                    self.part(&format!("xl/charts/chart{k}.xml"), "application/vnd.openxmlformats-officedocument.drawingml.chart+xml", chart::write(self.b, c));
                    rl.push((rid.clone(), "chart", format!("../charts/chart{k}.xml"), false));
                    let _ = write!(o, "<xdr:graphicFrame macro=\"\"><xdr:nvGraphicFramePr>{}<xdr:cNvGraphicFramePr/></xdr:nvGraphicFramePr>{zero}<a:graphic><a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/chart\"><c:chart xmlns:c=\"http://schemas.openxmlformats.org/drawingml/2006/chart\" r:id=\"{rid}\"/></a:graphicData></a:graphic></xdr:graphicFrame>", pr("グラフ"));
                }
                ObjKind::Image(d, ext) => {
                    let k = self.media.len() + 1;
                    let z = &mut self.z;
                    let f = self.media.entry(Rc::as_ptr(d)).or_insert_with(|| {
                        z.add(&format!("xl/media/image{k}.{ext}"), d);
                        format!("image{k}.{ext}")
                    });
                    rl.push((rid.clone(), "image", format!("../media/{f}"), false));
                    let _ = write!(o, "<xdr:pic><xdr:nvPicPr>{}<xdr:cNvPicPr><a:picLocks noChangeAspect=\"1\"/></xdr:cNvPicPr></xdr:nvPicPr><xdr:blipFill><a:blip r:embed=\"{rid}\"/><a:stretch><a:fillRect/></a:stretch></xdr:blipFill><xdr:spPr>{xf}<a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></xdr:spPr></xdr:pic>", pr("図"));
                }
                ObjKind::Shape(p) => {
                    let fill = |c: Option<Rgb>| c.map_or("<a:noFill/>".to_string(), |c| format!("<a:solidFill><a:srgbClr val=\"{:06X}\"/></a:solidFill>", c & 0xFFFFFF));
                    let tb = p.geom == 11;
                    let ps: String = p
                        .text
                        .split('\n')
                        .map(|l| {
                            format!(
                                "<a:p><a:pPr algn=\"{}\"/><a:r><a:rPr lang=\"ja-JP\" sz=\"{}\">{}</a:rPr><a:t>{}</a:t></a:r></a:p>",
                                if tb { "l" } else { "ctr" },
                                p.size,
                                fill(Some(p.color)),
                                esc(l)
                            )
                        })
                        .collect();
                    let body = if p.text.is_empty() { "<a:p><a:endParaRPr lang=\"ja-JP\"/></a:p>".into() } else { ps };
                    let _ = write!(o, "<xdr:sp macro=\"\" textlink=\"\"><xdr:nvSpPr>{}<xdr:cNvSpPr{}/></xdr:nvSpPr><xdr:spPr>{xf}<a:prstGeom prst=\"{}\"><a:avLst/></a:prstGeom>{}<a:ln w=\"{}\">{}</a:ln></xdr:spPr><xdr:txBody><a:bodyPr vertOverflow=\"clip\" horzOverflow=\"clip\" anchor=\"{}\"/><a:lstStyle/>{body}</xdr:txBody></xdr:sp>", pr("図形"), if tb { " txBox=\"1\"" } else { "" }, if tb { "rect" } else { SHAPES[p.geom as usize].0 }, if p.geom == 5 { String::new() } else { fill(p.fill) }, (p.width * 12700.0) as i64, fill(p.line), if tb { "t" } else { "ctr" });
                }
            }
            o += "<xdr:clientData/></xdr:oneCellAnchor>";
        }
        self.part(&format!("xl/drawings/drawing{n}.xml"), "application/vnd.openxmlformats-officedocument.drawing+xml", o + "</xdr:wsDr>");
        if !rl.is_empty() {
            self.z.add(&format!("xl/drawings/_rels/drawing{n}.xml.rels"), rel_xml(&rl).as_bytes());
        }
        n
    }
    fn pivots(&self) -> String {
        let j = |v: &[usize]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(",");
        let mut o = format!("{DOC}<karusheet xmlns=\"urn:karusheet:pivot\">");
        for s in &self.b.sheets {
            for p in &s.pivots {
                let _ = write!(
                    o,
                    "<pivot name=\"{}\" sheet=\"{}\" src=\"{}\" at=\"{}\" out=\"{}\" rows=\"{}\" cols=\"{}\">",
                    esc(&p.name),
                    esc(&s.name),
                    esc(&chart::full_ref(self.b, &p.src)),
                    cell_name(p.at.0, p.at.1),
                    p.out.map_or(String::new(), |g| g.a1()),
                    j(&p.rows),
                    j(&p.cols)
                );
                for v in &p.vals {
                    let _ = write!(o, "<val f=\"{}\" agg=\"{}\" show=\"{}\"/>", v.0, v.1, v.2);
                }
                for (f, l) in &p.filters {
                    let _ = write!(o, "<filter f=\"{f}\" all=\"{}\">{}</filter>", l.is_none() as u8, l.iter().flatten().map(|x| format!("<item>{}</item>", esc(x))).collect::<String>());
                }
                for (f, b) in &p.group {
                    let _ = write!(o, "<group f=\"{f}\" by=\"{b}\"/>");
                }
                for (n, f) in &p.calc {
                    let _ = write!(o, "<calc name=\"{}\" f=\"{}\"/>", esc(n), esc(f));
                }
                o += "</pivot>";
            }
        }
        o + "</karusheet>"
    }
}
fn theme() -> String {
    let c = |k: &str, v: &str| format!("<a:{k}><a:srgbClr val=\"{v}\"/></a:{k}>");
    let cs: String = [
        ("dk2", "44546A"),
        ("lt2", "E7E6E6"),
        ("accent1", "4472C4"),
        ("accent2", "ED7D31"),
        ("accent3", "A5A5A5"),
        ("accent4", "FFC000"),
        ("accent5", "5B9BD5"),
        ("accent6", "70AD47"),
        ("hlink", "0563C1"),
        ("folHlink", "954F72"),
    ]
    .iter()
    .map(|x| c(x.0, x.1))
    .collect();
    let f = "<a:solidFill><a:schemeClr val=\"phClr\"/></a:solidFill>";
    let l = format!("<a:ln w=\"6350\">{f}</a:ln>");
    let e = "<a:effectStyle><a:effectLst/></a:effectStyle>";
    let font = |k: &str, n: &str| format!("<a:{k}><a:latin typeface=\"{n}\"/><a:ea typeface=\"\"/><a:cs typeface=\"\"/><a:font script=\"Jpan\" typeface=\"{n}\"/></a:{k}>");
    format!("{DOC}<a:theme xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" name=\"Office\"><a:themeElements><a:clrScheme name=\"Office\"><a:dk1><a:sysClr val=\"windowText\" lastClr=\"000000\"/></a:dk1><a:lt1><a:sysClr val=\"window\" lastClr=\"FFFFFF\"/></a:lt1>{cs}</a:clrScheme><a:fontScheme name=\"Office\">{}{}</a:fontScheme><a:fmtScheme name=\"Office\"><a:fillStyleLst>{f}{f}{f}</a:fillStyleLst><a:lnStyleLst>{l}{l}{l}</a:lnStyleLst><a:effectStyleLst>{e}{e}{e}</a:effectStyleLst><a:bgFillStyleLst>{f}{f}{f}</a:bgFillStyleLst></a:fmtScheme></a:themeElements></a:theme>", font("majorFont", "游ゴシック Light"), font("minorFont", "游ゴシック"))
}
const NS_STYLE: &str = "http://schemas.microsoft.com/office/drawing/2012/chartStyle";
/// グラフの既定の見た目。どの要素も同じ最小の指定にする
fn chart_style() -> String {
    let names = "axisTitle categoryAxis chartArea dataLabel dataLabelCallout dataPoint dataPoint3D dataPointLine dataPointMarker dataPointMarkerLayout dataPointWireframe dataTable downBar dropLine errorBar floor gridlineMajor gridlineMinor hiLoLine leaderLine legend plotArea plotArea3D seriesAxis seriesLine title trendline trendlineLabel upBar valueAxis wall";
    let mut o = format!("{DOC}<cs:chartStyle xmlns:cs=\"{NS_STYLE}\" xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" id=\"395\">");
    for n in names.split(' ') {
        if n == "dataPointMarkerLayout" {
            o += "<cs:dataPointMarkerLayout symbol=\"circle\" size=\"5\"/>";
            continue;
        }
        let _ = write!(o, "<cs:{n}><cs:lnRef idx=\"0\"/><cs:fillRef idx=\"0\"/><cs:effectRef idx=\"0\"/><cs:fontRef idx=\"minor\"><a:schemeClr val=\"tx1\"/></cs:fontRef>");
        if n.starts_with("dataPoint") {
            o += "<cs:spPr><a:solidFill><a:schemeClr val=\"phClr\"/></a:solidFill></cs:spPr>";
        }
        let _ = write!(o, "</cs:{n}>");
    }
    o + "</cs:chartStyle>"
}
