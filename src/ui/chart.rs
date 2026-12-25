//! グラフと図形の描画。画面と印刷で同じものを使う。
use super::gfx::*;
use karusheet::book::Book;
use karusheet::i18n;
use karusheet::io::chart::{points, COLORS};
use karusheet::numfmt;
use karusheet::sheet::*;
use karusheet::style::Rgb;
use karusheet::value::Value;

const INK: Rgb = 0x595959;
const RULE: Rgb = 0xDDDDDD;

struct Ser {
    name: String,
    v: Vec<Option<f64>>,
    x: Vec<Option<f64>>,
    size: Vec<Option<f64>>,
    color: Rgb,
    kind: CK,
    second: bool,
    trend: u8,
}
#[derive(Clone, Copy)]
struct Scale {
    lo: f64,
    hi: f64,
    step: f64,
    log: bool,
}
impl Scale {
    fn new(lo: f64, hi: f64, c: &Chart, zero: bool, n: f64) -> Scale {
        let (mut lo, mut hi) = if lo > hi { (0.0, 1.0) } else { (lo, hi) };
        if c.log {
            let a = c.min.filter(|x| *x > 0.0).unwrap_or(10f64.powf(lo.max(1e-9).log10().floor()));
            let b = c.max.unwrap_or(10f64.powf(hi.max(1e-9).log10().ceil()));
            return Scale { lo: a, hi: if b > a { b } else { a * 10.0 }, step: 10.0, log: true };
        }
        // 値の幅が小さいときだけ 0 から離す
        if zero || (lo > 0.0 && lo < hi * 5.0 / 6.0) || lo == hi {
            lo = lo.min(0.0);
            hi = hi.max(0.0);
        }
        if lo == hi {
            hi = lo + 1.0;
        }
        (lo, hi) = (c.min.unwrap_or(lo), c.max.unwrap_or(hi));
        if hi <= lo {
            hi = lo + 1.0;
        }
        let raw = (hi - lo) / n.max(1.0);
        let m = 10f64.powf(raw.log10().floor());
        let step = [1.0, 2.0, 5.0, 10.0].into_iter().map(|k| k * m).find(|s| *s >= raw * 0.999).unwrap_or(m * 10.0);
        let a = (lo / step).floor() * step;
        let mut b = (hi / step).ceil() * step;
        if b - hi < step * 0.05 && hi > 0.0 && c.max.is_none() && !(zero && hi == 100.0) {
            b += step;
        }
        Scale { lo: c.min.unwrap_or(if a < 0.0 || lo >= step { a } else { 0.0 }), hi: c.max.unwrap_or(b), step, log: false }
    }
    fn t(&self, v: f64) -> f32 {
        (if self.log { (v.max(1e-300) / self.lo).ln() / (self.hi / self.lo).ln() } else { (v - self.lo) / (self.hi - self.lo) }) as f32
    }
    fn ticks(&self) -> Vec<f64> {
        if self.log {
            let mut v = vec![];
            let mut x = self.lo;
            while x <= self.hi * 1.0001 && v.len() < 40 {
                v.push(x);
                x *= 10.0;
            }
            return v;
        }
        let n = ((self.hi - self.lo) / self.step + 1e-6).floor().min(60.0) as i32;
        (0..=n).map(|i| ((self.lo + self.step * i as f64) / self.step * 1e6).round() / 1e6 * self.step).collect()
    }
    fn base(&self) -> f64 {
        if self.log {
            self.lo
        } else {
            0f64.clamp(self.lo, self.hi)
        }
    }
}
fn show(n: f64, fmt: &str) -> String {
    if fmt == "General" {
        numfmt::general(n)
    } else {
        numfmt::format_num(n, fmt).text.trim().to_string()
    }
}
fn num(v: &Value) -> Option<f64> {
    if let Value::Num(n) = v {
        Some(*n)
    } else {
        None
    }
}
fn minmax(it: impl Iterator<Item = f64>) -> (f64, f64) {
    it.fold((f64::MAX, f64::MIN), |a, x| (a.0.min(x), a.1.max(x)))
}

struct Ctx<'a> {
    g: &'a G,
    p: Gp,
    z: f32,
    f: Font,
    /// 図形の上に重ねる文字は最後にまとめて書く
    later: std::cell::RefCell<Vec<(R, String, Rgb, At)>>,
}
impl Ctx<'_> {
    fn px(&self, v: f32) -> i32 {
        (v * self.z).round() as i32
    }
    fn label(&self, x: f32, y: f32, s: String, c: Rgb) {
        let (w, h) = self.g.size(&s, &self.f);
        self.later.borrow_mut().push((r(x as i32 - w / 2 - 1, y as i32 - h / 2, w + 2, h), s, c, At::C));
    }
}

pub fn draw(b: &Book, c: &Chart, g: &G, q: R, z: f32) {
    g.fill(q, 0xFFFFFF);
    g.frame(q, 0xD9D9D9);
    let fname = "Yu Gothic UI";
    let cx = Ctx { g, p: Gp::new(g), z, f: font(fname, (12.0 * z).round() as i32), later: Default::default() };
    let pad = cx.px(10.0);
    let mut a = q.inset(pad);
    if !c.title.is_empty() {
        let f = font(fname, (18.0 * z).round() as i32);
        let h = g.size("あ", &f).1;
        g.text(r(a.x, a.y, a.w, h), &c.title, &f, INK, At::C);
        a.y += h + cx.px(4.0);
        a.h -= h + cx.px(4.0);
    }
    let mut cats: Vec<String> = vec![];
    let mut fmt = String::from("General");
    let ser: Vec<Ser> = c
        .series
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let cv = points(b, &s.cats);
            if cats.is_empty() {
                cats = cv.iter().map(|x| x.1.clone()).collect();
            }
            if let (Src::Ref(g), 0) = (&s.vals, i) {
                if let Some(sh) = b.sheet(g.sheet) {
                    fmt = b.styles.get(sh.style_at(g.r1, g.c1)).fmt.to_string();
                }
            }
            let v: Vec<Option<f64>> = points(b, &s.vals).iter().map(|x| num(&x.0)).collect();
            let name = points(b, &s.name).iter().map(|x| x.1.clone()).collect::<Vec<_>>().join(" ");
            Ser {
                name: if name.is_empty() { karusheet::tf!("系列{0}", i + 1) } else { name },
                x: cv.iter().map(|x| num(&x.0)).collect(),
                size: points(b, &s.sizes).iter().map(|x| num(&x.0)).collect(),
                color: s.color.unwrap_or(COLORS[i % COLORS.len()]),
                kind: s.kind.unwrap_or(c.kind),
                second: s.secondary,
                trend: s.trend,
                v,
            }
        })
        .collect();
    let n = ser.iter().map(|s| s.v.len()).max().unwrap_or(0);
    while cats.len() < n {
        cats.push((cats.len() + 1).to_string());
    }
    if n == 0 {
        return g.text(a, i18n::t("データがありません"), &cx.f, 0x999999, At::C);
    }
    // 凡例
    let by_cat = matches!(c.kind, CK::Pie | CK::Doughnut);
    let items: Vec<(String, Rgb)> = match c.kind {
        CK::Pie | CK::Doughnut => cats.iter().take(n).enumerate().map(|(i, s)| (s.clone(), COLORS[i % 12])).collect(),
        CK::Waterfall => vec![(i18n::t("増加").into(), COLORS[0]), (i18n::t("減少").into(), COLORS[1])],
        CK::Histogram | CK::Pareto | CK::Funnel | CK::Treemap | CK::Sunburst => vec![],
        _ => ser.iter().map(|s| (s.name.clone(), s.color)).collect(),
    };
    if c.legend > 0 && !items.is_empty() {
        a = legend(&cx, c, a, &items);
    }
    if a.w < 20 || a.h < 20 {
        return;
    }
    match c.kind {
        _ if by_cat => pie(&cx, c, a, &ser, n),
        CK::Radar => radar(&cx, c, a, &ser, &cats, n),
        CK::Scatter | CK::Bubble => scatter(&cx, c, a, &ser, &fmt),
        CK::Treemap => treemap(&cx, a, &ser[0], &cats),
        CK::Sunburst => sunburst(&cx, a, &ser[0], &cats),
        CK::Funnel => funnel(&cx, a, &ser[0], &cats, &fmt),
        CK::Bar => bars(&cx, c, a, &ser, &cats, n, &fmt),
        CK::Histogram => {
            let (s, l) = bins(&ser[0]);
            let mut c = Chart { kind: CK::Column, ..c.clone() };
            c.stack = 0;
            xy(&cx, &c, a, &[s], &l, l.len(), "General", 0.0);
        }
        CK::Pareto => {
            let mut o: Vec<usize> = (0..ser[0].v.len()).collect();
            let v = |i: usize| ser[0].v[i].unwrap_or(0.0);
            o.sort_by(|a, b| v(*b).total_cmp(&v(*a)));
            let total: f64 = o.iter().map(|i| v(*i)).sum();
            let mut sum = 0.0;
            let cum = o
                .iter()
                .map(|i| {
                    sum += v(*i);
                    Some(if total != 0.0 { sum / total } else { 0.0 })
                })
                .collect();
            let mk = |v: Vec<Option<f64>>, kind, second, color| Ser { name: String::new(), v, x: vec![], size: vec![], color, kind, second, trend: 0 };
            let s = [mk(o.iter().map(|i| Some(v(*i))).collect(), CK::Column, false, COLORS[0]), mk(cum, CK::Line, true, COLORS[1])];
            let l: Vec<String> = o.iter().map(|i| cats[*i].clone()).collect();
            xy(&cx, &Chart { kind: CK::Column, stack: 0, ..c.clone() }, a, &s, &l, l.len(), &fmt, 0.1);
        }
        _ => xy(&cx, c, a, &ser, &cats, n, &fmt, 0.4),
    }
    let Ctx { p, f, later, .. } = cx;
    drop(p);
    for (q, s, c, at) in later.into_inner() {
        g.text(q, &s, &f, c, at);
    }
}

fn legend(cx: &Ctx, c: &Chart, a: R, items: &[(String, Rgb)]) -> R {
    let g = cx.g;
    let (bx, gap, lh) = (cx.px(9.0), cx.px(5.0), g.size("あ", &cx.f).1 + cx.px(2.0));
    let ws: Vec<i32> = items.iter().map(|i| bx + gap + g.size(&i.0, &cx.f).0 + cx.px(12.0)).collect();
    let one = |x: i32, y: i32, w: i32, i: &(String, Rgb)| {
        g.fill(r(x, y + (lh - bx) / 2, bx, bx), i.1);
        g.text(r(x + bx + gap, y, w - bx - gap, lh), &i.0, &cx.f, INK, At::L);
    };
    if matches!(c.legend, 1 | 4) {
        let w = ws.iter().copied().max().unwrap_or(0).min(a.w / 3);
        let x = if c.legend == 1 { a.right() - w } else { a.x };
        let mut y = a.y + ((a.h - lh * items.len() as i32) / 2).max(0);
        for i in items {
            if y + lh > a.bottom() {
                break;
            }
            one(x, y, w, i);
            y += lh;
        }
        let d = w + cx.px(8.0);
        return r(if c.legend == 1 { a.x } else { a.x + d }, a.y, a.w - d, a.h);
    }
    // 上か下に、入るだけ並べて折り返す
    let mut lines: Vec<(i32, Vec<usize>)> = vec![(0, vec![])];
    for (i, w) in ws.iter().enumerate() {
        let w = (*w).min(a.w);
        if lines[lines.len() - 1].0 + w > a.w && !lines[lines.len() - 1].1.is_empty() {
            lines.push((0, vec![]));
        }
        let k = lines.len() - 1;
        lines[k].0 += w;
        lines[k].1.push(i);
    }
    lines.truncate(((a.h / 3) / lh).max(1) as usize);
    let h = lh * lines.len() as i32;
    let mut y = if c.legend == 2 { a.bottom() - h } else { a.y };
    for (w, v) in &lines {
        let mut x = a.x + (a.w - w) / 2;
        for i in v {
            one(x, y, ws[*i].min(a.w) - cx.px(6.0), &items[*i]);
            x += ws[*i].min(a.w);
        }
        y += lh;
    }
    let d = h + cx.px(6.0);
    r(a.x, if c.legend == 2 { a.y } else { a.y + d }, a.w, a.h - d)
}

/// 軸の題名の分を空けて書く
fn titles(cx: &Ctx, c: &Chart, a: R, swap: bool) -> R {
    let h = cx.g.size("あ", &cx.f).1 + cx.px(2.0);
    let (bottom, left) = if swap { (&c.ytitle, &c.xtitle) } else { (&c.xtitle, &c.ytitle) };
    let mut a = a;
    if !bottom.is_empty() {
        a.h -= h;
        cx.g.text(r(a.x, a.bottom(), a.w, h), bottom, &cx.f, INK, At::C);
    }
    if !left.is_empty() {
        let w = cx.g.size(left, &cx.f).0;
        cx.g.out(a.x, a.y + (a.h + w) / 2, left, &cx.f.clone().turn(90), INK);
        a.x += h;
        a.w -= h;
    }
    a
}
/// 積み上げを考えた、系列 i・項目 k の (下, 上)
fn stacked(ser: &[&Ser], i: usize, k: usize, stack: u8) -> Option<(f64, f64)> {
    let v = ser[i].v.get(k).copied().flatten();
    if stack == 0 {
        return v.map(|v| (0.0, v));
    }
    let v = v.unwrap_or(0.0);
    let get = |j: usize| ser[j].v.get(k).copied().flatten().unwrap_or(0.0);
    let base: f64 = (0..i).map(get).filter(|x| (*x < 0.0) == (v < 0.0)).sum();
    let d = if stack == 2 { (0..ser.len()).map(|j| get(j).abs()).sum::<f64>().max(1e-300) / 100.0 } else { 1.0 };
    Some((base / d, (base + v) / d))
}

/// 縦軸と横軸のあるグラフ（縦棒・折れ線・面・株価・ウォーターフォール・箱ひげ）
#[allow(clippy::too_many_arguments)]
fn xy(cx: &Ctx, c: &Chart, a: R, ser: &[Ser], cats: &[String], n: usize, fmt: &str, gap: f32) {
    let (g, p) = (cx.g, &cx.p);
    let mut a = titles(cx, c, a, false);
    let pctf = if c.stack == 2 { "0\"%\"" } else { fmt };
    let groups = |second: bool| -> Vec<(CK, Vec<&Ser>)> {
        let mut v: Vec<(CK, Vec<&Ser>)> = vec![];
        for s in ser.iter().filter(|s| s.second == second) {
            match v.iter_mut().find(|x| x.0 == s.kind) {
                Some(x) => x.1.push(s),
                None => v.push((s.kind, vec![s])),
            }
        }
        // 面 → 棒 → 線の順に重ねる
        v.sort_by_key(|x| match x.0 {
            CK::Area => 0,
            CK::Line => 2,
            _ => 1,
        });
        v
    };
    // ウォーターフォールは累計で考える
    let fall: Vec<(f64, f64)> = if c.kind == CK::Waterfall {
        let mut s = 0.0;
        ser[0]
            .v
            .iter()
            .map(|v| {
                let a = s;
                s += v.unwrap_or(0.0);
                (a, s)
            })
            .collect()
    } else {
        vec![]
    };
    let scale = |second: bool| {
        let gr = groups(second);
        let mut v = vec![];
        for (k, s) in &gr {
            let st = if matches!(k, CK::Stock | CK::BoxWhisker | CK::Waterfall) { 0 } else { c.stack };
            for i in 0..s.len() {
                v.extend((0..s[i].v.len()).filter_map(|j| stacked(s, i, j, st)).flat_map(|x| if st > 0 { vec![x.0, x.1] } else { vec![x.1] }));
            }
        }
        v.extend(fall.iter().flat_map(|x| [x.0, x.1]));
        let (lo, hi) = minmax(v.into_iter().filter(|v| !c.log || *v > 0.0));
        let zero = gr.iter().any(|g| matches!(g.0, CK::Column | CK::Area | CK::Waterfall));
        let cc = if second { Chart { min: None, max: None, log: false, ..c.clone() } } else { c.clone() };
        let mut s = Scale::new(lo, hi, &cc, zero, (a.h as f32 / cx.px(34.0) as f32).clamp(2.0, 8.0) as f64);
        if c.kind == CK::Column && second && hi <= 1.0 && lo >= 0.0 {
            (s.lo, s.hi, s.step) = (0.0, 1.0, 0.2);
        }
        if c.stack == 2 && !second && lo >= 0.0 {
            (s.lo, s.hi, s.step) = (0.0, 100.0, 20.0);
        }
        s
    };
    let sc = scale(false);
    let s2 = ser.iter().any(|s| s.second).then(|| scale(true));
    let f2 = if s2.is_some_and(|s| s.hi <= 1.0) { "0%" } else { fmt };
    let lh = g.size("0", &cx.f).1;
    let wide = |s: &Scale, f: &str| s.ticks().iter().map(|t| g.size(&show(*t, f), &cx.f).0).max().unwrap_or(0) + cx.px(6.0);
    let lw = wide(&sc, pctf);
    let rw = s2.map_or(cx.px(4.0), |s| wide(&s, f2));
    a = r(a.x + lw, a.y + lh / 2, a.w - lw - rw, a.h - lh / 2);
    // 横軸のラベル: 入らなければ斜めにし、それでも多ければ間引く
    let slot = a.w as f32 / n as f32;
    let mw = cats.iter().take(n).take(200).map(|t| g.size(t, &cx.f).0).max().unwrap_or(0);
    let tilt = mw as f32 > slot - 2.0 && n > 1;
    let ch = if tilt { ((mw as f32 * 0.71) as i32 + lh).min(a.h / 3) } else { lh + cx.px(2.0) };
    a.h -= ch;
    if a.w < 10 || a.h < 10 {
        return;
    }
    let y = |s: &Scale, v: f64| a.bottom() as f32 - s.t(v).clamp(-0.02, 1.02) * a.h as f32;
    for t in sc.ticks() {
        let yy = y(&sc, t) as i32;
        if c.grid {
            g.fill(r(a.x, yy, a.w, 1), RULE);
        }
        g.text(r(a.x - lw, yy - lh / 2, lw - cx.px(4.0), lh), &show(t, pctf), &cx.f, INK, At::R);
    }
    if let Some(s) = &s2 {
        for t in s.ticks() {
            g.text(r(a.right() + cx.px(4.0), y(s, t) as i32 - lh / 2, rw, lh), &show(t, f2), &cx.f, INK, At::L);
        }
    }
    let every = if tilt { (lh as f32 * 1.1 / slot).ceil().max(1.0) as usize } else { 1 };
    // 箱ひげ図は、まとめた項目ごとに名前を付ける
    let boxes_only = c.kind == CK::BoxWhisker;
    let mut heads: Vec<&String> = cats.iter().take(n).collect();
    if boxes_only {
        let mut seen = std::collections::HashSet::new();
        heads.retain(|t| seen.insert(*t));
        if heads.len() == n {
            heads.clear();
        }
    }
    let edge = n > 1 && ser.iter().all(|s| s.kind == CK::Area);
    for (i, t) in heads.iter().enumerate().step_by(every) {
        let x = a.x as f32
            + if edge {
                a.w as f32 * i as f32 / (n - 1) as f32
            } else if boxes_only {
                a.w as f32 * (i as f32 + 0.5) / heads.len() as f32
            } else {
                slot * (i as f32 + 0.5)
            };
        if tilt {
            let mut t = (*t).clone();
            while (g.size(&t, &cx.f).0 as f32 * 0.71) as i32 > ch && t.chars().count() > 2 {
                t = t.chars().take(t.chars().count() - 2).collect::<String>() + "…";
            }
            let w = g.size(&t, &cx.f).0 as f32 * 0.707;
            g.out(x as i32 - w as i32 - lh / 3, a.bottom() + w as i32 + cx.px(1.0), &t, &cx.f.clone().turn(45), INK);
        } else {
            g.text(r((x - slot / 2.0) as i32, a.bottom() + cx.px(2.0), slot as i32, lh), t, &cx.f, INK, At::C);
        }
    }
    let mid = |k: usize| a.x as f32 + slot * (k as f32 + 0.5);
    for (second, s) in [(false, Some(sc)), (true, s2)] {
        let Some(s) = s else { continue };
        for (kind, v) in groups(second) {
            let st = c.stack;
            let val = |k: usize, i: usize, x: f32, yy: f32| {
                if c.labels {
                    if let Some(d) = v[i].v.get(k).copied().flatten() {
                        cx.label(x, yy - lh as f32 * 0.6, show(d, fmt), 0x404040);
                    }
                }
            };
            match kind {
                CK::Waterfall => {
                    let w = slot * 0.66;
                    for (k, (f, t)) in fall.iter().enumerate() {
                        let x = mid(k) - w / 2.0;
                        p.rect(x, y(&s, *f), w, y(&s, *t) - y(&s, *f), if t >= f { COLORS[0] } else { COLORS[1] }, 255);
                        if k + 1 < fall.len() {
                            p.lines(&[(x + w, y(&s, *t)), (x + slot, y(&s, *t))], 0x999999, 1.0, 0, false);
                        }
                        val(k, 0, mid(k), y(&s, f.max(*t)));
                    }
                }
                CK::Stock => {
                    // 始値-高値-安値-終値、または 高値-安値-終値
                    let get = |i: usize, k: usize| v.get(i).and_then(|s| s.v.get(k).copied().flatten());
                    let o = (v.len() >= 4) as usize;
                    let w = slot * 0.5;
                    for k in 0..n {
                        let (Some(hi), Some(lo), Some(cl)) = (get(o, k), get(o + 1, k), get(o + 2, k)) else { continue };
                        p.lines(&[(mid(k), y(&s, hi)), (mid(k), y(&s, lo))], 0x404040, cx.z, 0, false);
                        match get(0, k).filter(|_| o == 1) {
                            Some(op) => {
                                let (ya, yb) = (y(&s, op.max(cl)), y(&s, op.min(cl)));
                                p.rect(mid(k) - w / 2.0, ya, w, (yb - ya).max(1.0), if cl >= op { 0xFFFFFF } else { 0x404040 }, 255);
                                let q = [(mid(k) - w / 2.0, ya), (mid(k) + w / 2.0, ya), (mid(k) + w / 2.0, yb), (mid(k) - w / 2.0, yb)];
                                p.outline(&q, 0x404040, cx.z);
                            }
                            None => p.lines(&[(mid(k), y(&s, cl)), (mid(k) + w / 2.0, y(&s, cl))], 0x404040, 2.0 * cx.z, 0, false),
                        }
                    }
                }
                CK::BoxWhisker => boxes(cx, &v, cats, n, a, slot, &|d| y(&s, d)),
                CK::Area => {
                    for i in 0..v.len() {
                        let x = |k: usize| if n > 1 { a.x as f32 + a.w as f32 * k as f32 / (n - 1) as f32 } else { mid(0) };
                        let e = |k: usize| stacked(&v, i, k, st).unwrap_or((0.0, 0.0));
                        let mut q: Vec<P> = (0..n).map(|k| (x(k), y(&s, e(k).1))).collect();
                        q.extend((0..n).rev().map(|k| (x(k), y(&s, if st == 0 { s.base() } else { e(k).0 }))));
                        p.fill(&q, v[i].color, if st == 0 && v.len() > 1 { 190 } else { 255 });
                    }
                }
                CK::Line | CK::Scatter | CK::Bubble | CK::Radar => {
                    for i in 0..v.len() {
                        let mut run: Vec<P> = vec![];
                        for k in 0..=n {
                            match stacked(&v, i, k, st).filter(|_| k < n && k < v[i].v.len()) {
                                Some(e) => {
                                    run.push((mid(k), y(&s, e.1)));
                                    val(k, i, mid(k), y(&s, e.1));
                                }
                                None => {
                                    p.lines(&run, v[i].color, 2.25 * cx.z, 0, c.smooth);
                                    if c.markers || run.len() == 1 {
                                        run.iter().for_each(|d| p.dot(d.0, d.1, 7.0 * cx.z, v[i].color, 255));
                                    }
                                    run.clear();
                                }
                            }
                        }
                    }
                }
                _ => {
                    let m = if st > 0 { 1 } else { v.len() };
                    let w = slot * (1.0 - gap) / m as f32;
                    for i in 0..v.len() {
                        for k in 0..v[i].v.len() {
                            let Some((f, t)) = stacked(&v, i, k, st) else { continue };
                            let x = mid(k) - slot * (1.0 - gap) / 2.0 + if st > 0 { 0.0 } else { w * i as f32 };
                            let ya = y(&s, if f == 0.0 { s.base() } else { f });
                            p.rect(x, ya, (w - if gap == 0.0 { 1.0 } else { 0.0 }).max(0.5), y(&s, t) - ya, v[i].color, 255);
                            if st > 0 {
                                if c.labels {
                                    cx.label(x + w / 2.0, (ya + y(&s, t)) / 2.0, show(v[i].v[k].unwrap_or(0.0), fmt), 0xFFFFFF);
                                }
                            } else {
                                val(k, i, x + w / 2.0, y(&s, t.max(0.0)));
                            }
                        }
                    }
                }
            }
            for sr in v.iter().filter(|s| s.trend > 0) {
                let d: Vec<P2> = sr.v.iter().enumerate().filter_map(|(k, v)| v.map(|v| (k as f64 + 1.0, v))).collect();
                let q = trend(&d, sr.trend);
                let q: Vec<P> = q.iter().map(|d| (a.x as f32 + slot * (d.0 as f32 - 0.5), y(&s, d.1))).collect();
                p.lines(&q, sr.color, 1.75 * cx.z, 2, false);
            }
        }
    }
    p.lines(&[(a.x as f32, y(&sc, sc.base())), (a.right() as f32, y(&sc, sc.base()))], 0xBFBFBF, cx.z.max(1.0), 0, false);
}
type P2 = (f64, f64);

/// 近似曲線の点
fn trend(d: &[P2], kind: u8) -> Vec<P2> {
    if d.len() < 2 {
        return vec![];
    }
    let (lo, hi) = minmax(d.iter().map(|p| p.0));
    if kind == 6 {
        return d.windows(2).map(|w| (w[1].0, (w[0].1 + w[1].1) / 2.0)).collect();
    }
    let xs = (0..=60).map(|i| lo + (hi - lo) * i as f64 / 60.0);
    if kind == 4 {
        // 2次の最小二乗
        let mut m = [[0.0f64; 4]; 3];
        for (x, y) in d {
            let v = [1.0, x - lo, (x - lo) * (x - lo)];
            for i in 0..3 {
                for j in 0..3 {
                    m[i][j] += v[i] * v[j];
                }
                m[i][3] += v[i] * y;
            }
        }
        for i in 0..3 {
            let k = (i..3).max_by(|a, b| m[*a][i].abs().total_cmp(&m[*b][i].abs())).unwrap_or(i);
            m.swap(i, k);
            if m[i][i].abs() < 1e-12 {
                return vec![];
            }
            let row = m[i];
            for (j, o) in m.iter_mut().enumerate() {
                if j != i {
                    let t = o[i] / row[i];
                    o.iter_mut().zip(row).for_each(|(a, b)| *a -= t * b);
                }
            }
        }
        return xs.map(|x| (x, m[0][3] / m[0][0] + m[1][3] / m[1][1] * (x - lo) + m[2][3] / m[2][2] * (x - lo) * (x - lo))).collect();
    }
    let (lx, ly) = (matches!(kind, 3 | 5), matches!(kind, 2 | 5));
    if d.iter().any(|p| (lx && p.0 <= 0.0) || (ly && p.1 <= 0.0)) {
        return vec![];
    }
    let fx = |x: f64| if lx { x.ln() } else { x };
    let t: Vec<P2> = d.iter().map(|p| (fx(p.0), if ly { p.1.ln() } else { p.1 })).collect();
    let n = t.len() as f64;
    let (mx, my) = (t.iter().map(|p| p.0).sum::<f64>() / n, t.iter().map(|p| p.1).sum::<f64>() / n);
    let den: f64 = t.iter().map(|p| (p.0 - mx).powi(2)).sum();
    if den == 0.0 {
        return vec![];
    }
    let k = t.iter().map(|p| (p.0 - mx) * (p.1 - my)).sum::<f64>() / den;
    xs.map(|x| {
        let y = my + k * (fx(x) - mx);
        (x, if ly { y.exp() } else { y })
    })
    .collect()
}
fn boxes(cx: &Ctx, v: &[&Ser], cats: &[String], n: usize, a: R, slot: f32, y: &dyn Fn(f64) -> f32) {
    // 同じ項目名の値をまとめて1つの箱にする
    let mut names: Vec<&String> = vec![];
    cats.iter().take(n).for_each(|c| {
        if !names.contains(&c) {
            names.push(c);
        }
    });
    let single = names.len() == n;
    let m = v.len() as f32;
    let groups = if single { 1 } else { names.len() };
    let gw = if single { a.w as f32 } else { slot * n as f32 / groups as f32 };
    for (gi, nm) in names.iter().take(groups).enumerate() {
        for (i, s) in v.iter().enumerate() {
            let mut d: Vec<f64> = s.v.iter().enumerate().filter(|(k, _)| single || cats[*k] == **nm).filter_map(|x| *x.1).collect();
            if d.is_empty() {
                continue;
            }
            d.sort_by(f64::total_cmp);
            let q = |p: f64| {
                let t = (p * (d.len() as f64 + 1.0) - 1.0).clamp(0.0, d.len() as f64 - 1.0);
                let k = t.floor() as usize;
                d[k] + (d[(k + 1).min(d.len() - 1)] - d[k]) * t.fract()
            };
            let (q1, q2, q3) = (q(0.25), q(0.5), q(0.75));
            let iqr = (q3 - q1) * 1.5;
            let inside: Vec<f64> = d.iter().copied().filter(|x| *x >= q1 - iqr && *x <= q3 + iqr).collect();
            let (lo, hi) = minmax(inside.iter().copied());
            let w = (gw / m * 0.5).min(60.0 * cx.z);
            let x = a.x as f32 + gw * gi as f32 + gw * (i as f32 + 0.5) / m;
            let line = |p: &[P]| cx.p.lines(p, 0x404040, cx.z, 0, false);
            line(&[(x, y(hi)), (x, y(lo))]);
            [lo, hi].iter().for_each(|e| line(&[(x - w / 4.0, y(*e)), (x + w / 4.0, y(*e))]));
            cx.p.rect(x - w / 2.0, y(q3), w, y(q1) - y(q3), s.color, 255);
            cx.p.outline(&[(x - w / 2.0, y(q3)), (x + w / 2.0, y(q3)), (x + w / 2.0, y(q1)), (x - w / 2.0, y(q1))], 0x404040, cx.z);
            line(&[(x - w / 2.0, y(q2)), (x + w / 2.0, y(q2))]);
            let mean = d.iter().sum::<f64>() / d.len() as f64;
            let e = 3.0 * cx.z;
            line(&[(x - e, y(mean) - e), (x + e, y(mean) + e)]);
            line(&[(x - e, y(mean) + e), (x + e, y(mean) - e)]);
            d.iter().filter(|v| **v < lo || **v > hi).for_each(|v| cx.p.dot(x, y(*v), 5.0 * cx.z, s.color, 255));
        }
    }
}
fn bins(s: &Ser) -> (Ser, Vec<String>) {
    let d: Vec<f64> = s.v.iter().flatten().copied().collect();
    let (lo, hi) = minmax(d.iter().copied());
    let n = d.len().max(1) as f64;
    let m = d.iter().sum::<f64>() / n;
    let sd = (d.iter().map(|x| (x - m).powi(2)).sum::<f64>() / (n - 1.0).max(1.0)).sqrt();
    // スコットの選択（Excel の自動と同じ決め方）
    let w = 3.49 * sd / n.cbrt();
    let (w, k) = if w > 0.0 && hi > lo { (w, ((hi - lo) / w).ceil().clamp(1.0, 100.0) as usize) } else { (1.0, 1) };
    let w = if k == 100 { (hi - lo) / 100.0 } else { w };
    let mut c = vec![0.0; k];
    for x in &d {
        let i = ((x - lo) / w).ceil().max(1.0) as usize - 1;
        c[i.min(k - 1)] += 1.0;
    }
    let t = |x: f64| numfmt::general((x * 100.0).round() / 100.0);
    let l = (0..k).map(|i| format!("{}{}, {}]", if i == 0 { "[" } else { "(" }, t(lo + w * i as f64), t(lo + w * (i + 1) as f64))).collect();
    (Ser { name: s.name.clone(), v: c.into_iter().map(Some).collect(), x: vec![], size: vec![], color: s.color, kind: CK::Column, second: false, trend: 0 }, l)
}
/// 横棒
fn bars(cx: &Ctx, c: &Chart, a: R, ser: &[Ser], cats: &[String], n: usize, fmt: &str) {
    let g = cx.g;
    let a = titles(cx, c, a, true);
    let v: Vec<&Ser> = ser.iter().collect();
    let all = (0..v.len()).flat_map(|i| (0..v[i].v.len()).map(move |k| (i, k))).filter_map(|(i, k)| stacked(&v, i, k, c.stack)).flat_map(|x| [x.0, x.1]);
    let (lo, hi) = minmax(all.filter(|v| !c.log || *v > 0.0));
    let mut s = Scale::new(lo, hi, c, true, (a.w as f32 / cx.px(60.0) as f32).clamp(2.0, 8.0) as f64);
    if c.stack == 2 && lo >= 0.0 {
        (s.lo, s.hi, s.step) = (0.0, 100.0, 20.0);
    }
    let f = if c.stack == 2 { "0\"%\"" } else { fmt };
    let lh = g.size("0", &cx.f).1;
    let lw = (cats.iter().take(n).map(|t| g.size(t, &cx.f).0).max().unwrap_or(0) + cx.px(6.0)).min(a.w / 3);
    let a = r(a.x + lw, a.y, a.w - lw - cx.px(12.0), a.h - lh - cx.px(3.0));
    let x = |v: f64| a.x as f32 + s.t(v).clamp(-0.02, 1.02) * a.w as f32;
    for t in s.ticks() {
        if c.grid {
            g.fill(r(x(t) as i32, a.y, 1, a.h), RULE);
        }
        let w = cx.px(60.0);
        g.text(r(x(t) as i32 - w / 2, a.bottom() + cx.px(3.0), w, lh), &show(t, f), &cx.f, INK, At::C);
    }
    let slot = a.h as f32 / n as f32;
    // 下から上へ並ぶ（Excel と同じ）
    let mid = |k: usize| a.bottom() as f32 - slot * (k as f32 + 0.5);
    let every = (lh as f32 / slot).ceil().max(1.0) as usize;
    for (k, t) in cats.iter().take(n).enumerate().step_by(every) {
        g.text(r(a.x - lw, mid(k) as i32 - lh / 2, lw - cx.px(5.0), lh), t, &cx.f, INK, At::R);
    }
    let m = if c.stack > 0 { 1 } else { v.len() };
    let h = slot * 0.6 / m as f32;
    for i in 0..v.len() {
        for k in 0..v[i].v.len() {
            let Some((f0, t)) = stacked(&v, i, k, c.stack) else { continue };
            let y = mid(k) + slot * 0.3 - h * (if c.stack > 0 { 0 } else { i } as f32 + 1.0);
            let xa = x(if f0 == 0.0 { s.base() } else { f0 });
            cx.p.rect(xa, y, x(t) - xa, h, v[i].color, 255);
            if c.labels {
                let s = show(v[i].v[k].unwrap_or(0.0), fmt);
                if c.stack > 0 {
                    cx.label((xa + x(t)) / 2.0, y + h / 2.0, s, 0xFFFFFF);
                } else {
                    let w = g.size(&s, &cx.f).0 as f32;
                    cx.label(x(t.max(0.0)) + w / 2.0 + 4.0 * cx.z, y + h / 2.0, s, 0x404040);
                }
            }
        }
    }
    cx.p.lines(&[(x(s.base()), a.y as f32), (x(s.base()), a.bottom() as f32)], 0xBFBFBF, cx.z.max(1.0), 0, false);
}
fn pie(cx: &Ctx, c: &Chart, a: R, ser: &[Ser], n: usize) {
    let rings = if c.kind == CK::Doughnut { ser } else { &ser[..1] };
    let (x, y) = (a.x as f32 + a.w as f32 / 2.0, a.y as f32 + a.h as f32 / 2.0);
    let rad = a.w.min(a.h) as f32 / 2.0 * 0.95;
    let hole = if c.kind == CK::Doughnut { rad * 0.55 } else { 0.0 };
    let t = (rad - hole) / rings.len() as f32;
    for (i, s) in rings.iter().enumerate().rev() {
        let ro = hole + t * (i as f32 + 1.0);
        let total: f64 = s.v.iter().flatten().map(|v| v.abs()).sum();
        if total <= 0.0 {
            continue;
        }
        let mut at = -90f32;
        for k in 0..n.min(s.v.len()) {
            let v = s.v[k].unwrap_or(0.0).abs();
            let w = (v / total * 360.0) as f32;
            cx.p.pie(x, y, ro, at, w, COLORS[k % 12]);
            let (sn, cs) = at.to_radians().sin_cos();
            if n > 1 {
                cx.p.lines(&[(x, y), (x + ro * cs, y + ro * sn)], 0xFFFFFF, 1.5 * cx.z, 0, false);
            }
            if c.labels && w > 8.0 {
                let (sn, cs) = (at + w / 2.0).to_radians().sin_cos();
                let d = if hole > 0.0 { ro - t / 2.0 } else { ro * 0.68 };
                cx.label(x + d * cs, y + d * sn, format!("{:.0}%", v / total * 100.0), 0xFFFFFF);
            }
            at += w;
        }
        cx.p.dot(x, y, (ro - t) * 2.0, 0xFFFFFF, 255);
    }
}
fn radar(cx: &Ctx, c: &Chart, a: R, ser: &[Ser], cats: &[String], n: usize) {
    let lh = cx.g.size("0", &cx.f).1 as f32;
    let (x, y) = (a.x as f32 + a.w as f32 / 2.0, a.y as f32 + a.h as f32 / 2.0);
    let rad = (a.w.min(a.h) as f32 / 2.0 - lh * 1.4).max(5.0);
    let (lo, hi) = minmax(ser.iter().flat_map(|s| s.v.iter().flatten().copied()));
    let s = Scale::new(lo, hi, c, true, 4.0);
    let at = |k: usize, t: f32| {
        let (sn, cs) = (std::f32::consts::TAU * k as f32 / n as f32 - std::f32::consts::FRAC_PI_2).sin_cos();
        (x + rad * t * cs, y + rad * t * sn)
    };
    for t in s.ticks() {
        cx.p.outline(&(0..n).map(|k| at(k, s.t(t))).collect::<Vec<_>>(), RULE, 1.0);
    }
    for (k, t) in cats.iter().take(n).enumerate() {
        cx.p.lines(&[(x, y), at(k, 1.0)], RULE, 1.0, 0, false);
        let q = at(k, 1.0 + lh / rad * 0.75);
        cx.label(q.0, q.1, t.clone(), INK);
    }
    for sr in ser {
        let q: Vec<P> = (0..n).map(|k| at(k, s.t(sr.v.get(k).copied().flatten().unwrap_or(s.lo)).clamp(0.0, 1.0))).collect();
        if c.filled {
            cx.p.fill(&q, sr.color, 150);
        }
        cx.p.outline(&q, sr.color, 2.25 * cx.z);
        if c.markers {
            q.iter().for_each(|d| cx.p.dot(d.0, d.1, 6.0 * cx.z, sr.color, 255));
        }
    }
}
fn scatter(cx: &Ctx, c: &Chart, a: R, ser: &[Ser], fmt: &str) {
    let g = cx.g;
    let mut a = titles(cx, c, a, false);
    let pts: Vec<Vec<(f64, f64, f64)>> = ser
        .iter()
        .map(|s| {
            let nx = s.x.iter().any(Option::is_some);
            (0..s.v.len()).filter_map(|k| Some((if nx { s.x.get(k).copied().flatten()? } else { k as f64 + 1.0 }, s.v[k]?, s.size.get(k).copied().flatten().unwrap_or(1.0)))).collect()
        })
        .collect();
    let all = || pts.iter().flatten();
    let (xl, xh) = minmax(all().map(|p| p.0));
    let (yl, yh) = minmax(all().map(|p| p.1));
    let free = Chart { min: None, max: None, log: false, ..c.clone() };
    let bub = c.kind == CK::Bubble;
    let sx = Scale::new(xl, xh, &free, false, (a.w as f32 / cx.px(60.0) as f32).clamp(2.0, 10.0) as f64);
    let sy = Scale::new(yl, if bub { yh * 1.1 } else { yh }, c, false, (a.h as f32 / cx.px(34.0) as f32).clamp(2.0, 8.0) as f64);
    let lh = g.size("0", &cx.f).1;
    let lw = sy.ticks().iter().map(|t| g.size(&show(*t, fmt), &cx.f).0).max().unwrap_or(0) + cx.px(6.0);
    a = r(a.x + lw, a.y + lh / 2, a.w - lw - cx.px(14.0), a.h - lh - lh / 2 - cx.px(4.0));
    let x = |v: f64| a.x as f32 + sx.t(v) * a.w as f32;
    let y = |v: f64| a.bottom() as f32 - sy.t(v) * a.h as f32;
    for t in sy.ticks() {
        if c.grid {
            g.fill(r(a.x, y(t) as i32, a.w, 1), RULE);
        }
        g.text(r(a.x - lw, y(t) as i32 - lh / 2, lw - cx.px(4.0), lh), &show(t, fmt), &cx.f, INK, At::R);
    }
    for t in sx.ticks() {
        if c.grid {
            g.fill(r(x(t) as i32, a.y, 1, a.h), RULE);
        }
        let w = cx.px(60.0);
        g.text(r(x(t) as i32 - w / 2, a.bottom() + cx.px(3.0), w, lh), &numfmt::general(t), &cx.f, INK, At::C);
    }
    let big = all().map(|p| p.2).fold(0.0, f64::max).max(1e-300);
    for (s, v) in ser.iter().zip(&pts) {
        let q: Vec<P> = v.iter().map(|p| (x(p.0), y(p.1))).collect();
        if !bub && c.lines {
            cx.p.lines(&q, s.color, 2.0 * cx.z, 0, c.smooth);
        }
        for (d, p) in q.iter().zip(v) {
            if bub {
                let m = a.w.min(a.h) as f64 * 0.25 * (p.2.max(0.0) / big).sqrt();
                cx.p.dot(d.0, d.1, m as f32, s.color, 180);
            } else if c.markers || !c.lines {
                cx.p.dot(d.0, d.1, 7.0 * cx.z, s.color, 255);
            }
            if c.labels {
                cx.label(d.0, d.1 - lh as f32 * 0.7, show(p.1, fmt), 0x404040);
            }
        }
        if s.trend > 0 {
            let mut d: Vec<P2> = v.iter().map(|p| (p.0, p.1)).collect();
            d.sort_by(|a, b| a.0.total_cmp(&b.0));
            let t: Vec<P> = trend(&d, s.trend).iter().map(|p| (x(p.0), y(p.1))).collect();
            cx.p.lines(&t, s.color, 1.75 * cx.z, 2, false);
        }
    }
    let (bx, by) = (x(sx.base()), y(sy.base()));
    cx.p.lines(&[(a.x as f32, by), (a.right() as f32, by)], 0xBFBFBF, 1.0, 0, false);
    cx.p.lines(&[(bx, a.y as f32), (bx, a.bottom() as f32)], 0xBFBFBF, 1.0, 0, false);
}
fn positive(s: &Ser) -> Vec<(usize, f64)> {
    let mut v: Vec<(usize, f64)> = s.v.iter().enumerate().filter_map(|(i, v)| v.filter(|v| *v > 0.0).map(|v| (i, v))).collect();
    v.sort_by(|a, b| b.1.total_cmp(&a.1));
    v
}
fn treemap(cx: &Ctx, a: R, s: &Ser, cats: &[String]) {
    // 残りを、正方形に近くなるよう長い辺から切り分けていく
    let v = positive(s);
    let mut left: f64 = v.iter().map(|x| x.1).sum();
    let (mut x, mut y, mut w, mut h) = (a.x as f64, a.y as f64, a.w as f64, a.h as f64);
    let mut i = 0;
    while i < v.len() && w > 1.0 && h > 1.0 {
        let side = w.min(h);
        let area = |t: f64| t / left * w * h;
        let worst = |n: usize| {
            let t: f64 = v[i..i + n].iter().map(|x| area(x.1)).sum();
            let k = t / side;
            v[i..i + n].iter().map(|x| area(x.1) / k).map(|l| (l / k).max(k / l)).fold(0.0, f64::max)
        };
        let mut n = 1;
        while i + n < v.len() && worst(n + 1) <= worst(n) {
            n += 1;
        }
        let t: f64 = v[i..i + n].iter().map(|x| x.1).sum();
        let k = area(t) / side;
        let mut o = 0.0;
        for (c, d) in &v[i..i + n] {
            let l = d / t * side;
            let q = if w >= h { (x, y + o, k, l) } else { (x + o, y, l, k) };
            let (qx, qy, qw, qh) = (q.0 as f32, q.1 as f32, q.2 as f32, q.3 as f32);
            cx.p.rect(qx, qy, qw - 2.0, qh - 2.0, COLORS[c % 12], 255);
            let lh = cx.g.size("0", &cx.f).1;
            if qh as i32 > lh && qw as i32 > lh {
                cx.later.borrow_mut().push((r(qx as i32 + cx.px(4.0), qy as i32 + cx.px(2.0), qw as i32 - cx.px(8.0), lh), cats[*c].clone(), 0xFFFFFF, At::L));
            }
            o += l;
        }
        if w >= h {
            (x, w) = (x + k, w - k);
        } else {
            (y, h) = (y + k, h - k);
        }
        left -= t;
        i += n;
    }
}
fn sunburst(cx: &Ctx, a: R, s: &Ser, cats: &[String]) {
    let v = positive(s);
    let total: f64 = v.iter().map(|x| x.1).sum();
    let (x, y) = (a.x as f32 + a.w as f32 / 2.0, a.y as f32 + a.h as f32 / 2.0);
    let rad = a.w.min(a.h) as f32 / 2.0 * 0.96;
    let mut at = -90f32;
    for (c, d) in &v {
        let w = (d / total * 360.0) as f32;
        cx.p.pie(x, y, rad, at, w, COLORS[c % 12]);
        let (sn, cs) = at.to_radians().sin_cos();
        cx.p.lines(&[(x, y), (x + rad * cs, y + rad * sn)], 0xFFFFFF, 2.0 * cx.z, 0, false);
        if w > 12.0 {
            let (sn, cs) = (at + w / 2.0).to_radians().sin_cos();
            cx.label(x + rad * 0.65 * cs, y + rad * 0.65 * sn, cats[*c].clone(), 0xFFFFFF);
        }
        at += w;
    }
    cx.p.dot(x, y, rad * 0.6, 0xFFFFFF, 255);
}
fn funnel(cx: &Ctx, a: R, s: &Ser, cats: &[String], fmt: &str) {
    let n = s.v.len();
    let hi = s.v.iter().flatten().fold(0f64, |a, b| a.max(*b)).max(1e-300);
    let lw = (cats.iter().take(n).map(|t| cx.g.size(t, &cx.f).0).max().unwrap_or(0) + cx.px(8.0)).min(a.w / 3);
    let h = a.h as f32 / n as f32;
    let w = (a.w - lw) as f32;
    for (i, v) in s.v.iter().enumerate() {
        let v = v.unwrap_or(0.0);
        let bw = (v.max(0.0) / hi) as f32 * w;
        let y = a.y as f32 + h * i as f32;
        cx.p.rect((a.x + lw) as f32 + (w - bw) / 2.0, y, bw, h * 0.94, s.color, 255);
        cx.g.text(r(a.x, y as i32, lw - cx.px(6.0), h as i32), &cats[i], &cx.f, INK, At::R);
        cx.label((a.x + lw) as f32 + w / 2.0, y + h / 2.0, show(v, fmt), if bw > 40.0 * cx.z { 0xFFFFFF } else { INK });
    }
}

// ───────── 図形 ─────────
pub fn shape(g: &G, s: &Shape, q: R, z: f32) {
    let (x, y, w, h) = (q.x as f32, q.y as f32, q.w as f32, q.h as f32);
    let at = |v: &[P]| v.iter().map(|p| (x + p.0 * w, y + p.1 * h)).collect::<Vec<_>>();
    let lw = (s.width * z * 4.0 / 3.0).max(1.0);
    {
        let p = Gp::new(g);
        let path: Vec<P> = match SHAPES[s.geom as usize % SHAPES.len()].0 {
            "line" => {
                p.lines(&at(&[(0.0, 0.0), (1.0, 1.0)]), s.line.unwrap_or(0), lw, 0, false);
                return;
            }
            "ellipse" => (0..72).map(|i| (i as f32 * 5.0).to_radians().sin_cos()).map(|(a, b)| (x + w * (0.5 + b * 0.5), y + h * (0.5 + a * 0.5))).collect(),
            "roundRect" => {
                let d = w.min(h) * 0.167;
                let c = [(x + w - d, y + d, -90.0), (x + w - d, y + h - d, 0.0), (x + d, y + h - d, 90.0), (x + d, y + d, 180.0)];
                c.iter().flat_map(|c| (0..=6).map(move |i| (c.2 + i as f32 * 15.0f32).to_radians().sin_cos()).map(move |(a, b)| (c.0 + b * d, c.1 + a * d))).collect()
            }
            "triangle" => at(&[(0.5, 0.0), (1.0, 1.0), (0.0, 1.0)]),
            "diamond" => at(&[(0.5, 0.0), (1.0, 0.5), (0.5, 1.0), (0.0, 0.5)]),
            k @ ("rightArrow" | "leftArrow") => {
                let t = (h / w / 2.0).min(1.0);
                let v = [(0.0, 0.25), (1.0 - t, 0.25), (1.0 - t, 0.0), (1.0, 0.5), (1.0 - t, 1.0), (1.0 - t, 0.75), (0.0, 0.75)];
                at(&if k == "leftArrow" { v.map(|p| (1.0 - p.0, p.1)) } else { v })
            }
            "star5" => (0..10)
                .map(|i| {
                    let (a, b) = (i as f32 * 36.0 - 90.0).to_radians().sin_cos();
                    let d = if i % 2 == 0 { 0.5 } else { 0.2 };
                    (x + w * (0.5 + b * d), y + h * (0.5 + a * d))
                })
                .collect(),
            "hexagon" => at(&[(0.2, 0.0), (0.8, 0.0), (1.0, 0.5), (0.8, 1.0), (0.2, 1.0), (0.0, 0.5)]),
            "wedgeRectCallout" => at(&[(0.0, 0.0), (1.0, 0.0), (1.0, 0.8), (0.42, 0.8), (0.29, 1.0), (0.17, 0.8), (0.0, 0.8)]),
            _ => at(&[(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)]),
        };
        if let Some(c) = s.fill {
            p.fill(&path, c, 255);
        }
        if let Some(c) = s.line {
            p.outline(&path, c, lw);
        }
    }
    if !s.text.is_empty() {
        let f = font("Yu Gothic UI", (s.size as f32 / 100.0 * 4.0 / 3.0 * z).round() as i32);
        let i = q.inset((6.0 * z) as i32);
        let lines = g.wrap(&s.text, &f, i.w.max(1));
        let lh = g.size("あ", &f).1;
        let tb = s.geom == 11;
        let mut ty = if tb { i.y } else { (i.y + (i.h - lh * lines.len() as i32) / 2).max(i.y) };
        g.clip(q, || {
            for l in &lines {
                g.text(r(i.x, ty, i.w, lh), l, &f, s.color, if tb { At::L } else { At::C });
                ty += lh;
            }
        });
    }
}
pub fn object(b: &Book, o: &Obj, g: &G, q: R, z: f32) {
    if o.rot != 0.0 && !matches!(o.kind, ObjKind::Chart(_)) {
        let o2 = Obj { rot: 0.0, ..o.clone() };
        return super::gfx::rotated(g, q.x as f32 + q.w as f32 / 2.0, q.y as f32 + q.h as f32 / 2.0, o.rot, || object(b, &o2, g, q, z));
    }
    match &o.kind {
        ObjKind::Chart(c) => g.clip(q, || draw(b, c, g, q, z)),
        ObjKind::Shape(s) => shape(g, s, q, z),
        ObjKind::Image(d, _) => {
            if !Gp::new(g).image(d, q.x as f32, q.y as f32, q.w as f32, q.h as f32) {
                g.frame(q, 0xD0D0D0);
                g.text(q, i18n::t("画像を表示できません"), &font("Yu Gothic UI", (12.0 * z) as i32), 0x999999, At::C);
            }
        }
    }
}
