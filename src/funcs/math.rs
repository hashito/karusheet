use super::*;
use crate::eval::{power, Crit};

pub fn round_to(x: f64, d: i32, mode: u8) -> f64 {
    // mode 0 四捨五入 1 切り捨て 2 切り上げ（0から遠い方）
    if x == 0.0 || !(-308..=308).contains(&d) {
        return if d < 0 { 0.0 } else { x };
    }
    let a = x.abs();
    let p = 10f64.powi(d.abs());
    let y = if d >= 0 { a * p } else { a / p };
    if !y.is_finite() {
        return x;
    }
    // 2進誤差を15桁で丸めてから判定
    let near = y.round();
    let y = if (y - near).abs() < y.abs() * 1e-15 { near } else { y };
    let r = match mode {
        0 => (y + 0.5 + y * 1e-16 * 2.0).floor(),
        1 => y.floor(),
        _ => y.ceil(),
    };
    let r = if d >= 0 { r / p } else { r * p };
    r.copysign(x)
}
fn snap_div(x: f64, s: f64) -> f64 {
    let q = x / s;
    if (q - q.round()).abs() < 1e-12 * q.abs().max(1.0) {
        q.round()
    } else {
        q
    }
}
pub fn gcd(a: f64, b: f64) -> f64 {
    let (mut a, mut b) = (a, b);
    while b != 0.0 {
        (a, b) = (b, a % b);
    }
    a
}
pub fn fact(n: f64) -> f64 {
    (2..=n.max(0.0) as u64).fold(1.0, |a, b| a * b as f64)
}
pub fn combin(n: f64, k: f64) -> f64 {
    let k = k.min(n - k);
    if k < 0.0 {
        return 0.0;
    }
    if k > 1e6 {
        return f64::INFINITY;
    }
    let mut r = 1.0;
    for i in 1..=k as u64 {
        r = r * (n - k + i as f64) / i as f64;
        if r < 1e15 {
            r = (r * 1e6).round() / 1e6;
        }
    }
    if r < 1e15 {
        r.round()
    } else {
        r
    }
}
fn ceil_like(x: f64, s: f64, up: bool) -> f64 {
    if s == 0.0 {
        return 0.0;
    }
    let q = snap_div(x, s);
    (if up { q.ceil() } else { q.floor() }) * s
}

// ───────── 条件つき集計 ─────────
/// 条件に合う位置だけを渡す。args は (範囲, 条件) の組
pub fn cond_each(c: &Ctx, args: &[Value], f: &mut dyn FnMut(usize, usize)) -> Result<(), Er> {
    let mut rs = vec![];
    for p in args.chunks(2) {
        ensure(p.len() == 2, Er::Value)?;
        match &p[0] {
            Value::Ref(g) => rs.push((*g, Crit::parse(&c.deref(p[1].clone())))),
            Value::Err(e) => return Err(*e),
            _ => return Err(Er::Value),
        }
    }
    let (h, w) = (rs[0].0.rows(), rs[0].0.cols());
    ensure(rs.iter().all(|x| x.0.rows() == h && x.0.cols() == w), Er::Value)?;
    let g0 = c.clip(rs[0].0);
    let hm = if h > MAX_ROW as usize { g0.rows() } else { h };
    let s0 = c.sh(rs[0].0.sheet).ok_or(Er::Ref)?;
    // 空白に当たらない条件なら、入力済みセルだけ見ればよい
    let sparse = !rs[0].1.test(&Value::Empty);
    let mut go = |r: usize, cc: usize, first: bool| -> Result<(), Er> {
        for (g, k) in rs.iter().skip(first as usize) {
            if !k.test(&c.cell(g.sheet, g.r1 + r as u32, g.c1 + cc as u16)) {
                return Ok(());
            }
        }
        f(r, cc);
        Ok(())
    };
    if sparse {
        let g = rs[0].0;
        for (r, cc, x) in s0.iter(g) {
            if rs[0].1.test(&x.v) {
                go((r - g.r1) as usize, (cc - g.c1) as usize, true)?;
            }
        }
    } else {
        for cc in 0..w {
            for r in 0..hm {
                go(r, cc, false)?;
            }
        }
    }
    Ok(())
}
/// 条件に合う数値を集める。target は値を取り出す範囲
pub fn cond_nums(c: &Ctx, target: &Value, args: &[Value], resize: bool) -> Result<Vec<f64>, Er> {
    let (Value::Ref(t), Value::Ref(g)) = (target, &args[0]) else {
        return Err(if let Value::Err(e) = target { *e } else { Er::Value });
    };
    ensure(resize || (t.rows() == g.rows() && t.cols() == g.cols()), Er::Value)?;
    let mut v = vec![];
    let mut err = None;
    cond_each(c, args, &mut |r, cc| {
        let (r, k) = (t.r1 as usize + r, t.c1 as usize + cc);
        if r > MAX_ROW as usize || k > MAX_COL as usize {
            return;
        }
        match c.cell(t.sheet, r as u32, k as u16) {
            Value::Num(n) => v.push(n),
            Value::Err(e) => err = err.or(Some(e)),
            _ => {}
        }
    })?;
    err.map_or(Ok(v), Err)
}
fn avg(v: &[f64]) -> R {
    ensure(!v.is_empty(), Er::Div0)?;
    ok(v.iter().sum::<f64>() / v.len() as f64)
}

/// SUBTOTAL / AGGREGATE の本体
pub fn aggregate(k: i32, v: &[f64], count_a: usize, p: f64) -> R {
    use super::stat::*;
    let n = v.len() as f64;
    match k {
        1 => avg(v),
        2 => ok(n),
        3 => ok(count_a as f64),
        4 => ok(v.iter().copied().reduce(f64::max).unwrap_or(0.0)),
        5 => ok(v.iter().copied().reduce(f64::min).unwrap_or(0.0)),
        6 => ok(if v.is_empty() { 0.0 } else { v.iter().product::<f64>() }),
        7 => ok(var(v, true)?.sqrt()),
        8 => ok(var(v, false)?.sqrt()),
        9 => ok(v.iter().sum::<f64>()),
        10 => ok(var(v, true)?),
        11 => ok(var(v, false)?),
        12 => ok(median(v)?),
        13 => ok(mode(v)?.0),
        14 => nth(v, p, true),
        15 => nth(v, p, false),
        16 => ok(percentile(v, p, false)?),
        17 => ok(percentile(v, p / 4.0, false)?),
        18 => ok(percentile(v, p, true)?),
        19 => ok(percentile(v, p / 4.0, true)?),
        _ => Err(Er::Value),
    }
}
/// opt: 1ネスト無視 2手動非表示も無視 4エラー無視
fn gather(c: &Ctx, args: &[Value], opt: u8) -> Result<(Vec<f64>, usize), Er> {
    let mut v = vec![];
    let mut ca = 0;
    for a in args {
        let l = match a {
            Value::Ref(g) => vec![*g],
            Value::Refs(l) => l.to_vec(),
            Value::Err(e) => return Err(*e),
            Value::Arr(x) => {
                for y in &x.data {
                    match y {
                        Value::Num(n) => v.push(*n),
                        Value::Err(e) if opt & 4 == 0 => return Err(*e),
                        _ => {}
                    }
                }
                ca = v.len();
                continue;
            }
            _ => return Err(Er::Value),
        };
        for g in l {
            let s = c.sh(g.sheet).ok_or(Er::Ref)?;
            c.cells(g, &mut |r, x| {
                if matches!(x.v, Value::Empty) {
                    return Ok(());
                }
                if let Some(i) = s.rows.get(&r) {
                    if i.filtered || (i.hidden && opt & 2 != 0) {
                        return Ok(());
                    }
                }
                if opt & 1 != 0 {
                    if let Some(f) = &x.f {
                        let mut nest = false;
                        f.ast.walk(&mut |e| {
                            if let crate::formula::Expr::Func(i, _) = e {
                                nest |= matches!(super::all()[*i as usize].name, "SUBTOTAL" | "AGGREGATE");
                            }
                        });
                        if nest {
                            return Ok(());
                        }
                    }
                }
                match &x.v {
                    Value::Num(n) => v.push(*n),
                    Value::Err(_) if opt & 4 != 0 => return Ok(()),
                    Value::Err(e) => return Err(*e),
                    _ => {}
                }
                ca += 1;
                Ok(())
            })?;
        }
    }
    Ok((v, ca))
}

fn pairs(c: &Ctx, a: &[Value], f: &dyn Fn(f64, f64) -> f64) -> R {
    let (x, y) = (c.arr(&a[0])?, c.arr(&a[1])?);
    ensure(x.data.len() == y.data.len(), Er::NA)?;
    let mut t = 0.0;
    for (p, q) in x.data.iter().zip(&y.data) {
        match (p, q) {
            (Value::Err(e), _) | (_, Value::Err(e)) => return Err(*e),
            (Value::Num(p), Value::Num(q)) => t += f(*p, *q),
            _ => {}
        }
    }
    ok(t)
}

// ───────── 行列 ─────────
pub type Mat = Vec<Vec<f64>>;
pub fn mat(c: &Ctx, v: &Value) -> Result<Mat, Er> {
    let a = c.arr(v)?;
    (0..a.rows)
        .map(|r| {
            a.row(r)
                .iter()
                .map(|x| match x {
                    Value::Num(n) => Ok(*n),
                    Value::Err(e) => Err(*e),
                    _ => Err(Er::Value),
                })
                .collect()
        })
        .collect()
}
pub fn from_mat(m: Mat) -> Value {
    Arr::from_rows(m.into_iter().map(|r| r.into_iter().map(Value::from).collect()).collect()).into()
}
/// 掃き出し法。戻り値は (行列式, 逆行列)
pub fn invert(m: &Mat) -> (f64, Option<Mat>) {
    let n = m.len();
    let mut a = m.clone();
    let mut b: Mat = (0..n).map(|i| (0..n).map(|j| (i == j) as u8 as f64).collect()).collect();
    let mut det = 1.0;
    for i in 0..n {
        let p = (i..n).max_by(|x, y| a[*x][i].abs().total_cmp(&a[*y][i].abs())).unwrap();
        if a[p][i].abs() < 1e-300 {
            return (0.0, None);
        }
        if p != i {
            a.swap(p, i);
            b.swap(p, i);
            det = -det;
        }
        let d = a[i][i];
        det *= d;
        for j in 0..n {
            a[i][j] /= d;
            b[i][j] /= d;
        }
        for r in 0..n {
            if r != i && a[r][i] != 0.0 {
                let k = a[r][i];
                for j in 0..n {
                    a[r][j] -= k * a[i][j];
                    b[r][j] -= k * b[i][j];
                }
            }
        }
    }
    (det, Some(b))
}
pub fn mul(a: &Mat, b: &Mat) -> Mat {
    a.iter().map(|r| (0..b[0].len()).map(|j| r.iter().zip(b).map(|(x, y)| x * y[j]).sum()).collect()).collect()
}

fn rand_u64() -> u64 {
    use std::cell::Cell;
    thread_local!(static S: Cell<u64> = Cell::new({
        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.as_nanos() as u64);
        t | 1
    }));
    S.with(|s| {
        let mut x = s.get();
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        s.set(x);
        x.wrapping_mul(0x2545F4914F6CDD1D)
    })
}
pub fn rand01() -> f64 {
    (rand_u64() >> 11) as f64 / (1u64 << 53) as f64
}
fn to_base(mut n: u64, b: u64) -> String {
    let mut v = vec![];
    while n > 0 || v.is_empty() {
        v.push(std::char::from_digit((n % b) as u32, b as u32).unwrap().to_ascii_uppercase());
        n /= b;
    }
    v.iter().rev().collect()
}
fn roman(mut n: i32, form: i32) -> String {
    // 簡略形ほど使える組み合わせが増える
    let mut t: Vec<(i32, &str)> = vec![(1000, "M"), (900, "CM"), (500, "D"), (400, "CD"), (100, "C"), (90, "XC"), (50, "L"), (40, "XL"), (10, "X"), (9, "IX"), (5, "V"), (4, "IV"), (1, "I")];
    if form >= 1 {
        t.extend([(950, "LM"), (450, "LD"), (95, "VC"), (45, "VL")]);
    }
    if form >= 2 {
        t.extend([(990, "XM"), (490, "XD"), (99, "IC"), (49, "IL")]);
    }
    if form >= 3 {
        t.extend([(995, "VM"), (495, "VD")]);
    }
    if form >= 4 {
        t.extend([(999, "IM"), (499, "ID")]);
    }
    t.sort_by_key(|x| -x.0);
    let mut s = String::new();
    for (v, r) in t {
        while n >= v {
            s.push_str(r);
            n -= v;
        }
    }
    s
}
fn arabic(s: &str) -> R {
    let s = s.trim().to_uppercase();
    let (neg, s) = s.strip_prefix('-').map_or((false, &*s), |r| (true, r));
    let v: Vec<f64> = s.chars().map(|c| "IVXLCDM".find(c).map(|i| [1., 5., 10., 50., 100., 500., 1000.][i]).ok_or(Er::Value)).collect::<Result<_, _>>()?;
    let t: f64 = v.iter().enumerate().map(|(i, x)| if v.get(i + 1).is_some_and(|y| y > x) { -x } else { *x }).sum();
    ok(if neg { -t } else { t })
}

pub const T: &[Row] = &[
    ("SUM", "数値1,[数値2],...", "r*", |c, a| {
        let mut t = 0.0;
        c.nums(a, &mut |n| t += n)?;
        ok(t)
    }),
    ("SUMIF", "範囲,検索条件,[合計範囲]", "rvr", |c, a| {
        let t = if a.has(2) { &a[2] } else { &a[0] };
        ok(cond_nums(c, t, &a[..2], true)?.iter().sum::<f64>())
    }),
    ("SUMIFS", "合計対象範囲,条件範囲1,条件1,...", "rrv**", |c, a| ok(cond_nums(c, &a[0], &a[1..], false)?.iter().sum::<f64>())),
    ("SUMPRODUCT", "配列1,[配列2],...", "r*", |c, a| {
        let v: Vec<Rc<Arr>> = a.iter().map(|x| c.arr(x)).collect::<Result<_, _>>()?;
        ensure(v.iter().all(|x| x.rows == v[0].rows && x.cols == v[0].cols), Er::Value)?;
        let mut t = 0.0;
        for i in 0..v[0].data.len() {
            let mut p = 1.0;
            for x in &v {
                p *= match &x.data[i] {
                    Value::Num(n) => *n,
                    Value::Err(e) => return Err(*e),
                    _ => 0.0,
                };
            }
            t += p;
        }
        ok(t)
    }),
    ("SUMSQ", "数値1,[数値2],...", "r*", |c, a| {
        let mut t = 0.0;
        c.nums(a, &mut |n| t += n * n)?;
        ok(t)
    }),
    ("SUMX2MY2", "配列1,配列2", "rr", |c, a| pairs(c, a, &|x, y| x * x - y * y)),
    ("SUMX2PY2", "配列1,配列2", "rr", |c, a| pairs(c, a, &|x, y| x * x + y * y)),
    ("SUMXMY2", "配列1,配列2", "rr", |c, a| pairs(c, a, &|x, y| (x - y) * (x - y))),
    ("SUBTOTAL", "集計方法,参照1,...", "nr*", |c, a| {
        let k = a.n(0) as i32;
        ensure((1..=11).contains(&k) || (101..=111).contains(&k), Er::Value)?;
        let (v, ca) = gather(c, &a[1..], if k > 100 { 3 } else { 1 })?;
        aggregate(k % 100, &v, ca, 0.0)
    }),
    ("AGGREGATE", "集計方法,オプション,参照1,...", "nnr*", |c, a| {
        let (k, o) = (a.n(0) as i32, a.n(1) as i32);
        ensure((1..=19).contains(&k) && (0..=7).contains(&o), Er::Value)?;
        let opt = [1, 3, 5, 7, 0, 2, 4, 6][o as usize];
        let (rs, p) = if k >= 14 {
            ensure(a.len() >= 4, Er::Value)?;
            (&a[2..3], c.deref(a[3].clone()).num()?)
        } else {
            (&a[2..], 0.0)
        };
        let (v, ca) = gather(c, rs, opt)?;
        aggregate(k, &v, ca, p)
    }),
    ("PRODUCT", "数値1,[数値2],...", "r*", |c, a| {
        let v = c.numv(a)?;
        ok(if v.is_empty() { 0.0 } else { v.iter().product::<f64>() })
    }),
    ("PERCENTOF", "対象,全体", "rr", |c, a| {
        let d = c.numv(&a[1..])?.iter().sum::<f64>();
        ensure(d != 0.0, Er::Div0)?;
        ok(c.numv(&a[..1])?.iter().sum::<f64>() / d)
    }),
    f1!("ABS", x, x.abs()),
    f1!("SIGN", x, if x == 0.0 { 0.0 } else { x.signum() }),
    f1!("INT", x, x.floor()),
    f1!("SQRT", x, if x < 0.0 { Value::Err(Er::Num) } else { x.sqrt().into() }),
    f1!("SQRTPI", x, if x < 0.0 { Value::Err(Er::Num) } else { (x * std::f64::consts::PI).sqrt().into() }),
    f1!("EXP", x, x.exp()),
    f1!("LN", x, if x <= 0.0 { Value::Err(Er::Num) } else { x.ln().into() }),
    f1!("LOG10", x, if x <= 0.0 { Value::Err(Er::Num) } else { x.log10().into() }),
    ("LOG", "数値,[底]", "nn", |_, a| {
        let (x, b) = (a.n(0), a.nd(1, 10.0));
        ensure(x > 0.0 && b > 0.0, Er::Num)?;
        ensure(b != 1.0, Er::Div0)?;
        ok(if b == 10.0 {
            x.log10()
        } else if b == 2.0 {
            x.log2()
        } else {
            x.ln() / b.ln()
        })
    }),
    f1!("SIN", x, x.sin()),
    f1!("COS", x, x.cos()),
    f1!("TAN", x, x.tan()),
    f1!("ASIN", x, x.asin()),
    f1!("ACOS", x, x.acos()),
    f1!("ATAN", x, x.atan()),
    ("ATAN2", "x座標,y座標", "nn", |_, a| {
        ensure(a.n(0) != 0.0 || a.n(1) != 0.0, Er::Div0)?;
        ok(a.n(1).atan2(a.n(0)))
    }),
    f1!("SINH", x, x.sinh()),
    f1!("COSH", x, x.cosh()),
    f1!("TANH", x, x.tanh()),
    f1!("ASINH", x, x.abs().asinh().copysign(x)),
    f1!("ACOSH", x, x.acosh()),
    f1!("ATANH", x, x.atanh()),
    f1!("COT", x, if x == 0.0 { Value::Err(Er::Div0) } else { (1.0 / x.tan()).into() }),
    f1!("COTH", x, if x == 0.0 { Value::Err(Er::Div0) } else { (1.0 / x.tanh()).into() }),
    f1!("CSC", x, if x == 0.0 { Value::Err(Er::Div0) } else { (1.0 / x.sin()).into() }),
    f1!("CSCH", x, if x == 0.0 { Value::Err(Er::Div0) } else { (1.0 / x.sinh()).into() }),
    f1!("SEC", x, 1.0 / x.cos()),
    f1!("SECH", x, 1.0 / x.cosh()),
    f1!("ACOT", x, std::f64::consts::FRAC_PI_2 - x.atan()),
    f1!("ACOTH", x, 0.5 * ((x + 1.0) / (x - 1.0)).ln()),
    f1!("DEGREES", x, x.to_degrees()),
    f1!("RADIANS", x, x.to_radians()),
    ("PI", "", "", |_, _| ok(std::f64::consts::PI)),
    ("POWER", "数値,指数", "nn", |_, a| power(a.n(0), a.n(1))),
    ("MOD", "数値,除数", "nn", |_, a| {
        let (n, d) = (a.n(0), a.n(1));
        ensure(d != 0.0, Er::Div0)?;
        let r = n - d * snap_div(n, d).floor();
        ok(if r.abs() < d.abs() * 1e-15 { 0.0 } else { r })
    }),
    ("QUOTIENT", "分子,分母", "nn", |_, a| {
        ensure(a.n(1) != 0.0, Er::Div0)?;
        ok((a.n(0) / a.n(1)).trunc())
    }),
    ("ROUND", "数値,桁数", "nn", |_, a| ok(round_to(a.n(0), a.n(1) as i32, 0))),
    ("ROUNDDOWN", "数値,桁数", "nn", |_, a| ok(round_to(a.n(0), a.n(1) as i32, 1))),
    ("ROUNDUP", "数値,桁数", "nn", |_, a| ok(round_to(a.n(0), a.n(1) as i32, 2))),
    ("TRUNC", "数値,[桁数]", "nn", |_, a| ok(round_to(a.n(0), a.n(1) as i32, 1))),
    ("MROUND", "数値,倍数", "nn", |_, a| {
        let (x, m) = (a.n(0), a.n(1));
        if x == 0.0 || m == 0.0 {
            return ok(0.0);
        }
        ensure(x * m > 0.0, Er::Num)?;
        ok((snap_div(x, m) + 0.5).floor() * m)
    }),
    ("CEILING", "数値,基準値", "nn", |_, a| {
        ensure(!(a.n(0) > 0.0 && a.n(1) < 0.0), Er::Num)?;
        ok(ceil_like(a.n(0), a.n(1), true))
    }),
    ("FLOOR", "数値,基準値", "nn", |_, a| {
        let (x, s) = (a.n(0), a.n(1));
        ensure(!(x > 0.0 && s < 0.0), Er::Num)?;
        ensure(s != 0.0 || x == 0.0, Er::Div0)?;
        ok(ceil_like(x, s, false))
    }),
    ("CEILING.MATH", "数値,[基準値],[モード]", "nnn", |_, a| {
        let (x, s) = (a.n(0), a.nd(1, 1.0).abs());
        ok(if x < 0.0 && a.n(2) != 0.0 { ceil_like(x, s, false) } else { ceil_like(x, s, true) })
    }),
    ("FLOOR.MATH", "数値,[基準値],[モード]", "nnn", |_, a| {
        let (x, s) = (a.n(0), a.nd(1, 1.0).abs());
        ok(if x < 0.0 && a.n(2) != 0.0 { ceil_like(x, s, true) } else { ceil_like(x, s, false) })
    }),
    ("CEILING.PRECISE", "数値,[基準値]", "nn", |_, a| ok(ceil_like(a.n(0), a.nd(1, 1.0).abs(), true))),
    ("ISO.CEILING", "数値,[基準値]", "nn", |_, a| ok(ceil_like(a.n(0), a.nd(1, 1.0).abs(), true))),
    ("FLOOR.PRECISE", "数値,[基準値]", "nn", |_, a| ok(ceil_like(a.n(0), a.nd(1, 1.0).abs(), false))),
    f1!("EVEN", x, (x.abs() / 2.0).ceil() * 2.0 * if x < 0.0 { -1.0 } else { 1.0 }),
    f1!("ODD", x, {
        let k = x.abs().ceil();
        let k = if k % 2.0 == 0.0 { k + 1.0 } else { k };
        if x < 0.0 {
            -k
        } else {
            k
        }
    }),
    f1!("FACT", x, if !(0.0..171.0).contains(&x) { Value::Err(Er::Num) } else { fact(x).into() }),
    f1!("FACTDOUBLE", x, {
        if !(-1.0..=300.0).contains(&x) {
            Value::Err(Er::Num)
        } else {
            let mut n = x.floor();
            let mut r = 1.0;
            while n > 1.0 {
                r *= n;
                n -= 2.0;
            }
            r.into()
        }
    }),
    ("COMBIN", "総数,抜き取り数", "nn", |_, a| {
        let (n, k) = (a.n(0).trunc(), a.n(1).trunc());
        ensure(n >= 0.0 && k >= 0.0 && k <= n, Er::Num)?;
        ok(combin(n, k))
    }),
    ("COMBINA", "総数,抜き取り数", "nn", |_, a| {
        let (n, k) = (a.n(0).trunc(), a.n(1).trunc());
        ensure(n >= 0.0 && k >= 0.0 && !(n == 0.0 && k > 0.0), Er::Num)?;
        ok(if k == 0.0 { 1.0 } else { combin(n + k - 1.0, k) })
    }),
    ("MULTINOMIAL", "数値1,[数値2],...", "r*", |c, a| {
        let v = c.numv(a)?;
        ensure(v.iter().all(|x| *x >= 0.0), Er::Num)?;
        let (mut s, mut r) = (0.0, 1.0);
        for x in v {
            s += x.trunc();
            r *= combin(s, x.trunc());
        }
        ok(r)
    }),
    ("GCD", "数値1,[数値2],...", "r*", |c, a| {
        let v = c.numv(a)?;
        ensure(v.iter().all(|x| *x >= 0.0), Er::Num)?;
        ok(v.iter().fold(0.0, |p, q| gcd(p, q.trunc())))
    }),
    ("LCM", "数値1,[数値2],...", "r*", |c, a| {
        let v = c.numv(a)?;
        ensure(v.iter().all(|x| *x >= 0.0), Er::Num)?;
        ok(v.iter().map(|x| x.trunc()).fold(1.0, |p, q| if p == 0.0 || q == 0.0 { 0.0 } else { p / gcd(p, q) * q }))
    }),
    ("RAND", "", "", |_, _| ok(rand01())),
    ("RANDBETWEEN", "最小値,最大値", "nn", |_, a| {
        let (l, h) = (a.n(0).ceil(), a.n(1).floor());
        ensure(l <= h, Er::Num)?;
        ok(l + (rand01() * (h - l + 1.0)).floor())
    }),
    ("RANDARRAY", "[行],[列],[最小],[最大],[整数]", "nnnnb", |_, a| {
        let (r, c, l, h) = (a.nd(0, 1.0) as usize, a.nd(1, 1.0) as usize, a.nd(2, 0.0), a.nd(3, 1.0));
        ensure(r > 0 && c > 0 && r * c <= 5_000_000 && l <= h, Er::Value)?;
        let int = a.b(4);
        ok(Arr::new(r, c, (0..r * c).map(|_| Value::Num(if int { l + (rand01() * (h - l + 1.0)).floor() } else { l + rand01() * (h - l) })).collect()))
    }),
    ("SEQUENCE", "行,[列],[開始],[目盛り]", "nnnn", |_, a| {
        let (r, c, s, d) = (a.nd(0, 1.0), a.nd(1, 1.0), a.nd(2, 1.0), a.nd(3, 1.0));
        ensure(r >= 0.0 && c >= 0.0, Er::Value)?;
        ensure(r >= 1.0 && c >= 1.0, Er::Calc)?;
        let (r, c) = (r as usize, c as usize);
        ensure(r.saturating_mul(c) <= 5_000_000, Er::Num)?;
        ok(Arr::new(r, c, (0..r * c).map(|i| Value::Num(s + d * i as f64)).collect()))
    }),
    ("BASE", "数値,基数,[最小長]", "nnn", |_, a| {
        let (n, b, w) = (a.n(0).trunc(), a.n(1), a.n(2) as usize);
        ensure((0.0..9007199254740992.0).contains(&n) && (2.0..=36.0).contains(&b) && w <= 255, Er::Num)?;
        ok(format!("{:0>w$}", to_base(n as u64, b as u64)))
    }),
    ("DECIMAL", "文字列,基数", "sn", |_, a| {
        let b = a.n(1);
        ensure((2.0..=36.0).contains(&b), Er::Num)?;
        let mut t = 0.0;
        for c in a.s(0).trim().chars() {
            t = t * b + c.to_digit(b as u32).ok_or(Er::Num)? as f64;
        }
        ok(t)
    }),
    ("ROMAN", "数値,[書式]", "nv", |_, a| {
        let f = match a.v(1) {
            Value::Bool(false) => 4,
            Value::Num(n) => n as i32,
            _ => 0,
        };
        ensure((0.0..4000.0).contains(&a.n(0)) && (0..=4).contains(&f), Er::Value)?;
        ok(roman(a.n(0) as i32, f))
    }),
    ("ARABIC", "文字列", "s", |_, a| arabic(&a.s(0))),
    ("SERIESSUM", "x,n,m,係数", "nnnr", |c, a| ok(c.numv(&a[3..])?.iter().enumerate().map(|(i, k)| k * a.n(0).powf(a.n(1) + i as f64 * a.n(2))).sum::<f64>())),
    ("MDETERM", "配列", "r", |c, a| {
        let m = mat(c, &a[0])?;
        ensure(m.len() == m[0].len(), Er::Value)?;
        ok(invert(&m).0)
    }),
    ("MINVERSE", "配列", "r", |c, a| {
        let m = mat(c, &a[0])?;
        ensure(m.len() == m[0].len(), Er::Value)?;
        invert(&m).1.map(from_mat).ok_or(Er::Num)
    }),
    ("MMULT", "配列1,配列2", "rr", |c, a| {
        let (x, y) = (mat(c, &a[0])?, mat(c, &a[1])?);
        ensure(x[0].len() == y.len(), Er::Value)?;
        Ok(from_mat(mul(&x, &y)))
    }),
    ("MUNIT", "次元", "n", |_, a| {
        let n = a.n(0) as usize;
        ensure((1..=1000).contains(&n), Er::Value)?;
        Ok(from_mat((0..n).map(|i| (0..n).map(|j| (i == j) as u8 as f64).collect()).collect()))
    }),
];
