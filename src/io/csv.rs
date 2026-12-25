//! CSV・TSV と、クリップボードの表形式テキスト。
use crate::book::Book;
use crate::platform;
use crate::value::*;

pub fn parse(t: &str, sep: char) -> Vec<Vec<String>> {
    let mut rows = vec![];
    let (mut row, mut cur) = (vec![], String::new());
    let mut it = t.chars().peekable();
    let (mut q, mut start) = (false, true);
    while let Some(c) = it.next() {
        if q {
            if c == '"' {
                if it.peek() == Some(&'"') {
                    it.next();
                    cur.push('"');
                } else {
                    q = false;
                }
            } else if c != '\r' {
                cur.push(c);
            }
            continue;
        }
        match c {
            '"' if start => q = true,
            c if c == sep => {
                row.push(std::mem::take(&mut cur));
                start = true;
                continue;
            }
            '\r' | '\n' => {
                if c == '\r' && it.peek() == Some(&'\n') {
                    it.next();
                }
                row.push(std::mem::take(&mut cur));
                rows.push(std::mem::take(&mut row));
                start = true;
                continue;
            }
            c => cur.push(c),
        }
        start = false;
    }
    if !cur.is_empty() || !row.is_empty() {
        row.push(cur);
        rows.push(row);
    }
    rows
}
pub fn decode(b: &[u8]) -> String {
    if let Some(r) = b.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        return String::from_utf8_lossy(r).into();
    }
    if b.starts_with(&[0xFF, 0xFE]) || b.starts_with(&[0xFE, 0xFF]) {
        let le = b[0] == 0xFF;
        let w: Vec<u16> = b[2..].chunks_exact(2).map(|c| if le { u16::from_le_bytes([c[0], c[1]]) } else { u16::from_be_bytes([c[0], c[1]]) }).collect();
        return String::from_utf16_lossy(&w);
    }
    match std::str::from_utf8(b) {
        Ok(s) => s.into(),
        Err(_) => platform::decode(b, platform::SJIS),
    }
}
pub fn load(b: &[u8], name: &str, tsv: bool) -> Book {
    let t = decode(b);
    let head = t.lines().next().unwrap_or("");
    let n = |c: char| head.matches(c).count();
    let sep = if tsv && n('\t') > 0 || n('\t') > n(',') {
        '\t'
    } else if n(';') > n(',') {
        ';'
    } else {
        ','
    };
    let mut k = Book::empty();
    k.add_sheet(if name.is_empty() { "Sheet1" } else { name }, 0);
    let rows = parse(&t, sep);
    if rows.len() > MAX_ROW as usize + 1 {
        k.lossy.push(crate::tf!("行数が上限を超えたため、{0} 行目以降", MAX_ROW + 2));
    }
    for (r, row) in rows.iter().take(MAX_ROW as usize + 1).enumerate() {
        for (c, x) in row.iter().take(MAX_COL as usize + 1).enumerate() {
            if !x.is_empty() && k.set_input(0, r as u32, c as u16, x).is_err() {
                let _ = k.set_input(0, r as u32, c as u16, &format!("'{x}"));
            }
        }
    }
    k.rebuild();
    k
}
pub fn quote(s: &str, sep: char) -> String {
    if s.contains([sep, '"', '\n', '\r']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.into()
    }
}
pub fn save(b: &Book, sep: char, sjis: bool) -> Vec<u8> {
    let s = b.cur();
    let mut o = String::new();
    if let Some((r2, c2)) = s.used_content() {
        for r in 0..=r2 {
            for c in 0..=c2 {
                if c > 0 {
                    o.push(sep);
                }
                o.push_str(&quote(&b.shown(s, r, c), sep));
            }
            o.push_str("\r\n");
        }
    }
    if sjis {
        return platform::encode(&o, platform::SJIS);
    }
    let mut v = vec![0xEF, 0xBB, 0xBF];
    v.extend(o.as_bytes());
    v
}
