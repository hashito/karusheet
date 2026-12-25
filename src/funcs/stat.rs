use super::math::{combin, cond_each, cond_nums, invert, mul, Mat};
use super::*;
use std::f64::consts::PI;

// ───────── 特殊関数 ─────────
pub fn gammaln(x: f64) -> f64 {
    if x < 0.5 {
        return (PI / (PI * x).sin().abs()).ln() - gammaln(1.0 - x);
    }
    const G: [f64; 9] = [
        0.999_999_999_999_809_9,
        676.5203681218851,
        -1259.1392167224028,
        771.323_428_777_653_1,
        -176.615_029_162_140_6,
        12.507343278686905,
        -0.13857109526572012,
        9.984_369_578_019_572e-6,
        1.5056327351493116e-7,
    ];
    let x = x - 1.0;
    let t = x + 7.5;
    let s = G[1..].iter().enumerate().fold(G[0], |s, (i, g)| s + g / (x + i as f64 + 1.0));
    0.5 * (2.0 * PI).ln() + (x + 0.5) * t.ln() - t + s.ln()
}
pub fn gamma(x: f64) -> f64 {
    if x.fract() == 0.0 && x > 0.0 && x < 171.0 {
        return super::math::fact(x - 1.0);
    }
    if x < 0.5 {
        return PI / ((PI * x).sin() * gamma(1.0 - x));
    }
    gammaln(x).exp()
}
/// 正則化不完全ガンマ関数 P(a,x)
pub fn gammap(a: f64, x: f64) -> f64 {
    if x <= 0.0 {
        return 0.0;
    }
    if x < a + 1.0 {
        let (mut s, mut t, mut n) = (1.0 / a, 1.0 / a, a);
        for _ in 0..10000 {
            n += 1.0;
            t *= x / n;
            s += t;
            if t.abs() < s.abs() * 1e-16 {
                break;
            }
        }
        s * (-x + a * x.ln() - gammaln(a)).exp()
    } else {
        1.0 - gammaq_cf(a, x)
    }
}
fn gammaq_cf(a: f64, x: f64) -> f64 {
    let mut b = x + 1.0 - a;
    let mut c = 1e300;
    let mut d = 1.0 / b;
    let mut h = d;
    for i in 1..10000 {
        let an = -(i as f64) * (i as f64 - a);
        b += 2.0;
        d = an * d + b;
        d = 1.0 / if d.abs() < 1e-300 { 1e-300 } else { d };
        c = b + an / c;
        c = if c.abs() < 1e-300 { 1e-300 } else { c };
        let k = d * c;
        h *= k;
        if (k - 1.0).abs() < 1e-16 {
            break;
        }
    }
    (-x + a * x.ln() - gammaln(a)).exp() * h
}
pub fn gammaq(a: f64, x: f64) -> f64 {
    if x <= 0.0 {
        1.0
    } else if x < a + 1.0 {
        1.0 - gammap(a, x)
    } else {
        gammaq_cf(a, x)
    }
}
/// 正則化不完全ベータ関数
pub fn betai(a: f64, b: f64, x: f64) -> f64 {
    if x <= 0.0 {
        return 0.0;
    }
    if x >= 1.0 {
        return 1.0;
    }
    let bt = (gammaln(a + b) - gammaln(a) - gammaln(b) + a * x.ln() + b * (-x).ln_1p()).exp();
    let cf = |a: f64, b: f64, x: f64| {
        let t = |v: f64| if v.abs() < 1e-300 { 1e-300 } else { v };
        let mut c = 1.0;
        let mut d = 1.0 / t(1.0 - (a + b) * x / (a + 1.0));
        let mut h = d;
        for m in 1..5000 {
            let m = m as f64;
            let aa = m * (b - m) * x / ((a + 2.0 * m - 1.0) * (a + 2.0 * m));
            d = 1.0 / t(1.0 + aa * d);
            c = t(1.0 + aa / c);
            h *= d * c;
            let aa = -(a + m) * (a + b + m) * x / ((a + 2.0 * m) * (a + 2.0 * m + 1.0));
            d = 1.0 / t(1.0 + aa * d);
            c = t(1.0 + aa / c);
            let k = d * c;
            h *= k;
            if (k - 1.0).abs() < 1e-16 {
                break;
            }
        }
        h
    };
    if x < (a + 1.0) / (a + b + 2.0) {
        bt * cf(a, b, x) / a
    } else {
        1.0 - bt * cf(b, a, 1.0 - x) / b
    }
}
pub fn erf(x: f64) -> f64 {
    gammap(0.5, x * x).copysign(x)
}
pub fn erfc(x: f64) -> f64 {
    if x < 0.0 {
        1.0 + gammap(0.5, x * x)
    } else {
        gammaq(0.5, x * x)
    }
}
pub fn ncdf(z: f64) -> f64 {
    0.5 * erfc(-z / std::f64::consts::SQRT_2)
}
pub fn npdf(z: f64) -> f64 {
    (-z * z / 2.0).exp() / (2.0 * PI).sqrt()
}
pub fn ninv(p: f64) -> f64 {
    const A: [f64; 6] = [-39.69683028665376, 220.9460984245205, -275.9285104469687, 138.357751867269, -30.66479806614716, 2.506628277459239];
    const B: [f64; 5] = [-54.47609879822406, 161.5858368580409, -155.6989798598866, 66.80131188771972, -13.28068155288572];
    const C: [f64; 6] = [-0.007784894002430293, -0.3223964580411365, -2.400758277161838, -2.549732539343734, 4.374664141464968, 2.938163982698783];
    const D: [f64; 4] = [0.007784695709041462, 0.3224671290700398, 2.445134137142996, 3.754408661907416];
    let tail = |q: f64| (((((C[0] * q + C[1]) * q + C[2]) * q + C[3]) * q + C[4]) * q + C[5]) / ((((D[0] * q + D[1]) * q + D[2]) * q + D[3]) * q + 1.0);
    let mut x = if p < 0.02425 {
        tail((-2.0 * p.ln()).sqrt())
    } else if p > 1.0 - 0.02425 {
        -tail((-2.0 * (1.0 - p).ln()).sqrt())
    } else {
        let q = p - 0.5;
        let r = q * q;
        (((((A[0] * r + A[1]) * r + A[2]) * r + A[3]) * r + A[4]) * r + A[5]) * q / (((((B[0] * r + B[1]) * r + B[2]) * r + B[3]) * r + B[4]) * r + 1.0)
    };
    for _ in 0..3 {
        let e = ncdf(x) - p;
        let u = e * (2.0 * PI).sqrt() * (x * x / 2.0).exp();
        x -= u / (1.0 + x * u / 2.0);
    }
    x
}
/// 単調増加な分布関数の逆関数（二分法）
fn inv(f: &dyn Fn(f64) -> f64, p: f64, mut lo: f64, mut hi: f64, open: bool) -> f64 {
    if open {
        while f(hi) < p && hi < 1e300 {
            lo = hi;
            hi *= 2.0;
        }
    }
    for _ in 0..400 {
        let m = 0.5 * (lo + hi);
        if m == lo || m == hi {
            break;
        }
        if f(m) < p {
            lo = m
        } else {
            hi = m
        }
    }
    0.5 * (lo + hi)
}
fn tcdf(x: f64, d: f64) -> f64 {
    let p = 0.5 * betai(d / 2.0, 0.5, d / (d + x * x));
    if x > 0.0 {
        1.0 - p
    } else {
        p
    }
}
fn t2(x: f64, d: f64) -> f64 {
    betai(d / 2.0, 0.5, d / (d + x * x))
}
pub fn tinv2(p: f64, d: f64) -> f64 {
    inv(&|x| -t2(x, d), -p, 0.0, 10.0, true)
}
fn fcdf(x: f64, a: f64, b: f64) -> f64 {
    if x <= 0.0 {
        0.0
    } else {
        betai(a / 2.0, b / 2.0, a * x / (a * x + b))
    }
}
fn frt(x: f64, a: f64, b: f64) -> f64 {
    if x <= 0.0 {
        1.0
    } else {
        betai(b / 2.0, a / 2.0, b / (a * x + b))
    }
}
fn binom(k: f64, n: f64, p: f64) -> f64 {
    if k < 0.0 || k > n {
        return 0.0;
    }
    if p == 0.0 || p == 1.0 {
        return ((p == 0.0 && k == 0.0) || (p == 1.0 && k == n)) as u8 as f64;
    }
    if n < 60.0 {
        return combin(n, k) * p.powf(k) * (1.0 - p).powf(n - k);
    }
    (gammaln(n + 1.0) - gammaln(k + 1.0) - gammaln(n - k + 1.0) + k * p.ln() + (n - k) * (1.0 - p).ln()).exp()
}
fn bcdf(k: f64, n: f64, p: f64) -> f64 {
    if k >= n {
        1.0
    } else if k < 0.0 {
        0.0
    } else {
        1.0 - betai(k + 1.0, n - k, p)
    }
}

// ───────── 記述統計 ─────────
pub fn mean(v: &[f64]) -> Result<f64, Er> {
    ensure(!v.is_empty(), Er::Div0)?;
    Ok(v.iter().sum::<f64>() / v.len() as f64)
}
pub fn devsq(v: &[f64]) -> f64 {
    mean(v).map_or(0.0, |m| v.iter().map(|x| (x - m) * (x - m)).sum())
}
pub fn var(v: &[f64], sample: bool) -> Result<f64, Er> {
    ensure(v.len() > sample as usize, Er::Div0)?;
    Ok(devsq(v) / (v.len() - sample as usize) as f64)
}
fn sorted(v: &[f64]) -> Vec<f64> {
    let mut v = v.to_vec();
    v.sort_by(f64::total_cmp);
    v
}
pub fn median(v: &[f64]) -> Result<f64, Er> {
    ensure(!v.is_empty(), Er::Num)?;
    let s = sorted(v);
    let n = s.len();
    Ok(if n % 2 == 1 { s[n / 2] } else { (s[n / 2 - 1] + s[n / 2]) / 2.0 })
}
/// (最初に現れた最頻値, 全部の最頻値)
pub fn mode(v: &[f64]) -> Result<(f64, Vec<f64>), Er> {
    let mut m: Map<u64, usize> = Map::default();
    for x in v {
        *m.entry((x + 0.0).to_bits()).or_default() += 1;
    }
    let mx = m.values().copied().max().unwrap_or(0);
    ensure(mx >= 2, Er::NA)?;
    let mut o: Vec<f64> = vec![];
    for x in v {
        if m[&(x + 0.0).to_bits()] == mx && !o.contains(x) {
            o.push(*x);
        }
    }
    Ok((o[0], o))
}
pub fn nth(v: &[f64], k: f64, large: bool) -> R {
    let k = k.ceil();
    ensure(k >= 1.0 && k <= v.len() as f64, Er::Num)?;
    let s = sorted(v);
    ok(if large { s[s.len() - k as usize] } else { s[k as usize - 1] })
}
pub fn percentile(v: &[f64], p: f64, exc: bool) -> Result<f64, Er> {
    ensure(!v.is_empty() && (0.0..=1.0).contains(&p), Er::Num)?;
    let s = sorted(v);
    let n = s.len() as f64;
    let pos = if exc { p * (n + 1.0) - 1.0 } else { p * (n - 1.0) };
    ensure(pos >= -1e-12 && pos <= n - 1.0 + 1e-12, Er::Num)?;
    let i = pos.max(0.0).floor() as usize;
    let f = pos - i as f64;
    Ok(if i + 1 < s.len() { s[i] + (s[i + 1] - s[i]) * f } else { s[i] })
}
fn percentrank(v: &[f64], x: f64, sig: f64, exc: bool) -> R {
    let s = sorted(v);
    ensure(!s.is_empty() && sig >= 1.0, Er::Num)?;
    ensure(x >= s[0] && x <= s[s.len() - 1], Er::NA)?;
    let below = s.iter().filter(|y| **y < x).count() as f64;
    let n = s.len() as f64;
    let pos = if s.contains(&x) {
        below
    } else {
        let (a, b) = (s[below as usize - 1], s[below as usize]);
        below - 1.0 + (x - a) / (b - a)
    };
    let r = if exc {
        (pos + 1.0) / (n + 1.0)
    } else if n == 1.0 {
        1.0
    } else {
        pos / (n - 1.0)
    };
    let k = 10f64.powf(sig.trunc());
    ok((r * k + 1e-9).floor() / k)
}
fn rank(c: &Ctx, a: &[Value], avg: bool) -> R {
    let v = c.numv(&a[1..2])?;
    let x = a.n(0);
    let asc = a.len() > 2 && c.deref(a[2].clone()).num()? != 0.0;
    let same = v.iter().filter(|y| **y == x).count();
    ensure(same > 0, Er::NA)?;
    let b = v.iter().filter(|y| if asc { **y < x } else { **y > x }).count() as f64;
    ok(b + 1.0 + if avg { (same as f64 - 1.0) / 2.0 } else { 0.0 })
}
/// A 系（文字列は 0、論理値は数値）
fn numva(c: &Ctx, a: &[Value]) -> Result<Vec<f64>, Er> {
    let mut v = vec![];
    for x in a {
        c.each(x, &mut |y, r| {
            match y {
                Value::Str(_) if r => v.push(0.0),
                y => v.push(y.num()?),
            }
            Ok(())
        })?;
    }
    Ok(v)
}
pub fn xy(c: &Ctx, x: &Value, y: &Value) -> Result<(Vec<f64>, Vec<f64>), Er> {
    let (a, b) = (c.arr(x)?, c.arr(y)?);
    ensure(a.data.len() == b.data.len(), Er::NA)?;
    let (mut p, mut q) = (vec![], vec![]);
    for (i, j) in a.data.iter().zip(&b.data) {
        match (i, j) {
            (Value::Err(e), _) | (_, Value::Err(e)) => return Err(*e),
            (Value::Num(i), Value::Num(j)) => {
                p.push(*i);
                q.push(*j);
            }
            _ => {}
        }
    }
    Ok((p, q))
}
fn sxy(x: &[f64], y: &[f64]) -> Result<f64, Er> {
    let (a, b) = (mean(x)?, mean(y)?);
    Ok(x.iter().zip(y).map(|(p, q)| (p - a) * (q - b)).sum())
}
/// (傾き, 切片)。引数は (y, x)
pub fn line(y: &[f64], x: &[f64]) -> Result<(f64, f64), Er> {
    let d = devsq(x);
    ensure(d != 0.0, Er::Div0)?;
    let m = sxy(x, y)? / d;
    Ok((m, mean(y)? - m * mean(x)?))
}
fn correl(x: &[f64], y: &[f64]) -> Result<f64, Er> {
    let d = (devsq(x) * devsq(y)).sqrt();
    ensure(d != 0.0, Er::Div0)?;
    Ok(sxy(x, y)? / d)
}

// ───────── 重回帰 ─────────
struct Fit {
    coef: Vec<f64>,
    se: Vec<f64>,
    r2: f64,
    sey: f64,
    f: f64,
    df: f64,
    reg: f64,
    res: f64,
}
/// y と、行=観測 列=変数 の x
fn regress(y: &[f64], x: &Mat, cons: bool) -> Result<Fit, Er> {
    let k = x[0].len();
    let n = y.len();
    let m = k + cons as usize;
    // 平均を引いてから解いて桁落ちを減らす
    let mx: Vec<f64> = (0..k).map(|j| if cons { x.iter().map(|r| r[j]).sum::<f64>() / n as f64 } else { 0.0 }).collect();
    let my = if cons { mean(y)? } else { 0.0 };
    let xc: Mat = x.iter().map(|r| r.iter().zip(&mx).map(|(a, b)| a - b).collect()).collect();
    let xt: Mat = (0..k).map(|j| xc.iter().map(|r| r[j]).collect()).collect();
    let (_, xi) = invert(&mul(&xt, &xc));
    let xi = xi.ok_or(Er::Num)?;
    let yc: Mat = y.iter().map(|v| vec![v - my]).collect();
    let b: Vec<f64> = mul(&xi, &mul(&xt, &yc)).into_iter().map(|r| r[0]).collect();
    let b0 = if cons { my - b.iter().zip(&mx).map(|(p, q)| p * q).sum::<f64>() } else { 0.0 };
    let res: f64 = xc.iter().zip(&yc).map(|(r, v)| (v[0] - r.iter().zip(&b).map(|(p, q)| p * q).sum::<f64>()).powi(2)).sum();
    let tot: f64 = yc.iter().map(|v| v[0] * v[0]).sum();
    let df = n as f64 - m as f64;
    let s2 = if df > 0.0 { res / df } else { 0.0 };
    let mut se: Vec<f64> = (0..k).map(|i| (s2 * xi[i][i]).sqrt()).collect();
    if cons {
        let q: f64 = (0..k).map(|i| (0..k).map(|j| mx[i] * xi[i][j] * mx[j]).sum::<f64>()).sum();
        se.push((s2 * (1.0 / n as f64 + q)).sqrt());
    }
    let mut coef = b;
    coef.push(b0);
    let reg = tot - res;
    Ok(Fit { coef, se, r2: if tot == 0.0 { 1.0 } else { reg / tot }, sey: s2.sqrt(), f: reg / k as f64 / s2, df, reg, res })
}
/// 引数から y と x の行列を作る
fn xymat(c: &Ctx, a: &[Value], log: bool) -> Result<(Vec<f64>, Mat, bool), Er> {
    let ya = c.arr(&a[0])?;
    let mut y = vec![];
    for v in &ya.data {
        let n = if let Value::Num(n) = v { *n } else { return Err(Er::Value) };
        ensure(!log || n > 0.0, Er::Num)?;
        y.push(if log { n.ln() } else { n });
    }
    let x = if a.has(1) { xmat(c, &a[1], &ya)? } else { (1..=y.len()).map(|i| vec![i as f64]).collect() };
    ensure(x.len() == y.len(), Er::Ref)?;
    Ok((y, x, ya.cols == 1))
}
fn xmat(c: &Ctx, v: &Value, ya: &Arr) -> Result<Mat, Er> {
    let x = super::math::mat(c, v)?;
    if ya.cols == 1 {
        return Ok(x);
    }
    if x.len() == ya.rows && x[0].len() == ya.cols && ya.rows > 1 {
        return Ok(x.into_iter().flatten().map(|v| vec![v]).collect());
    }
    Ok((0..x[0].len()).map(|j| x.iter().map(|r| r[j]).collect()).collect())
}
fn linest(c: &Ctx, a: &[Value], log: bool) -> R {
    let (y, x, _) = xymat(c, a, log)?;
    let b = |i: usize, d: bool| if a.has(i) { c.deref(a.v(i)).boolean() } else { Ok(d) };
    let (cons, stats) = (b(2, true)?, b(3, false)?);
    let f = regress(&y, &x, cons)?;
    let k = f.coef.len() - 1;
    let e = |v: f64| if log { v.exp() } else { v };
    let mut head: Vec<Value> = (0..k).rev().map(|i| e(f.coef[i]).into()).collect();
    head.push(e(f.coef[k]).into());
    if !stats {
        return ok(Arr::from_rows(vec![head]));
    }
    let mut se: Vec<Value> = (0..k).rev().map(|i| f.se[i].into()).collect();
    se.push(if cons { f.se[k].into() } else { Value::Err(Er::NA) });
    let pad = |p: f64, q: f64| {
        let mut v = vec![p.into(), q.into()];
        v.resize(k + 1, Value::Err(Er::NA));
        v
    };
    ok(Arr::from_rows(vec![head, se, pad(f.r2, f.sey), pad(f.f, f.df), pad(f.reg, f.res)]))
}
fn trend(c: &Ctx, a: &[Value], log: bool) -> R {
    let (y, x, col) = xymat(c, a, log)?;
    let cons = if a.has(3) { c.deref(a.v(3)).boolean()? } else { true };
    let f = regress(&y, &x, cons)?;
    let (nx, shape) = if a.has(2) {
        let na = c.arr(&a[2])?;
        let m = super::math::mat(c, &a[2])?;
        if x[0].len() == 1 {
            (m.into_iter().flatten().map(|v| vec![v]).collect(), (na.rows, na.cols))
        } else if col {
            (m, (na.rows, 1))
        } else {
            ((0..na.cols).map(|j| m.iter().map(|r| r[j]).collect()).collect(), (1, na.cols))
        }
    } else {
        let n = x.len();
        (x, if col { (n, 1) } else { (1, n) })
    };
    let k = f.coef.len() - 1;
    let out = nx
        .iter()
        .map(|r: &Vec<f64>| {
            let v = f.coef[k] + r.iter().zip(&f.coef).map(|(p, q)| p * q).sum::<f64>();
            Value::from(if log { v.exp() } else { v })
        })
        .collect();
    ok(Arr::new(shape.0, shape.1, out))
}

// ───────── 指数平滑法 ─────────
struct Ets {
    a: f64,
    b: f64,
    g: f64,
    level: f64,
    tr: f64,
    season: Vec<f64>,
    n: usize,
    m: usize,
    rmse: f64,
    mae: f64,
    smape: f64,
    mase: f64,
    start: f64,
    step: f64,
}
fn ets_run(y: &[f64], m: usize, a: f64, b: f64, g: f64) -> (f64, f64, f64, Vec<f64>, Vec<f64>) {
    let n = y.len();
    let (mut l, mut t);
    let mut s = vec![0.0; m];
    if m > 1 && n >= 2 * m {
        let m1 = y[..m].iter().sum::<f64>() / m as f64;
        let m2 = y[m..2 * m].iter().sum::<f64>() / m as f64;
        t = (m2 - m1) / m as f64;
        l = m1 - t * (m as f64 + 1.0) / 2.0;
        for i in 0..m {
            s[i] = y[i] - (l + t * (i as f64 + 1.0));
        }
    } else {
        t = if n > 1 { (y[n - 1] - y[0]) / (n - 1) as f64 } else { 0.0 };
        l = y[0] - t;
    }
    let mut err = Vec::with_capacity(n);
    let mut sse = 0.0;
    for (i, v) in y.iter().enumerate() {
        let k = i % m;
        let f = l + t + s[k];
        let e = v - f;
        err.push(e);
        sse += e * e;
        let nl = a * (v - s[k]) + (1.0 - a) * (l + t);
        t = b * (nl - l) + (1.0 - b) * t;
        if m > 1 {
            s[k] = g * (v - nl) + (1.0 - g) * s[k];
        }
        l = nl;
    }
    (sse, l, t, s, err)
}
fn season_len(y: &[f64]) -> usize {
    // 傾向を除いた自己相関が最も高い周期
    let n = y.len();
    let x: Vec<f64> = (0..n).map(|i| i as f64).collect();
    let Ok((k, b)) = line(y, &x) else { return 1 };
    let d: Vec<f64> = y.iter().zip(&x).map(|(v, t)| v - k * t - b).collect();
    let v: f64 = d.iter().map(|x| x * x).sum();
    if v < 1e-12 {
        return 1;
    }
    let ac = |p: usize| (p..n).map(|i| d[i] * d[i - p]).sum::<f64>() / v * n as f64 / (n - p) as f64;
    (2..=n / 2).map(|p| (p, ac(p))).filter(|x| x.1 > 0.5).fold((1, 0.0), |b, x| if x.1 > b.1 + 0.02 { x } else { b }).0
}
/// values, timeline の位置と季節性などから当てはめる
fn ets(c: &Ctx, vals: &Value, time: &Value, season: f64, fill: f64, agg: f64) -> Result<Ets, Er> {
    let (t, y) = xy(c, time, vals)?;
    ensure(t.len() >= 2, Er::NA)?;
    let mut p: Vec<(f64, f64)> = t.into_iter().zip(y).collect();
    p.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut q: Vec<(f64, Vec<f64>)> = vec![];
    for (a, b) in p {
        match q.last_mut() {
            Some(l) if l.0 == a => l.1.push(b),
            _ => q.push((a, vec![b])),
        }
    }
    let q: Vec<(f64, f64)> =
        q.into_iter().map(|(t, v)| super::math::aggregate([1, 1, 2, 3, 4, 12, 5, 9][(agg as usize).min(7)], &v, v.len(), 0.0).and_then(|x| x.num()).map(|x| (t, x))).collect::<Result<_, _>>()?;
    ensure(q.len() >= 2, Er::Num)?;
    let step = q.windows(2).map(|w| w[1].0 - w[0].0).fold(f64::INFINITY, f64::min);
    // 月・年単位の日付は等間隔とみなす
    let monthly = (28.0..=31.0).contains(&step) || (365.0..=366.0).contains(&step);
    let y: Vec<f64> = if monthly {
        q.iter().map(|x| x.1).collect()
    } else {
        let n = ((q[q.len() - 1].0 - q[0].0) / step).round() as usize + 1;
        ensure(n < 100_000, Er::Num)?;
        let mut v = vec![];
        let mut j = 0;
        for i in 0..n {
            let t = q[0].0 + step * i as f64;
            while j + 1 < q.len() && q[j + 1].0 <= t + step * 1e-6 {
                j += 1;
            }
            v.push(if (q[j].0 - t).abs() < step * 1e-3 {
                q[j].1
            } else if fill == 0.0 {
                0.0
            } else {
                q[j].1 + (q[j + 1].1 - q[j].1) * (t - q[j].0) / (q[j + 1].0 - q[j].0)
            });
        }
        v
    };
    let m = if season == 1.0 { season_len(&y) } else { (season as usize).max(1) };
    let m = if y.len() >= 2 * m { m } else { 1 };
    // 粗い格子から始めて、周りを細かく探す
    let mut best = (f64::INFINITY, 0.3, 0.1, 0.1);
    let mut w = 0.25;
    for round in 0..7 {
        let b0 = best;
        let cand = |x: f64| -> Vec<f64> {
            if round == 0 {
                vec![0.001, 0.1, 0.25, 0.5, 0.75, 0.9, 0.999]
            } else {
                [-1.0, -0.5, 0.0, 0.5, 1.0].iter().map(|k| (x + k * w).clamp(0.001, 0.999)).collect()
            }
        };
        for a in cand(b0.1) {
            for b in cand(b0.2) {
                for g in if m > 1 { cand(b0.3) } else { vec![0.001] } {
                    let s = ets_run(&y, m, a, b, g).0;
                    if s < best.0 {
                        best = (s, a, b, g);
                    }
                }
            }
        }
        w *= 0.5;
    }
    let (sse, level, tr, season, err) = ets_run(&y, m, best.1, best.2, best.3);
    let n = y.len();
    let mae = err.iter().map(|e| e.abs()).sum::<f64>() / n as f64;
    let naive = y.windows(2).map(|w| (w[1] - w[0]).abs()).sum::<f64>() / (n - 1) as f64;
    let smape = err.iter().zip(&y).map(|(e, v)| 2.0 * e.abs() / ((v - e).abs() + v.abs()).max(1e-300)).sum::<f64>() / n as f64;
    Ok(Ets {
        a: best.1,
        b: best.2,
        g: best.3,
        level,
        tr,
        season,
        n,
        m,
        rmse: (sse / n as f64).sqrt(),
        mae,
        smape,
        mase: mae / naive,
        start: q[0].0,
        step: if monthly { (q[q.len() - 1].0 - q[0].0) / (q.len() - 1) as f64 } else { step },
    })
}
impl Ets {
    fn steps(&self, t: f64) -> Result<f64, Er> {
        let h = (t - self.start) / self.step - (self.n - 1) as f64;
        ensure(h > -0.5, Er::Num)?;
        Ok(h)
    }
    fn at(&self, h: f64) -> f64 {
        let k = h.round().max(0.0) as usize;
        self.level + self.tr * h + self.season[(self.n + k + self.m - 1) % self.m]
    }
}

fn each_num(c: &Ctx, v: &Value, f: &dyn Fn(f64) -> R) -> R {
    match c.deref(v.clone()) {
        Value::Arr(a) => ok(Arr::new(a.rows, a.cols, a.data.iter().map(|x| x.num().and_then(f).unwrap_or_else(Value::Err)).collect())),
        v => f(v.num()?),
    }
}
fn ttest(c: &Ctx, a: &[Value]) -> R {
    let (tails, kind) = (a.n(2), a.n(3) as i32);
    ensure((1.0..3.0).contains(&tails) && (1..=3).contains(&kind), Er::Num)?;
    let (t, df) = if kind == 1 {
        let (x, y) = xy(c, &a[0], &a[1])?;
        let d: Vec<f64> = x.iter().zip(&y).map(|(p, q)| p - q).collect();
        (mean(&d)? / (var(&d, true)? / d.len() as f64).sqrt(), d.len() as f64 - 1.0)
    } else {
        let (x, y) = (c.numv(&a[..1])?, c.numv(&a[1..2])?);
        let (n, m) = (x.len() as f64, y.len() as f64);
        let (vx, vy) = (var(&x, true)?, var(&y, true)?);
        let d = mean(&x)? - mean(&y)?;
        if kind == 2 {
            let s = ((n - 1.0) * vx + (m - 1.0) * vy) / (n + m - 2.0);
            (d / (s * (1.0 / n + 1.0 / m)).sqrt(), n + m - 2.0)
        } else {
            let (p, q) = (vx / n, vy / m);
            (d / (p + q).sqrt(), (p + q) * (p + q) / (p * p / (n - 1.0) + q * q / (m - 1.0)))
        }
    };
    ok(t2(t, df) * if tails < 2.0 { 0.5 } else { 1.0 })
}
fn ftest(c: &Ctx, a: &[Value]) -> R {
    let (x, y) = (c.numv(&a[..1])?, c.numv(&a[1..2])?);
    let (p, q) = (var(&x, true)?, var(&y, true)?);
    ensure(p > 0.0 && q > 0.0, Er::Div0)?;
    let r = frt(p / q, x.len() as f64 - 1.0, y.len() as f64 - 1.0);
    ok(2.0 * r.min(1.0 - r))
}
fn ztest(c: &Ctx, a: &[Value]) -> R {
    let v = c.numv(&a[..1])?;
    let s = if a.has(2) { a.n(2) } else { var(&v, true)?.sqrt() };
    ok(1.0 - ncdf((mean(&v)? - a.n(1)) / (s / (v.len() as f64).sqrt())))
}
fn chitest(c: &Ctx, a: &[Value]) -> R {
    let (o, e) = (c.arr(&a[0])?, c.arr(&a[1])?);
    ensure(o.rows == e.rows && o.cols == e.cols, Er::NA)?;
    let mut s = 0.0;
    for (x, y) in o.data.iter().zip(&e.data) {
        let (x, y) = (x.num()?, y.num()?);
        ensure(y != 0.0, Er::Div0)?;
        s += (x - y) * (x - y) / y;
    }
    let df = if o.rows > 1 && o.cols > 1 { (o.rows - 1) * (o.cols - 1) } else { o.rows * o.cols - 1 };
    ensure(df > 0, Er::NA)?;
    ok(gammaq(df as f64 / 2.0, s / 2.0))
}

// 分布関数の本体（新旧の名前で共用）
type S = fn(&Ctx, &[Value]) -> R;
const BETA_DIST: S = |_, a| beta_dist(a.n(0), a.n(1), a.n(2), a.b(3), a.nd(4, 0.0), a.nd(5, 1.0));
fn beta_dist(x: f64, p: f64, q: f64, cum: bool, lo: f64, hi: f64) -> R {
    ensure(p > 0.0 && q > 0.0 && x >= lo && x <= hi && lo < hi, Er::Num)?;
    let z = (x - lo) / (hi - lo);
    ok(if cum { betai(p, q, z) } else { (gammaln(p + q) - gammaln(p) - gammaln(q)).exp() * z.powf(p - 1.0) * (1.0 - z).powf(q - 1.0) / (hi - lo) })
}
const BETA_INV: S = |_, a| {
    let (p, x, y, lo, hi) = (a.n(0), a.n(1), a.n(2), a.nd(3, 0.0), a.nd(4, 1.0));
    ensure(x > 0.0 && y > 0.0 && p > 0.0 && p <= 1.0, Er::Num)?;
    ok(lo + (hi - lo) * inv(&|z| betai(x, y, z), p, 0.0, 1.0, false))
};
const BINOM_DIST: S = |_, a| {
    let (k, n, p) = (a.n(0).trunc(), a.n(1).trunc(), a.n(2));
    ensure(k >= 0.0 && k <= n && (0.0..=1.0).contains(&p), Er::Num)?;
    ok(if a.b(3) { bcdf(k, n, p) } else { binom(k, n, p) })
};
const BINOM_INV: S = |_, a| {
    let (n, p, al) = (a.n(0).trunc(), a.n(1), a.n(2));
    ensure(n >= 0.0 && p > 0.0 && p < 1.0 && al > 0.0 && al < 1.0, Er::Num)?;
    let mut k = 0.0;
    while bcdf(k, n, p) < al && k < n {
        k += 1.0;
    }
    ok(k)
};
const CHI_RT: S = |_, a| {
    ensure(a.n(0) >= 0.0 && a.n(1) >= 1.0, Er::Num)?;
    ok(gammaq(a.n(1).trunc() / 2.0, a.n(0) / 2.0))
};
const CHI_INV_RT: S = |_, a| {
    let (p, d) = (a.n(0), a.n(1).trunc() / 2.0);
    ensure(p > 0.0 && p <= 1.0 && d >= 0.5, Er::Num)?;
    ok(inv(&|x| -gammaq(d, x / 2.0), -p, 0.0, 10.0, true))
};
const CONF_NORM: S = |_, a| {
    ensure(a.n(0) > 0.0 && a.n(0) < 1.0 && a.n(1) > 0.0 && a.n(2) >= 1.0, Er::Num)?;
    ok(-ninv(a.n(0) / 2.0) * a.n(1) / a.n(2).trunc().sqrt())
};
const COVAR_P: S = |c, a| {
    let (x, y) = xy(c, &a[0], &a[1])?;
    ok(sxy(&x, &y)? / x.len() as f64)
};
const EXPON: S = |_, a| {
    let (x, l) = (a.n(0), a.n(1));
    ensure(x >= 0.0 && l > 0.0, Er::Num)?;
    ok(if a.b(2) { -(-l * x).exp_m1() } else { l * (-l * x).exp() })
};
const F_RT: S = |_, a| {
    ensure(a.n(0) >= 0.0 && a.n(1) >= 1.0 && a.n(2) >= 1.0, Er::Num)?;
    ok(frt(a.n(0), a.n(1).trunc(), a.n(2).trunc()))
};
const F_INV_RT: S = |_, a| {
    let (p, x, y) = (a.n(0), a.n(1).trunc(), a.n(2).trunc());
    ensure(p > 0.0 && p <= 1.0 && x >= 1.0 && y >= 1.0, Er::Num)?;
    ok(inv(&|z| -frt(z, x, y), -p, 0.0, 10.0, true))
};
const FORECAST: S = |c, a| {
    let (y, x) = xy(c, &a[1], &a[2])?;
    let (m, b) = line(&y, &x)?;
    ok(a.n(0) * m + b)
};
const GAMMA_DIST: S = |_, a| {
    let (x, p, b) = (a.n(0), a.n(1), a.n(2));
    ensure(x >= 0.0 && p > 0.0 && b > 0.0, Er::Num)?;
    ok(if a.b(3) { gammap(p, x / b) } else { ((p - 1.0) * x.ln() - x / b - p * b.ln() - gammaln(p)).exp() })
};
const GAMMA_INV: S = |_, a| {
    let (q, p, b) = (a.n(0), a.n(1), a.n(2));
    ensure((0.0..1.0).contains(&q) && p > 0.0 && b > 0.0, Er::Num)?;
    ok(if q == 0.0 { 0.0 } else { b * inv(&|x| gammap(p, x), q, 0.0, 10.0, true) })
};
fn hyper(k: f64, n: f64, m: f64, t: f64) -> f64 {
    combin(m, k) * combin(t - m, n - k) / combin(t, n)
}
const LOGN_INV: S = |_, a| {
    ensure(a.n(0) > 0.0 && a.n(0) < 1.0 && a.n(2) > 0.0, Er::Num)?;
    ok((a.n(1) + a.n(2) * ninv(a.n(0))).exp())
};
const MODE1: S = |c, a| ok(mode(&c.numv(a)?)?.0);
fn negbinom(f: f64, s: f64, p: f64) -> f64 {
    combin(f + s - 1.0, s - 1.0) * p.powf(s) * (1.0 - p).powf(f)
}
const NORM_DIST: S = |_, a| {
    ensure(a.n(2) > 0.0, Er::Num)?;
    let z = (a.n(0) - a.n(1)) / a.n(2);
    ok(if a.b(3) { ncdf(z) } else { npdf(z) / a.n(2) })
};
const NORM_INV: S = |_, a| {
    ensure(a.n(0) > 0.0 && a.n(0) < 1.0 && a.n(2) > 0.0, Er::Num)?;
    ok(a.n(1) + a.n(2) * ninv(a.n(0)))
};
const NORMS_INV: S = |_, a| {
    ensure(a.n(0) > 0.0 && a.n(0) < 1.0, Er::Num)?;
    ok(ninv(a.n(0)))
};
const PERC: S = |c, a| ok(percentile(&c.numv(&a[..1])?, a.n(1), false)?);
const PERCRANK: S = |c, a| percentrank(&c.numv(&a[..1])?, a.n(1), a.nd(2, 3.0), false);
const POISSON: S = |_, a| {
    let (x, m) = (a.n(0).trunc(), a.n(1));
    ensure(x >= 0.0 && m >= 0.0, Er::Num)?;
    ok(if a.b(2) {
        gammaq(x + 1.0, m)
    } else if m == 0.0 {
        (x == 0.0) as u8 as f64
    } else {
        (x * m.ln() - m - gammaln(x + 1.0)).exp()
    })
};
const QUART: S = |c, a| {
    ensure((0.0..5.0).contains(&a.n(1)), Er::Num)?;
    ok(percentile(&c.numv(&a[..1])?, a.n(1).trunc() / 4.0, false)?)
};
const STDEV_S: S = |c, a| ok(var(&c.numv(a)?, true)?.sqrt());
const STDEV_P: S = |c, a| ok(var(&c.numv(a)?, false)?.sqrt());
const VAR_S: S = |c, a| ok(var(&c.numv(a)?, true)?);
const VAR_P: S = |c, a| ok(var(&c.numv(a)?, false)?);
const T_INV2: S = |_, a| {
    ensure(a.n(0) > 0.0 && a.n(0) <= 1.0 && a.n(1) >= 1.0, Er::Num)?;
    ok(tinv2(a.n(0), a.n(1).trunc()))
};
const WEIBULL: S = |_, a| {
    let (x, p, b) = (a.n(0), a.n(1), a.n(2));
    ensure(x >= 0.0 && p > 0.0 && b > 0.0, Er::Num)?;
    let e = (-(x / b).powf(p)).exp();
    ok(if a.b(3) { 1.0 - e } else { p / b.powf(p) * x.powf(p - 1.0) * e })
};
fn minmax(v: Vec<f64>, max: bool) -> R {
    ok(v.into_iter().reduce(if max { f64::max } else { f64::min }).unwrap_or(0.0))
}

pub const T: &[Row] = &[
    ("AVERAGE", "数値1,[数値2],...", "r*", |c, a| {
        let (mut s, mut n) = (0.0, 0.0);
        c.nums(a, &mut |x| {
            s += x;
            n += 1.0;
        })?;
        ensure(n > 0.0, Er::Div0)?;
        ok(s / n)
    }),
    ("AVERAGEA", "値1,[値2],...", "r*", |c, a| ok(mean(&numva(c, a)?)?)),
    ("AVERAGEIF", "範囲,条件,[平均対象範囲]", "rvr", |c, a| {
        let t = if a.has(2) { &a[2] } else { &a[0] };
        ok(mean(&cond_nums(c, t, &a[..2], true)?)?)
    }),
    ("AVERAGEIFS", "平均対象範囲,条件範囲1,条件1,...", "rrv**", |c, a| ok(mean(&cond_nums(c, &a[0], &a[1..], false)?)?)),
    ("COUNT", "値1,[値2],...", "r*", |c, a| {
        let mut n = 0.0;
        for x in a {
            c.each(x, &mut |v, r| {
                if matches!(v, Value::Num(_)) || (!r && v.num().is_ok()) {
                    n += 1.0;
                }
                Ok(())
            })?;
        }
        ok(n)
    }),
    ("COUNTA", "値1,[値2],...", "r*", |c, a| {
        let mut n = 0.0;
        for x in a {
            c.each(x, &mut |v, _| {
                n += !matches!(v, Value::Empty) as u8 as f64;
                Ok(())
            })?;
        }
        ok(n)
    }),
    ("COUNTBLANK", "範囲", "r", |c, a| {
        let Value::Ref(g) = &a[0] else { return Err(Er::Value) };
        let mut n = g.rows() as f64 * g.cols() as f64;
        c.each(&a[0], &mut |v, _| {
            n -= !matches!(v, Value::Str(s) if s.is_empty()) as u8 as f64;
            Ok(())
        })?;
        ok(n)
    }),
    ("COUNTIF", "範囲,検索条件", "rv", |c, a| {
        let mut n = 0.0;
        cond_each(c, a, &mut |_, _| n += 1.0)?;
        if let (Value::Ref(g), true) = (&a[0], matches!(crate::eval::Crit::parse(&a[1]), crate::eval::Crit::Blank | crate::eval::Crit::Empty)) {
            // 列全体を指定したとき、使っていない行の空白も数える
            let k = c.clip(*g);
            n += (g.rows() - k.rows()) as f64 * g.cols() as f64;
        }
        ok(n)
    }),
    ("COUNTIFS", "範囲1,条件1,...", "rv**", |c, a| {
        let mut n = 0.0;
        cond_each(c, a, &mut |_, _| n += 1.0)?;
        ok(n)
    }),
    ("MAX", "数値1,[数値2],...", "r*", |c, a| minmax(c.numv(a)?, true)),
    ("MIN", "数値1,[数値2],...", "r*", |c, a| minmax(c.numv(a)?, false)),
    ("MAXA", "値1,[値2],...", "r*", |c, a| minmax(numva(c, a)?, true)),
    ("MINA", "値1,[値2],...", "r*", |c, a| minmax(numva(c, a)?, false)),
    ("MAXIFS", "最大範囲,条件範囲1,条件1,...", "rrv**", |c, a| minmax(cond_nums(c, &a[0], &a[1..], false)?, true)),
    ("MINIFS", "最小範囲,条件範囲1,条件1,...", "rrv**", |c, a| minmax(cond_nums(c, &a[0], &a[1..], false)?, false)),
    ("MEDIAN", "数値1,[数値2],...", "r*", |c, a| ok(median(&c.numv(a)?)?)),
    ("MODE.SNGL", "数値1,[数値2],...", "r*", MODE1),
    ("MODE.MULT", "数値1,[数値2],...", "r*", |c, a| ok(Arr::col_vec(mode(&c.numv(a)?)?.1.into_iter().map(Value::Num).collect()))),
    ("LARGE", "配列,順位", "rn", |c, a| nth(&c.numv(&a[..1])?, a.n(1), true)),
    ("SMALL", "配列,順位", "rn", |c, a| nth(&c.numv(&a[..1])?, a.n(1), false)),
    ("RANK.EQ", "数値,参照,[順序]", "nrr", |c, a| rank(c, a, false)),
    ("RANK.AVG", "数値,参照,[順序]", "nrr", |c, a| rank(c, a, true)),
    ("PERCENTILE.INC", "配列,率", "rn", PERC),
    ("PERCENTILE.EXC", "配列,率", "rn", |c, a| ok(percentile(&c.numv(&a[..1])?, a.n(1), true)?)),
    ("QUARTILE.INC", "配列,戻り値", "rn", QUART),
    ("QUARTILE.EXC", "配列,戻り値", "rn", |c, a| {
        ensure((1.0..4.0).contains(&a.n(1)), Er::Num)?;
        ok(percentile(&c.numv(&a[..1])?, a.n(1).trunc() / 4.0, true)?)
    }),
    ("PERCENTRANK.INC", "配列,x,[有効桁数]", "rnn", PERCRANK),
    ("PERCENTRANK.EXC", "配列,x,[有効桁数]", "rnn", |c, a| percentrank(&c.numv(&a[..1])?, a.n(1), a.nd(2, 3.0), true)),
    ("STDEV.S", "数値1,[数値2],...", "r*", STDEV_S),
    ("STDEV.P", "数値1,[数値2],...", "r*", STDEV_P),
    ("STDEVA", "値1,[値2],...", "r*", |c, a| ok(var(&numva(c, a)?, true)?.sqrt())),
    ("STDEVPA", "値1,[値2],...", "r*", |c, a| ok(var(&numva(c, a)?, false)?.sqrt())),
    ("VAR.S", "数値1,[数値2],...", "r*", VAR_S),
    ("VAR.P", "数値1,[数値2],...", "r*", VAR_P),
    ("VARA", "値1,[値2],...", "r*", |c, a| ok(var(&numva(c, a)?, true)?)),
    ("VARPA", "値1,[値2],...", "r*", |c, a| ok(var(&numva(c, a)?, false)?)),
    ("DEVSQ", "数値1,[数値2],...", "r*", |c, a| {
        let v = c.numv(a)?;
        ensure(!v.is_empty(), Er::Num)?;
        ok(devsq(&v))
    }),
    ("AVEDEV", "数値1,[数値2],...", "r*", |c, a| {
        let v = c.numv(a)?;
        ensure(!v.is_empty(), Er::Num)?;
        let m = mean(&v)?;
        ok(v.iter().map(|x| (x - m).abs()).sum::<f64>() / v.len() as f64)
    }),
    ("GEOMEAN", "数値1,[数値2],...", "r*", |c, a| {
        let v = c.numv(a)?;
        ensure(!v.is_empty() && v.iter().all(|x| *x > 0.0), Er::Num)?;
        ok((v.iter().map(|x| x.ln()).sum::<f64>() / v.len() as f64).exp())
    }),
    ("HARMEAN", "数値1,[数値2],...", "r*", |c, a| {
        let v = c.numv(a)?;
        ensure(!v.is_empty() && v.iter().all(|x| *x > 0.0), Er::Num)?;
        ok(v.len() as f64 / v.iter().map(|x| 1.0 / x).sum::<f64>())
    }),
    ("TRIMMEAN", "配列,割合", "rn", |c, a| {
        let v = sorted(&c.numv(&a[..1])?);
        ensure((0.0..1.0).contains(&a.n(1)) && !v.is_empty(), Er::Num)?;
        let k = (v.len() as f64 * a.n(1) / 2.0 + 1e-9).floor() as usize;
        ok(mean(&v[k..v.len() - k])?)
    }),
    ("SKEW", "数値1,[数値2],...", "r*", |c, a| {
        let v = c.numv(a)?;
        let n = v.len() as f64;
        ensure(n >= 3.0, Er::Div0)?;
        let (m, s) = (mean(&v)?, var(&v, true)?.sqrt());
        ensure(s != 0.0, Er::Div0)?;
        ok(n / (n - 1.0) / (n - 2.0) * v.iter().map(|x| ((x - m) / s).powi(3)).sum::<f64>())
    }),
    ("SKEW.P", "数値1,[数値2],...", "r*", |c, a| {
        let v = c.numv(a)?;
        ensure(v.len() >= 3, Er::Div0)?;
        let (m, s) = (mean(&v)?, var(&v, false)?.sqrt());
        ensure(s != 0.0, Er::Div0)?;
        ok(v.iter().map(|x| ((x - m) / s).powi(3)).sum::<f64>() / v.len() as f64)
    }),
    ("KURT", "数値1,[数値2],...", "r*", |c, a| {
        let v = c.numv(a)?;
        let n = v.len() as f64;
        ensure(n >= 4.0, Er::Div0)?;
        let (m, s) = (mean(&v)?, var(&v, true)?.sqrt());
        ensure(s != 0.0, Er::Div0)?;
        let k: f64 = v.iter().map(|x| ((x - m) / s).powi(4)).sum();
        ok(n * (n + 1.0) / ((n - 1.0) * (n - 2.0) * (n - 3.0)) * k - 3.0 * (n - 1.0) * (n - 1.0) / ((n - 2.0) * (n - 3.0)))
    }),
    ("CORREL", "配列1,配列2", "rr", |c, a| {
        let (x, y) = xy(c, &a[0], &a[1])?;
        ok(correl(&x, &y)?)
    }),
    ("PEARSON", "配列1,配列2", "rr", |c, a| {
        let (x, y) = xy(c, &a[0], &a[1])?;
        ok(correl(&x, &y)?)
    }),
    ("RSQ", "既知のy,既知のx", "rr", |c, a| {
        let (x, y) = xy(c, &a[0], &a[1])?;
        ok(correl(&x, &y)?.powi(2))
    }),
    ("COVARIANCE.P", "配列1,配列2", "rr", COVAR_P),
    ("COVARIANCE.S", "配列1,配列2", "rr", |c, a| {
        let (x, y) = xy(c, &a[0], &a[1])?;
        ensure(x.len() > 1, Er::Div0)?;
        ok(sxy(&x, &y)? / (x.len() as f64 - 1.0))
    }),
    ("SLOPE", "既知のy,既知のx", "rr", |c, a| {
        let (y, x) = xy(c, &a[0], &a[1])?;
        ok(line(&y, &x)?.0)
    }),
    ("INTERCEPT", "既知のy,既知のx", "rr", |c, a| {
        let (y, x) = xy(c, &a[0], &a[1])?;
        ok(line(&y, &x)?.1)
    }),
    ("STEYX", "既知のy,既知のx", "rr", |c, a| {
        let (y, x) = xy(c, &a[0], &a[1])?;
        ensure(x.len() > 2, Er::Div0)?;
        ok(((devsq(&y) - sxy(&x, &y)?.powi(2) / devsq(&x)) / (x.len() as f64 - 2.0)).sqrt())
    }),
    ("FORECAST.LINEAR", "x,既知のy,既知のx", "nrr", FORECAST),
    ("FORECAST.ETS", "目標期日,値,タイムライン,[季節性],[補間],[集計]", "rrrnnn", |c, a| {
        let e = ets(c, &a[1], &a[2], a.nd(3, 1.0), a.nd(4, 1.0), a.nd(5, 1.0))?;
        each_num(c, &a[0], &|t| ok(e.at(e.steps(t)?)))
    }),
    ("FORECAST.ETS.CONFINT", "目標期日,値,タイムライン,[信頼レベル],[季節性],[補間],[集計]", "rrrnnnn", |c, a| {
        let lv = a.nd(3, 0.95);
        ensure(lv > 0.0 && lv < 1.0, Er::Num)?;
        let e = ets(c, &a[1], &a[2], a.nd(4, 1.0), a.nd(5, 1.0), a.nd(6, 1.0))?;
        each_num(c, &a[0], &|t| {
            let h = e.steps(t)?.round().max(1.0);
            let s: f64 = (1..h as usize)
                .map(|j| {
                    let k = e.a * (1.0 + e.b * j as f64) + if e.m > 1 && j % e.m == 0 { e.g * (1.0 - e.a) } else { 0.0 };
                    k * k
                })
                .sum();
            ok(ninv(0.5 + lv / 2.0) * e.rmse * (1.0 + s).sqrt())
        })
    }),
    ("FORECAST.ETS.SEASONALITY", "値,タイムライン,[補間],[集計]", "rrnn", |c, a| ok(ets(c, &a[0], &a[1], 1.0, a.nd(2, 1.0), a.nd(3, 1.0))?.m as f64)),
    ("FORECAST.ETS.STAT", "値,タイムライン,統計の種類,[季節性],[補間],[集計]", "rrnnnn", |c, a| {
        let e = ets(c, &a[0], &a[1], a.nd(3, 1.0), a.nd(4, 1.0), a.nd(5, 1.0))?;
        let k = a.n(2) as usize;
        ensure((1..=8).contains(&k), Er::Num)?;
        ok([e.a, e.b, e.g, e.mase, e.smape, e.mae, e.rmse, e.step][k - 1])
    }),
    ("LINEST", "既知のy,[既知のx],[定数],[補正]", "rrrr", |c, a| linest(c, a, false)),
    ("LOGEST", "既知のy,[既知のx],[定数],[補正]", "rrrr", |c, a| linest(c, a, true)),
    ("TREND", "既知のy,[既知のx],[新しいx],[定数]", "rrrr", |c, a| trend(c, a, false)),
    ("GROWTH", "既知のy,[既知のx],[新しいx],[定数]", "rrrr", |c, a| trend(c, a, true)),
    ("FREQUENCY", "データ配列,区間配列", "rr", |c, a| {
        let v = c.numv(&a[..1])?;
        let b = c.numv(&a[1..2])?;
        let mut idx: Vec<usize> = (0..b.len()).collect();
        idx.sort_by(|x, y| b[*x].total_cmp(&b[*y]));
        let mut o = vec![0.0; b.len() + 1];
        for x in v {
            let k = idx.iter().find(|i| x <= b[**i]).copied().unwrap_or(b.len());
            o[k] += 1.0;
        }
        ok(Arr::col_vec(o.into_iter().map(Value::Num).collect()))
    }),
    ("PROB", "x範囲,確率範囲,下限,[上限]", "rrnn", |c, a| {
        let (x, p) = xy(c, &a[0], &a[1])?;
        ensure(p.iter().all(|q| (0.0..=1.0).contains(q)) && (p.iter().sum::<f64>() - 1.0).abs() < 1e-9, Er::Num)?;
        let hi = a.nd(3, a.n(2));
        ok(x.iter().zip(&p).filter(|(x, _)| **x >= a.n(2) && **x <= hi).map(|(_, p)| p).sum::<f64>())
    }),
    ("PERMUT", "標本数,抜き取り数", "nn", |_, a| {
        let (n, k) = (a.n(0).trunc(), a.n(1).trunc());
        ensure(n > 0.0 && k >= 0.0 && k <= n, Er::Num)?;
        ok((0..k as u64).map(|i| n - i as f64).product::<f64>())
    }),
    ("PERMUTATIONA", "総数,抜き取り数", "nn", |_, a| {
        ensure(a.n(0) >= 0.0 && a.n(1) >= 0.0, Er::Num)?;
        ok(a.n(0).trunc().powf(a.n(1).trunc()))
    }),
    ("STANDARDIZE", "x,平均,標準偏差", "nnn", |_, a| {
        ensure(a.n(2) > 0.0, Er::Num)?;
        ok((a.n(0) - a.n(1)) / a.n(2))
    }),
    f1!("FISHER", x, if x.abs() >= 1.0 { Value::Err(Er::Num) } else { x.atanh().into() }),
    f1!("FISHERINV", x, x.tanh()),
    f1!("GAMMA", x, if x == 0.0 || (x < 0.0 && x.fract() == 0.0) { Value::Err(Er::Num) } else { gamma(x).into() }),
    f1!("GAMMALN", x, if x <= 0.0 { Value::Err(Er::Num) } else { gammaln(x).into() }),
    f1!("GAMMALN.PRECISE", x, if x <= 0.0 { Value::Err(Er::Num) } else { gammaln(x).into() }),
    f1!("GAUSS", x, ncdf(x) - 0.5),
    f1!("PHI", x, npdf(x)),
    ("NORM.DIST", "x,平均,標準偏差,関数形式", "nnnb", NORM_DIST),
    ("NORM.INV", "確率,平均,標準偏差", "nnn", NORM_INV),
    ("NORM.S.DIST", "z,関数形式", "nb", |_, a| ok(if a.b(1) { ncdf(a.n(0)) } else { npdf(a.n(0)) })),
    ("NORM.S.INV", "確率", "n", NORMS_INV),
    ("LOGNORM.DIST", "x,平均,標準偏差,関数形式", "nnnb", |_, a| {
        ensure(a.n(0) > 0.0 && a.n(2) > 0.0, Er::Num)?;
        let z = (a.n(0).ln() - a.n(1)) / a.n(2);
        ok(if a.b(3) { ncdf(z) } else { npdf(z) / a.n(0) / a.n(2) })
    }),
    ("LOGNORM.INV", "確率,平均,標準偏差", "nnn", LOGN_INV),
    ("T.DIST", "x,自由度,関数形式", "nnb", |_, a| {
        let (x, d) = (a.n(0), a.n(1).trunc());
        ensure(d >= 1.0, Er::Num)?;
        ok(if a.b(2) { tcdf(x, d) } else { (gammaln((d + 1.0) / 2.0) - gammaln(d / 2.0)).exp() / (d * PI).sqrt() * (1.0 + x * x / d).powf(-(d + 1.0) / 2.0) })
    }),
    ("T.DIST.2T", "x,自由度", "nn", |_, a| {
        ensure(a.n(0) >= 0.0 && a.n(1) >= 1.0, Er::Num)?;
        ok(t2(a.n(0), a.n(1).trunc()))
    }),
    ("T.DIST.RT", "x,自由度", "nn", |_, a| {
        ensure(a.n(1) >= 1.0, Er::Num)?;
        ok(tcdf(-a.n(0), a.n(1).trunc()))
    }),
    ("T.INV", "確率,自由度", "nn", |_, a| {
        let (p, d) = (a.n(0), a.n(1).trunc());
        ensure(p > 0.0 && p < 1.0 && d >= 1.0, Er::Num)?;
        ok(if p == 0.5 {
            0.0
        } else if p < 0.5 {
            -tinv2(2.0 * p, d)
        } else {
            tinv2(2.0 * (1.0 - p), d)
        })
    }),
    ("T.INV.2T", "確率,自由度", "nn", T_INV2),
    ("T.TEST", "配列1,配列2,尾部,検定の種類", "rrnn", ttest),
    ("CHISQ.DIST", "x,自由度,関数形式", "nnb", |_, a| {
        let (x, d) = (a.n(0), a.n(1).trunc() / 2.0);
        ensure(x >= 0.0 && d >= 0.5, Er::Num)?;
        ok(if a.b(2) { gammap(d, x / 2.0) } else { ((d - 1.0) * x.ln() - x / 2.0 - d * 2f64.ln() - gammaln(d)).exp() })
    }),
    ("CHISQ.DIST.RT", "x,自由度", "nn", CHI_RT),
    ("CHISQ.INV", "確率,自由度", "nn", |_, a| {
        let (p, d) = (a.n(0), a.n(1).trunc() / 2.0);
        ensure((0.0..1.0).contains(&p) && d >= 0.5, Er::Num)?;
        ok(if p == 0.0 { 0.0 } else { inv(&|x| gammap(d, x / 2.0), p, 0.0, 10.0, true) })
    }),
    ("CHISQ.INV.RT", "確率,自由度", "nn", CHI_INV_RT),
    ("CHISQ.TEST", "実測値範囲,期待値範囲", "rr", chitest),
    ("F.DIST", "x,自由度1,自由度2,関数形式", "nnnb", |_, a| {
        let (x, p, q) = (a.n(0), a.n(1).trunc(), a.n(2).trunc());
        ensure(x >= 0.0 && p >= 1.0 && q >= 1.0, Er::Num)?;
        if a.b(3) {
            return ok(fcdf(x, p, q));
        }
        let l = gammaln((p + q) / 2.0) - gammaln(p / 2.0) - gammaln(q / 2.0) + p / 2.0 * (p / q).ln();
        ok(l.exp() * x.powf(p / 2.0 - 1.0) * (1.0 + p * x / q).powf(-(p + q) / 2.0))
    }),
    ("F.DIST.RT", "x,自由度1,自由度2", "nnn", F_RT),
    ("F.INV", "確率,自由度1,自由度2", "nnn", |_, a| {
        let (p, x, y) = (a.n(0), a.n(1).trunc(), a.n(2).trunc());
        ensure((0.0..1.0).contains(&p) && x >= 1.0 && y >= 1.0, Er::Num)?;
        ok(if p == 0.0 { 0.0 } else { inv(&|z| fcdf(z, x, y), p, 0.0, 10.0, true) })
    }),
    ("F.INV.RT", "確率,自由度1,自由度2", "nnn", F_INV_RT),
    ("F.TEST", "配列1,配列2", "rr", ftest),
    ("Z.TEST", "配列,x,[σ]", "rnn", ztest),
    ("BETA.DIST", "x,α,β,関数形式,[A],[B]", "nnnbnn", BETA_DIST),
    ("BETA.INV", "確率,α,β,[A],[B]", "nnnnn", BETA_INV),
    ("BINOM.DIST", "成功数,試行回数,成功率,関数形式", "nnnb", BINOM_DIST),
    ("BINOM.DIST.RANGE", "試行回数,成功率,成功数,[成功数2]", "nnnn", |_, a| {
        let (n, p, k) = (a.n(0).trunc(), a.n(1), a.n(2).trunc());
        let k2 = a.nd(3, k).trunc();
        ensure((0.0..=1.0).contains(&p) && k >= 0.0 && k <= k2 && k2 <= n, Er::Num)?;
        ok(if k == k2 { binom(k, n, p) } else { bcdf(k2, n, p) - bcdf(k - 1.0, n, p) })
    }),
    ("BINOM.INV", "試行回数,成功率,α", "nnn", BINOM_INV),
    ("NEGBINOM.DIST", "失敗数,成功数,成功率,関数形式", "nnnb", |_, a| {
        let (f, s, p) = (a.n(0).trunc(), a.n(1).trunc(), a.n(2));
        ensure(f >= 0.0 && s >= 1.0 && (0.0..=1.0).contains(&p), Er::Num)?;
        ok(if a.b(3) { betai(s, f + 1.0, p) } else { negbinom(f, s, p) })
    }),
    ("HYPGEOM.DIST", "標本の成功数,標本数,母集団の成功数,母集団の大きさ,関数形式", "nnnnb", |_, a| {
        let (k, n, m, t) = (a.n(0).trunc(), a.n(1).trunc(), a.n(2).trunc(), a.n(3).trunc());
        ensure(k >= 0.0 && k <= n.min(m) && k >= n - t + m && n <= t && m <= t && n > 0.0, Er::Num)?;
        ok(if a.b(4) { (0..=k as u64).map(|i| i as f64).filter(|i| n - i <= t - m).map(|i| hyper(i, n, m, t)).sum() } else { hyper(k, n, m, t) })
    }),
    ("POISSON.DIST", "イベント数,平均,関数形式", "nnb", POISSON),
    ("EXPON.DIST", "x,λ,関数形式", "nnb", EXPON),
    ("GAMMA.DIST", "x,α,β,関数形式", "nnnb", GAMMA_DIST),
    ("GAMMA.INV", "確率,α,β", "nnn", GAMMA_INV),
    ("WEIBULL.DIST", "x,α,β,関数形式", "nnnb", WEIBULL),
    ("CONFIDENCE.NORM", "α,標準偏差,標本数", "nnn", CONF_NORM),
    ("CONFIDENCE.T", "α,標準偏差,標本数", "nnn", |_, a| {
        let n = a.n(2).trunc();
        ensure(a.n(0) > 0.0 && a.n(0) < 1.0 && a.n(1) > 0.0 && n >= 1.0, Er::Num)?;
        ensure(n > 1.0, Er::Div0)?;
        ok(tinv2(a.n(0), n - 1.0) * a.n(1) / n.sqrt())
    }),
];

pub const COMPAT: &[Row] = &[
    ("BETADIST", "x,α,β,[A],[B]", "nnnnn", |_, a| beta_dist(a.n(0), a.n(1), a.n(2), true, a.nd(3, 0.0), a.nd(4, 1.0))),
    ("BETAINV", "確率,α,β,[A],[B]", "nnnnn", BETA_INV),
    ("BINOMDIST", "成功数,試行回数,成功率,関数形式", "nnnb", BINOM_DIST),
    ("CHIDIST", "x,自由度", "nn", CHI_RT),
    ("CHIINV", "確率,自由度", "nn", CHI_INV_RT),
    ("CHITEST", "実測値範囲,期待値範囲", "rr", chitest),
    ("CONFIDENCE", "α,標準偏差,標本数", "nnn", CONF_NORM),
    ("COVAR", "配列1,配列2", "rr", COVAR_P),
    ("CRITBINOM", "試行回数,成功率,α", "nnn", BINOM_INV),
    ("EXPONDIST", "x,λ,関数形式", "nnb", EXPON),
    ("FDIST", "x,自由度1,自由度2", "nnn", F_RT),
    ("FINV", "確率,自由度1,自由度2", "nnn", F_INV_RT),
    ("FORECAST", "x,既知のy,既知のx", "nrr", FORECAST),
    ("FTEST", "配列1,配列2", "rr", ftest),
    ("GAMMADIST", "x,α,β,関数形式", "nnnb", GAMMA_DIST),
    ("GAMMAINV", "確率,α,β", "nnn", GAMMA_INV),
    ("HYPGEOMDIST", "標本の成功数,標本数,母集団の成功数,母集団の大きさ", "nnnn", |_, a| {
        let (k, n, m, t) = (a.n(0).trunc(), a.n(1).trunc(), a.n(2).trunc(), a.n(3).trunc());
        ensure(k >= 0.0 && k <= n.min(m) && k >= n - t + m && n <= t && m <= t, Er::Num)?;
        ok(hyper(k, n, m, t))
    }),
    ("LOGINV", "確率,平均,標準偏差", "nnn", LOGN_INV),
    ("LOGNORMDIST", "x,平均,標準偏差", "nnn", |_, a| {
        ensure(a.n(0) > 0.0 && a.n(2) > 0.0, Er::Num)?;
        ok(ncdf((a.n(0).ln() - a.n(1)) / a.n(2)))
    }),
    ("MODE", "数値1,[数値2],...", "r*", MODE1),
    ("NEGBINOMDIST", "失敗数,成功数,成功率", "nnn", |_, a| {
        ensure(a.n(0) >= 0.0 && a.n(1) >= 1.0 && (0.0..=1.0).contains(&a.n(2)), Er::Num)?;
        ok(negbinom(a.n(0).trunc(), a.n(1).trunc(), a.n(2)))
    }),
    ("NORMDIST", "x,平均,標準偏差,関数形式", "nnnb", NORM_DIST),
    ("NORMINV", "確率,平均,標準偏差", "nnn", NORM_INV),
    f1!("NORMSDIST", x, ncdf(x)),
    ("NORMSINV", "確率", "n", NORMS_INV),
    ("PERCENTILE", "配列,率", "rn", PERC),
    ("PERCENTRANK", "配列,x,[有効桁数]", "rnn", PERCRANK),
    ("POISSON", "イベント数,平均,関数形式", "nnb", POISSON),
    ("QUARTILE", "配列,戻り値", "rn", QUART),
    ("RANK", "数値,参照,[順序]", "nrr", |c, a| rank(c, a, false)),
    ("STDEV", "数値1,[数値2],...", "r*", STDEV_S),
    ("STDEVP", "数値1,[数値2],...", "r*", STDEV_P),
    ("TDIST", "x,自由度,尾部", "nnn", |_, a| {
        ensure(a.n(0) >= 0.0 && a.n(1) >= 1.0 && (1.0..3.0).contains(&a.n(2)), Er::Num)?;
        ok(t2(a.n(0), a.n(1).trunc()) * if a.n(2) < 2.0 { 0.5 } else { 1.0 })
    }),
    ("TINV", "確率,自由度", "nn", T_INV2),
    ("TTEST", "配列1,配列2,尾部,検定の種類", "rrnn", ttest),
    ("VAR", "数値1,[数値2],...", "r*", VAR_S),
    ("VARP", "数値1,[数値2],...", "r*", VAR_P),
    ("WEIBULL", "x,α,β,関数形式", "nnnb", WEIBULL),
    ("ZTEST", "配列,x,[σ]", "rnn", ztest),
];

// ───────── データベース関数 ─────────
/// 条件に合う行の、指定した列の値
fn db(c: &Ctx, a: &[Value]) -> Result<Vec<Value>, Er> {
    let (d, q) = (c.arr(&a[0])?, c.arr(&a[2])?);
    let find = |t: &Value| -> Option<usize> { (0..d.cols).find(|i| t.cmp(d.at(0, *i)) == std::cmp::Ordering::Equal && !t.is_empty()) };
    let col = match c.deref(a[1].clone()) {
        Value::Missing | Value::Empty => None,
        Value::Num(n) => {
            ensure(n >= 1.0 && n as usize <= d.cols, Er::Value)?;
            Some(n as usize - 1)
        }
        Value::Err(e) => return Err(e),
        v => Some(find(&v).ok_or(Er::Value)?),
    };
    let mut o = vec![];
    for r in 1..d.rows {
        let hit = (1..q.rows).any(|k| {
            (0..q.cols).all(|j| {
                let v = q.at(k, j);
                if v.is_empty() {
                    return true;
                }
                let Some(i) = find(q.at(0, j)) else { return matches!(v, Value::Bool(true)) };
                // 演算子のない文字列は前方一致
                let cr = match v {
                    Value::Str(s) if !s.starts_with(['=', '<', '>']) && crate::numfmt::parse_number(s).is_none() => crate::eval::Crit::parse(&format!("{s}*").into()),
                    v => crate::eval::Crit::parse(v),
                };
                cr.test(d.at(r, i))
            })
        });
        if hit {
            o.push(col.map_or(Value::Num(1.0), |i| d.at(r, i).clone()));
        }
    }
    Ok(o)
}
fn dbn(c: &Ctx, a: &[Value]) -> Result<Vec<f64>, Er> {
    let mut o = vec![];
    for v in db(c, a)? {
        match v {
            Value::Num(n) => o.push(n),
            Value::Err(e) => return Err(e),
            _ => {}
        }
    }
    Ok(o)
}
const DA: &str = "データベース,フィールド,検索条件";
pub const DB: &[Row] = &[
    ("DSUM", DA, "rrr", |c, a| ok(dbn(c, a)?.iter().sum::<f64>())),
    ("DAVERAGE", DA, "rrr", |c, a| ok(mean(&dbn(c, a)?)?)),
    ("DCOUNT", DA, "rrr", |c, a| ok(dbn(c, a)?.len() as f64)),
    ("DCOUNTA", DA, "rrr", |c, a| ok(db(c, a)?.iter().filter(|v| !v.is_empty()).count() as f64)),
    ("DGET", DA, "rrr", |c, a| {
        let mut v = db(c, a)?;
        ensure(!v.is_empty(), Er::Value)?;
        ensure(v.len() == 1, Er::Num)?;
        Ok(v.remove(0))
    }),
    ("DMAX", DA, "rrr", |c, a| minmax(dbn(c, a)?, true)),
    ("DMIN", DA, "rrr", |c, a| minmax(dbn(c, a)?, false)),
    ("DPRODUCT", DA, "rrr", |c, a| super::math::aggregate(6, &dbn(c, a)?, 0, 0.0)),
    ("DSTDEV", DA, "rrr", |c, a| ok(var(&dbn(c, a)?, true)?.sqrt())),
    ("DSTDEVP", DA, "rrr", |c, a| ok(var(&dbn(c, a)?, false)?.sqrt())),
    ("DVAR", DA, "rrr", |c, a| ok(var(&dbn(c, a)?, true)?)),
    ("DVARP", DA, "rrr", |c, a| ok(var(&dbn(c, a)?, false)?)),
];
