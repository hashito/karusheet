use super::regex::Regex;
use super::*;
use crate::eval::like;
use crate::numfmt;

/// Excel の文字数は UTF-16 単位
fn u16v(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}
fn from16(v: &[u16]) -> String {
    String::from_utf16_lossy(v)
}
/// 日本語環境でのバイト数（全角=2）
pub fn width(c: char) -> usize {
    if (c as u32) < 0x80 || ('\u{FF61}'..='\u{FF9F}').contains(&c) {
        1
    } else {
        2
    }
}
fn bytes_mid(s: &str, st: usize, n: usize) -> String {
    let mut p = 0;
    let mut o = String::new();
    for c in s.chars() {
        let w = width(c);
        if p >= st && p + w <= st + n {
            o.push(c);
        } else if p < st + n && p + w > st {
            o.push(' '); // 全角の片割れ
        }
        p += w;
    }
    o
}
fn lenb(s: &str) -> usize {
    s.chars().map(width).sum()
}
fn find(t: &str, s: &str, st: f64, wild: bool) -> Result<usize, Er> {
    ensure(st >= 1.0, Er::Value)?;
    let h = u16v(s);
    let i0 = st as usize - 1;
    ensure(i0 <= h.len(), Er::Value)?;
    if !wild {
        let n = u16v(t);
        if n.is_empty() {
            return Ok(i0 + 1);
        }
        return h[i0..].windows(n.len()).position(|w| w == n).map(|p| p + i0 + 1).ok_or(Er::Value);
    }
    let pat = format!("{}*", t);
    (i0..=h.len()).find(|i| like(&pat, &from16(&h[*i..]))).map(|p| p + 1).ok_or(Er::Value)
}
fn proper(s: &str) -> String {
    let mut up = true;
    let mut o = String::new();
    for c in s.chars() {
        if up {
            o.extend(c.to_uppercase());
        } else {
            o.extend(c.to_lowercase());
        }
        up = !c.is_alphabetic();
    }
    o
}
const KH: &str = "ｱｲｳｴｵｶｷｸｹｺｻｼｽｾｿﾀﾁﾂﾃﾄﾅﾆﾇﾈﾉﾊﾋﾌﾍﾎﾏﾐﾑﾒﾓﾔﾕﾖﾗﾘﾙﾚﾛﾜｦﾝｧｨｩｪｫｯｬｭｮｰ｡｢｣､･ﾞﾟ";
const KF: &str = "アイウエオカキクケコサシスセソタチツテトナニヌネノハヒフヘホマミムメモヤユヨラリルレロワヲンァィゥェォッャュョー。「」、・゛゜";
const DK: &str = "ｶガｷギｸグｹゲｺゴｻザｼジｽズｾゼｿゾﾀダﾁヂﾂヅﾃデﾄドﾊバﾋビﾌブﾍベﾎボｳヴ";
const HK: &str = "ﾊパﾋピﾌプﾍペﾎポ";
pub fn to_wide(s: &str) -> String {
    let c: Vec<char> = s.chars().collect();
    let mut o = String::new();
    let mut i = 0;
    while i < c.len() {
        let x = c[i];
        let t = match c.get(i + 1) {
            Some('ﾞ') => DK,
            Some('ﾟ') => HK,
            _ => "",
        };
        if let Some(p) = t.chars().step_by(2).position(|k| k == x) {
            o.push(t.chars().nth(p * 2 + 1).unwrap());
            i += 2;
            continue;
        }
        o.push(match x {
            ' ' => '　',
            '\\' => '￥',
            '!'..='~' => char::from_u32(x as u32 + 0xFEE0).unwrap(),
            _ => KH.chars().position(|k| k == x).and_then(|p| KF.chars().nth(p)).unwrap_or(x),
        });
        i += 1;
    }
    o
}
pub fn to_narrow(s: &str) -> String {
    let mut o = String::new();
    for x in s.chars() {
        match x {
            '　' => o.push(' '),
            '￥' => o.push('\\'),
            '！'..='～' => o.push(char::from_u32(x as u32 - 0xFEE0).unwrap()),
            _ => {
                if let Some(p) = KF.chars().position(|k| k == x) {
                    o.extend(KH.chars().nth(p));
                } else if let Some(p) = DK.chars().skip(1).step_by(2).position(|k| k == x) {
                    o.extend([DK.chars().nth(p * 2).unwrap(), 'ﾞ']);
                } else if let Some(p) = HK.chars().skip(1).step_by(2).position(|k| k == x) {
                    o.extend([HK.chars().nth(p * 2).unwrap(), 'ﾟ']);
                } else {
                    o.push(x);
                }
            }
        }
    }
    o
}
fn baht(n: f64) -> String {
    const D: [&str; 10] = ["ศูนย์", "หนึ่ง", "สอง", "สาม", "สี่", "ห้า", "หก", "เจ็ด", "แปด", "เก้า"];
    const U: [&str; 6] = ["", "สิบ", "ร้อย", "พัน", "หมื่น", "แสน"];
    fn rd(n: u64) -> String {
        if n >= 1_000_000 {
            return rd(n / 1_000_000) + "ล้าน" + &if !n.is_multiple_of(1_000_000) { rd(n % 1_000_000) } else { String::new() };
        }
        let s = n.to_string();
        let l = s.len();
        let mut o = String::new();
        for (i, c) in s.bytes().enumerate() {
            let (d, p) = ((c - 48) as usize, l - 1 - i);
            if d == 0 {
                continue;
            }
            o += match (d, p) {
                (1, 1) => "",
                (2, 1) => "ยี่",
                (1, 0) if l > 1 => "เอ็ด",
                _ => D[d],
            };
            o += U[p];
        }
        o
    }
    let t = (n.abs() * 100.0).round() as u64;
    let (b, s) = (t / 100, t % 100);
    let mut o = if n < 0.0 { "ลบ".to_string() } else { String::new() };
    if b > 0 || s == 0 {
        o += &(if b == 0 { D[0].into() } else { rd(b) } + "บาท");
    }
    o += &(if s == 0 { "ถ้วน".into() } else { rd(s) + "สตางค์" });
    o
}
fn fixed(n: f64, d: i32, comma: bool) -> String {
    let x = super::math::round_to(n, d, 0);
    let f = if comma { "#,##0" } else { "0" };
    let f = if d > 0 { format!("{f}.{}", "0".repeat(d.min(127) as usize)) } else { f.into() };
    numfmt::format_num(x, &f).text
}
/// 区切り文字の引数（1つでも配列でも）
fn delims(c: &Ctx, v: &Value) -> Result<Vec<String>, Er> {
    if matches!(v, Value::Missing) {
        return Ok(vec![]);
    }
    c.arr(v)?.data.iter().map(|x| x.text().map(|s| s.to_string())).collect()
}
/// 区切りの位置（開始,終了）を左から全部
fn split_pos(s: &[char], ds: &[String], ic: bool) -> Vec<(usize, usize)> {
    let lo = |c: char| if ic { c.to_lowercase().next().unwrap_or(c) } else { c };
    let ds: Vec<Vec<char>> = ds.iter().map(|d| d.chars().map(lo).collect()).collect();
    let s: Vec<char> = s.iter().map(|c| lo(*c)).collect();
    let mut v = vec![];
    let mut i = 0;
    while i < s.len() {
        match ds.iter().filter(|d| !d.is_empty() && s[i..].starts_with(d)).map(|d| d.len()).max() {
            Some(l) => {
                v.push((i, i + l));
                i += l;
            }
            None => i += 1,
        }
    }
    v
}
fn before_after(c: &Ctx, a: &[Value], after: bool) -> R {
    let s: Vec<char> = a.s(0).chars().collect();
    let n = a.nd(2, 1.0) as i64;
    ensure(n != 0, Er::Value)?;
    let ds = delims(c, &a[1])?;
    let mut p = split_pos(&s, &ds, a.n(3) != 0.0);
    if ds.iter().any(|d| d.is_empty()) {
        p = if (n > 0) != after { vec![(0, 0)] } else { vec![(0, 0), (s.len(), s.len())] };
        let e = if n > 0 { 0 } else { s.len() };
        p.retain(|x| x.0 == e);
        if p.is_empty() {
            p.push((e, e));
        }
    }
    if a.n(4) != 0.0 {
        if n > 0 {
            p.push((s.len(), s.len()));
        } else {
            p.insert(0, (0, 0));
        }
    }
    let k = if n > 0 { n - 1 } else { p.len() as i64 + n };
    match p.get(k.max(-1) as usize) {
        Some((x, y)) if k >= 0 => ok(if after { s[*y..].iter().collect::<String>() } else { s[..*x].iter().collect() }),
        _ if a.has(5) => Ok(c.deref(a.v(5))),
        _ => Err(Er::NA),
    }
}
fn textsplit(c: &Ctx, a: &[Value]) -> R {
    let s: Vec<char> = a.s(0).chars().collect();
    let (cd, rd) = (delims(c, &a[1])?, if a.has(2) { delims(c, &a[2])? } else { vec![] });
    ensure(!(cd.iter().all(|d| d.is_empty()) && rd.iter().all(|d| d.is_empty())), Er::Value)?;
    let (skip, ic) = (a.b(3), a.n(4) != 0.0);
    let cut = |s: &[char], d: &[String]| -> Vec<Vec<char>> {
        let mut v = vec![];
        let mut i = 0;
        for (x, y) in split_pos(s, d, ic) {
            v.push(s[i..x].to_vec());
            i = y;
        }
        v.push(s[i..].to_vec());
        if skip {
            v.retain(|x| !x.is_empty());
        }
        v
    };
    let rows: Vec<Vec<Vec<char>>> = cut(&s, &rd).iter().map(|r| cut(r, &cd)).collect();
    let w = rows.iter().map(|r| r.len()).max().unwrap_or(0);
    let pad = if a.has(5) { c.deref(a.v(5)) } else { Value::Err(Er::NA) };
    ok(Arr::from_rows(
        rows.into_iter()
            .map(|r| {
                let mut r: Vec<Value> = r.into_iter().map(|x| x.into_iter().collect::<String>().into()).collect();
                r.resize(w, pad.clone());
                r
            })
            .collect(),
    ))
}
fn strict(v: &Value, f: bool) -> String {
    match v {
        Value::Str(s) if f => format!("\"{}\"", s.replace('"', "\"\"")),
        v => v.show(),
    }
}
fn re(a: &[Value], i: usize, ci: usize) -> Result<Regex, Er> {
    Regex::new(&a.s(i), a.n(ci) != 0.0).ok_or(Er::Value)
}
fn joined(c: &Ctx, a: &[Value], sep: &[String], skip: bool) -> R {
    let mut o = String::new();
    let mut k = 0;
    for x in a {
        let arr = c.arr(x)?;
        for v in &arr.data {
            let t = v.text()?;
            if skip && t.is_empty() {
                continue;
            }
            if k > 0 && !sep.is_empty() {
                o.push_str(&sep[(k - 1) % sep.len()]);
            }
            o.push_str(&t);
            k += 1;
        }
        ensure(o.encode_utf16().count() <= 32767, Er::Value)?;
    }
    ok(o)
}
/// シフトJIS の1文字（CODE / CHAR 用）。Windows の変換表を使う
fn sjis(c: char) -> Option<u32> {
    if c.is_ascii() {
        return Some(c as u32);
    }
    crate::platform::to_sjis(c)
}

pub const T: &[Row] = &[
    ("LEN", "文字列", "s", |_, a| ok(a.s(0).encode_utf16().count() as f64)),
    ("LENB", "文字列", "s", |_, a| ok(lenb(&a.s(0)) as f64)),
    ("LEFT", "文字列,[文字数]", "sn", |_, a| {
        ensure(a.nd(1, 1.0) >= 0.0, Er::Value)?;
        let v = u16v(&a.s(0));
        ok(from16(&v[..(a.nz(1, 1.0) as usize).min(v.len())]))
    }),
    ("RIGHT", "文字列,[文字数]", "sn", |_, a| {
        ensure(a.nd(1, 1.0) >= 0.0, Er::Value)?;
        let v = u16v(&a.s(0));
        ok(from16(&v[v.len() - (a.nz(1, 1.0) as usize).min(v.len())..]))
    }),
    ("MID", "文字列,開始位置,文字数", "snn", |_, a| {
        ensure(a.n(1) >= 1.0 && a.n(2) >= 0.0, Er::Value)?;
        let v = u16v(&a.s(0));
        let s = (a.n(1) as usize - 1).min(v.len());
        ok(from16(&v[s..(s + a.n(2) as usize).min(v.len())]))
    }),
    ("LEFTB", "文字列,[バイト数]", "sn", |_, a| ok(bytes_mid(&a.s(0), 0, a.nz(1, 1.0).max(0.0) as usize))),
    ("RIGHTB", "文字列,[バイト数]", "sn", |_, a| {
        let s = a.s(0);
        let (l, n) = (lenb(&s), a.nz(1, 1.0).max(0.0) as usize);
        ok(bytes_mid(&s, l.saturating_sub(n), n))
    }),
    ("MIDB", "文字列,開始位置,バイト数", "snn", |_, a| {
        ensure(a.n(1) >= 1.0 && a.n(2) >= 0.0, Er::Value)?;
        ok(bytes_mid(&a.s(0), a.n(1) as usize - 1, a.n(2) as usize))
    }),
    ("UPPER", "文字列", "s", |_, a| ok(a.s(0).to_uppercase())),
    ("LOWER", "文字列", "s", |_, a| ok(a.s(0).to_lowercase())),
    ("PROPER", "文字列", "s", |_, a| ok(proper(&a.s(0)))),
    ("TRIM", "文字列", "s", |_, a| ok(a.s(0).split([' ', '　']).filter(|x| !x.is_empty()).collect::<Vec<_>>().join(" "))),
    ("CLEAN", "文字列", "s", |_, a| ok(a.s(0).chars().filter(|c| *c as u32 >= 32).collect::<String>())),
    ("CONCAT", "文字列1,[文字列2],...", "r*", |c, a| joined(c, a, &[], false)),
    ("CONCATENATE", "文字列1,[文字列2],...", "s*", |_, a| ok(a.iter().map(|x| x.show()).collect::<String>())),
    ("TEXTJOIN", "区切り文字,空を無視,文字列1,...", "rbr*", |c, a| {
        let d = delims(c, &a[0])?;
        joined(c, &a[2..], &d, a.b(1))
    }),
    ("EXACT", "文字列1,文字列2", "ss", |_, a| ok(a.s(0) == a.s(1))),
    ("FIND", "検索文字列,対象,[開始位置]", "ssn", |_, a| ok(find(&a.s(0), &a.s(1), a.nd(2, 1.0), false)? as f64)),
    ("SEARCH", "検索文字列,対象,[開始位置]", "ssn", |_, a| ok(find(&a.s(0), &a.s(1), a.nd(2, 1.0), true)? as f64)),
    ("FINDB", "検索文字列,対象,[開始位置]", "ssn", |_, a| findb(a, false)),
    ("SEARCHB", "検索文字列,対象,[開始位置]", "ssn", |_, a| findb(a, true)),
    ("REPLACE", "文字列,開始位置,文字数,置換文字列", "snns", |_, a| {
        ensure(a.n(1) >= 1.0 && a.n(2) >= 0.0, Er::Value)?;
        let v = u16v(&a.s(0));
        let s = (a.n(1) as usize - 1).min(v.len());
        let e = (s + a.n(2) as usize).min(v.len());
        ok(from16(&v[..s]) + &a.s(3) + &from16(&v[e..]))
    }),
    ("REPLACEB", "文字列,開始位置,バイト数,置換文字列", "snns", |_, a| {
        ensure(a.n(1) >= 1.0 && a.n(2) >= 0.0, Er::Value)?;
        let (s, p, n) = (a.s(0), a.n(1) as usize - 1, a.n(2) as usize);
        ok(bytes_mid(&s, 0, p) + &a.s(3) + &bytes_mid(&s, p + n, lenb(&s)))
    }),
    ("SUBSTITUTE", "文字列,検索文字列,置換文字列,[置換対象]", "sssn", |_, a| {
        let (s, o, n) = (a.s(0), a.s(1), a.s(2));
        if o.is_empty() {
            return ok(&*s);
        }
        if !a.has(3) {
            return ok(s.replace(&*o, &n));
        }
        ensure(a.n(3) >= 1.0, Er::Value)?;
        match s.match_indices(&*o).nth(a.n(3) as usize - 1) {
            Some((i, _)) => ok(format!("{}{n}{}", &s[..i], &s[i + o.len()..])),
            None => ok(&*s),
        }
    }),
    ("REPT", "文字列,繰り返し回数", "sn", |_, a| {
        let n = a.n(1);
        ensure(n >= 0.0 && a.s(0).len() as f64 * n.trunc() <= 100_000.0, Er::Value)?;
        ok(a.s(0).repeat(n as usize))
    }),
    ("CHAR", "数値", "n", |_, a| {
        let n = a.n(0) as u32;
        ensure(n >= 1, Er::Value)?;
        if n < 128 {
            return ok((n as u8 as char).to_string());
        }
        ok(crate::platform::from_sjis(n).ok_or(Er::Value)?.to_string())
    }),
    ("CODE", "文字列", "s", |_, a| ok(sjis(a.s(0).chars().next().ok_or(Er::Value)?).unwrap_or(63) as f64)),
    ("UNICHAR", "数値", "n", |_, a| {
        ensure(a.n(0) >= 1.0, Er::Value)?;
        ok(char::from_u32(a.n(0) as u32).ok_or(Er::Value)?.to_string())
    }),
    ("UNICODE", "文字列", "s", |_, a| ok(a.s(0).chars().next().ok_or(Er::Value)? as u32 as f64)),
    ("VALUE", "文字列", "e", |_, a| ok(a[0].num()?)),
    ("NUMBERVALUE", "文字列,[小数点記号],[桁区切り記号]", "sss", |_, a| {
        let d = a.s(1).chars().next().unwrap_or('.');
        let g = a.s(2).chars().next().unwrap_or(',');
        let t: String = a.s(0).chars().filter(|c| !c.is_whitespace()).collect();
        let (b, p) = (t.trim_end_matches('%'), t.len() - t.trim_end_matches('%').len());
        if b.is_empty() {
            return ok(0.0);
        }
        let (i, f) = b.split_once(d).map_or((b, None), |(i, f)| (i, Some(f)));
        ensure(f.is_none_or(|f| !f.contains([g, d])), Er::Value)?;
        let t = i.replace(g, "") + &f.map_or(String::new(), |f| format!(".{f}"));
        ok(t.parse::<f64>().map_err(|_| Er::Value)? / 100f64.powi(p as i32))
    }),
    ("TEXT", "値,表示形式", "es", |_, a| {
        let f = a.s(1);
        let v = match &a[0] {
            Value::Str(s) => numfmt::parse_number(s).map_or(a.v(0), |x| Value::Num(x.0)),
            Value::Empty | Value::Missing => Value::Num(0.0),
            v => v.clone(),
        };
        if f.is_empty() {
            return ok("");
        }
        if let Value::Num(n) = v {
            if n < 0.0 && numfmt::is_date(&f) && !f.contains('[') {
                return Err(Er::Value);
            }
        }
        ok(numfmt::format(&v, &f).text)
    }),
    ("FIXED", "数値,[桁数],[桁区切りなし]", "nnb", |_, a| ok(fixed(a.n(0), a.nd(1, 2.0) as i32, !a.b(2)))),
    ("DOLLAR", "数値,[桁数]", "nn", |_, a| {
        let s = fixed(a.n(0).abs(), a.nd(1, 2.0) as i32, true);
        ok(if a.n(0) < 0.0 { format!("($ {s})").replace("$ ", "$") } else { format!("${s}") })
    }),
    ("YEN", "数値,[桁数]", "nn", |_, a| {
        let s = fixed(a.n(0).abs(), a.nd(1, 0.0) as i32, true);
        ok(if a.n(0) < 0.0 { format!("¥-{s}") } else { format!("¥{s}") })
    }),
    ("FORMATNUMBER", "数値,[桁数],[桁区切り]", "nnb", |_, a| ok(fixed(a.n(0), a.nd(1, 2.0) as i32, a.bd(2, true)))),
    ("T", "値", "r", |c, a| {
        let v = c.deref(a.v(0));
        let v = if let Value::Arr(x) = &v { x.data[0].clone() } else { v };
        match v {
            Value::Str(s) => Ok(Value::Str(s)),
            Value::Err(e) => Err(e),
            _ => ok(""),
        }
    }),
    ("ASC", "文字列", "s", |_, a| ok(to_narrow(&a.s(0)))),
    ("JIS", "文字列", "s", |_, a| ok(to_wide(&a.s(0)))),
    ("DBCS", "文字列", "s", |_, a| ok(to_wide(&a.s(0)))),
    ("PHONETIC", "参照", "r", |c, a| {
        let v = c.arr(&a[0])?;
        ok(v.data.iter().filter_map(|x| if let Value::Str(s) = x { Some(s.to_string()) } else { None }).collect::<String>())
    }),
    ("BAHTTEXT", "数値", "n", |_, a| ok(baht(a.n(0)))),
    ("NUMBERSTRING", "数値,書式", "nn", |_, a| {
        ensure((1.0..4.0).contains(&a.n(1)) && a.n(0) >= 0.0 && a.n(0) < 1e16, Er::Num)?;
        let k = a.n(1) as u8;
        let s = format!("{:.0}", a.n(0).trunc());
        ok(if k == 3 { numfmt::dbnum(&format!("000{s}"), 1, false)[9..].to_string() } else { numfmt::dbnum(&s, k, true) })
    }),
    ("TEXTBEFORE", "文字列,区切り,[何番目],[一致モード],[末尾一致],[見つからない場合]", "srnnnr", |c, a| before_after(c, a, false)),
    ("TEXTAFTER", "文字列,区切り,[何番目],[一致モード],[末尾一致],[見つからない場合]", "srnnnr", |c, a| before_after(c, a, true)),
    ("TEXTSPLIT", "文字列,列区切り,[行区切り],[空を無視],[一致モード],[代替値]", "srrbnr", textsplit),
    ("VALUETOTEXT", "値,[書式]", "vn", |_, a| ok(strict(&a[0], a.n(1) == 1.0))),
    ("ARRAYTOTEXT", "配列,[書式]", "rn", |c, a| {
        let v = c.arr(&a[0])?;
        let s = a.n(1) == 1.0;
        let sep = if s { (",", ";") } else { (", ", ", ") };
        let t = (0..v.rows).map(|r| v.row(r).iter().map(|x| strict(x, s)).collect::<Vec<_>>().join(sep.0)).collect::<Vec<_>>().join(sep.1);
        ok(if s { format!("{{{t}}}") } else { t })
    }),
    ("REGEXTEST", "文字列,パターン,[大文字小文字]", "ssn", |_, a| {
        let s: Vec<char> = a.s(0).chars().collect();
        ok(re(a, 1, 2)?.find(&s, 0).map_err(|_| Er::Calc)?.is_some())
    }),
    ("REGEXEXTRACT", "文字列,パターン,[戻り値モード],[大文字小文字]", "ssnn", |_, a| {
        let s: Vec<char> = a.s(0).chars().collect();
        let m = re(a, 1, 3)?.all(&s).map_err(|_| Er::Calc)?;
        ensure(!m.is_empty(), Er::NA)?;
        let t = |x: &Option<(usize, usize)>| Value::from(x.map_or(String::new(), |(p, q)| s[p..q].iter().collect()));
        match a.n(2) as i32 {
            0 => Ok(t(&m[0][0])),
            1 => ok(Arr::col_vec(m.iter().map(|c| t(&c[0])).collect())),
            2 => ok(Arr::from_rows(vec![m[0][if m[0].len() > 1 { 1 } else { 0 }..].iter().map(t).collect()])),
            _ => Err(Er::Value),
        }
    }),
    ("REGEXREPLACE", "文字列,パターン,置換,[何番目],[大文字小文字]", "sssnn", |_, a| {
        let s: Vec<char> = a.s(0).chars().collect();
        let m = re(a, 1, 4)?.all(&s).map_err(|_| Er::Calc)?;
        let k = a.n(3) as i64;
        let k = if k < 0 { m.len() as i64 + k + 1 } else { k };
        let rep: Vec<char> = a.s(2).chars().collect();
        let mut o = String::new();
        let mut i = 0;
        for (j, c) in m.iter().enumerate() {
            if a.n(3) != 0.0 && j as i64 + 1 != k {
                continue;
            }
            let (p, q) = c[0].unwrap();
            o.extend(&s[i..p]);
            let mut r = 0;
            while r < rep.len() {
                match (rep[r], rep.get(r + 1)) {
                    ('$', Some(d)) if d.is_ascii_digit() => {
                        if let Some((x, y)) = c.get(*d as usize - 48).copied().flatten() {
                            o.extend(&s[x..y]);
                        }
                        r += 1;
                    }
                    ('\\', Some('n')) => {
                        o.push('\n');
                        r += 1;
                    }
                    (ch, _) => o.push(ch),
                }
                r += 1;
            }
            i = q;
        }
        o.extend(&s[i.min(s.len())..]);
        ok(o)
    }),
];
fn findb(a: &[Value], wild: bool) -> R {
    let s = a.s(1);
    // バイト位置 → 文字位置に直してから探す
    let (mut b, mut st) = (1.0, 1.0);
    for c in s.chars() {
        if b >= a.nd(2, 1.0) {
            break;
        }
        b += width(c) as f64;
        st += c.len_utf16() as f64;
    }
    let p = find(&a.s(0), &s, st, wild)?;
    ok(lenb(&from16(&u16v(&s)[..p - 1])) as f64 + 1.0)
}

pub const WEB: &[Row] = &[
    ("ENCODEURL", "文字列", "s", |_, a| {
        let mut o = String::new();
        for b in a.s(0).bytes() {
            if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
                o.push(b as char);
            } else {
                o.push_str(&format!("%{b:02X}"));
            }
        }
        ok(o)
    }),
    ("FILTERXML", "xml,xpath", "ss", |_, a| {
        let x = crate::xml::parse(&a.s(0)).ok_or(Er::Value)?;
        let v = crate::xml::xpath(&x, &a.s(1)).ok_or(Er::Value)?;
        ensure(!v.is_empty(), Er::Value)?;
        ok(Arr::col_vec(v.into_iter().map(|s| numfmt::parse_number(&s).map_or(Value::from(s), |n| Value::Num(n.0))).collect()))
    }),
];
