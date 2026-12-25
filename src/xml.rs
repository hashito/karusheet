//! XML の読み取り（木構造にせず先頭から順に読む方式と、小さな文書用の木）。
use std::borrow::Cow;

pub struct Reader<'a> {
    s: &'a str,
    i: usize,
    pending: Option<&'a str>,
}
pub enum Ev<'a> {
    /// 要素名（接頭辞なし）, 属性の並び, 空要素か
    Open(&'a str, Attrs<'a>, bool),
    Close(&'a str),
    Text(Cow<'a, str>),
    Eof,
}
#[derive(Clone, Copy)]
pub struct Attrs<'a>(&'a str);
impl<'a> Attrs<'a> {
    pub fn iter(self) -> impl Iterator<Item = (&'a str, Cow<'a, str>)> {
        let mut r = self.0;
        std::iter::from_fn(move || {
            let e = r.find('=')?;
            let n = r[..e].trim();
            let rest = r[e + 1..].trim_start();
            let q = rest.chars().next().filter(|c| matches!(c, '"' | '\''))?;
            let z = rest[1..].find(q)?;
            r = &rest[z + 2..];
            Some((n, unesc(&rest[1..z + 1])))
        })
    }
    /// 接頭辞も含めた名前で探す
    pub fn get(self, n: &str) -> Option<Cow<'a, str>> {
        self.iter().find(|x| x.0 == n).map(|x| x.1)
    }
    pub fn num<T: std::str::FromStr>(self, n: &str) -> Option<T> {
        self.get(n)?.trim().parse().ok()
    }
    /// 省略時は d
    pub fn flag(self, n: &str, d: bool) -> bool {
        self.get(n).map_or(d, |v| v != "0" && v != "false")
    }
}
pub fn local(n: &str) -> &str {
    n.rsplit(':').next().unwrap_or(n)
}
pub fn unesc(s: &str) -> Cow<'_, str> {
    if !s.contains('&') {
        return Cow::Borrowed(s);
    }
    let mut o = String::with_capacity(s.len());
    let mut r = s;
    while let Some(i) = r.find('&') {
        o.push_str(&r[..i]);
        r = &r[i..];
        let Some(e) = r.bytes().take(12).position(|b| b == b';') else {
            o.push('&');
            r = &r[1..];
            continue;
        };
        match &r[1..e] {
            "amp" => o.push('&'),
            "lt" => o.push('<'),
            "gt" => o.push('>'),
            "quot" => o.push('"'),
            "apos" => o.push('\''),
            x => {
                let n = x.strip_prefix("#x").map(|h| u32::from_str_radix(h, 16).ok()).unwrap_or_else(|| x.strip_prefix('#').and_then(|d| d.parse().ok()));
                o.extend(n.and_then(char::from_u32));
            }
        }
        r = &r[e + 1..];
    }
    o.push_str(r);
    Cow::Owned(o)
}
pub fn esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 8);
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            '\r' => {}
            '\n' => o.push_str("&#10;"),
            '\t' => o.push_str("&#9;"),
            c if (c as u32) < 32 || c == '\u{FFFE}' || c == '\u{FFFF}' => {}
            c => o.push(c),
        }
    }
    o
}
impl<'a> Reader<'a> {
    pub fn new(s: &'a str) -> Reader<'a> {
        Reader { s, i: 0, pending: None }
    }
    pub fn next(&mut self) -> Ev<'a> {
        if let Some(n) = self.pending.take() {
            return Ev::Close(n);
        }
        loop {
            let r = &self.s[self.i..];
            if r.is_empty() {
                return Ev::Eof;
            }
            if !r.starts_with('<') {
                let e = r.find('<').unwrap_or(r.len());
                self.i += e;
                return Ev::Text(unesc(&r[..e]));
            }
            if r.starts_with("<?") {
                self.i += r.find("?>").map_or(r.len(), |e| e + 2);
            } else if r.starts_with("<!--") {
                self.i += r.find("-->").map_or(r.len(), |e| e + 3);
            } else if r.starts_with("<![CDATA[") {
                let e = r.find("]]>").unwrap_or(r.len());
                self.i += (e + 3).min(r.len());
                return Ev::Text(Cow::Borrowed(&r[9.min(e)..e]));
            } else if r.starts_with("<!") {
                self.i += r.find('>').map_or(r.len(), |e| e + 1);
            } else if r.starts_with("</") {
                let e = r.find('>').unwrap_or(r.len());
                self.i += (e + 1).min(r.len());
                return Ev::Close(local(r[2.min(e)..e].trim()));
            } else {
                // 属性値の中の > を飛ばす
                let b = r.as_bytes();
                let (mut e, mut q) = (1, 0u8);
                while e < b.len() && (q != 0 || b[e] != b'>') {
                    if q == 0 && (b[e] == b'"' || b[e] == b'\'') {
                        q = b[e];
                    } else if q == b[e] {
                        q = 0;
                    }
                    e += 1;
                }
                self.i += (e + 1).min(r.len());
                let t = &r[1..e];
                let (t, empty) = t.strip_suffix('/').map_or((t, false), |t| (t, true));
                let k = t.find(|c: char| c.is_whitespace()).unwrap_or(t.len());
                let n = local(&t[..k]);
                if empty {
                    self.pending = Some(n);
                }
                return Ev::Open(n, Attrs(&t[k..]), empty);
            }
        }
    }
    /// 今開いた要素を、子孫ごと木として読む
    pub fn node(&mut self, n: &str, a: Attrs) -> Node {
        let mk = |n: &str, a: Attrs| Node { name: n.into(), attrs: a.iter().filter(|x| !x.0.starts_with("xmlns")).map(|x| (x.0.to_string(), x.1.into_owned())).collect(), ..Default::default() };
        let mut st = vec![mk(n, a)];
        // 深すぎる入れ子は読み飛ばす（解放のときにスタックがあふれないように）
        let mut skip = 0usize;
        loop {
            match self.next() {
                Ev::Open(..) if st.len() >= 200 => skip += 1,
                Ev::Close(_) if skip > 0 => skip -= 1,
                Ev::Text(_) if skip > 0 => {}
                Ev::Open(n, a, _) => st.push(mk(n, a)),
                Ev::Text(t) => st.last_mut().unwrap().text.push_str(&t),
                Ev::Close(_) | Ev::Eof => {
                    let x = st.pop().unwrap();
                    match st.last_mut() {
                        Some(p) => p.kids.push(x),
                        None => return x,
                    }
                }
            }
        }
    }
    /// 今開いた要素の中の文字を全部つなげて、閉じるところまで進む
    pub fn text(&mut self) -> String {
        let mut o = String::new();
        let mut d = 1;
        loop {
            match self.next() {
                Ev::Open(..) => d += 1,
                Ev::Close(_) => {
                    d -= 1;
                    if d == 0 {
                        return o;
                    }
                }
                Ev::Text(t) => o.push_str(&t),
                Ev::Eof => return o,
            }
        }
    }
}

// ───────── 小さな文書用の木 ─────────
#[derive(Debug, Default, Clone)]
pub struct Node {
    pub name: String,
    pub attrs: Vec<(String, String)>,
    pub kids: Vec<Node>,
    pub text: String,
}
impl Node {
    pub fn kid(&self, n: &str) -> Option<&Node> {
        self.kids.iter().find(|k| k.name == n)
    }
    pub fn all<'a>(&'a self, n: &'a str) -> impl Iterator<Item = &'a Node> {
        self.kids.iter().filter(move |k| k.name == n)
    }
    /// "a/b/c" とたどる
    pub fn path(&self, p: &str) -> Option<&Node> {
        p.split('/').try_fold(self, |n, k| n.kid(k))
    }
    pub fn attr(&self, n: &str) -> Option<&str> {
        self.attrs.iter().find(|a| a.0 == n).map(|a| &*a.1)
    }
    pub fn num<T: std::str::FromStr>(&self, n: &str) -> Option<T> {
        self.attr(n)?.trim().parse().ok()
    }
    /// 子孫から最初に見つかったもの
    pub fn find(&self, n: &str) -> Option<&Node> {
        self.kids.iter().find_map(|k| if k.name == n { Some(k) } else { k.find(n) })
    }
    pub fn deep_text(&self) -> String {
        let mut s = self.text.clone();
        self.kids.iter().for_each(|k| s += &k.deep_text());
        s
    }
    fn collect<'a>(&'a self, n: &str, o: &mut Vec<&'a Node>) {
        for k in &self.kids {
            if n == "*" || k.name == n {
                o.push(k);
            }
            k.collect(n, o);
        }
    }
}
pub fn parse(s: &str) -> Option<Node> {
    let mut r = Reader::new(s);
    let mut st = vec![Node::default()];
    loop {
        match r.next() {
            Ev::Open(n, a, _) => {
                if st.len() > 200 {
                    return None;
                }
                st.push(Node { name: n.into(), attrs: a.iter().filter(|x| !x.0.starts_with("xmlns")).map(|x| (x.0.to_string(), x.1.into_owned())).collect(), ..Default::default() });
            }
            Ev::Text(t) => st.last_mut()?.text.push_str(&t),
            Ev::Close(_) => {
                let n = st.pop()?;
                st.last_mut()?.kids.push(n);
            }
            Ev::Eof => break,
        }
    }
    (st.len() == 1 && !st[0].kids.is_empty()).then(|| st.remove(0))
}
/// FILTERXML 用の簡単な XPath（/a/b, //b, b[n], b[@x='y'], @attr）
pub fn xpath(doc: &Node, p: &str) -> Option<Vec<String>> {
    let mut cur = vec![doc];
    let mut rest = p.trim();
    while !rest.is_empty() {
        let deep = rest.starts_with("//");
        rest = rest.trim_start_matches('/');
        let mut depth = 0;
        let e = rest
            .char_indices()
            .find(|(_, c)| {
                match c {
                    '[' => depth += 1,
                    ']' => depth -= 1,
                    _ => {}
                }
                *c == '/' && depth == 0
            })
            .map_or(rest.len(), |x| x.0);
        let step = &rest[..e];
        rest = &rest[e..];
        if let Some(a) = step.strip_prefix('@') {
            return Some(cur.iter().filter_map(|n| n.attr(a).map(String::from)).collect());
        }
        let (name, pred) = step.split_once('[').map_or((step, None), |(n, p)| (n, p.strip_suffix(']')));
        if name == "text()" {
            break;
        }
        let mut next = vec![];
        for n in cur {
            let mut v = vec![];
            if deep {
                n.collect(name, &mut v);
            } else {
                v.extend(n.kids.iter().filter(|k| name == "*" || k.name == name));
            }
            if let Some(p) = pred {
                if let Ok(i) = p.parse::<usize>() {
                    v = v.get(i.checked_sub(1)?).copied().into_iter().collect();
                } else if p == "last()" {
                    v = v.last().copied().into_iter().collect();
                } else {
                    let (k, x) = p.split_once('=')?;
                    let x = x.trim().trim_matches(['"', '\'']);
                    v.retain(|n| match k.trim().strip_prefix('@') {
                        Some(a) => n.attr(a) == Some(x),
                        None => n.kid(k.trim()).is_some_and(|y| y.deep_text().trim() == x),
                    });
                }
            }
            next.extend(v);
        }
        cur = next;
    }
    Some(cur.iter().map(|n| n.deep_text().trim().to_string()).collect())
}
