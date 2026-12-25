//! グラフの XML（従来形式 c: と、Excel 2016 以降の新形式 cx:）。
use super::read::{src_ref, Theme};
use crate::book::Book;
use crate::formula::quote_sheet;
use crate::i18n;
use crate::numfmt;
use crate::sheet::*;
use crate::value::*;
use crate::xml::{esc, Node};
use std::fmt::Write;

/// 色を決めていない系列の色（かるシートの配色: 藍・珊瑚・青緑・琥珀・菫・空・薔薇・若草、その濃い色）
pub const COLORS: [u32; 12] = [0x4F5BD5, 0xF2735B, 0x2BB3A3, 0xF5B83D, 0x9B6FD9, 0x4EA8DE, 0xE0607E, 0x8DB04A, 0x2F3A9E, 0xB8503D, 0x1E7F74, 0xB7862A];
const DOC: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n";
const NS_A: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
const TREND: [&str; 7] = ["", "linear", "exp", "log", "poly", "power", "movingAvg"];

pub fn full_ref(b: &Book, g: &Range) -> String {
    b.sheet(g.sheet).map_or("#REF!".into(), |s| format!("{}!{}", quote_sheet(&s.name), g.abs_a1()))
}
/// 範囲の値を順に（最大 10 万点）
pub fn points(b: &Book, s: &Src) -> Vec<(Value, String)> {
    match s {
        Src::Ref(g) => {
            let Some(sh) = b.sheet(g.sheet) else { return vec![] };
            let u = sh.used().unwrap_or((0, 0));
            let mut v = vec![];
            for r in g.r1..=g.r2.min(u.0.max(g.r1)) {
                if sh.row_hidden(r) {
                    continue;
                }
                for c in g.c1..=g.c2.min(u.1.max(g.c1)) {
                    v.push((sh.val(r, c), b.shown(sh, r, c)));
                    if v.len() >= 100_000 {
                        return v;
                    }
                }
            }
            v
        }
        Src::Text(t) if t.starts_with('{') => {
            t.trim_matches(['{', '}']).split(',').map(|x| (x.trim().parse::<f64>().map_or(Value::from(x.trim_matches('"')), Value::Num), x.trim_matches('"').into())).collect()
        }
        Src::Text(t) => vec![(t.as_str().into(), t.clone())],
        Src::None => vec![],
    }
}
pub fn src_text(b: &Book, s: &Src) -> String {
    points(b, s).into_iter().map(|x| x.1).filter(|x| !x.is_empty()).collect::<Vec<_>>().join(" ")
}

// ───────── 読み込み ─────────
fn text(n: &Node) -> String {
    let mut v = vec![];
    fn go(n: &Node, v: &mut Vec<String>) {
        for k in &n.kids {
            if k.name == "p" {
                let mut s = String::new();
                for r in k.kids.iter().filter(|r| r.name == "r" || r.name == "fld") {
                    s += r.kid("t").map_or("", |t| &t.text);
                }
                v.push(s);
            } else {
                go(k, v);
            }
        }
    }
    go(n, &mut v);
    if v.iter().all(|x| x.is_empty()) {
        return n.find("v").map_or(String::new(), |v| v.text.clone());
    }
    v.join("\n")
}
fn source(b: &Book, id: u16, n: Option<&Node>) -> Src {
    let Some(n) = n else { return Src::None };
    if let Some(g) = n.find("f").and_then(|f| src_ref(b, id, &f.text)) {
        return Src::Ref(g);
    }
    if n.name == "tx" {
        return Src::Text(text(n));
    }
    let mut v = vec![];
    fn pts(n: &Node, v: &mut Vec<String>) {
        for k in &n.kids {
            if k.name == "pt" {
                v.push(k.kid("v").map_or(k.text.clone(), |x| x.text.clone()));
            } else {
                pts(k, v);
            }
        }
    }
    pts(n, &mut v);
    if v.is_empty() {
        Src::None
    } else {
        Src::Text(format!("{{{}}}", v.iter().map(|x| if x.parse::<f64>().is_ok() { x.clone() } else { format!("\"{x}\"") }).collect::<Vec<_>>().join(",")))
    }
}
pub fn read(b: &Book, id: u16, doc: &Node, th: &Theme) -> Option<Chart> {
    let space = doc.find("chartSpace")?;
    let ch = space.kid("chart")?;
    let pa = ch.kid("plotArea")?;
    let mut o = Chart { legend: 0, grid: false, ..Default::default() };
    if let Some(l) = ch.kid("legend") {
        o.legend = match l.attr("pos").or_else(|| l.kid("legendPos").and_then(|p| p.attr("val"))) {
            Some("b") => 2,
            Some("t") => 3,
            Some("l") => 4,
            _ => 1,
        };
    }
    let val = |n: &Node, k: &str| n.kid(k).and_then(|x| x.attr("val")).map(String::from);
    if let Some(rg) = pa.kid("plotAreaRegion") {
        o.title = ch.kid("title").map_or(String::new(), text);
        o.grid = pa.all("axis").any(|a| a.kid("majorGridlines").is_some());
        return read_ex(b, id, space, rg, o, th);
    }
    let mut first = true;
    let mut ax_ids: Vec<String> = vec![];
    for g in pa.kids.iter().filter(|k| k.name.ends_with("Chart")) {
        let k = match &*g.name {
            "barChart" | "bar3DChart" => {
                if val(g, "barDir").as_deref() == Some("bar") {
                    CK::Bar
                } else {
                    CK::Column
                }
            }
            "lineChart" | "line3DChart" => CK::Line,
            "areaChart" | "area3DChart" | "surfaceChart" | "surface3DChart" => CK::Area,
            "pieChart" | "pie3DChart" | "ofPieChart" => CK::Pie,
            "doughnutChart" => CK::Doughnut,
            "scatterChart" => CK::Scatter,
            "bubbleChart" => CK::Bubble,
            "radarChart" => CK::Radar,
            "stockChart" => CK::Stock,
            _ => continue,
        };
        let ax: Vec<String> = g.all("axId").filter_map(|a| a.attr("val").map(String::from)).collect();
        if first {
            o.kind = k;
            ax_ids = ax.clone();
            o.stack = match val(g, "grouping").as_deref() {
                Some("stacked") => 1,
                Some("percentStacked") => 2,
                _ => 0,
            };
            o.markers = val(g, "marker").as_deref() == Some("1");
            o.filled = val(g, "radarStyle").as_deref() == Some("filled");
        }
        o.labels |= g.kid("dLbls").into_iter().chain(g.all("ser").filter_map(|s| s.kid("dLbls"))).any(|d| ["showVal", "showPercent", "showCatName"].iter().any(|k| val(d, k).as_deref() == Some("1")));
        for (i, s) in g.all("ser").enumerate() {
            let sp = s.kid("spPr");
            let no_line = sp.and_then(|p| p.kid("ln")).is_some_and(|l| l.kid("noFill").is_some());
            if k == CK::Scatter && i == 0 {
                o.lines = !no_line && val(g, "scatterStyle").as_deref() != Some("marker");
            }
            let no_mark = s.kid("marker").and_then(|m| val(m, "symbol")).as_deref() == Some("none");
            if matches!(k, CK::Line | CK::Scatter) && i == 0 {
                o.markers = !no_mark && (o.markers || k == CK::Scatter);
                o.smooth = val(s, "smooth").as_deref() == Some("1");
            }
            o.series.push(Series {
                name: source(b, id, s.kid("tx")),
                cats: source(b, id, s.kid("cat").or(s.kid("xVal"))),
                vals: source(b, id, s.kid("val").or(s.kid("yVal"))),
                sizes: source(b, id, s.kid("bubbleSize")),
                color: sp.and_then(|p| p.kid("solidFill").or_else(|| p.kid("ln").and_then(|l| l.kid("solidFill")))).and_then(|f| th.draw(f)),
                kind: (!first && k != o.kind).then_some(k),
                secondary: !first && ax != ax_ids,
                trend: s.kid("trendline").and_then(|t| val(t, "trendlineType")).and_then(|t| TREND.iter().position(|x| *x == t)).unwrap_or(0) as u8,
            });
        }
        first = false;
    }
    if o.series.is_empty() {
        return None;
    }
    if let Some(t) = ch.kid("title") {
        o.title = text(t);
        if o.title.is_empty() && o.series.len() == 1 {
            o.title = src_text(b, &o.series[0].name);
        }
        if o.title.is_empty() {
            o.title = i18n::t("グラフ タイトル").into();
        }
    } else if o.series.len() == 1 && ch.kid("autoTitleDeleted").is_none_or(|a| a.attr("val") == Some("0")) {
        o.title = src_text(b, &o.series[0].name);
    }
    let xy = matches!(o.kind, CK::Scatter | CK::Bubble);
    for a in pa.kids.iter().filter(|k| k.name.ends_with("Ax")) {
        let i = val(a, "axId").unwrap_or_default();
        let Some(p) = ax_ids.iter().position(|x| *x == i) else { continue };
        let t = a.kid("title").map_or(String::new(), text);
        if a.name == "valAx" && !(xy && p == 0) {
            o.ytitle = t;
            o.grid = a.kid("majorGridlines").is_some();
            if let Some(s) = a.kid("scaling") {
                o.min = val(s, "min").and_then(|x| x.parse().ok());
                o.max = val(s, "max").and_then(|x| x.parse().ok());
                o.log = s.kid("logBase").is_some();
            }
        } else {
            o.xtitle = t;
        }
    }
    Some(o)
}
fn read_ex(b: &Book, id: u16, space: &Node, rg: &Node, mut o: Chart, th: &Theme) -> Option<Chart> {
    for s in rg.all("series") {
        let k = match s.attr("layoutId")? {
            "waterfall" => CK::Waterfall,
            "funnel" => CK::Funnel,
            "treemap" => CK::Treemap,
            "sunburst" => CK::Sunburst,
            "boxWhisker" => CK::BoxWhisker,
            "clusteredColumn" => CK::Histogram,
            "paretoLine" => {
                o.kind = CK::Pareto;
                continue;
            }
            _ => return None,
        };
        if o.kind != CK::Pareto {
            o.kind = k;
        }
        let d = s.kid("dataId").and_then(|d| d.attr("val")).unwrap_or("0");
        let data = space.kid("chartData")?.all("data").find(|x| x.attr("id") == Some(d))?;
        o.labels |= s.kid("dataLabels").is_some();
        o.series.push(Series {
            name: source(b, id, s.kid("tx")),
            cats: source(b, id, data.kid("strDim")),
            vals: source(b, id, data.kid("numDim")),
            color: s.kid("spPr").and_then(|p| p.kid("solidFill")).and_then(|f| th.draw(f)),
            ..Default::default()
        });
    }
    (!o.series.is_empty()).then_some(o)
}

// ───────── 書き込み ─────────
fn title(tag: &str, t: &str, size: u32, ex: bool) -> String {
    let ps: String =
        t.split('\n').map(|l| format!("<a:p><a:pPr><a:defRPr sz=\"{size}\" b=\"0\"/></a:pPr><a:r><a:rPr lang=\"ja-JP\" sz=\"{size}\" b=\"0\"/><a:t>{}</a:t></a:r></a:p>", esc(l))).collect();
    if ex {
        return format!("<cx:title pos=\"t\" align=\"ctr\" overlay=\"0\"><cx:tx><cx:txData><cx:v>{}</cx:v></cx:txData></cx:tx><cx:txPr><a:bodyPr/><a:lstStyle/>{ps}</cx:txPr></cx:title>", esc(t));
    }
    format!("<c:{tag}><c:tx><c:rich><a:bodyPr/><a:lstStyle/>{ps}</c:rich></c:tx><c:overlay val=\"0\"/></c:{tag}>")
}
fn num_cache(v: &[(Value, String)]) -> String {
    let mut o = format!("<c:formatCode>General</c:formatCode><c:ptCount val=\"{}\"/>", v.len());
    for (i, x) in v.iter().enumerate() {
        if let Value::Num(n) = x.0 {
            let _ = write!(o, "<c:pt idx=\"{i}\"><c:v>{}</c:v></c:pt>", numfmt::full(n));
        }
    }
    o
}
fn str_cache(v: &[(Value, String)]) -> String {
    let mut o = format!("<c:ptCount val=\"{}\"/>", v.len());
    for (i, x) in v.iter().enumerate().filter(|x| !x.1 .1.is_empty()) {
        let _ = write!(o, "<c:pt idx=\"{i}\"><c:v>{}</c:v></c:pt>", esc(&x.1));
    }
    o
}
fn dim(b: &Book, tag: &str, s: &Src, num: bool) -> String {
    let v = points(b, s);
    let num = num || (!v.is_empty() && v.iter().all(|x| matches!(x.0, Value::Num(_) | Value::Empty)) && tag != "c:tx");
    match s {
        Src::None => String::new(),
        Src::Ref(g) if num => format!("<{tag}><c:numRef><c:f>{}</c:f><c:numCache>{}</c:numCache></c:numRef></{tag}>", esc(&full_ref(b, g)), num_cache(&v)),
        Src::Ref(g) => format!("<{tag}><c:strRef><c:f>{}</c:f><c:strCache>{}</c:strCache></c:strRef></{tag}>", esc(&full_ref(b, g)), str_cache(&v)),
        Src::Text(t) if tag == "c:tx" => format!("<{tag}><c:v>{}</c:v></{tag}>", esc(t)),
        Src::Text(_) if num => format!("<{tag}><c:numLit>{}</c:numLit></{tag}>", num_cache(&v)),
        Src::Text(_) => format!("<{tag}><c:strLit>{}</c:strLit></{tag}>", str_cache(&v)),
    }
}
fn fill(c: u32) -> String {
    format!("<a:solidFill><a:srgbClr val=\"{:06X}\"/></a:solidFill>", c & 0xFFFFFF)
}
pub fn write(b: &Book, c: &Chart) -> String {
    let mut o =
        format!("{DOC}<c:chartSpace xmlns:c=\"http://schemas.openxmlformats.org/drawingml/2006/chart\" xmlns:a=\"{NS_A}\" xmlns:r=\"{}\"><c:roundedCorners val=\"0\"/><c:chart>", super::NS_REL);
    if !c.title.is_empty() {
        o += &title("title", &c.title, 1400, false);
    }
    let _ = write!(o, "<c:autoTitleDeleted val=\"{}\"/><c:plotArea><c:layout/>", c.title.is_empty() as u8);
    // 種類と軸の組ごとにまとめる
    let mut groups: Vec<(CK, bool, Vec<usize>)> = vec![];
    for (i, s) in c.series.iter().enumerate() {
        let k = s.kind.filter(|_| matches!(c.kind, CK::Column | CK::Line | CK::Area)).unwrap_or(c.kind);
        match groups.iter_mut().find(|g| g.0 == k && g.1 == s.secondary) {
            Some(g) => g.2.push(i),
            None => groups.push((k, s.secondary, vec![i])),
        }
    }
    let pie = matches!(c.kind, CK::Pie | CK::Doughnut);
    let labels = format!(
        "<c:dLbls><c:showLegendKey val=\"0\"/><c:showVal val=\"{}\"/><c:showCatName val=\"0\"/><c:showSerName val=\"0\"/><c:showPercent val=\"{}\"/><c:showBubbleSize val=\"0\"/></c:dLbls>",
        !pie as u8, pie as u8
    );
    for (k, sec, idx) in &groups {
        let grouping = ["standard", "stacked", "percentStacked"][c.stack as usize];
        let vary = "<c:varyColors val=\"0\"/>";
        let (tag, head) = match k {
            CK::Column | CK::Bar => {
                ("barChart", format!("<c:barDir val=\"{}\"/><c:grouping val=\"{}\"/>{vary}", if *k == CK::Bar { "bar" } else { "col" }, if c.stack == 0 { "clustered" } else { grouping }))
            }
            CK::Line => ("lineChart", format!("<c:grouping val=\"{grouping}\"/>{vary}")),
            CK::Area => ("areaChart", format!("<c:grouping val=\"{grouping}\"/>{vary}")),
            CK::Pie => ("pieChart", "<c:varyColors val=\"1\"/>".into()),
            CK::Doughnut => ("doughnutChart", "<c:varyColors val=\"1\"/>".into()),
            CK::Scatter => ("scatterChart", format!("<c:scatterStyle val=\"{}\"/>{vary}", if c.smooth { "smoothMarker" } else { "lineMarker" })),
            CK::Bubble => ("bubbleChart", vary.into()),
            CK::Radar => ("radarChart", format!("<c:radarStyle val=\"{}\"/>{vary}", if c.filled { "filled" } else { "marker" })),
            _ => ("stockChart", String::new()),
        };
        let _ = write!(o, "<c:{tag}>{head}");
        for &i in idx {
            let s = &c.series[i];
            let col = s.color.unwrap_or(COLORS[i % 12]);
            let _ = write!(o, "<c:ser><c:idx val=\"{i}\"/><c:order val=\"{i}\"/>{}", dim(b, "c:tx", &s.name, false));
            let lined = matches!(k, CK::Line | CK::Scatter | CK::Radar) && !(c.filled && *k == CK::Radar);
            if *k == CK::Stock {
                o += "<c:spPr><a:ln w=\"28575\"><a:noFill/></a:ln></c:spPr><c:marker><c:symbol val=\"none\"/></c:marker>";
            } else if lined {
                if c.lines || *k != CK::Scatter {
                    let _ = write!(o, "<c:spPr><a:ln w=\"28575\" cap=\"rnd\">{}<a:round/></a:ln></c:spPr>", fill(col));
                } else {
                    o += "<c:spPr><a:ln w=\"19050\"><a:noFill/></a:ln></c:spPr>";
                }
                if c.markers || (*k == CK::Scatter && !c.lines) {
                    let _ = write!(o, "<c:marker><c:symbol val=\"circle\"/><c:size val=\"5\"/><c:spPr>{}</c:spPr></c:marker>", fill(col));
                } else {
                    o += "<c:marker><c:symbol val=\"none\"/></c:marker>";
                }
            } else if !pie {
                let _ = write!(o, "<c:spPr>{}</c:spPr>", fill(col));
            }
            if matches!(k, CK::Column | CK::Bar | CK::Bubble) {
                o += "<c:invertIfNegative val=\"0\"/>";
            }
            if pie {
                for p in 0..points(b, &s.vals).len().min(200) {
                    let _ = write!(o, "<c:dPt><c:idx val=\"{p}\"/><c:bubble3D val=\"0\"/><c:spPr>{}<a:ln w=\"19050\">{}</a:ln></c:spPr></c:dPt>", fill(COLORS[p % 12]), fill(0xFFFFFF));
                }
            }
            if c.labels {
                o += &labels;
            }
            if s.trend > 0 && !pie && !matches!(k, CK::Radar | CK::Stock) && c.stack == 0 {
                let x = match s.trend {
                    4 => "<c:order val=\"2\"/>",
                    6 => "<c:period val=\"2\"/>",
                    _ => "",
                };
                let _ = write!(
                    o,
                    "<c:trendline><c:spPr><a:ln w=\"19050\">{}<a:prstDash val=\"sysDot\"/></a:ln></c:spPr><c:trendlineType val=\"{}\"/>{x}<c:dispRSqr val=\"0\"/><c:dispEq val=\"0\"/></c:trendline>",
                    fill(col),
                    TREND[(s.trend as usize).min(6)]
                );
            }
            if matches!(k, CK::Scatter | CK::Bubble) {
                o += &dim(b, "c:xVal", &s.cats, false);
                o += &dim(b, "c:yVal", &s.vals, true);
                if *k == CK::Bubble {
                    o += &dim(b, "c:bubbleSize", if s.sizes == Src::None { &s.vals } else { &s.sizes }, true);
                    o += "<c:bubble3D val=\"0\"/>";
                }
            } else {
                o += &dim(b, "c:cat", &s.cats, false);
                o += &dim(b, "c:val", &s.vals, true);
            }
            if matches!(k, CK::Line | CK::Scatter | CK::Stock) {
                let _ = write!(o, "<c:smooth val=\"{}\"/>", c.smooth as u8);
            }
            o += "</c:ser>";
        }
        let ax = if *sec { (3, 4) } else { (1, 2) };
        let ids = format!("<c:axId val=\"{}\"/><c:axId val=\"{}\"/>", ax.0, ax.1);
        o += &match k {
            CK::Column | CK::Bar => format!("<c:gapWidth val=\"{}\"/>{}{ids}", if c.stack > 0 { 100 } else { 150 }, if c.stack > 0 { "<c:overlap val=\"100\"/>" } else { "" }),
            CK::Line => format!("<c:marker val=\"{}\"/>{ids}", c.markers as u8),
            CK::Pie => "<c:firstSliceAng val=\"0\"/>".into(),
            CK::Doughnut => "<c:firstSliceAng val=\"0\"/><c:holeSize val=\"60\"/>".into(),
            CK::Bubble => format!("<c:bubbleScale val=\"60\"/><c:showNegBubbles val=\"0\"/>{ids}"),
            CK::Stock => format!("<c:hiLowLines/>{}{ids}", if idx.len() >= 4 { "<c:upDownBars><c:gapWidth val=\"150\"/><c:upBars/><c:downBars/></c:upDownBars>" } else { "" }),
            _ => ids,
        };
        let _ = write!(o, "</c:{tag}>");
    }
    if !pie {
        let axes: Vec<bool> = [false, true].into_iter().filter(|a| groups.iter().any(|g| g.1 == *a)).collect();
        let bar = c.kind == CK::Bar;
        let xy = matches!(c.kind, CK::Scatter | CK::Bubble);
        let line = format!("<c:spPr><a:ln w=\"9525\">{}</a:ln></c:spPr>", fill(0xD9D9D9));
        for sec in axes {
            let (a, v) = if sec { (3, 4) } else { (1, 2) };
            let tt = |t: &str| if t.is_empty() || sec { String::new() } else { title("title", t, 1000, false) };
            let _ = write!(
                o,
                "<c:{0}><c:axId val=\"{a}\"/><c:scaling><c:orientation val=\"minMax\"/></c:scaling><c:delete val=\"{1}\"/><c:axPos val=\"{2}\"/>{4}<c:numFmt formatCode=\"General\" sourceLinked=\"1\"/><c:majorTickMark val=\"none\"/><c:minorTickMark val=\"none\"/><c:tickLblPos val=\"low\"/>{line}<c:crossAx val=\"{v}\"/><c:crosses val=\"autoZero\"/>{3}</c:{0}>",
                if xy { "valAx" } else { "catAx" },
                sec as u8,
                if bar { "l" } else { "b" },
                if xy { "<c:crossBetween val=\"midCat\"/>" } else { "<c:auto val=\"1\"/><c:lblAlgn val=\"ctr\"/><c:lblOffset val=\"100\"/><c:noMultiLvlLbl val=\"0\"/>" },
                tt(&c.xtitle)
            );
            let lim = |t: &str, x: Option<f64>| x.filter(|_| !sec).map_or(String::new(), |x| format!("<c:{t} val=\"{}\"/>", numfmt::full(x)));
            let pos = match (bar, sec) {
                (true, _) => "b",
                (_, true) => "r",
                _ => "l",
            };
            let _ = write!(
                o,
                "<c:valAx><c:axId val=\"{v}\"/><c:scaling>{}<c:orientation val=\"minMax\"/>{}{}</c:scaling><c:delete val=\"0\"/><c:axPos val=\"{pos}\"/>{}{}<c:numFmt formatCode=\"General\" sourceLinked=\"{}\"/><c:majorTickMark val=\"none\"/><c:minorTickMark val=\"none\"/><c:tickLblPos val=\"nextTo\"/><c:crossAx val=\"{a}\"/><c:crosses val=\"{}\"/><c:crossBetween val=\"{}\"/></c:valAx>",
                if c.log && !sec { "<c:logBase val=\"10\"/>" } else { "" },
                lim("max", c.max),
                lim("min", c.min),
                if c.grid && !sec { format!("<c:majorGridlines>{line}</c:majorGridlines>") } else { String::new() },
                tt(&c.ytitle),
                (c.stack != 2) as u8,
                if sec { "max" } else { "autoZero" },
                if xy || c.kind == CK::Area { "midCat" } else { "between" }
            );
        }
    }
    o += "</c:plotArea>";
    if c.legend > 0 {
        let _ = write!(o, "<c:legend><c:legendPos val=\"{}\"/><c:overlay val=\"0\"/></c:legend>", ["r", "r", "b", "t", "l"][c.legend as usize]);
    }
    let _ = write!(o, "<c:plotVisOnly val=\"1\"/><c:dispBlanksAs val=\"gap\"/></c:chart><c:spPr>{}<a:ln w=\"9525\">{}</a:ln></c:spPr></c:chartSpace>", fill(0xFFFFFF), fill(0xD9D9D9));
    o
}
pub fn write_ex(b: &Book, c: &Chart) -> String {
    let mut o = format!("{DOC}<cx:chartSpace xmlns:a=\"{NS_A}\" xmlns:r=\"{}\" xmlns:cx=\"http://schemas.microsoft.com/office/drawing/2014/chartex\"><cx:chartData>", super::NS_REL);
    let tree = matches!(c.kind, CK::Treemap | CK::Sunburst);
    let hist = c.kind == CK::Histogram;
    let dir = |g: &Range| if g.rows() == 1 && g.cols() > 1 { " dir=\"row\"" } else { "" };
    for (i, s) in c.series.iter().enumerate() {
        let _ = write!(o, "<cx:data id=\"{i}\">");
        if let (Src::Ref(g), false) = (&s.cats, hist) {
            let v = points(b, &s.cats);
            let _ = write!(o, "<cx:strDim type=\"cat\"><cx:f{}>{}</cx:f>", dir(g), esc(&full_ref(b, g)));
            let w = if dir(g).is_empty() { g.cols() } else { 1 };
            for k in (0..w).rev() {
                let l: Vec<&String> = v.iter().skip(k).step_by(w).map(|x| &x.1).collect();
                let _ = write!(o, "<cx:lvl ptCount=\"{}\">", l.len());
                for (i, x) in l.iter().enumerate().filter(|x| !x.1.is_empty()) {
                    let _ = write!(o, "<cx:pt idx=\"{i}\">{}</cx:pt>", esc(x));
                }
                o += "</cx:lvl>";
            }
            o += "</cx:strDim>";
        }
        if let Src::Ref(g) = &s.vals {
            let v = points(b, &s.vals);
            let ty = if tree { "size" } else { "val" };
            let _ = write!(o, "<cx:numDim type=\"{ty}\"><cx:f{}>{}</cx:f><cx:lvl ptCount=\"{}\" formatCode=\"General\">", dir(g), esc(&full_ref(b, g)), v.len());
            for (i, x) in v.iter().enumerate() {
                if let Value::Num(n) = x.0 {
                    let _ = write!(o, "<cx:pt idx=\"{i}\">{}</cx:pt>", numfmt::full(n));
                }
            }
            o += "</cx:lvl></cx:numDim>";
        }
        o += "</cx:data>";
    }
    o += "</cx:chartData><cx:chart>";
    if !c.title.is_empty() {
        o += &title("title", &c.title, 1400, true);
    }
    o += "<cx:plotArea><cx:plotAreaRegion>";
    let layout = match c.kind {
        CK::Waterfall => "waterfall",
        CK::Funnel => "funnel",
        CK::Treemap => "treemap",
        CK::Sunburst => "sunburst",
        CK::BoxWhisker => "boxWhisker",
        _ => "clusteredColumn",
    };
    for (i, s) in c.series.iter().enumerate() {
        let uid = |k: usize| format!("{{{:08X}-4B61-4275-8A4B-{:012X}}}", 0x6B61_7275 + k, i + 1);
        let tx = match &s.name {
            Src::Ref(g) => format!("<cx:tx><cx:txData><cx:f>{}</cx:f><cx:v>{}</cx:v></cx:txData></cx:tx>", esc(&full_ref(b, g)), esc(&src_text(b, &s.name))),
            Src::Text(t) => format!("<cx:tx><cx:txData><cx:v>{}</cx:v></cx:txData></cx:tx>", esc(t)),
            Src::None => String::new(),
        };
        let _ = write!(o, "<cx:series layoutId=\"{layout}\" uniqueId=\"{}\">{tx}", uid(0));
        if let (Some(k), false) = (s.color, tree) {
            let _ = write!(o, "<cx:spPr>{}</cx:spPr>", fill(k));
        }
        if c.labels || tree {
            let pos = if tree || c.kind == CK::Funnel { "" } else { " pos=\"outEnd\"" };
            let _ = write!(o, "<cx:dataLabels{pos}><cx:visibility seriesName=\"0\" categoryName=\"{}\" value=\"{}\"/></cx:dataLabels>", tree as u8, c.labels as u8);
        }
        let _ = write!(o, "<cx:dataId val=\"{i}\"/>");
        o += match c.kind {
            CK::Waterfall => "<cx:layoutPr><cx:subtotals/></cx:layoutPr>",
            CK::Histogram => "<cx:layoutPr><cx:binning intervalClosed=\"r\"/></cx:layoutPr>",
            CK::Pareto => "<cx:layoutPr><cx:aggregation/></cx:layoutPr><cx:axisId val=\"1\"/>",
            CK::Treemap => "<cx:layoutPr><cx:parentLabelLayout val=\"overlapping\"/></cx:layoutPr>",
            CK::BoxWhisker => "<cx:layoutPr><cx:visibility meanLine=\"0\" meanMarker=\"1\" nonoutliers=\"0\" outliers=\"1\"/><cx:statistics quartileMethod=\"exclusive\"/></cx:layoutPr>",
            _ => "",
        };
        o += "</cx:series>";
        if c.kind == CK::Pareto {
            let _ = write!(o, "<cx:series layoutId=\"paretoLine\" ownerIdx=\"{}\" uniqueId=\"{}\"><cx:axisId val=\"2\"/></cx:series>", i * 2, uid(1));
        }
    }
    o += "</cx:plotAreaRegion>";
    if !tree {
        let gap = match c.kind {
            CK::Histogram | CK::Pareto => "0",
            CK::Funnel => "0.06",
            _ => "0.5",
        };
        let _ = write!(o, "<cx:axis id=\"0\"><cx:catScaling gapWidth=\"{gap}\"/><cx:tickLabels/></cx:axis>");
        if c.kind != CK::Funnel {
            let _ = write!(o, "<cx:axis id=\"1\"><cx:valScaling/>{}<cx:tickLabels/></cx:axis>", if c.grid { "<cx:majorGridlines/>" } else { "" });
        }
        if c.kind == CK::Pareto {
            o += "<cx:axis id=\"2\"><cx:valScaling max=\"1\" min=\"0\"/><cx:units unit=\"percentage\"/><cx:tickLabels/></cx:axis>";
        }
    }
    o += "</cx:plotArea>";
    if c.legend > 0 && !hist {
        let _ = write!(o, "<cx:legend pos=\"{}\" align=\"ctr\" overlay=\"0\"/>", ["r", "r", "b", "t", "l"][c.legend as usize]);
    }
    o + "</cx:chart></cx:chartSpace>"
}
