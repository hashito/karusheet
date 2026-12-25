use super::*;
use crate::eval::{like, wild};
use crate::i18n;
use std::cmp::Ordering;

/// 検索対象の1列（または1行）。参照のままなら索引を使える
enum Line {
    Ref(Range),
    Arr(Rc<Arr>),
}
impl Line {
    fn new(c: &Ctx, v: &Value) -> Result<Line, Er> {
        match v {
            Value::Ref(g) => Ok(Line::Ref(c.clip(*g))),
            v => Ok(Line::Arr(c.arr(v)?)),
        }
    }
    fn dims(&self) -> (usize, usize) {
        match self {
            Line::Ref(g) => (g.rows(), g.cols()),
            Line::Arr(a) => (a.rows, a.cols),
        }
    }
    fn len(&self) -> usize {
        let (h, w) = self.dims();
        h * w
    }
    /// 先頭列だけ / 先頭行だけにする
    fn first(&self, col: bool) -> Line {
        match self {
            Line::Ref(g) if col => Line::Ref(Range { c2: g.c1, ..*g }),
            Line::Ref(g) => Line::Ref(Range { r2: g.r1, ..*g }),
            Line::Arr(a) if col => Line::Arr(Rc::new(Arr::col_vec((0..a.rows).map(|r| a.at(r, 0).clone()).collect()))),
            Line::Arr(a) => Line::Arr(Rc::new(Arr::new(1, a.cols, a.row(0).to_vec()))),
        }
    }
    fn at(&self, c: &Ctx, i: usize) -> Value {
        match self {
            Line::Ref(g) if g.cols() == 1 => c.cell(g.sheet, g.r1 + i as u32, g.c1),
            Line::Ref(g) => c.cell(g.sheet, g.r1, g.c1 + i as u16),
            Line::Arr(a) => a.data[i].clone(),
        }
    }
    /// 完全一致（wc: ワイルドカードを使う）
    fn exact(&self, c: &Ctx, k: &Value, wc: bool, rev: bool) -> Option<usize> {
        if let (Value::Str(p), true) = (k, wc) {
            if wild(p) {
                let t = |i: &usize| matches!(self.at(c, *i), Value::Str(s) if like(p, &s));
                return if rev { (0..self.len()).rev().find(t) } else { (0..self.len()).find(t) };
            }
        }
        if let (Line::Ref(g), false) = (self, rev) {
            if g.cols() == 1 && g.rows() > 32 {
                return c.book.index(g).find(k).map(|r| r as usize);
            }
        }
        let t = |i: &usize| {
            let v = self.at(c, *i);
            !v.is_empty() && v.cmp(k) == Ordering::Equal
        };
        if rev {
            (0..self.len()).rev().find(t)
        } else {
            (0..self.len()).find(t)
        }
    }
    /// 並べ替え済みとみなした二分探索。k 以下で最後のもの（desc なら k 以上で最後）
    fn bin(&self, c: &Ctx, k: &Value, desc: bool) -> Option<usize> {
        let same = |v: &Value| std::mem::discriminant(v) == std::mem::discriminant(k);
        let (mut lo, mut hi) = (0usize, self.len());
        let mut ans = None;
        while lo < hi {
            let mid = (lo + hi) / 2;
            // 型の違うセルは近い方へずらす
            let mut m = mid;
            while m > lo && !same(&self.at(c, m)) {
                m -= 1;
            }
            let v = self.at(c, m);
            if !same(&v) {
                lo = mid + 1;
                continue;
            }
            let o = v.cmp(k);
            if o == Ordering::Equal || (o == Ordering::Less) != desc {
                ans = Some(m);
                lo = mid + 1;
            } else {
                hi = m;
            }
        }
        ans
    }
    /// XLOOKUP の近似一致。up: 次に大きいもの
    fn near(&self, c: &Ctx, k: &Value, up: bool, rev: bool) -> Option<usize> {
        let mut best: Option<(usize, Value)> = None;
        let n = self.len();
        for j in 0..n {
            let i = if rev { n - 1 - j } else { j };
            let v = self.at(c, i);
            if std::mem::discriminant(&v) != std::mem::discriminant(k) {
                continue;
            }
            match v.cmp(k) {
                Ordering::Equal => return Some(i),
                o if (o == Ordering::Greater) == up && best.as_ref().is_none_or(|b| (v.cmp(&b.1) == Ordering::Less) == up && v.cmp(&b.1) != Ordering::Equal) => best = Some((i, v)),
                _ => {}
            }
        }
        best.map(|b| b.0)
    }
}
fn key(v: Value) -> Result<Value, Er> {
    match v {
        Value::Err(e) => Err(e),
        Value::Empty | Value::Missing => Ok(Value::Num(0.0)),
        v => Ok(v),
    }
}
fn blank0(v: Value) -> Value {
    if v.is_empty() {
        Value::Num(0.0)
    } else {
        v
    }
}
fn vh(c: &Ctx, a: &[Value], vert: bool) -> R {
    let t = Line::new(c, &a[1])?;
    let (h, w) = t.dims();
    let k = key(a.v(0))?;
    let n = a.n(2);
    ensure(n >= 1.0, Er::Value)?;
    ensure(n as usize <= if vert { w } else { h }, Er::Ref)?;
    let approx = match a.get(3) {
        None => true,
        Some(Value::Missing) => false,
        Some(v) => v.boolean()?,
    };
    let f = t.first(vert);
    let i = if approx { f.bin(c, &k, false) } else { f.exact(c, &k, true, false) }.ok_or(Er::NA)?;
    let (r, j) = if vert { (i, n as usize - 1) } else { (n as usize - 1, i) };
    Ok(blank0(match &t {
        Line::Ref(g) => c.cell(g.sheet, g.r1 + r as u32, g.c1 + j as u16),
        Line::Arr(x) => x.at(r, j).clone(),
    }))
}
/// XLOOKUP / XMATCH の位置
fn xpos(c: &Ctx, k: Value, l: &Line, m: i32, s: i32) -> Result<usize, Er> {
    let k = if matches!(k, Value::Empty | Value::Missing) { return (0..l.len()).find(|i| l.at(c, *i).is_empty()).ok_or(Er::NA) } else { key(k)? };
    let (h, w) = l.dims();
    ensure(h == 1 || w == 1, Er::Value)?;
    ensure((-1..=3).contains(&m) && matches!(s, 1 | -1 | 2 | -2), Er::Value)?;
    let rev = s < 0;
    if s.abs() == 2 {
        let desc = s == -2;
        let p = l.bin(c, &k, desc);
        if let Some(p) = p {
            if l.at(c, p).cmp(&k) == Ordering::Equal {
                return Ok(p);
            }
        }
        let next = p.map_or(0, |x| x + 1);
        return match (m, desc) {
            (-1, false) | (1, true) => p.ok_or(Er::NA),
            (1, false) | (-1, true) if next < l.len() => Ok(next),
            _ => Err(Er::NA),
        };
    }
    match m {
        0 => l.exact(c, &k, false, rev),
        2 => l.exact(c, &k, true, rev),
        3 => {
            let re = super::regex::Regex::new(&k.text()?, false).ok_or(Er::Value)?;
            let t = |i: &usize| matches!(l.at(c, *i), Value::Str(s) if matches!(re.find(&s.chars().collect::<Vec<_>>(), 0), Ok(Some(_))));
            if rev {
                (0..l.len()).rev().find(t)
            } else {
                (0..l.len()).find(t)
            }
        }
        _ => l.near(c, &k, m == 1, rev),
    }
    .ok_or(Er::NA)
}
fn xlookup(c: &Ctx, a: &[Value]) -> R {
    let l = Line::new(c, &a[1])?;
    let (m, s) = (a.n(4) as i32, a.nd(5, 1.0) as i32);
    let (h, w) = l.dims();
    let vert = w == 1 && (h > 1 || !matches!(&a[2], Value::Ref(g) if g.rows() > 1 && h == 1));
    let ks = c.deref(a.v(0));
    let multi = matches!(ks, Value::Arr(_));
    let ret = match &a[2] {
        Value::Ref(g) => Line::Ref(Range { r2: if vert { g.r1 + h as u32 - 1 } else { g.r2 }, c2: if vert { g.c2 } else { g.c1 + w as u16 - 1 }, ..*g }),
        v => Line::Arr(c.arr(v)?),
    };
    let (rh, rw) = ret.dims();
    ensure(if vert { rh == h } else { rw == w }, Er::Value)?;
    let one = |k: &Value| -> R {
        match xpos(c, k.clone(), &l, m, s) {
            Ok(i) => Ok(match &ret {
                Line::Ref(g) if vert => Value::Ref(Range { r1: g.r1 + i as u32, r2: g.r1 + i as u32, ..*g }),
                Line::Ref(g) => Value::Ref(Range { c1: g.c1 + i as u16, c2: g.c1 + i as u16, ..*g }),
                Line::Arr(x) if vert => Arr::new(1, rw, x.row(i).to_vec()).into(),
                Line::Arr(x) => Arr::col_vec((0..rh).map(|r| x.at(r, i).clone()).collect()).into(),
            }),
            Err(Er::NA) if a.has(3) => Ok(a.v(3)),
            Err(e) => Err(e),
        }
    };
    match &ks {
        Value::Arr(x) if multi => {
            // 検索値が複数のとき: 戻りが1列なら検索値と同じ形、複数列なら行ごとに並べる
            if x.cols == 1 && vert && rw > 1 {
                let mut rows = vec![];
                for k in &x.data {
                    let v = one(k).map(|v| c.deref(v)).unwrap_or_else(Value::Err);
                    rows.push(match v {
                        Value::Arr(r) if r.cols == rw => r.data.clone(),
                        v => vec![v; rw],
                    });
                }
                return ok(Arr::from_rows(rows));
            }
            let f = |k: &Value| match one(k).map(|v| c.deref(v)) {
                Ok(Value::Arr(r)) => r.data[0].clone(),
                Ok(v) => v,
                Err(e) => Value::Err(e),
            };
            ok(Arr::new(x.rows, x.cols, x.data.iter().map(f).collect()))
        }
        k => one(k),
    }
}
fn index(c: &Ctx, a: &[Value]) -> R {
    let src = match &a[0] {
        Value::Refs(l) => Value::Ref(*l.get(a.nd(3, 1.0) as usize - 1).ok_or(Er::Ref)?),
        v => v.clone(),
    };
    let (h, w) = match &src {
        Value::Ref(g) => (g.rows(), g.cols()),
        v => {
            let x = c.arr(v)?;
            (x.rows, x.cols)
        }
    };
    let (mut r, mut k) = (a.n(1).trunc(), a.n(2).trunc());
    if h == 1 && a.len() == 2 {
        (r, k) = (if matches!(src, Value::Ref(_)) && w == 1 { r } else { 1.0 }, r);
    }
    ensure(r >= 0.0 && k >= 0.0, Er::Value)?;
    ensure(r as usize <= h && k as usize <= w, Er::Ref)?;
    let (r, k) = (r as usize, k as usize);
    let k = if w == 1 { 1 } else { k };
    let r = if h == 1 { 1 } else { r };
    match &src {
        Value::Ref(g) => {
            let mut o = *g;
            if r > 0 {
                o.r1 = g.r1 + r as u32 - 1;
                o.r2 = o.r1;
            }
            if k > 0 {
                o.c1 = g.c1 + k as u16 - 1;
                o.c2 = o.c1;
            }
            Ok(Value::Ref(o))
        }
        v => {
            let x = c.arr(v)?;
            Ok(match (r, k) {
                (0, 0) => Value::Arr(x),
                (0, k) => Arr::col_vec((0..h).map(|i| x.at(i, k - 1).clone()).collect()).into(),
                (r, 0) => Arr::new(1, w, x.row(r - 1).to_vec()).into(),
                (r, k) => x.at(r - 1, k - 1).clone(),
            })
        }
    }
}
fn indirect(c: &Ctx, a: &[Value]) -> R {
    let t = a.s(0);
    let t = t.trim();
    let g = if a.bd(1, true) {
        let e = crate::formula::parse(t, (c.r, c.c), &|n| c.book.sheet_by_name(n).map(|s| s.id)).map_err(|_| Er::Ref)?;
        match c.eval(&e, &mut vec![]) {
            v @ (Value::Ref(_) | Value::Refs(_)) => v,
            _ => return Err(Er::Ref),
        }
    } else {
        let (sh, body) = match t.rsplit_once('!') {
            Some((s, b)) => (c.book.sheet_by_name(s.trim_matches('\'')).ok_or(Er::Ref)?.id, b),
            None => (c.sheet, t),
        };
        let one = |p: &str| -> Option<(i64, i64)> {
            let p = p.to_uppercase();
            let i = p.find('C')?;
            let f = |s: &str, cur: i64| -> Option<i64> {
                if s.is_empty() {
                    Some(cur)
                } else if let Some(r) = s.strip_prefix('[') {
                    Some(cur + r.strip_suffix(']')?.parse::<i64>().ok()?)
                } else {
                    s.parse::<i64>().ok().map(|x| x - 1)
                }
            };
            Some((f(p[..i].strip_prefix('R')?, c.r as i64)?, f(&p[i + 1..], c.c as i64)?))
        };
        let (x, y) = body.split_once(':').unwrap_or((body, body));
        let (p, q) = (one(x).ok_or(Er::Ref)?, one(y).ok_or(Er::Ref)?);
        ensure([p, q].iter().all(|z| (0..=MAX_ROW as i64).contains(&z.0) && (0..=MAX_COL as i64).contains(&z.1)), Er::Ref)?;
        Value::Ref(Range::new(sh, p.0 as u32, p.1 as u16, q.0 as u32, q.1 as u16))
    };
    if let Value::Ref(g) = &g {
        c.touch(*g);
    }
    Ok(g)
}

// ───────── 並べ替え・絞り込み ─────────
fn cmp_dir(a: &Value, b: &Value, d: f64) -> Ordering {
    // 空白は常に末尾
    match (a.is_empty(), b.is_empty()) {
        (true, true) => Ordering::Equal,
        (true, false) => Ordering::Greater,
        (false, true) => Ordering::Less,
        _ if d < 0.0 => b.cmp(a),
        _ => a.cmp(b),
    }
}
fn pick_rows(a: &Arr, idx: &[usize]) -> Arr {
    Arr { rows: idx.len(), cols: a.cols, data: idx.iter().flat_map(|i| a.row(*i).to_vec()).collect() }
}
fn unique(c: &Ctx, a: &[Value]) -> R {
    let x = c.arr(&a[0])?;
    let (by_col, once) = (a.b(1), a.b(2));
    let m = if by_col { x.transpose() } else { (*x).clone() };
    let mut seen: HashMap<String, (usize, usize)> = HashMap::new();
    for r in 0..m.rows {
        let k: String = m.row(r).iter().map(|v| format!("{}\u{1}{}\u{2}", std::mem::discriminant(v) == std::mem::discriminant(&Value::Num(0.0)), v.show().to_lowercase())).collect();
        seen.entry(k).or_insert((r, 0)).1 += 1;
    }
    let mut idx: Vec<usize> = seen.values().filter(|v| !once || v.1 == 1).map(|v| v.0).collect();
    idx.sort();
    ensure(!idx.is_empty(), Er::Calc)?;
    let o = pick_rows(&m, &idx);
    ok(if by_col { o.transpose() } else { o })
}
fn span(n: f64, len: usize, take: bool) -> Result<(usize, usize), Er> {
    let k = (n.trunc().abs() as usize).min(len);
    let (s, e) = match (n >= 0.0, take) {
        (true, true) => (0, k),
        (false, true) => (len - k, len),
        (true, false) => (k, len),
        (false, false) => (0, len - k),
    };
    ensure(e > s, Er::Calc)?;
    Ok((s, e))
}
fn take_drop(c: &Ctx, a: &[Value], take: bool) -> R {
    let x = c.arr(&a[0])?;
    let def = |i: usize, l: usize| if a.has(i) { span(a.n(i), l, take) } else { Ok((0, l)) };
    let ((r1, r2), (c1, c2)) = (def(1, x.rows)?, def(2, x.cols)?);
    ok(Arr::from_rows((r1..r2).map(|r| x.row(r)[c1..c2].to_vec()).collect()))
}
fn choose_rc(c: &Ctx, a: &[Value], row: bool) -> R {
    let x = c.arr(&a[0])?;
    let m = if row { (*x).clone() } else { x.transpose() };
    let mut idx = vec![];
    for v in &a[1..] {
        for k in &c.arr(v)?.data {
            let n = k.num()?.trunc() as i64;
            ensure(n != 0 && n.unsigned_abs() as usize <= m.rows, Er::Value)?;
            idx.push(if n > 0 { n as usize - 1 } else { (m.rows as i64 + n) as usize });
        }
    }
    let o = pick_rows(&m, &idx);
    ok(if row { o } else { o.transpose() })
}
fn stack(c: &Ctx, a: &[Value], v: bool) -> R {
    let xs: Vec<Arr> = a.iter().map(|x| c.arr(x).map(|x| if v { (*x).clone() } else { x.transpose() })).collect::<Result<_, _>>()?;
    let w = xs.iter().map(|x| x.cols).max().unwrap();
    let mut rows = vec![];
    for x in &xs {
        for r in 0..x.rows {
            let mut l: Vec<Value> = x.row(r).to_vec();
            l.resize(w, Value::Err(Er::NA));
            rows.push(l);
        }
    }
    let o = Arr::from_rows(rows);
    ok(if v { o } else { o.transpose() })
}
fn to_line(c: &Ctx, a: &[Value]) -> Result<Vec<Value>, Er> {
    let x = c.arr(&a[0])?;
    let ig = a.n(1) as u8;
    let d = if a.b(2) { x.transpose().data } else { x.data.clone() };
    let d: Vec<Value> = d.into_iter().filter(|v| !(ig & 1 != 0 && v.is_empty() || ig & 2 != 0 && matches!(v, Value::Err(_)))).collect();
    ensure(!d.is_empty(), Er::Calc)?;
    Ok(d)
}
fn wrap(c: &Ctx, a: &[Value], row: bool) -> R {
    let x = c.arr(&a[0])?;
    ensure(x.rows == 1 || x.cols == 1, Er::Value)?;
    let n = a.n(1) as usize;
    ensure(n >= 1, Er::Num)?;
    let pad = if a.has(2) { a.v(2) } else { Value::Err(Er::NA) };
    let o = Arr::from_rows(
        x.data
            .chunks(n)
            .map(|r| {
                let mut r = r.to_vec();
                r.resize(n, pad.clone());
                r
            })
            .collect(),
    );
    ok(if row { o } else { o.transpose() })
}

// ───────── GROUPBY / PIVOTBY ─────────
fn same_row(a: &[Value], b: &[Value]) -> bool {
    a.iter().zip(b).all(|(x, y)| x.cmp(y) == Ordering::Equal)
}
fn group_keys(x: &Arr, rows: &[usize]) -> Vec<(Vec<Value>, Vec<usize>)> {
    let mut idx = rows.to_vec();
    idx.sort_by(|p, q| x.row(*p).iter().zip(x.row(*q)).map(|(a, b)| cmp_dir(a, b, 1.0)).find(|o| *o != Ordering::Equal).unwrap_or(Ordering::Equal));
    let mut g: Vec<(Vec<Value>, Vec<usize>)> = vec![];
    for i in idx {
        match g.last_mut() {
            Some(l) if same_row(&l.0, x.row(i)) => l.1.push(i),
            _ => g.push((x.row(i).to_vec(), vec![i])),
        }
    }
    g
}
fn agg(c: &Ctx, f: &Value, v: &Arr, col: usize, idx: &[usize], all: &[usize]) -> Value {
    let pick = |ix: &[usize]| Value::Arr(Rc::new(Arr::col_vec(ix.iter().map(|i| v.at(*i, col).clone()).collect())));
    let two = match f {
        Value::Lambda(l) => l.params.len() >= 2 || l.builtin.is_some_and(|b| super::all()[b as usize].name == "PERCENTOF"),
        _ => false,
    };
    let r = if two { c.call(f, &[pick(idx), pick(all)]) } else { c.call(f, &[pick(idx)]) };
    match c.deref(r) {
        Value::Arr(a) => a.data[0].clone(),
        v => v,
    }
}
fn sort_groups(g: &mut [(Vec<Value>, Vec<Value>)], o: &Value, c: &Ctx) -> Result<(), Er> {
    if matches!(o, Value::Missing) {
        return Ok(());
    }
    let ks: Vec<f64> = c.arr(o)?.data.iter().map(|v| v.num()).collect::<Result<_, _>>()?;
    let nk = g.first().map_or(0, |x| x.0.len());
    g.sort_by(|a, b| {
        for k in &ks {
            let i = (k.abs() as usize).max(1) - 1;
            let at = |x: &(Vec<Value>, Vec<Value>)| if i < nk { x.0[i].clone() } else { x.1.get(i - nk).cloned().unwrap_or_default() };
            let r = cmp_dir(&at(a), &at(b), *k);
            if r != Ordering::Equal {
                return r;
            }
        }
        Ordering::Equal
    });
    Ok(())
}
/// 見出しの有無: 0なし 1あり(出さない) 2なし(作る) 3あり(出す)
fn headers(x: &Arr, v: &Arr, opt: &Value) -> Result<(bool, bool), Er> {
    Ok(match opt {
        Value::Missing => (v.rows > 1 && matches!(v.at(0, 0), Value::Str(_)) && matches!(v.at(1, 0), Value::Num(_)) && x.rows == v.rows, false),
        o => {
            let n = o.num()? as i32;
            (n == 1 || n == 3, n >= 2)
        }
    })
}
fn filter_idx(c: &Ctx, f: &Value, from: usize, n: usize) -> Result<Vec<usize>, Er> {
    if matches!(f, Value::Missing) {
        return Ok((from..n).collect());
    }
    let x = c.arr(f)?;
    let d = n - x.data.len().min(n);
    (from..n).filter_map(|i| if i < d { None } else { x.data[i - d].boolean().map(|b| b.then_some(i)).transpose() }).collect()
}
fn groupby(c: &Ctx, a: &[Value]) -> R {
    let (x, v) = (c.arr(&a[0])?, c.arr(&a[1])?);
    ensure(x.rows == v.rows, Er::Value)?;
    let (has, show) = headers(&x, &v, &a.v(3))?;
    let idx = filter_idx(c, &a.v(6), has as usize, x.rows)?;
    let mut g: Vec<(Vec<Value>, Vec<Value>)> = group_keys(&x, &idx).into_iter().map(|(k, ix)| (k, (0..v.cols).map(|j| agg(c, &a[2], &v, j, &ix, &idx)).collect())).collect();
    sort_groups(&mut g, &a.v(5), c)?;
    let total = a.nd(4, 1.0);
    let tot = || {
        let mut r: Vec<Value> = vec![i18n::t("合計").into()];
        r.resize(x.cols, "".into());
        r.extend((0..v.cols).map(|j| agg(c, &a[2], &v, j, &idx, &idx)));
        r
    };
    let mut rows = vec![];
    if show {
        rows.push(if has {
            x.row(0).iter().chain(v.row(0)).cloned().collect()
        } else {
            (0..x.cols).map(|i| crate::tf!("行フィールド {0}", i + 1).into()).chain((0..v.cols).map(|i| crate::tf!("値 {0}", i + 1).into())).collect::<Vec<Value>>()
        });
    }
    if total < 0.0 {
        rows.push(tot());
    }
    rows.extend(g.into_iter().map(|(mut k, v)| {
        k.extend(v);
        k
    }));
    if total > 0.0 {
        rows.push(tot());
    }
    ok(Arr::from_rows(rows))
}
fn pivotby(c: &Ctx, a: &[Value]) -> R {
    let (x, y, v) = (c.arr(&a[0])?, c.arr(&a[1])?, c.arr(&a[2])?);
    ensure(x.rows == v.rows && y.rows == v.rows, Er::Value)?;
    let (has, _) = headers(&x, &v, &a.v(4))?;
    let idx = filter_idx(c, &a.v(9), has as usize, x.rows)?;
    let cols = group_keys(&y, &idx);
    let (rt, ct) = (a.nd(5, 1.0), a.nd(7, 1.0));
    let line = |ix: &[usize]| -> Vec<Value> {
        let mut o = vec![];
        for (_, cx) in &cols {
            let both: Vec<usize> = ix.iter().copied().filter(|i| cx.contains(i)).collect();
            for j in 0..v.cols {
                o.push(if both.is_empty() { "".into() } else { agg(c, &a[3], &v, j, &both, cx) });
            }
        }
        if ct != 0.0 {
            o.extend((0..v.cols).map(|j| agg(c, &a[3], &v, j, ix, &idx)));
        }
        o
    };
    let mut g: Vec<(Vec<Value>, Vec<Value>)> = group_keys(&x, &idx).into_iter().map(|(k, ix)| (k, line(&ix))).collect();
    sort_groups(&mut g, &a.v(6), c)?;
    let mut rows = vec![];
    for k in 0..y.cols {
        let mut r: Vec<Value> = vec!["".into(); x.cols];
        for (ck, _) in &cols {
            r.extend((0..v.cols).map(|_| ck[k].clone()));
        }
        if ct != 0.0 {
            r.extend((0..v.cols).map(|_| Value::from(if k == 0 { i18n::t("合計") } else { "" })));
        }
        rows.push(r);
    }
    rows.extend(g.into_iter().map(|(mut k, v)| {
        k.extend(v);
        k
    }));
    if rt != 0.0 {
        let mut r: Vec<Value> = vec![i18n::t("合計").into()];
        r.resize(x.cols, "".into());
        r.extend(line(&idx));
        rows.push(r);
    }
    ok(Arr::from_rows(rows))
}
fn rowcol(c: &Ctx, a: &[Value], row: bool) -> R {
    match a.v(0) {
        Value::Missing => ok(if row { c.r as f64 } else { c.c as f64 } + 1.0),
        Value::Ref(g) => {
            let g = c.clip(g);
            let d: Vec<Value> = if row { (g.r1..=g.r2).map(|r| Value::Num(r as f64 + 1.0)).collect() } else { (g.c1..=g.c2).map(|r| Value::Num(r as f64 + 1.0)).collect() };
            ok(if row { Arr::col_vec(d) } else { Arr::new(1, d.len(), d) })
        }
        Value::Err(e) => Err(e),
        _ => Err(Er::Value),
    }
}

pub const T: &[Row] = &[
    ("VLOOKUP", "検索値,範囲,列番号,[検索方法]", "vrnv", |c, a| vh(c, a, true)),
    ("HLOOKUP", "検索値,範囲,行番号,[検索方法]", "vrnv", |c, a| vh(c, a, false)),
    ("XLOOKUP", "検索値,検索範囲,戻り範囲,[見つからない場合],[一致モード],[検索モード]", "rrrrnn", xlookup),
    ("XMATCH", "検索値,検索範囲,[一致モード],[検索モード]", "vrnn", |c, a| ok(xpos(c, a.v(0), &Line::new(c, &a[1])?, a.n(2) as i32, a.nd(3, 1.0) as i32)? as f64 + 1.0)),
    ("MATCH", "検索値,検索範囲,[照合の種類]", "vrn", |c, a| {
        let l = Line::new(c, &a[1])?;
        let (h, w) = l.dims();
        ensure(h == 1 || w == 1, Er::NA)?;
        let k = key(a.v(0))?;
        let t = a.nz(2, 1.0);
        let i = if t == 0.0 { l.exact(c, &k, true, false) } else { l.bin(c, &k, t < 0.0) };
        ok(i.ok_or(Er::NA)? as f64 + 1.0)
    }),
    ("LOOKUP", "検査値,検査範囲または配列,[対応範囲]", "vrr", |c, a| {
        let l = Line::new(c, &a[1])?;
        let (h, w) = l.dims();
        let col = h >= w;
        let k = key(a.v(0))?;
        let f = if h > 1 && w > 1 { l.first(col) } else { Line::new(c, &a[1])? };
        let i = f.bin(c, &k, false).ok_or(Er::NA)?;
        let r = if a.has(2) {
            Line::new(c, &a[2])?
        } else if h > 1 && w > 1 {
            let x = c.arr(&a[1])?;
            return Ok(blank0(if col { x.at(i, w - 1) } else { x.at(h - 1, i) }.clone()));
        } else {
            l
        };
        ensure(i < r.len(), Er::NA)?;
        Ok(blank0(r.at(c, i)))
    }),
    ("INDEX", "配列または参照,行番号,[列番号],[領域番号]", "rnnn", index),
    ("OFFSET", "参照,行数,列数,[高さ],[幅]", "rnnnn", |c, a| {
        let Value::Ref(g) = &a[0] else { return Err(Er::Value) };
        let (h, w) = (a.nd(3, g.rows() as f64).trunc() as i64, a.nd(4, g.cols() as f64).trunc() as i64);
        ensure(h != 0 && w != 0, Er::Ref)?;
        let (r, k) = (g.r1 as i64 + a.n(1).trunc() as i64, g.c1 as i64 + a.n(2).trunc() as i64);
        let (r2, k2) = (r + h - h.signum(), k + w - w.signum());
        ensure(r.min(r2) >= 0 && k.min(k2) >= 0 && r.max(r2) <= MAX_ROW as i64 && k.max(k2) <= MAX_COL as i64, Er::Ref)?;
        let o = Range::new(g.sheet, r as u32, k as u16, r2 as u32, k2 as u16);
        c.touch(o);
        Ok(Value::Ref(o))
    }),
    ("INDIRECT", "参照文字列,[参照形式]", "sb", indirect),
    ("ROW", "[参照]", "r", |c, a| rowcol(c, a, true)),
    ("COLUMN", "[参照]", "r", |c, a| rowcol(c, a, false)),
    ("ROWS", "配列", "r", |c, a| if let Value::Ref(g) = &a[0] { ok(g.rows() as f64) } else { ok(c.arr(&a[0])?.rows as f64) }),
    ("COLUMNS", "配列", "r", |c, a| if let Value::Ref(g) = &a[0] { ok(g.cols() as f64) } else { ok(c.arr(&a[0])?.cols as f64) }),
    ("AREAS", "参照", "r", |_, a| match &a[0] {
        Value::Ref(_) => ok(1.0),
        Value::Refs(l) => ok(l.len() as f64),
        _ => Err(Er::Value),
    }),
    ("ADDRESS", "行番号,列番号,[参照の種類],[参照形式],[シート名]", "nnnbs", |_, a| {
        let (r, k, t) = (a.n(0) as i64, a.n(1) as i64, a.nd(2, 1.0) as i32);
        ensure((1..=MAX_ROW as i64 + 1).contains(&r) && (1..=MAX_COL as i64 + 1).contains(&k) && (1..=4).contains(&t), Er::Value)?;
        let (ra, ca) = (t == 1 || t == 2, t == 1 || t == 3);
        let s = if a.bd(3, true) {
            format!("{}{}{}{r}", if ca { "$" } else { "" }, col_name(k as u16 - 1), if ra { "$" } else { "" })
        } else {
            format!("R{}C{}", if ra { r.to_string() } else { format!("[{r}]") }, if ca { k.to_string() } else { format!("[{k}]") })
        };
        ok(if a.has(4) { format!("{}!{s}", if a.s(4).is_empty() { String::new() } else { crate::formula::quote_sheet(&a.s(4)) }) } else { s })
    }),
    ("TRANSPOSE", "配列", "r", |c, a| ok(c.arr(&a[0])?.transpose())),
    ("HYPERLINK", "リンク先,[別名]", "sv", |_, a| Ok(if a.has(1) { a.v(1) } else { a.v(0) })),
    ("FORMULATEXT", "参照", "r", |c, a| {
        let Value::Ref(g) = &a[0] else { return Err(Er::Value) };
        c.book.formula_text(g.sheet, g.r1, g.c1).map(Value::from).ok_or(Er::NA)
    }),
    ("FILTER", "配列,含む,[空の場合]", "rrr", |c, a| {
        let (x, f) = (c.arr(&a[0])?, c.arr(&a[1])?);
        let by_row = f.cols == 1 && f.rows == x.rows;
        ensure(by_row || (f.rows == 1 && f.cols == x.cols), Er::Value)?;
        let m = if by_row { (*x).clone() } else { x.transpose() };
        let mut idx = vec![];
        for (i, v) in f.data.iter().enumerate() {
            if v.boolean()? {
                idx.push(i);
            }
        }
        if idx.is_empty() {
            return if a.has(2) { Ok(a.v(2)) } else { Err(Er::Calc) };
        }
        let o = pick_rows(&m, &idx);
        ok(if by_row { o } else { o.transpose() })
    }),
    ("SORT", "配列,[並べ替えインデックス],[順序],[列で並べ替え]", "rrrb", |c, a| {
        let x = c.arr(&a[0])?;
        let by_col = a.b(3);
        let m = if by_col { x.transpose() } else { (*x).clone() };
        let nums = |v: Value| -> Result<Vec<f64>, Er> {
            if matches!(v, Value::Missing) {
                Ok(vec![1.0])
            } else {
                c.arr(&v)?.data.iter().map(|v| v.num()).collect()
            }
        };
        let (ks, ds) = (nums(a.v(1))?, nums(a.v(2))?);
        ensure(ks.iter().all(|k| *k >= 1.0 && *k as usize <= m.cols), Er::Value)?;
        let mut idx: Vec<usize> = (0..m.rows).collect();
        idx.sort_by(|p, q| {
            ks.iter().enumerate().map(|(i, k)| cmp_dir(m.at(*p, *k as usize - 1), m.at(*q, *k as usize - 1), ds[i.min(ds.len() - 1)])).find(|o| *o != Ordering::Equal).unwrap_or(Ordering::Equal)
        });
        let o = pick_rows(&m, &idx);
        ok(if by_col { o.transpose() } else { o })
    }),
    ("SORTBY", "配列,基準1,[順序1],...", "r*", |c, a| {
        let x = c.arr(&a[0])?;
        let mut ks = vec![];
        for p in a[1..].chunks(2) {
            ks.push((c.arr(&p[0])?, p.get(1).filter(|v| !matches!(v, Value::Missing)).map_or(Ok(1.0), |v| c.deref(v.clone()).num())?));
        }
        let by_row = ks[0].0.cols == 1 && ks[0].0.rows == x.rows;
        let m = if by_row { (*x).clone() } else { x.transpose() };
        ensure(ks.iter().all(|k| k.0.data.len() == m.rows), Er::Value)?;
        let mut idx: Vec<usize> = (0..m.rows).collect();
        idx.sort_by(|p, q| ks.iter().map(|(k, d)| cmp_dir(&k.data[*p], &k.data[*q], *d)).find(|o| *o != Ordering::Equal).unwrap_or(Ordering::Equal));
        let o = pick_rows(&m, &idx);
        ok(if by_row { o } else { o.transpose() })
    }),
    ("UNIQUE", "配列,[列の比較],[回数指定]", "rbb", unique),
    ("TAKE", "配列,[行数],[列数]", "rnn", |c, a| take_drop(c, a, true)),
    ("DROP", "配列,[行数],[列数]", "rnn", |c, a| take_drop(c, a, false)),
    ("CHOOSEROWS", "配列,行番号1,...", "r*", |c, a| choose_rc(c, a, true)),
    ("CHOOSECOLS", "配列,列番号1,...", "r*", |c, a| choose_rc(c, a, false)),
    ("VSTACK", "配列1,[配列2],...", "r*", |c, a| stack(c, a, true)),
    ("HSTACK", "配列1,[配列2],...", "r*", |c, a| stack(c, a, false)),
    ("TOCOL", "配列,[無視],[列方向に読む]", "rnb", |c, a| ok(Arr::col_vec(to_line(c, a)?))),
    ("TOROW", "配列,[無視],[列方向に読む]", "rnb", |c, a| {
        let d = to_line(c, a)?;
        ok(Arr::new(1, d.len(), d))
    }),
    ("WRAPROWS", "ベクトル,折り返し数,[代替値]", "rnv", |c, a| wrap(c, a, true)),
    ("WRAPCOLS", "ベクトル,折り返し数,[代替値]", "rnv", |c, a| wrap(c, a, false)),
    ("EXPAND", "配列,[行数],[列数],[代替値]", "rnnv", |c, a| {
        let x = c.arr(&a[0])?;
        let (h, w) = (a.nd(1, x.rows as f64) as usize, a.nd(2, x.cols as f64) as usize);
        ensure(h >= x.rows && w >= x.cols && h * w <= 5_000_000, Er::Value)?;
        let pad = if a.has(3) { a.v(3) } else { Value::Err(Er::NA) };
        ok(Arr::new(h, w, (0..h * w).map(|i| if i / w < x.rows && i % w < x.cols { x.at(i / w, i % w).clone() } else { pad.clone() }).collect()))
    }),
    ("TRIMRANGE", "範囲,[行の切り詰め],[列の切り詰め]", "rnn", |c, a| {
        let Value::Ref(g) = &a[0] else { return Err(Er::Value) };
        let (tr, tc) = (a.nd(1, 3.0) as u8, a.nd(2, 3.0) as u8);
        let s = c.sh(g.sheet).ok_or(Er::Ref)?;
        let mut b: Option<Range> = None;
        for (r, k, x) in s.iter(*g) {
            if !x.v.is_empty() {
                let p = Range::cell(g.sheet, r, k);
                b = Some(b.map_or(p, |q| q.union(&p)));
            }
        }
        let b = b.ok_or(Er::Ref)?;
        Ok(Value::Ref(Range {
            sheet: g.sheet,
            r1: if tr & 1 != 0 { b.r1 } else { g.r1 },
            r2: if tr & 2 != 0 { b.r2 } else { g.r2 },
            c1: if tc & 1 != 0 { b.c1 } else { g.c1 },
            c2: if tc & 2 != 0 { b.c2 } else { g.c2 },
        }))
    }),
    ("GROUPBY", "行フィールド,値,関数,[見出し],[合計],[並べ替え],[フィルター]", "rrrrnrr", groupby),
    ("PIVOTBY", "行フィールド,列フィールド,値,関数,[見出し],[行合計],[行並べ替え],[列合計],[列並べ替え],[フィルター]", "rrrrrnrnrr", pivotby),
    ("GETPIVOTDATA", "データフィールド,ピボットテーブル,[フィールド1],[アイテム1],...", "srv**", |c, a| {
        let Value::Ref(g) = &a[1] else { return Err(Er::Ref) };
        let v: Vec<(String, Value)> = a[2..].chunks(2).filter(|p| p.len() == 2).map(|p| (c.deref(p[0].clone()).show(), c.deref(p[1].clone()))).collect();
        c.book.pivot_data(*g, &a.s(0), &v).ok_or(Er::Ref)
    }),
    ("IMAGE", "ソース,[代替テキスト],[サイズ],[高さ],[幅]", "ssnnn", |_, a| ok(if a.has(1) { a.s(1).to_string() } else { "[画像]".into() })),
];
