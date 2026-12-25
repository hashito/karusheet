//! 表示形式（数値・日付・文字列）と、入力文字列の解釈。
use crate::value::Value;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

// ───────── 日付 ─────────
/// 1970-01-01 からの日数
pub fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    era * 146097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719468
}
pub fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + (m <= 2) as i64, m, doy - (153 * mp + 2) / 5 + 1)
}
/// 年月日 → シリアル値（1900年うるう日の互換あり）。月・日は範囲外でも繰り上げる。
pub fn serial(y: i64, m: i64, d: i64) -> f64 {
    let y = y + (m - 1).div_euclid(12);
    let m = (m - 1).rem_euclid(12) + 1;
    let n = days_from_civil(y, m, 1) + d - 1 + 25569;
    (if n < 61 { n - 1 } else { n }) as f64
}
/// シリアル値 → 年月日
pub fn ymd(s: f64) -> (i64, i64, i64) {
    let n = s.floor() as i64;
    if n == 60 {
        return (1900, 2, 29);
    }
    if n == 0 {
        return (1900, 1, 0);
    }
    civil_from_days(if n < 60 { n + 1 } else { n } - 25569)
}
pub fn is_leap(y: i64) -> bool {
    (y % 4 == 0 && y % 100 != 0) || y % 400 == 0
}
pub fn month_days(y: i64, m: i64) -> i64 {
    match m {
        2 => 28 + is_leap(y) as i64,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}
/// 0=日曜
pub fn weekday(s: f64) -> i64 {
    (s.floor() as i64 - 1).rem_euclid(7)
}
/// (元号1文字ローマ字, 略, 正式, 年)
pub fn era(s: f64) -> (&'static str, &'static str, &'static str, i64) {
    let y = ymd(s).0;
    if s >= 43586.0 {
        ("R", "令", "令和", y - 2018)
    } else if s >= 32516.0 {
        ("H", "平", "平成", y - 1988)
    } else if s >= 9856.0 {
        ("S", "昭", "昭和", y - 1925)
    } else if s >= 4595.0 {
        ("T", "大", "大正", y - 1911)
    } else {
        ("M", "明", "明治", y - 1867)
    }
}

// ───────── 標準形式 ─────────
/// 有効 digits 桁に丸めて (負か, 数字列, 10の指数) を返す。
fn sci(n: f64, digits: usize) -> (bool, String, i32) {
    let s = format!("{:.*e}", digits - 1, n.abs());
    let (m, e) = s.split_once('e').unwrap();
    let d: String = m.chars().filter(|c| *c != '.').collect();
    let d = d.trim_end_matches('0');
    (n < 0.0, if d.is_empty() { "0".into() } else { d.into() }, e.parse().unwrap())
}
fn plain(d: &str, e: i32) -> String {
    if e < 0 {
        format!("0.{}{}", "0".repeat((-e - 1) as usize), d)
    } else if d.len() as i32 <= e + 1 {
        format!("{d}{}", "0".repeat((e + 1) as usize - d.len()))
    } else {
        format!("{}.{}", &d[..(e + 1) as usize], &d[(e + 1) as usize..])
    }
}
fn expo(d: &str, e: i32) -> String {
    let m = if d.len() > 1 { format!("{}.{}", &d[..1], &d[1..]) } else { d.into() };
    format!("{m}E{}{:02}", if e < 0 { '-' } else { '+' }, e.abs())
}
/// 文字列に変換するときの標準形式（15桁）
pub fn general(n: f64) -> String {
    if n == 0.0 || !n.is_finite() {
        return "0".into();
    }
    if n.fract() == 0.0 && n.abs() < 1e15 {
        return format!("{}", n as i64);
    }
    let (neg, d, e) = sci(n, 15);
    // 20文字に収まるなら指数を使わない
    let t = if (-18..20).contains(&e) && (e >= 0 || d.len() as i32 - e < 20) { plain(&d, e) } else { expo(&d, e) };
    format!("{}{t}", if neg { "-" } else { "" })
}
/// Excel と同じく、入力は有効15桁より先を切り捨てる
pub fn parse15(s: &str) -> Option<f64> {
    if s.len() <= 15 {
        return s.parse().ok();
    }
    let (m, e) = s.find(['e', 'E']).map_or((s, ""), |i| s.split_at(i));
    let mut n = 0;
    let t: String = m
        .chars()
        .map(|c| {
            if c.is_ascii_digit() && (n > 0 || c != '0') {
                n += 1;
            }
            if n > 15 && c.is_ascii_digit() {
                '0'
            } else {
                c
            }
        })
        .collect();
    (t + e).parse().ok()
}
/// 読み戻して同じ値になる表現（数式・ファイル用）
pub fn full(n: f64) -> String {
    if n == 0.0 {
        return "0".into();
    }
    if n.abs() >= 1e21 || n.abs() < 1e-5 {
        let s = format!("{n:E}");
        return if s.contains("E-") { s } else { s.replace('E', "E+") };
    }
    format!("{n}")
}
/// セル幅（文字数）に収まる標準形式。収まらなければ None。
pub fn general_fit(n: f64, width: usize) -> Option<String> {
    let w = width.min(11);
    let g = general(n);
    let len = |s: &str| s.len() - s.starts_with('-') as usize;
    if n == 0.0 || (len(&g) <= w && g.len() <= width) {
        return Some(g);
    }
    let sgn = if n < 0.0 { "-" } else { "" };
    let e0 = sci(n, 15).2;
    // 小数を丸めて収める
    if (-4..11).contains(&e0) {
        let int = e0.max(0) + 1;
        let dec = w as i32 - int - 1;
        if int <= w as i32 && (e0 >= 0 || dec + e0 >= 1) {
            let t = format!("{:.*}", dec.max(0) as usize, n.abs());
            let t = if t.contains('.') { t.trim_end_matches('0').trim_end_matches('.').to_string() } else { t };
            if t.len() <= w && t.len() + sgn.len() <= width && (t != "0" || width < 5) {
                return Some(format!("{sgn}{t}"));
            }
        }
    }
    for k in (1..=6).rev() {
        let (_, d, e) = sci(n, k);
        let t = format!("{sgn}{}", expo(&d, e));
        if t.len() <= width {
            return Some(t);
        }
    }
    None
}

// ───────── 表示形式の解析 ─────────
#[derive(Clone, Debug, PartialEq)]
enum T {
    Lit(String),
    Dig(char),
    Point,
    Comma,
    Pct,
    Exp(bool),
    Slash,
    At,
    Star(char),
    Skip(char),
    Y(usize),
    Mon(usize),
    D(usize),
    H(usize),
    Min(usize),
    S(usize),
    SFrac(usize),
    Am(String, String),
    El(char, usize),
    G(usize),
    E(usize),
    Aaa(usize),
    General,
}
#[derive(Clone, Debug, Default)]
struct Section {
    cond: Option<(String, f64)>,
    color: Option<u32>,
    toks: Vec<T>,
    date: bool,
    dbnum: u8,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Out {
    pub text: String,
    pub color: Option<u32>,
    /// `*x` の位置（バイト）と埋める文字
    pub fill: Option<(usize, char)>,
}

thread_local!(static CACHE: RefCell<HashMap<Rc<str>, Rc<Vec<Section>>>> = RefCell::new(HashMap::new()));

const COLORS: [(&str, &str, u32); 8] = [
    ("black", "黒", 0x000000),
    ("red", "赤", 0xFF0000),
    ("blue", "青", 0x0000FF),
    ("green", "緑", 0x00FF00),
    ("yellow", "黄", 0xFFFF00),
    ("magenta", "紫", 0xFF00FF),
    ("cyan", "水", 0x00FFFF),
    ("white", "白", 0xFFFFFF),
];

fn sections(f: &str) -> Vec<Section> {
    let mut out = vec![];
    let mut cur = Section::default();
    let c: Vec<char> = f.chars().collect();
    let mut i = 0;
    let lit = |v: &mut Vec<T>, ch: char| {
        if let Some(T::Lit(s)) = v.last_mut() {
            s.push(ch)
        } else {
            v.push(T::Lit(ch.to_string()))
        }
    };
    while i < c.len() {
        let ch = c[i];
        let lower = ch.to_ascii_lowercase();
        let run = c[i..].iter().take_while(|x| x.to_ascii_lowercase() == lower).count();
        match ch {
            ';' => out.push(std::mem::take(&mut cur)),
            '"' => {
                i += 1;
                cur.toks.push(T::Lit(String::new()));
                while i < c.len() && c[i] != '"' {
                    lit(&mut cur.toks, c[i]);
                    i += 1;
                }
            }
            '\\' | '!' => {
                i += 1;
                if i < c.len() {
                    lit(&mut cur.toks, c[i]);
                }
            }
            '_' => {
                i += 1;
                cur.toks.push(T::Skip(c.get(i).copied().unwrap_or(' ')));
            }
            '*' => {
                i += 1;
                cur.toks.push(T::Star(c.get(i).copied().unwrap_or(' ')));
            }
            '[' => {
                let end = c[i..].iter().position(|x| *x == ']').map_or(c.len(), |k| i + k);
                let t: String = c[i + 1..end].iter().collect();
                let tl = t.to_lowercase();
                if let Some(r) = t.strip_prefix('$') {
                    let sym = r.rsplit_once('-').map_or(r, |x| x.0);
                    sym.chars().for_each(|x| lit(&mut cur.toks, x));
                } else if tl.starts_with(['<', '>', '=']) {
                    let k = tl.find(|x: char| !matches!(x, '<' | '>' | '=')).unwrap_or(tl.len());
                    cur.cond = Some((tl[..k].into(), tl[k..].trim().parse().unwrap_or(0.0)));
                } else if tl.starts_with("dbnum") {
                    cur.dbnum = tl[5..].parse().unwrap_or(0);
                } else if !tl.is_empty() && (tl.chars().all(|x| x == 'h') || tl.chars().all(|x| x == 'm') || tl.chars().all(|x| x == 's')) {
                    cur.toks.push(T::El(tl.chars().next().unwrap(), tl.len()));
                    cur.date = true;
                } else if let Some(x) = COLORS.iter().find(|x| x.0 == tl || x.1 == tl) {
                    cur.color = Some(x.2);
                } else if tl.starts_with("color") || tl.starts_with('色') {
                    let n: usize = tl.trim_start_matches(|x: char| !x.is_ascii_digit()).parse().unwrap_or(1);
                    cur.color = Some(crate::style::INDEXED[(n + 7).min(63)]);
                }
                i = end;
            }
            '0' | '#' | '?' => cur.toks.push(T::Dig(ch)),
            '.' => {
                // 秒の小数
                let z = c[i + 1..].iter().take_while(|x| **x == '0').count();
                if z > 0 && matches!(cur.toks.iter().rev().find(|t| !matches!(t, T::Lit(_))), Some(T::S(_) | T::El('s', _))) {
                    cur.toks.push(T::SFrac(z));
                    i += z;
                } else {
                    cur.toks.push(T::Point);
                }
            }
            ',' => cur.toks.push(T::Comma),
            '%' => cur.toks.push(T::Pct),
            '@' => cur.toks.push(T::At),
            '/' => cur.toks.push(T::Slash),
            'E' | 'e' if matches!(c.get(i + 1), Some('+' | '-')) => {
                cur.toks.push(T::Exp(c[i + 1] == '+'));
                i += 1;
            }
            'G' if c[i..].iter().take(7).collect::<String>() == "General" => {
                cur.toks.push(T::General);
                i += 6;
            }
            'G' if c[i..].iter().take(4).collect::<String>() == "G/標準" => {
                cur.toks.push(T::General);
                i += 3;
            }
            'A' | 'a' => {
                let s: String = c[i..].iter().take(5).collect();
                if s.eq_ignore_ascii_case("AM/PM") {
                    cur.toks.push(T::Am(s[..2].into(), s[3..].into()));
                    i += 4;
                } else if s.to_uppercase().starts_with("A/P") {
                    cur.toks.push(T::Am(s[..1].into(), s[2..3].into()));
                    i += 2;
                } else if run >= 3 {
                    cur.toks.push(T::Aaa(run));
                    i += run - 1;
                } else {
                    lit(&mut cur.toks, ch);
                }
                cur.date |= !matches!(cur.toks.last(), Some(T::Lit(_)));
            }
            'y' | 'Y' | 'm' | 'M' | 'd' | 'D' | 'h' | 'H' | 's' | 'S' | 'g' | 'e' | 'r' => {
                cur.toks.push(match lower {
                    'y' => T::Y(run),
                    'm' => T::Mon(run),
                    'd' => T::D(run),
                    'h' => T::H(run),
                    's' => T::S(run),
                    'g' => T::G(run),
                    _ => T::E(run),
                });
                cur.date = true;
                i += run - 1;
            }
            _ => lit(&mut cur.toks, ch),
        }
        i += 1;
    }
    out.push(cur);
    for s in &mut out {
        // h の直後・s の直前の m は分
        let idx: Vec<usize> = (0..s.toks.len()).filter(|i| matches!(s.toks[*i], T::Y(_) | T::Mon(_) | T::D(_) | T::H(_) | T::S(_) | T::El(..) | T::E(_) | T::Aaa(_))).collect();
        for (k, i) in idx.iter().enumerate() {
            if let T::Mon(n) = s.toks[*i] {
                let prev = k > 0 && matches!(s.toks[idx[k - 1]], T::H(_) | T::El('h', _));
                let next = k + 1 < idx.len() && matches!(s.toks[idx[k + 1]], T::S(_) | T::El('s', _));
                if n <= 2 && (prev || next) {
                    s.toks[*i] = T::Min(n);
                }
            }
        }
    }
    out
}

fn get(f: &str) -> Rc<Vec<Section>> {
    CACHE.with(|c| {
        if let Some(x) = c.borrow().get(f) {
            return x.clone();
        }
        let s = Rc::new(sections(f));
        let mut m = c.borrow_mut();
        if m.len() > 2000 {
            m.clear();
        }
        m.insert(f.into(), s.clone());
        s
    })
}
pub fn is_date(f: &str) -> bool {
    f != "General" && get(f)[0].date
}
pub fn is_text(f: &str) -> bool {
    f == "@"
}
/// 小数点以下の桁を増減した書式を返す。
pub fn change_decimals(f: &str, n: f64, up: bool) -> String {
    let f = if f == "General" {
        let g = general(n);
        let d = g.split_once('.').map_or(0, |x| x.1.len());
        if d == 0 {
            "0".into()
        } else {
            format!("0.{}", "0".repeat(d))
        }
    } else {
        f.to_string()
    };
    f.split(';')
        .map(|s| {
            let c: Vec<char> = s.chars().collect();
            if let Some(p) = c.iter().position(|x| *x == '.') {
                let z = c[p + 1..].iter().take_while(|x| matches!(x, '0' | '#' | '?')).count();
                let mut v = c.clone();
                if up {
                    v.insert(p + 1 + z, '0');
                } else if z <= 1 {
                    v.drain(p..p + 1 + z);
                } else {
                    v.remove(p + z);
                }
                v.into_iter().collect()
            } else if up {
                match c.iter().rposition(|x| matches!(x, '0' | '#' | '?')) {
                    Some(p) => c[..=p].iter().collect::<String>() + ".0" + &c[p + 1..].iter().collect::<String>(),
                    None => s.to_string(),
                }
            } else {
                s.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join(";")
}

fn cond_ok(op: &str, a: f64, n: f64) -> bool {
    match op {
        "<" => n < a,
        "<=" => n <= a,
        ">" => n > a,
        ">=" => n >= a,
        "<>" => n != a,
        _ => n == a,
    }
}

/// 値を表示形式どおりの文字にする。
pub fn format(v: &Value, f: &str) -> Out {
    match v {
        Value::Num(n) => format_num(*n, f),
        Value::Str(s) => {
            if f == "General" || f == "@" {
                return Out { text: s.to_string(), ..Default::default() };
            }
            let secs = get(f);
            let sec = if secs.len() >= 4 { Some(&secs[3]) } else { secs.iter().find(|s| s.toks.contains(&T::At)) };
            let Some(sec) = sec else { return Out { text: s.to_string(), ..Default::default() } };
            let mut o = Out { color: sec.color, ..Default::default() };
            for t in &sec.toks {
                match t {
                    T::At | T::General => o.text.push_str(s),
                    T::Lit(l) => o.text.push_str(l),
                    T::Skip(_) => o.text.push(' '),
                    T::Star(c) => o.fill = Some((o.text.len(), *c)),
                    _ => {}
                }
            }
            o
        }
        v => Out { text: v.show(), ..Default::default() },
    }
}

pub fn format_num(n: f64, f: &str) -> Out {
    if f == "General" || f.is_empty() || f == "@" {
        return Out { text: general(n), ..Default::default() };
    }
    let secs = get(f);
    let has_cond = secs.iter().any(|s| s.cond.is_some());
    let num = secs.len().min(3);
    let mut strip = false;
    let sec = if has_cond {
        let mut pick = None;
        for (i, s) in secs.iter().take(num).enumerate() {
            let ok = match &s.cond {
                Some((op, a)) => cond_ok(op, *a, n),
                None => i == num - 1 || (i == 1 && num == 3 && n < 0.0) || (i == 0 && n > 0.0),
            };
            if ok {
                strip = n < 0.0 && matches!(&s.cond, Some((op, a)) if op.starts_with('<') && *a <= 0.0);
                pick = Some(s);
                break;
            }
        }
        match pick {
            Some(s) => s,
            None => return Out { text: "#".repeat(8), ..Default::default() },
        }
    } else if n < 0.0 && num >= 2 {
        strip = true;
        &secs[1]
    } else if n == 0.0 && num >= 3 {
        &secs[2]
    } else {
        &secs[0]
    };
    let x = if strip { n.abs() } else { n };
    let mut o = if sec.date { date_text(x, sec) } else { num_text(x, sec) };
    o.color = sec.color;
    if sec.dbnum > 0 {
        o.text = dbnum(&o.text, sec.dbnum, !sec.date && (sec.toks.is_empty() || sec.toks.contains(&T::General)));
        o.fill = None;
    }
    o
}

/// 漢数字など。pos=true なら桁（十百千）を付ける。
pub fn dbnum(s: &str, k: u8, pos: bool) -> String {
    let date = s.contains(['年', '月', '日', '/', ':', '時']);
    let d: [char; 10] = match k {
        1 => ['〇', '一', '二', '三', '四', '五', '六', '七', '八', '九'],
        2 => ['零', '壱', '弐', '参', '四', '伍', '六', '七', '八', '九'],
        _ => ['０', '１', '２', '３', '４', '５', '６', '７', '８', '９'],
    };
    let unit = if k == 2 { ["", "拾", "百", "阡"] } else { ["", "十", "百", "千"] };
    let big = if k == 2 { ["", "萬", "億", "兆"] } else { ["", "万", "億", "兆"] };
    let one = |t: &str| -> String {
        if k == 3 {
            return t.chars().map(|c| d[c as usize - 48]).collect();
        }
        if !pos && (t.len() > 2 || !date) {
            return t.chars().map(|c| d[c as usize - 48]).collect();
        }
        let t = t.trim_start_matches('0');
        if t.is_empty() {
            return d[0].to_string();
        }
        if t.len() > 16 {
            return t.chars().map(|c| d[c as usize - 48]).collect();
        }
        let mut o = String::new();
        let n = t.len();
        let mut any = false;
        for (i, c) in t.chars().enumerate() {
            let p = n - 1 - i;
            let v = c as usize - 48;
            if v > 0 {
                any = true;
                if !(v == 1 && !p.is_multiple_of(4) && k == 1) {
                    o.push(d[v]);
                }
                o.push_str(unit[p % 4]);
            }
            if p.is_multiple_of(4) {
                if any {
                    o.push_str(big[p / 4]);
                }
                any = false;
            }
        }
        o
    };
    let mut o = String::new();
    let mut run = String::new();
    for c in s.chars().chain(['\0']) {
        if c.is_ascii_digit() {
            run.push(c);
            continue;
        }
        if c == ',' && !run.is_empty() {
            continue;
        }
        if !run.is_empty() {
            o.push_str(&one(&run));
            run.clear();
        }
        if c != '\0' {
            o.push(c);
        }
    }
    o
}

fn date_text(n: f64, s: &Section) -> Out {
    if !(0.0..2958466.0).contains(&n) && !s.toks.iter().any(|t| matches!(t, T::El(..))) {
        return Out { text: "#".repeat(8), ..Default::default() };
    }
    let frac_digits = s.toks.iter().find_map(|t| if let T::SFrac(k) = t { Some(*k) } else { None }).unwrap_or(0);
    let unit = 10f64.powi(frac_digits as i32);
    let has_s = s.toks.iter().any(|t| matches!(t, T::S(_) | T::El('s', _)));
    let neg = n < 0.0;
    let n = n.abs();
    let total = if has_s { (n * 86400.0 * unit).round() } else { (n * 86400.0 * 1000.0).round() / 1000.0 * unit };
    let tsec = (total / unit + 1e-9).floor();
    let day = (tsec / 86400.0).floor();
    let sod = (tsec - day * 86400.0) as i64;
    let (h, mi, se) = (sod / 3600, sod / 60 % 60, sod % 60);
    let (y, mo, d) = ymd(day);
    let wd = weekday(day) as usize;
    let am = s.toks.iter().any(|t| matches!(t, T::Am(..)));
    let mut o = Out::default();
    if neg {
        o.text.push('-');
    }
    let z = |v: i64, n: usize| if n >= 2 { format!("{v:0n$}") } else { v.to_string() };
    const MN: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
    const DN: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
    for t in &s.toks {
        let x = match t {
            T::Lit(l) => l.clone(),
            T::Y(k) => {
                if *k <= 2 {
                    format!("{:02}", y % 100)
                } else {
                    format!("{y:04}")
                }
            }
            T::Mon(k) => match k {
                1 | 2 => z(mo, *k),
                3 => MN[mo as usize - 1][..3].into(),
                4 => MN[mo as usize - 1].into(),
                _ => MN[mo as usize - 1][..1].into(),
            },
            T::D(k) => match k {
                1 | 2 => z(d, *k),
                3 => DN[wd][..3].into(),
                _ => DN[wd].into(),
            },
            T::Aaa(k) => {
                let c = ["日", "月", "火", "水", "木", "金", "土"][wd];
                if *k >= 4 {
                    format!("{c}曜日")
                } else {
                    c.into()
                }
            }
            T::G(k) => {
                let e = era(day);
                [e.0, e.1, e.2][(*k).clamp(1, 3) - 1].into()
            }
            T::E(k) => z(era(day).3, *k),
            T::H(k) => z(if am { (h + 11) % 12 + 1 } else { h }, *k),
            T::Min(k) => z(mi, *k),
            T::S(k) => z(se, *k),
            T::SFrac(k) => format!(".{:0k$}", (total - tsec * unit).max(0.0) as i64, k = *k),
            T::Am(a, p) => if h < 12 { a } else { p }.clone(),
            T::El(c, k) => {
                let v = match c {
                    'h' => tsec / 3600.0,
                    'm' => tsec / 60.0,
                    _ => tsec,
                };
                z(v.floor() as i64, *k)
            }
            T::Slash => "/".into(),
            T::Comma => ",".into(),
            T::Point => ".".into(),
            T::Skip(_) => " ".into(),
            T::Star(c) => {
                o.fill = Some((o.text.len(), *c));
                String::new()
            }
            T::Dig(c) => c.to_string(),
            T::Pct => "%".into(),
            _ => String::new(),
        };
        o.text.push_str(&x);
    }
    o
}

/// 10進文字列で四捨五入（Excel と同じく15桁に丸めてから桁をそろえる）
fn fixed(n: f64, dec: usize) -> String {
    if n == 0.0 || n.abs() >= 1e15 {
        return format!("{n:.dec$}");
    }
    let (_, d, e) = sci(n, 15);
    let keep = e + 1 + dec as i32;
    if d.len() as i32 <= keep {
        let p = plain(&d, e);
        let (a, b) = p.split_once('.').unwrap_or((&p, ""));
        return if dec == 0 { a.into() } else { format!("{a}.{b:0<dec$}") };
    }
    let mut v: Vec<u8> = vec![0; (1 - e).max(1) as usize];
    let lead = v.len();
    v.extend(d.bytes().map(|b| b - 48));
    // v[lead] の位は e。残すのは keep 桁
    let cut = (lead as i32 + keep).max(0) as usize;
    let up = v.get(cut).is_some_and(|x| *x >= 5);
    v.truncate(cut);
    if up {
        let mut i = v.len();
        while i > 0 {
            i -= 1;
            if v[i] == 9 {
                v[i] = 0;
            } else {
                v[i] += 1;
                break;
            }
        }
    }
    let s: String = v.iter().map(|x| (x + 48) as char).collect();
    let k = s.len().saturating_sub(dec);
    let int = s[..k].trim_start_matches('0');
    let int = if int.is_empty() { "0" } else { int };
    if dec == 0 {
        int.into()
    } else {
        format!("{int}.{}", &s[k..])
    }
}

fn num_text(n: f64, s: &Section) -> Out {
    let toks = &s.toks;
    let mut o = Out::default();
    if s.dbnum > 0 && toks.is_empty() {
        o.text = general(n);
        return o;
    }
    if toks.contains(&T::General) {
        for t in toks {
            match t {
                T::General => o.text.push_str(&general(n)),
                T::Lit(l) => o.text.push_str(l),
                T::Skip(_) => o.text.push(' '),
                _ => {}
            }
        }
        return o;
    }
    let digs: Vec<usize> = (0..toks.len()).filter(|i| matches!(toks[*i], T::Dig(_))).collect();
    if digs.is_empty() {
        if n < 0.0 && !toks.is_empty() {
            o.text.push('-');
        }
        for t in toks {
            match t {
                T::Lit(l) => o.text.push_str(l),
                T::At => o.text.push_str(&general(n.abs())),
                T::Skip(_) => o.text.push(' '),
                T::Star(c) => o.fill = Some((o.text.len(), *c)),
                T::Pct => o.text.push('%'),
                T::Slash => o.text.push('/'),
                T::Comma => o.text.push(','),
                T::Point => o.text.push('.'),
                _ => {}
            }
        }
        return o;
    }
    // 分数
    if let Some(sl) = toks.iter().position(|t| *t == T::Slash) {
        if let Some(x) = fraction(n, toks, sl) {
            return x;
        }
    }
    let first = digs[0];
    let exp = toks.iter().position(|t| matches!(t, T::Exp(_)));
    let mend = exp.unwrap_or(toks.len());
    let point = toks[..mend].iter().position(|t| *t == T::Point);
    let iend = point.unwrap_or(mend);
    let ints: Vec<usize> = digs.iter().copied().filter(|i| *i < iend).collect();
    let decs: Vec<usize> = digs.iter().copied().filter(|i| *i > iend && *i < mend).collect();
    let last = digs.iter().copied().rfind(|i| *i < mend).unwrap_or(first);
    // 桁区切り: 数字の間のカンマ。末尾のカンマは千単位の縮小
    let thousands = toks[first..last].contains(&T::Comma) && ints.len() > 1 && toks[first..*ints.last().unwrap()].contains(&T::Comma);
    let mut scale = toks[last + 1..].iter().take_while(|t| **t == T::Comma).count() as i32;
    if let (Some(_), Some(li)) = (point, ints.last()) {
        if !decs.is_empty() {
            scale += toks[li + 1..iend].iter().filter(|t| **t == T::Comma).count() as i32;
        }
    }
    let pct = toks.iter().filter(|t| **t == T::Pct).count() as i32;
    let mut x = n.abs() * 100f64.powi(pct) / 1000f64.powi(scale);
    let mut ex = 0i32;
    if exp.is_some() {
        let il = ints.len().max(1) as i32;
        if x != 0.0 {
            let e0 = sci(x, (il as usize + decs.len()).clamp(1, 15)).2;
            ex = if il > 1 { e0.div_euclid(il) * il } else { e0 };
            x /= 10f64.powi(ex);
        }
    }
    let t = fixed(x, decs.len());
    let (ip, dp) = t.split_once('.').unwrap_or((&t, ""));
    let zero = t.bytes().all(|b| matches!(b, b'0' | b'.'));
    let ip = if ip == "0" { "" } else { ip };
    // 整数部を右から割り当てる
    let id: Vec<char> = ip.chars().collect();
    let mut slot: HashMap<usize, String> = HashMap::new();
    let k = ints.len();
    for (j, i) in ints.iter().enumerate() {
        let from_right = k - 1 - j;
        let mut w = String::new();
        let put = |pos: usize, w: &mut String| {
            // pos は右からの位置
            if pos < id.len() {
                w.push(id[id.len() - 1 - pos]);
            } else {
                match toks[*i] {
                    T::Dig('0') => w.push('0'),
                    T::Dig('?') => w.push(' '),
                    _ => return,
                }
            }
            if thousands && pos > 0 && pos.is_multiple_of(3) {
                w.push(if w.ends_with(' ') { ' ' } else { ',' });
            }
        };
        if j == 0 {
            for p in (k..id.len().max(k)).rev() {
                put(p, &mut w);
            }
        }
        put(from_right, &mut w);
        slot.insert(*i, w);
    }
    let dc: Vec<char> = dp.chars().collect();
    let mut keep = dc.len();
    while keep > 0 && dc[keep - 1] == '0' && !matches!(toks[decs[keep - 1]], T::Dig('0')) {
        keep -= 1;
    }
    for (j, i) in decs.iter().enumerate() {
        let w = if j < keep {
            dc[j].to_string()
        } else if matches!(toks[*i], T::Dig('?')) {
            " ".into()
        } else {
            String::new()
        };
        slot.insert(*i, w);
    }
    let mut neg = n < 0.0 && !zero;
    let mut exp_done = false;
    for (i, t) in toks.iter().enumerate() {
        if neg && !matches!(t, T::Star(_) | T::Skip(_)) {
            // 負号は先頭に付ける
            o.text.push('-');
            neg = false;
        }
        match t {
            T::Dig(_) if i < mend => o.text.push_str(&slot[&i]),
            T::Dig(_) if !exp_done => {
                let w = digs.iter().filter(|x| **x > mend).count();
                o.text.push_str(&format!("{:0w$}", ex.abs()));
                exp_done = true;
            }
            T::Point => {
                if ints.is_empty() && !id.is_empty() {
                    o.text.push_str(ip);
                }
                o.text.push('.');
            }
            T::Exp(plus) => {
                o.text.push('E');
                if ex < 0 {
                    o.text.push('-');
                } else if *plus {
                    o.text.push('+');
                }
            }
            T::Lit(l) => o.text.push_str(l),
            T::Skip(_) => o.text.push(' '),
            T::Star(c) => o.fill = Some((o.text.len(), *c)),
            T::Pct => o.text.push('%'),
            T::Slash => o.text.push('/'),
            _ => {}
        }
    }
    o
}

/// 連分数で分母が max 以下の最良近似を求める。
pub fn approx(x: f64, max: i64) -> (i64, i64) {
    let mut best = (x.round() as i64, 1i64);
    let mut err = (x - best.0 as f64).abs();
    for d in 2..=max {
        let n = (x * d as f64).round();
        let e = (x - n / d as f64).abs();
        if e < err - 1e-12 {
            err = e;
            best = (n as i64, d);
            if e < 1e-11 {
                break;
            }
        }
    }
    best
}

fn fraction(n: f64, toks: &[T], sl: usize) -> Option<Out> {
    let num_start = toks[..sl].iter().rposition(|t| !matches!(t, T::Dig(_))).map_or(0, |i| i + 1);
    let whole: Vec<usize> = (0..num_start).filter(|i| matches!(toks[*i], T::Dig(_))).collect();
    let nw = sl - num_start;
    if nw == 0 {
        return None;
    }
    let mut den_end = sl + 1;
    let mut fixed_den = String::new();
    let mut dw = 0;
    while den_end < toks.len() {
        match &toks[den_end] {
            T::Dig(c) => {
                dw += 1;
                if *c == '0' && !fixed_den.is_empty() {
                    fixed_den.push('0');
                }
            }
            T::Lit(l) if l.chars().all(|c| c.is_ascii_digit()) => {
                fixed_den.push_str(l);
                dw += l.len();
            }
            _ => break,
        }
        den_end += 1;
    }
    let a = n.abs();
    let (w, f) = if whole.is_empty() { (0.0, a) } else { (a.floor(), a.fract()) };
    let (mut nn, dd) = match fixed_den.parse::<i64>() {
        Ok(d) if d > 0 => ((f * d as f64).round() as i64, d),
        _ => approx(f, 10i64.pow(dw.clamp(1, 4) as u32) - 1),
    };
    let mut w = w as i64;
    if !whole.is_empty() && nn == dd {
        w += 1;
        nn = 0;
    }
    let mut o = Out::default();
    if n < 0.0 {
        o.text.push('-');
    }
    let hide = nn == 0 && !whole.is_empty();
    if !whole.is_empty() {
        if w != 0 || hide || matches!(toks[whole[0]], T::Dig('0')) {
            o.text.push_str(&w.to_string());
        }
        for t in &toks[*whole.last().unwrap() + 1..num_start] {
            if let T::Lit(l) = t {
                o.text.push_str(l);
            }
        }
    }
    if hide {
        o.text.push_str(&" ".repeat(nw + 1 + dw));
    } else {
        o.text.push_str(&format!("{nn:>nw$}/{dd:<dw$}"));
    }
    for t in &toks[den_end..] {
        if let T::Lit(l) = t {
            o.text.push_str(l);
        }
    }
    Some(o)
}

// ───────── 入力の解釈 ─────────
fn half(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '！'..='～' => char::from_u32(c as u32 - 0xFEE0).unwrap(),
            '　' => ' ',
            '￥' | '\\' => '¥',
            c => c,
        })
        .collect()
}
pub fn this_year() -> i64 {
    ymd(crate::now_serial()).0
}

/// 文字列を数値・日付・時刻として解釈し、(値, 自動で付く表示形式) を返す。
pub fn parse_number(s: &str) -> Option<(f64, Option<&'static str>)> {
    let t = s.trim();
    let b = t.as_bytes();
    if b.is_empty() || t.len() > 64 {
        return None;
    }
    // よくある形を先に片付ける
    if (b[0].is_ascii_digit() || matches!(b[0], b'-' | b'+' | b'.')) && b.iter().all(|c| c.is_ascii_digit() || matches!(c, b'.' | b'-' | b'+' | b'e' | b'E')) {
        if let Some(n) = parse15(t) {
            let sci = b.iter().any(|c| matches!(c, b'e' | b'E'));
            return n.is_finite().then_some((n, if sci { Some("0.00E+00") } else { None }));
        }
    }
    let h;
    let t = if t.is_ascii() && !t.contains('\\') {
        t
    } else {
        h = half(t);
        h.trim()
    };
    if !t.chars().any(|c| c.is_ascii_digit()) {
        return None;
    }
    if let Some(x) = parse_plain(t) {
        return Some(x);
    }
    parse_datetime(t)
}

fn parse_plain(t: &str) -> Option<(f64, Option<&'static str>)> {
    let mut t = t;
    let mut neg = false;
    if t.starts_with('(') && t.ends_with(')') {
        neg = true;
        t = t[1..t.len() - 1].trim();
    }
    let mut cur = None;
    for _ in 0..2 {
        if let Some(r) = t.strip_prefix('-') {
            if neg {
                return None;
            }
            neg = true;
            t = r.trim_start();
        } else if let Some(r) = t.strip_prefix('+') {
            t = r;
        }
        for (p, k) in [('¥', 1), ('$', 2), ('€', 3)] {
            if let Some(r) = t.strip_prefix(p) {
                cur = Some(k);
                t = r.trim_start();
            }
        }
    }
    let mut pct = false;
    if let Some(r) = t.strip_suffix('%') {
        pct = true;
        t = r.trim_end();
    }
    if let Some(r) = t.strip_suffix('円') {
        cur = Some(1);
        t = r.trim_end();
    }
    // 帯分数 1 1/2
    if let Some((w, f)) = t.split_once(' ') {
        if let Some((a, b)) = f.split_once('/') {
            let (w, a, b): (f64, f64, f64) = (w.parse().ok()?, a.trim().parse().ok()?, b.trim().parse().ok()?);
            if b == 0.0 {
                return None;
            }
            let v = w + a / b;
            return Some((if neg { -v } else { v }, Some(if b < 10.0 { "# ?/?" } else { "# ??/??" })));
        }
        return None;
    }
    let comma = t.contains(',');
    let clean;
    let t2 = if comma {
        let (ip, _) = t.split_once('.').unwrap_or((t, ""));
        let g: Vec<&str> = ip.split(',').collect();
        if g[0].is_empty() || g[0].len() > 3 || g[1..].iter().any(|x| x.len() != 3) || t[ip.len()..].contains(',') {
            return None;
        }
        clean = t.replace(',', "");
        &clean
    } else {
        t
    };
    if !t2.starts_with(|c: char| c.is_ascii_digit() || c == '.') || !t2.bytes().all(|c| c.is_ascii_digit() || matches!(c, b'.' | b'e' | b'E' | b'+' | b'-')) {
        return None;
    }
    let mut n = parse15(t2)?;
    if !n.is_finite() {
        return None;
    }
    if neg {
        n = -n;
    }
    let dec = t2.contains('.');
    let f = if pct {
        n /= 100.0;
        Some(if dec { "0.00%" } else { "0%" })
    } else {
        match cur {
            Some(1) => Some(if dec { "\"¥\"#,##0.00" } else { "\"¥\"#,##0" }),
            Some(2) => Some(if dec { "\"$\"#,##0.00" } else { "\"$\"#,##0" }),
            Some(_) => Some(if dec { "\"€\"#,##0.00" } else { "\"€\"#,##0" }),
            None if comma => Some(if dec { "#,##0.00" } else { "#,##0" }),
            None if t2.contains(['e', 'E']) => Some("0.00E+00"),
            None => None,
        }
    };
    Some((n, f))
}

fn parse_time(t: &str) -> Option<(f64, &'static str)> {
    let u = t.trim().to_uppercase();
    let (mut u, mut ap) = (u.as_str(), 0);
    for (p, k) in [("AM", 1), ("PM", 2), ("午前", 1), ("午後", 2)] {
        if let Some(r) = u.strip_suffix(p).or_else(|| u.strip_prefix(p)) {
            ap = k;
            u = r.trim();
        }
    }
    let jp = u.contains('時');
    let w = if jp { u.replace(['時', '分'], ":").replace('秒', "") } else { u.to_string() };
    let w = if jp { w.trim_end_matches(':') } else { &w };
    let p: Vec<&str> = w.split(':').collect();
    if p.len() > 3 || (p.len() == 1 && ap == 0 && !jp) {
        return None;
    }
    let v = |i: usize| -> Option<f64> {
        match p.get(i) {
            None => Some(0.0),
            Some(x) if !x.is_empty() && x.bytes().all(|c| c.is_ascii_digit() || (c == b'.' && i == p.len() - 1 && i > 0)) => x.parse().ok(),
            _ => None,
        }
    };
    let (mut h, m, s) = (v(0)?, v(1)?, v(2)?);
    if m >= 60.0 || s >= 60.0 || h > 9999.0 || (ap > 0 && h > 12.0) {
        return None;
    }
    if ap == 1 && h == 12.0 {
        h = 0.0;
    }
    if ap == 2 && h < 12.0 {
        h += 12.0;
    }
    let f = if ap > 0 {
        "h:mm AM/PM"
    } else if h >= 24.0 {
        "[h]:mm:ss"
    } else if p.len() == 3 {
        "h:mm:ss"
    } else {
        "h:mm"
    };
    Some(((h * 3600.0 + m * 60.0 + s) / 86400.0, f))
}

fn parse_date(t: &str) -> Option<(f64, &'static str)> {
    let t = t.trim();
    let mk = |y: i64, m: i64, d: i64| -> Option<f64> {
        let y = match y {
            0..=29 => y + 2000,
            30..=99 => y + 1900,
            _ => y,
        };
        ((1900..=9999).contains(&y) && (1..=12).contains(&m) && d >= 1 && d <= month_days(y, m)).then(|| serial(y, m, d))
    };
    // 和暦
    for (n, r, b) in [("令和", 'R', 2018), ("平成", 'H', 1988), ("昭和", 'S', 1925), ("大正", 'T', 1911), ("明治", 'M', 1867)] {
        let rest = t.strip_prefix(n).or_else(|| {
            let mut c = t.chars();
            (c.next()?.to_ascii_uppercase() == r && c.next()?.is_ascii_digit()).then(|| &t[1..])
        });
        if let Some(x) = rest {
            let x = x.replace("元年", "1年").replace(['年', '月', '.', '-'], "/").replace('日', "");
            let p: Vec<i64> = x.split('/').map(|x| x.trim().parse().ok()).collect::<Option<_>>()?;
            if p.len() == 3 {
                return Some((mk(p[0] + b, p[1], p[2])?, if n == &t[..n.len().min(t.len())] { "ggge\"年\"m\"月\"d\"日\"" } else { "[$-411]ge.m.d" }));
            }
            return None;
        }
    }
    if t.contains(['年', '月']) {
        let x = t.replace(['年', '月'], "/").replace('日', "");
        let p: Vec<i64> = x.trim_end_matches('/').split('/').map(|x| x.trim().parse().ok()).collect::<Option<_>>()?;
        return match (p.len(), t.contains('年')) {
            (3, true) => Some((mk(p[0], p[1], p[2])?, "yyyy\"年\"m\"月\"d\"日\"")),
            (2, true) => Some((mk(p[0], p[1], 1)?, "yyyy\"年\"m\"月\"")),
            (2, false) => Some((mk(this_year(), p[0], p[1])?, "m\"月\"d\"日\"")),
            _ => None,
        };
    }
    // 英語の月名 1-Jan-2024 / Jan 5, 2024
    let up = t.to_uppercase();
    const M: [&str; 12] = ["JAN", "FEB", "MAR", "APR", "MAY", "JUN", "JUL", "AUG", "SEP", "OCT", "NOV", "DEC"];
    if up.bytes().any(|c| c.is_ascii_alphabetic()) {
        let w: Vec<&str> = up.split(['-', ' ', ',', '/']).filter(|x| !x.is_empty()).collect();
        let mi = w.iter().position(|x| x.len() >= 3 && M.contains(&x.get(..3).unwrap_or("")) && x.bytes().all(|c| c.is_ascii_alphabetic()))?;
        let m = M.iter().position(|x| *x == &w[mi][..3])? as i64 + 1;
        let n: Vec<i64> = w.iter().enumerate().filter(|(i, _)| *i != mi).map(|(_, x)| x.parse().ok()).collect::<Option<_>>()?;
        return match n.len() {
            2 => Some((mk(n[1], m, n[0])?, "d-mmm-yy")),
            1 if n[0] > 31 => Some((mk(n[0], m, 1)?, "mmm-yy")),
            1 => Some((mk(this_year(), m, n[0])?, "d-mmm")),
            _ => None,
        };
    }
    let sep = if t.contains('/') { '/' } else { '-' };
    let p: Vec<&str> = t.split(sep).collect();
    if p.iter().any(|x| x.is_empty() || x.len() > 4 || !x.bytes().all(|c| c.is_ascii_digit())) {
        return None;
    }
    let p: Vec<i64> = p.iter().map(|x| x.parse().unwrap()).collect();
    match p.len() {
        3 => Some((mk(p[0], p[1], p[2]).or_else(|| if p[2] > 31 { mk(p[2], p[0], p[1]) } else { None })?, "yyyy/m/d")),
        2 if p[0] > 31 => Some((mk(p[0], p[1], 1)?, "yyyy/m")),
        2 => mk(this_year(), p[0], p[1]).map(|s| (s, "m\"月\"d\"日\"")).or_else(|| if p[1] > 31 { mk(p[1], p[0], 1).map(|s| (s, "mmm-yy")) } else { None }),
        _ => None,
    }
}

fn parse_datetime(t: &str) -> Option<(f64, Option<&'static str>)> {
    if let Some((v, f)) = parse_time(t) {
        return Some((v, Some(f)));
    }
    if let Some((v, f)) = parse_date(t) {
        return Some((v, Some(f)));
    }
    for (i, _) in t.match_indices([' ', 'T']) {
        if let (Some((d, _)), Some((h, _))) = (parse_date(&t[..i]), parse_time(t[i + 1..].trim_end_matches('Z'))) {
            return Some((d + h, Some("yyyy/m/d h:mm")));
        }
    }
    None
}
