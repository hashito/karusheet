//! 条件付き書式の評価と、入力規則の判定。
use crate::book::Book;
use crate::formula::*;
use crate::i18n;
use crate::numfmt;
use crate::sheet::*;
use crate::style::Rgb;
use crate::value::*;
use std::collections::HashMap;
use std::rc::Rc;

/// ルールごとに1回だけ求めておく値
#[derive(Default)]
pub struct Stat {
    nums: Vec<f64>,
    lo: f64,
    hi: f64,
    count: HashMap<String, u32>,
    pts: Vec<f64>,
}
#[derive(Default, Clone)]
pub struct CfOut {
    pub dxf: Dxf,
    /// 始まり, 終わり（0-1）, 色, 単色, 棒のみ, 軸の位置
    pub bar: Option<(f64, f64, Rgb, bool, bool, f64)>,
    /// アイコンセット, 位置（0が最小）, アイコンのみ
    pub icon: Option<(u8, u8, bool)>,
}

fn rel(op: u8, v: &Value, a: &Value, b: &Value) -> bool {
    let (x, y) = (v.cmp_op(a), v.cmp_op(b));
    match op {
        0 | 1 => {
            let (lo, hi) = if a.cmp_op(b).is_gt() { (y, x) } else { (x, y) };
            (lo.is_ge() && hi.is_le()) == (op == 0)
        }
        2 => x.is_eq(),
        3 => x.is_ne(),
        4 => x.is_gt(),
        5 => x.is_lt(),
        6 => x.is_ge(),
        _ => x.is_le(),
    }
}

impl Book {
    fn cfvo(&self, s: &Sheet, f: &Cfvo, v: &[f64], at: (u32, u16)) -> f64 {
        let (lo, hi) = (v.first().copied().unwrap_or(0.0), v.last().copied().unwrap_or(0.0));
        match f {
            Cfvo::Min => lo,
            Cfvo::Max => hi,
            Cfvo::Num(n) => *n,
            Cfvo::Percent(p) => lo + (hi - lo) * p / 100.0,
            Cfvo::Percentile(p) => {
                let k = p / 100.0 * (v.len().max(1) - 1) as f64;
                let i = k.floor() as usize;
                let a = v.get(i).copied().unwrap_or(0.0);
                a + (v.get(i + 1).copied().unwrap_or(a) - a) * k.fract()
            }
            Cfvo::Formula(x) => self.eval_at(x, s.id, at.0, at.1).num().unwrap_or(0.0),
        }
    }
    pub fn cf_stats(&self, s: &Sheet) -> Vec<Stat> {
        s.cf.iter()
            .map(|c| {
                let mut st = Stat::default();
                let need = !matches!(c.rule, Rule::CellIs(..) | Rule::Expr(_) | Rule::Text(..) | Rule::Time(_) | Rule::Blanks(_) | Rule::Errors(_));
                if !need {
                    return st;
                }
                let base = c.ranges.first().map_or((0, 0), |g| (g.r1, g.c1));
                for g in &c.ranges {
                    for (_, _, x) in s.iter(*g) {
                        match &x.v {
                            Value::Num(n) => st.nums.push(*n),
                            Value::Empty => continue,
                            _ => {}
                        }
                        if matches!(c.rule, Rule::Dup(_)) {
                            *st.count.entry(x.v.show().to_lowercase()).or_default() += 1;
                        }
                    }
                }
                st.nums.sort_by(f64::total_cmp);
                let v = &st.nums;
                match &c.rule {
                    Rule::Top { n, pct, bottom } if !v.is_empty() => {
                        let k = if *pct { (v.len() * *n as usize / 100).max(1) } else { *n as usize }.clamp(1, v.len());
                        (st.lo, st.hi) = if *bottom { (f64::NEG_INFINITY, v[k - 1]) } else { (v[v.len() - k], f64::INFINITY) };
                    }
                    Rule::Avg { .. } => st.lo = v.iter().sum::<f64>() / v.len().max(1) as f64,
                    Rule::Scale(p) => st.pts = p.iter().map(|x| self.cfvo(s, &x.0, v, base)).collect(),
                    Rule::Bar { min, max, .. } => {
                        // 自動の下限は 0 を含める
                        let lo = self.cfvo(s, min, v, base);
                        let hi = self.cfvo(s, max, v, base);
                        st.pts = vec![if *min == Cfvo::Min { lo.min(0.0) } else { lo }, if *max == Cfvo::Max { hi.max(0.0) } else { hi }];
                    }
                    Rule::Icons { th, .. } => st.pts = th.iter().map(|x| self.cfvo(s, x, v, base)).collect(),
                    _ => {}
                }
                st
            })
            .collect()
    }
    pub fn cf_at(&self, s: &Sheet, stats: &[Stat], r: u32, c: u16) -> Option<CfOut> {
        let mut out: Option<CfOut> = None;
        for (cf, st) in s.cf.iter().zip(stats) {
            if !cf.ranges.iter().any(|g| g.has(r, c)) {
                continue;
            }
            let v = s.val(r, c);
            let b = &cf.ranges[0];
            // 式は範囲の左上を基準に書かれているが、相対位置で持つのでそのまま評価できる
            let _ = b;
            let ev = |f: &Rc<Formula>| self.eval_at(f, s.id, r, c);
            let ok = match &cf.rule {
                Rule::CellIs(op, a, b) => {
                    let a = ev(a);
                    let b = b.as_ref().map_or(Value::Empty, ev);
                    !matches!(v, Value::Err(_))
                        && !matches!(a, Value::Err(_))
                        && (!v.is_empty() || matches!(op, 0..=3 | 5..=7))
                        && !(v.is_empty() && matches!(a, Value::Str(_)))
                        && rel(*op, &v, &a, &b)
                }
                Rule::Expr(f) => match ev(f) {
                    Value::Num(n) => n != 0.0,
                    Value::Bool(b) => b,
                    _ => false,
                },
                Rule::Text(k, t) => {
                    let (x, t) = (self.shown(s, r, c).to_lowercase(), t.to_lowercase());
                    match k {
                        0 => x.contains(&t),
                        1 => !x.contains(&t),
                        2 => x.starts_with(&t),
                        _ => x.ends_with(&t),
                    }
                }
                Rule::Time(k) => match v {
                    Value::Num(n) => in_period(n.floor(), *k),
                    _ => false,
                },
                Rule::Top { .. } => matches!(v, Value::Num(n) if n >= st.lo && n <= st.hi) && !st.nums.is_empty(),
                Rule::Avg { below, equal } => matches!(v, Value::Num(n) if (*equal && n == st.lo) || if *below { n < st.lo } else { n > st.lo }),
                Rule::Dup(dup) => !v.is_empty() && (st.count.get(&v.show().to_lowercase()).copied().unwrap_or(0) > 1) == *dup,
                Rule::Blanks(b) => v.show().trim().is_empty() == *b,
                Rule::Errors(b) => matches!(v, Value::Err(_)) == *b,
                _ => matches!(v, Value::Num(_)),
            };
            if !ok {
                continue;
            }
            let o = out.get_or_insert_with(Default::default);
            let n = v.num().unwrap_or(0.0);
            match &cf.rule {
                Rule::Scale(p) if o.dxf.fill.is_none() => o.dxf.fill = Some(scale(&st.pts, &p.iter().map(|x| x.1).collect::<Vec<_>>(), n)),
                Rule::Bar { color, solid, only, .. } if o.bar.is_none() => {
                    let (lo, hi) = (st.pts[0], st.pts[1]);
                    let f = |x: f64| if hi > lo { ((x - lo) / (hi - lo)).clamp(0.0, 1.0) } else { 0.5 };
                    let z = f(0.0f64.clamp(lo.min(hi), hi.max(lo)));
                    let e = f(n);
                    o.bar = Some((z.min(e), z.max(e), if n < 0.0 { 0xFF5050 } else { *color }, *solid, *only, z));
                }
                Rule::Icons { set, reverse, only, .. } if o.icon.is_none() => {
                    let k = st.pts.iter().skip(1).filter(|p| n >= **p).count() as u8;
                    let m = st.pts.len().max(1) as u8 - 1;
                    o.icon = Some((*set, if *reverse { m - k } else { k }, *only));
                }
                Rule::Scale(_) | Rule::Bar { .. } | Rule::Icons { .. } => {}
                _ => {
                    let (d, x) = (&mut o.dxf, &cf.dxf);
                    d.color = d.color.or(x.color);
                    d.fill = d.fill.or(x.fill);
                    d.bold = d.bold.or(x.bold);
                    d.italic = d.italic.or(x.italic);
                    d.strike = d.strike.or(x.strike);
                    d.under = d.under.or(x.under);
                    d.border = d.border.or(x.border);
                    if d.fmt.is_none() {
                        d.fmt = x.fmt.clone();
                    }
                }
            }
            if cf.stop {
                break;
            }
        }
        out
    }

    // ───── 入力規則 ─────
    pub fn dv_at<'a>(&self, s: &'a Sheet, r: u32, c: u16) -> Option<&'a Validation> {
        s.dv.iter().find(|d| d.ranges.iter().any(|g| g.has(r, c)))
    }
    pub fn dv_list(&self, s: &Sheet, d: &Validation, r: u32, c: u16) -> Vec<String> {
        let Some(f) = &d.f1 else { return vec![] };
        if let Expr::Str(t) = &f.ast {
            return t.split(',').map(|x| x.trim().to_string()).collect();
        }
        match self.eval_raw(f, s.id, r, c) {
            Value::Ref(g) => {
                let Some(t) = self.sheet(g.sheet) else { return vec![] };
                let mut v = vec![];
                let end = g.r2.min(t.used().map_or(0, |u| u.0));
                for r in g.r1..=end {
                    for c in g.c1..=g.c2 {
                        let x = self.shown(t, r, c);
                        if !x.is_empty() {
                            v.push(x);
                        }
                    }
                }
                v
            }
            Value::Arr(a) => a.data.iter().map(|x| x.show()).collect(),
            Value::Err(_) => vec![],
            x => vec![x.show()],
        }
    }
    /// 今の値が規則に合っているか
    pub fn dv_ok(&self, s: &Sheet, d: &Validation, r: u32, c: u16) -> bool {
        let v = s.val(r, c);
        if v.is_empty() || matches!(&v, Value::Str(t) if t.is_empty()) {
            return d.blank || d.kind == 0;
        }
        let ev = |f: &Option<Rc<Formula>>| f.as_ref().map_or(Value::Empty, |f| self.eval_at(f, s.id, r, c));
        let n = |x: &Value| if let Value::Num(n) = x { Some(*n) } else { None };
        match d.kind {
            0 => true,
            3 => {
                let t = self.shown(s, r, c);
                self.dv_list(s, d, r, c).iter().any(|x| {
                    *x == t
                        || (numfmt::parse_number(x).is_some_and(|y| Some(y.0) == n(&v)))
                        || cmp_text(x, &v.show()).is_eq() && matches!(d.f1.as_ref().map(|f| &f.ast), Some(Expr::Range(..) | Expr::Name(..)))
                })
            }
            6 => rel(d.op, &Value::Num(v.show().chars().count() as f64), &ev(&d.f1), &ev(&d.f2)),
            7 => match ev(&d.f1) {
                Value::Bool(b) => b,
                Value::Num(n) => n != 0.0,
                _ => false,
            },
            k => match n(&v) {
                Some(x) if k != 1 || x.fract() == 0.0 => rel(d.op, &v, &ev(&d.f1), &ev(&d.f2)),
                _ => false,
            },
        }
    }
    pub fn dv_message(d: &Validation) -> (String, String) {
        let t = if d.error.0.is_empty() { i18n::t("かるシート").into() } else { d.error.0.clone() };
        (t, if d.error.1.is_empty() { i18n::t("この値は、このセルに定義されているデータ入力規則の制限を満たしていません。").into() } else { d.error.1.clone() })
    }
    /// エラー インジケーター: 1数値が文字列 2周りと違う数式 3隣のセルを含まない合計
    pub fn warn_at(&self, s: &Sheet, r: u32, c: u16) -> u8 {
        let Some(x) = s.get(r, c) else { return 0 };
        if let (None, Value::Str(t), false) = (&x.f, &x.v, x.spill) {
            if t.len() < 25 && t.starts_with(|c: char| c.is_ascii_digit() || matches!(c, '-' | '.')) && t.trim().parse::<f64>().is_ok() {
                return 1;
            }
        }
        if let Some(f) = &x.f {
            let near = |r: Option<u32>, c: Option<u16>| r.zip(c).and_then(|(r, c)| s.get(r, c)).and_then(|y| y.f.clone());
            let pair = |a: Option<Rc<Formula>>, b: Option<Rc<Formula>>| matches!((a, b), (Some(a), Some(b)) if a.ast == b.ast && a.ast != f.ast);
            if pair(near(r.checked_sub(1), Some(c)), near(Some(r + 1), Some(c))) || pair(near(Some(r), c.checked_sub(1)), near(Some(r), Some(c + 1))) {
                return 2;
            }
        }
        0
    }
}
fn scale(p: &[f64], c: &[Rgb], n: f64) -> Rgb {
    let m = p.len().min(c.len());
    if m == 0 {
        return 0xFFFFFF;
    }
    if n <= p[0] {
        return c[0];
    }
    for i in 1..m {
        if n <= p[i] {
            let t = if p[i] > p[i - 1] { (n - p[i - 1]) / (p[i] - p[i - 1]) } else { 1.0 };
            let f = |s: u32| {
                let (a, b) = ((c[i - 1] >> s & 255) as f64, (c[i] >> s & 255) as f64);
                (a + (b - a) * t).round() as u32
            };
            return f(16) << 16 | f(8) << 8 | f(0);
        }
    }
    c[m - 1]
}
fn in_period(d: f64, k: u8) -> bool {
    let t = crate::now_serial().floor();
    let week = t - (numfmt::weekday(t) as f64);
    let (y, m, _) = numfmt::ymd(t);
    let (a, b, _) = numfmt::ymd(d);
    let mon = (a * 12 + b) - (y * 12 + m);
    match k {
        0 => d == t - 1.0,
        1 => d == t,
        2 => d == t + 1.0,
        3 => d > t - 7.0 && d <= t,
        4 => d >= week - 7.0 && d < week,
        5 => d >= week && d < week + 7.0,
        6 => d >= week + 7.0 && d < week + 14.0,
        7 => mon == -1,
        8 => mon == 0,
        _ => mon == 1,
    }
}
