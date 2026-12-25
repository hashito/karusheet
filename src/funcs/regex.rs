//! 小さな正規表現エンジン（後戻り方式・手数の上限つき）。
#[derive(Debug, Clone)]
enum Nd {
    Ch(char),
    Any,
    Set(Vec<It>, bool),
    Start,
    End,
    Word(bool),
    Group(Box<Nd>, Option<usize>),
    Cat(Vec<Nd>),
    Alt(Vec<Nd>),
    Rep(Box<Nd>, usize, usize, bool),
    Back(usize),
    Look(Box<Nd>, bool, bool),
}
#[derive(Debug, Clone)]
enum It {
    R(char, char),
    Cls(char),
}
pub struct Regex {
    root: Nd,
    groups: usize,
    icase: bool,
}
struct P<'a> {
    s: &'a [char],
    i: usize,
    g: usize,
    icase: bool,
    depth: usize,
}
impl P<'_> {
    fn pk(&self) -> Option<char> {
        self.s.get(self.i).copied()
    }
    fn alt(&mut self) -> Option<Nd> {
        self.depth += 1;
        if self.depth > 100 {
            return None;
        }
        let mut v = vec![self.cat()?];
        while self.pk() == Some('|') {
            self.i += 1;
            v.push(self.cat()?);
        }
        self.depth -= 1;
        Some(if v.len() == 1 { v.pop()? } else { Nd::Alt(v) })
    }
    fn cat(&mut self) -> Option<Nd> {
        let mut v = vec![];
        while let Some(c) = self.pk() {
            if c == '|' || c == ')' {
                break;
            }
            let a = self.atom()?;
            v.push(self.quant(a)?);
        }
        Some(Nd::Cat(v))
    }
    fn quant(&mut self, a: Nd) -> Option<Nd> {
        let (lo, hi) = match self.pk() {
            Some('*') => (0, usize::MAX),
            Some('+') => (1, usize::MAX),
            Some('?') => (0, 1),
            Some('{') => {
                let e = self.s[self.i..].iter().position(|c| *c == '}')? + self.i;
                let t: String = self.s[self.i + 1..e].iter().collect();
                let r = match t.split_once(',') {
                    None => t.parse().ok().map(|n| (n, n)),
                    Some((a, "")) => a.parse().ok().map(|n| (n, usize::MAX)),
                    Some((a, b)) => a.parse().ok().zip(b.parse().ok()),
                };
                let Some(r) = r else { return Some(a) };
                self.i = e;
                r
            }
            _ => return Some(a),
        };
        self.i += 1;
        let lazy = self.pk() == Some('?');
        if lazy || self.pk() == Some('+') {
            self.i += 1;
        }
        (lo <= hi).then(|| Nd::Rep(Box::new(a), lo, hi, lazy))
    }
    fn esc(&mut self) -> Option<It> {
        let c = self.pk()?;
        self.i += 1;
        let one = |c| Some(It::R(c, c));
        match c {
            'd' | 'D' | 'w' | 'W' | 's' | 'S' => Some(It::Cls(c)),
            'n' => one('\n'),
            't' => one('\t'),
            'r' => one('\r'),
            'x' | 'u' => {
                let t: String = if self.pk() == Some('{') {
                    let e = self.s[self.i..].iter().position(|c| *c == '}')? + self.i;
                    let t = self.s[self.i + 1..e].iter().collect();
                    self.i = e + 1;
                    t
                } else {
                    let n = if c == 'x' { 2 } else { 4 };
                    let t = self.s.get(self.i..self.i + n)?.iter().collect();
                    self.i += n;
                    t
                };
                one(char::from_u32(u32::from_str_radix(&t, 16).ok()?)?)
            }
            c => one(c),
        }
    }
    fn atom(&mut self) -> Option<Nd> {
        let c = self.pk()?;
        self.i += 1;
        Some(match c {
            '.' => Nd::Any,
            '^' => Nd::Start,
            '$' => Nd::End,
            '(' => {
                if self.pk() == Some('?') {
                    let t: String = self.s[self.i..].iter().take(4).collect();
                    for (p, behind, neg) in [("?=", false, false), ("?!", false, true), ("?<=", true, false), ("?<!", true, true)] {
                        if t.starts_with(p) {
                            self.i += p.len();
                            let n = self.alt()?;
                            self.close()?;
                            return Some(Nd::Look(Box::new(n), behind, neg));
                        }
                    }
                    if t.starts_with("?i)") {
                        self.icase = true;
                        self.i += 3;
                        return Some(Nd::Cat(vec![]));
                    }
                    if t.starts_with("?:") {
                        self.i += 2;
                        let n = self.alt()?;
                        self.close()?;
                        return Some(Nd::Group(Box::new(n), None));
                    }
                    if t.starts_with("?<") || t.starts_with("?P<") {
                        self.i += self.s[self.i..].iter().position(|c| *c == '>')? + 1;
                    } else {
                        return None;
                    }
                }
                self.g += 1;
                let k = self.g;
                let n = self.alt()?;
                self.close()?;
                Nd::Group(Box::new(n), Some(k))
            }
            '[' => {
                let neg = self.pk() == Some('^');
                self.i += neg as usize;
                let mut v = vec![];
                let mut first = true;
                loop {
                    let c = self.pk()?;
                    self.i += 1;
                    if c == ']' && !first {
                        break;
                    }
                    first = false;
                    if c == '[' && self.pk() == Some(':') {
                        let t: String = self.s[self.i..].iter().take(10).collect();
                        let e = t.find(":]")?;
                        match &t[1..e] {
                            "alpha" => v.extend([It::R('a', 'z'), It::R('A', 'Z')]),
                            "digit" => v.push(It::Cls('d')),
                            "alnum" => v.extend([It::R('a', 'z'), It::R('A', 'Z'), It::R('0', '9')]),
                            "space" => v.push(It::Cls('s')),
                            "upper" => v.push(It::R('A', 'Z')),
                            "lower" => v.push(It::R('a', 'z')),
                            "punct" => v.extend([It::R('!', '/'), It::R(':', '@'), It::R('[', '`'), It::R('{', '~')]),
                            _ => return None,
                        }
                        self.i += e + 2;
                        continue;
                    }
                    let a = if c == '\\' { self.esc()? } else { It::R(c, c) };
                    if let It::R(lo, _) = a {
                        if self.pk() == Some('-') && self.s.get(self.i + 1).is_some_and(|c| *c != ']') {
                            self.i += 1;
                            let h = self.pk()?;
                            self.i += 1;
                            let hi = if h == '\\' {
                                match self.esc()? {
                                    It::R(h, _) => h,
                                    _ => return None,
                                }
                            } else {
                                h
                            };
                            v.push(It::R(lo, hi));
                            continue;
                        }
                    }
                    v.push(a);
                }
                Nd::Set(v, neg)
            }
            '\\' => match self.pk()? {
                'b' => {
                    self.i += 1;
                    Nd::Word(true)
                }
                'B' => {
                    self.i += 1;
                    Nd::Word(false)
                }
                d @ '1'..='9' => {
                    self.i += 1;
                    Nd::Back(d as usize - 48)
                }
                _ => match self.esc()? {
                    It::R(c, _) => Nd::Ch(c),
                    x => Nd::Set(vec![x], false),
                },
            },
            '*' | '+' | '?' => return None,
            c => Nd::Ch(c),
        })
    }
    fn close(&mut self) -> Option<()> {
        (self.pk() == Some(')')).then(|| self.i += 1)
    }
}
fn word(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}
fn low(c: char) -> char {
    c.to_lowercase().next().unwrap_or(c)
}
pub type Caps = Vec<Option<(usize, usize)>>;
struct M<'a> {
    s: &'a [char],
    ic: bool,
    cap: Caps,
    fuel: usize,
    depth: usize,
}
type K<'k> = &'k mut dyn FnMut(&mut M, usize) -> bool;
impl M<'_> {
    fn eq(&self, a: char, b: char) -> bool {
        a == b || (self.ic && low(a) == low(b))
    }
    fn set(&self, v: &[It], c: char) -> bool {
        let t = |c: char| {
            v.iter().any(|x| match x {
                It::R(a, b) => *a <= c && c <= *b,
                It::Cls(k) => {
                    let r = match k.to_ascii_lowercase() {
                        'd' => c.is_ascii_digit(),
                        'w' => word(c),
                        _ => c.is_whitespace(),
                    };
                    r != k.is_ascii_uppercase()
                }
            })
        };
        t(c) || (self.ic && (t(low(c)) || t(c.to_uppercase().next().unwrap_or(c))))
    }
    fn go(&mut self, n: &Nd, i: usize, k: K) -> bool {
        if self.fuel == 0 || self.depth > 20_000 {
            self.fuel = 0;
            return false;
        }
        self.fuel -= 1;
        self.depth += 1;
        let r = self.step(n, i, k);
        self.depth -= 1;
        r
    }
    fn step(&mut self, n: &Nd, i: usize, k: K) -> bool {
        match n {
            Nd::Ch(c) => i < self.s.len() && self.eq(*c, self.s[i]) && k(self, i + 1),
            Nd::Any => i < self.s.len() && self.s[i] != '\n' && k(self, i + 1),
            Nd::Set(v, neg) => i < self.s.len() && self.set(v, self.s[i]) != *neg && k(self, i + 1),
            Nd::Start => i == 0 && k(self, i),
            Nd::End => (i == self.s.len() || (i + 1 == self.s.len() && self.s[i] == '\n')) && k(self, i),
            Nd::Word(b) => {
                let a = i > 0 && word(self.s[i - 1]);
                let c = i < self.s.len() && word(self.s[i]);
                (a != c) == *b && k(self, i)
            }
            Nd::Group(n, None) => self.go(n, i, k),
            Nd::Group(n, Some(g)) => {
                let old = self.cap[*g];
                if self.go(n, i, &mut |m, j| {
                    let o = m.cap[*g];
                    m.cap[*g] = Some((i, j));
                    if k(m, j) {
                        return true;
                    }
                    m.cap[*g] = o;
                    false
                }) {
                    return true;
                }
                self.cap[*g] = old;
                false
            }
            Nd::Cat(v) => self.cat(v, i, k),
            Nd::Alt(v) => v.iter().any(|n| self.go(n, i, k)),
            Nd::Rep(n, lo, hi, lazy) => self.rep(n, *lo, *hi, *lazy, i, k),
            Nd::Back(g) => match self.cap.get(*g).copied().flatten() {
                Some((a, b)) => {
                    let l = b - a;
                    i + l <= self.s.len() && (0..l).all(|j| self.eq(self.s[a + j], self.s[i + j])) && k(self, i + l)
                }
                None => false,
            },
            Nd::Look(n, behind, neg) => {
                let hit = if *behind { (0..=i).rev().any(|st| self.go(n, st, &mut |_, j| j == i)) } else { self.go(n, i, &mut |_, _| true) };
                hit != *neg && k(self, i)
            }
        }
    }
    fn cat(&mut self, v: &[Nd], i: usize, k: K) -> bool {
        match v.split_first() {
            None => k(self, i),
            Some((a, r)) => self.go(a, i, &mut |m, j| m.cat(r, j, k)),
        }
    }
    fn rep(&mut self, n: &Nd, lo: usize, hi: usize, lazy: bool, i: usize, k: K) -> bool {
        // 1文字ずつ進む要素は繰り返しを平らに処理する
        if matches!(n, Nd::Ch(_) | Nd::Any | Nd::Set(..)) {
            let mut c = 0;
            let one = |m: &mut Self, p: usize| m.step(n, p, &mut |_, _| true);
            if lazy {
                while c < lo {
                    if !one(self, i + c) {
                        return false;
                    }
                    c += 1;
                }
                loop {
                    if k(self, i + c) {
                        return true;
                    }
                    if c >= hi || self.fuel == 0 || !one(self, i + c) {
                        return false;
                    }
                    c += 1;
                }
            }
            while c < hi && one(self, i + c) {
                c += 1;
            }
            while c >= lo {
                if self.fuel == 0 {
                    return false;
                }
                if k(self, i + c) {
                    return true;
                }
                if c == 0 {
                    break;
                }
                c -= 1;
            }
            return false;
        }
        if hi == 0 {
            return k(self, i);
        }
        if lo == 0 && lazy && k(self, i) {
            return true;
        }
        if self.go(n, i, &mut |m, j| {
            if j == i && lo == 0 {
                return false;
            }
            m.depth += 1;
            let r = m.fuel > 0 && m.depth < 20_000 && m.rep(n, lo.saturating_sub(1), if hi == usize::MAX { hi } else { hi - 1 }, lazy, j, k);
            m.depth -= 1;
            r
        }) {
            return true;
        }
        lo == 0 && !lazy && k(self, i)
    }
}
impl Regex {
    pub fn new(p: &str, icase: bool) -> Option<Regex> {
        let s: Vec<char> = p.chars().collect();
        let mut q = P { s: &s, i: 0, g: 0, icase, depth: 0 };
        let root = q.alt()?;
        (q.i == s.len()).then_some(Regex { root, groups: q.g, icase: q.icase })
    }
    /// 手数の上限に達したら Err
    pub fn find(&self, s: &[char], from: usize) -> Result<Option<Caps>, ()> {
        let mut m = M { s, ic: self.icase, cap: vec![None; self.groups + 1], fuel: 5_000_000, depth: 0 };
        for st in from..=s.len() {
            m.cap.iter_mut().for_each(|c| *c = None);
            let mut end = 0;
            if m.go(&self.root, st, &mut |_, j| {
                end = j;
                true
            }) {
                m.cap[0] = Some((st, end));
                return Ok(Some(m.cap));
            }
            if m.fuel == 0 {
                return Err(());
            }
        }
        Ok(None)
    }
    pub fn all(&self, s: &[char]) -> Result<Vec<Caps>, ()> {
        let mut v = vec![];
        let mut i = 0;
        while i <= s.len() {
            let Some(c) = self.find(s, i)? else { break };
            let (a, b) = c[0].unwrap();
            v.push(c);
            i = if a == b { b + 1 } else { b };
        }
        Ok(v)
    }
}
