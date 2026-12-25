use super::date::{days360, edate, yearfrac};
use super::*;
use crate::numfmt::{is_leap, month_days, serial, ymd};

fn pmt(r: f64, n: f64, pv: f64, fv: f64, t: f64) -> f64 {
    if r == 0.0 {
        return -(pv + fv) / n;
    }
    let k = (1.0 + r).powf(n);
    -(pv * k + fv) * r / ((1.0 + r * t) * (k - 1.0))
}
fn fv(r: f64, n: f64, p: f64, pv: f64, t: f64) -> f64 {
    if r == 0.0 {
        return -(pv + p * n);
    }
    let k = (1.0 + r).powf(n);
    -(pv * k + p * (1.0 + r * t) * (k - 1.0) / r)
}
fn ty(a: &[Value], i: usize) -> f64 {
    (a.n(i) != 0.0) as u8 as f64
}
fn ipmt(r: f64, per: f64, n: f64, pv: f64, f: f64, t: f64) -> f64 {
    let p = pmt(r, n, pv, f, t);
    if per == 1.0 {
        return if t == 1.0 { 0.0 } else { -pv * r };
    }
    if t == 1.0 {
        (fv(r, per - 2.0, p, pv, 1.0) - p) * r
    } else {
        fv(r, per - 1.0, p, pv, 0.0) * r
    }
}
/// 方程式 f(x)=0 を解く。まずニュートン法、だめなら符号の変わる区間を探して二分法
pub fn solve(f: &dyn Fn(f64) -> f64, guess: f64, lo: f64) -> Result<f64, Er> {
    let mut x = guess;
    for _ in 0..60 {
        let y = f(x);
        if !y.is_finite() {
            break;
        }
        let h = (x.abs() * 1e-6).max(1e-8);
        let d = (f(x + h) - f(x - h)) / (2.0 * h);
        if d == 0.0 || !d.is_finite() {
            break;
        }
        let nx = x - y / d;
        if nx <= lo || !nx.is_finite() {
            break;
        }
        if (nx - x).abs() < 1e-13 * nx.abs().max(1.0) {
            return Ok(nx);
        }
        x = nx;
    }
    if f(x).abs() < 1e-9 && x > lo {
        return Ok(x);
    }
    let pts: Vec<f64> = (1..400).map(|i| lo + 0.001 * 1.04f64.powi(i)).collect();
    for w in pts.windows(2) {
        let (mut a, mut b) = (w[0], w[1]);
        let (fa, fb) = (f(a), f(b));
        if fa.is_finite() && fb.is_finite() && fa * fb <= 0.0 {
            for _ in 0..200 {
                let m = (a + b) / 2.0;
                if f(m) * fa > 0.0 {
                    a = m
                } else {
                    b = m
                }
            }
            return Ok((a + b) / 2.0);
        }
    }
    Err(Er::Num)
}
fn npv(r: f64, v: &[f64]) -> f64 {
    v.iter().rev().fold(0.0, |s, x| (s + x) / (1.0 + r))
}
fn mixed(v: &[f64]) -> Result<(), Er> {
    ensure(v.iter().any(|x| *x > 0.0) && v.iter().any(|x| *x < 0.0), Er::Num)
}
fn xdates(c: &Ctx, v: &Value, d: &Value) -> Result<(Vec<f64>, Vec<f64>), Er> {
    let (v, d) = (c.numv(std::slice::from_ref(v))?, c.numv(std::slice::from_ref(d))?);
    ensure(v.len() == d.len() && !v.is_empty() && d.iter().all(|x| *x >= d[0]), Er::Num)?;
    Ok((v, d.into_iter().map(f64::floor).collect()))
}
fn ddb(cost: f64, salv: f64, life: f64, per: f64, k: f64) -> f64 {
    let r = (k / life).min(1.0);
    let o = if r == 1.0 {
        if per == 1.0 {
            cost
        } else {
            0.0
        }
    } else {
        cost * (1.0 - r).powf(per - 1.0)
    };
    let n = cost * (1.0 - r).powf(per);
    if n < salv { o - salv } else { o - n }.max(0.0)
}
fn vdb(cost: f64, salv: f64, life: f64, s: f64, e: f64, k: f64, nosw: bool) -> f64 {
    // 期間をまたぐ端数は按分する
    let mut total = 0.0;
    let mut book = cost;
    let mut sl = false;
    let mut per = 0.0;
    while per < e {
        let mut d = (book * (k / life).min(1.0)).min((book - salv).max(0.0));
        if !nosw {
            let l = (book - salv).max(0.0) / (life - per).max(1e-12);
            if sl || l > d {
                sl = true;
                d = l.min((book - salv).max(0.0));
            }
        }
        let w = (e.min(per + 1.0) - s.max(per)).max(0.0);
        total += d * w;
        book -= d;
        per += 1.0;
    }
    total
}

// ───────── 債券 ─────────
fn yfrac(a: f64, b: f64, basis: i32) -> Result<f64, Er> {
    yearfrac(a, b, basis)
}
fn eom(s: f64) -> bool {
    let (y, m, d) = ymd(s);
    d == month_days(y, m)
}
struct Coup {
    prev: f64,
    next: f64,
    n: f64,
}
fn shift(mat: f64, months: i64) -> f64 {
    let r = edate(mat, months);
    if eom(mat) {
        let (y, m, _) = ymd(r);
        serial(y, m, month_days(y, m))
    } else {
        r
    }
}
fn coup(s: f64, m: f64, f: f64) -> Coup {
    let step = (12.0 / f) as i64;
    let mut n = 0;
    while shift(m, -step * (n + 1)) > s {
        n += 1;
    }
    Coup { prev: shift(m, -step * (n + 1)), next: shift(m, -step * n), n: n as f64 + 1.0 }
}
fn bond(a: &[Value], s: usize, m: usize, f: usize, b: usize) -> Result<(f64, f64, f64, i32), Er> {
    let (s, m, f, b) = (a.n(s).floor(), a.n(m).floor(), a.n(f).trunc(), a.n(b) as i32);
    ensure(s < m && matches!(f as i32, 1 | 2 | 4) && (0..=4).contains(&b) && s >= 1.0, Er::Num)?;
    Ok((s, m, f, b))
}
fn dcount(a: f64, b: f64, basis: i32) -> f64 {
    match basis {
        0 => days360(a, b, false),
        4 => days360(a, b, true),
        _ => b - a,
    }
}
fn cdays(k: &Coup, f: f64, basis: i32) -> f64 {
    match basis {
        1 => k.next - k.prev,
        3 => 365.0 / f,
        _ => 360.0 / f,
    }
}
/// (経過日数, 次の利払までの日数, 期間の日数, 残り利払回数)
fn cparts(s: f64, m: f64, f: f64, b: i32) -> (f64, f64, f64, f64) {
    let k = coup(s, m, f);
    let e = cdays(&k, f, b);
    let acc = dcount(k.prev, s, b);
    let nsc = if b == 0 || b == 4 { e - acc } else { k.next - s };
    (acc, nsc, e, k.n)
}
fn price(s: f64, m: f64, rate: f64, y: f64, red: f64, f: f64, b: i32) -> f64 {
    let (acc, dsc, e, n) = cparts(s, m, f, b);
    let c = 100.0 * rate / f;
    if n == 1.0 {
        return (red + c) / (1.0 + dsc / e * y / f) - c * acc / e;
    }
    let v = 1.0 + y / f;
    let t = dsc / e;
    red / v.powf(n - 1.0 + t) + (0..n as i32).map(|k| c / v.powf(k as f64 + t)).sum::<f64>() - c * acc / e
}
fn duration(a: &[Value]) -> Result<(f64, f64, f64), Er> {
    let (s, m, f, b) = bond(a, 0, 1, 4, 5)?;
    let (cp, y) = (a.n(2), a.n(3));
    ensure(cp >= 0.0 && y >= 0.0, Er::Num)?;
    let (_, dsc, e, n) = cparts(s, m, f, b);
    let (c, v, t) = (100.0 * cp / f, 1.0 + y / f, dsc / e);
    let (mut p, mut w) = (0.0, 0.0);
    for k in 0..n as i32 {
        let x = k as f64 + t;
        let cf = (c + if k as f64 == n - 1.0 { 100.0 } else { 0.0 }) / v.powf(x);
        p += cf;
        w += cf * x;
    }
    Ok((w / p / f, y, f))
}
fn two(a: &[Value], b: usize) -> Result<(f64, f64, i32), Er> {
    let (s, m, b) = (a.n(0).floor(), a.n(1).floor(), a.n(b) as i32);
    ensure(s < m && (0..=4).contains(&b), Er::Num)?;
    Ok((s, m, b))
}
fn oddf(s: f64, m: f64, iss: f64, fc: f64, rate: f64, y: f64, red: f64, f: f64, b: i32) -> f64 {
    let step = (12.0 / f) as i64;
    let n = {
        let mut n = 0;
        while shift(m, -step * n) > fc {
            n += 1;
        }
        n as f64
    };
    let c = 100.0 * rate / f;
    let v = 1.0 + y / f;
    let prev = shift(fc, -step);
    let len = |p: f64, q: f64| match b {
        1 => q - p,
        3 => 365.0 / f,
        _ => 360.0 / f,
    };
    if iss >= prev {
        let e = len(prev, fc);
        let (dfc, dsc, acc) = (dcount(iss, fc, b), dcount(s, fc, b), dcount(iss, s, b));
        let t = dsc / e;
        return red / v.powf(n + t) + c * dfc / e / v.powf(t) + (1..=n as i32).map(|k| c / v.powf(k as f64 + t)).sum::<f64>() - c * acc / e;
    }
    // 最初の期間が通常より長い場合
    let (mut dc, mut ac, mut end) = (0.0, 0.0, fc);
    let mut nq = 0.0;
    let mut dsc = 0.0;
    while end > iss {
        let st = shift(end, -step);
        let l = len(st, end);
        dc += dcount(st.max(iss), end, b) / l;
        if s > st.max(iss) {
            ac += dcount(st.max(iss), s.min(end), b) / l;
        }
        if s >= st && s < end {
            dsc = dcount(s, end, b) / l;
        } else if s < st {
            nq += 1.0;
        }
        end = st;
    }
    let t = nq + dsc;
    red / v.powf(n + t) + c * dc / v.powf(t) + (1..=n as i32).map(|k| c / v.powf(k as f64 + t)).sum::<f64>() - c * ac
}
/// 最後の期間が半端な債券の (Σ DC/NL, Σ A/NL, Σ DSC/NL)
fn oddl(s: f64, m: f64, li: f64, f: f64, b: i32) -> (f64, f64, f64) {
    let step = (12.0 / f) as i64;
    let (mut dc, mut ac, mut ds) = (0.0, 0.0, 0.0);
    let mut k = 0;
    loop {
        let st = shift(li, step * k);
        if st >= m {
            break;
        }
        let en = shift(li, step * (k + 1));
        let l = match b {
            1 => en - st,
            3 => 365.0 / f,
            _ => 360.0 / f,
        };
        let e = en.min(m);
        dc += dcount(st, e, b) / l;
        if s > st {
            ac += dcount(st, s.min(e), b) / l;
        }
        if s < e {
            ds += dcount(s.max(st), e, b) / l;
        }
        k += 1;
    }
    (dc, ac, ds)
}
fn amor(a: &[Value], deg: bool) -> R {
    let (cost, date, first, salv, per, rate, b) = (a.n(0), a.n(1).floor(), a.n(2).floor(), a.n(3), a.n(4).trunc(), a.n(5), a.n(6) as i32);
    ensure(cost > 0.0 && rate > 0.0 && per >= 0.0 && date <= first && salv <= cost, Er::Num)?;
    let yf = if b == 1 {
        let y = ymd(date).0;
        (first - date) / if is_leap(y) { 366.0 } else { 365.0 }
    } else {
        yfrac(date, first, b)?
    };
    if !deg {
        let d = cost * rate;
        let d0 = yf * rate * cost;
        let left = cost - salv;
        let full = ((left - d0) / d).trunc();
        return ok(if per == 0.0 {
            d0
        } else if per <= full {
            d
        } else if per == full + 1.0 {
            left - d * full - d0
        } else {
            0.0
        });
    }
    let life = 1.0 / rate;
    let co = if life < 3.0 {
        1.0
    } else if life < 5.0 {
        1.5
    } else if life <= 6.0 {
        2.0
    } else {
        2.5
    };
    let r = rate * co;
    let mut n = (yf * r * cost).round();
    let mut c = cost - n;
    let mut rest = c - salv;
    for k in 0..per as i32 {
        n = (r * c).round();
        rest -= n;
        if rest < 0.0 {
            return ok(match per as i32 - k {
                0 | 1 => (c * 0.5).round(),
                _ => 0.0,
            });
        }
        c -= n;
    }
    ok(n)
}

pub const T: &[Row] = &[
    ("PMT", "利率,期間,現在価値,[将来価値],[支払期日]", "nnnnn", |_, a| {
        ensure(a.n(1) != 0.0, Er::Num)?;
        ok(pmt(a.n(0), a.n(1), a.n(2), a.n(3), ty(a, 4)))
    }),
    ("FV", "利率,期間,定期支払額,[現在価値],[支払期日]", "nnnnn", |_, a| ok(fv(a.n(0), a.n(1), a.n(2), a.n(3), ty(a, 4)))),
    ("PV", "利率,期間,定期支払額,[将来価値],[支払期日]", "nnnnn", |_, a| {
        let (r, n, p, f, t) = (a.n(0), a.n(1), a.n(2), a.n(3), ty(a, 4));
        if r == 0.0 {
            return ok(-(f + p * n));
        }
        let k = (1.0 + r).powf(n);
        ok(-(f + p * (1.0 + r * t) * (k - 1.0) / r) / k)
    }),
    ("NPER", "利率,定期支払額,現在価値,[将来価値],[支払期日]", "nnnnn", |_, a| {
        let (r, p, v, f, t) = (a.n(0), a.n(1), a.n(2), a.n(3), ty(a, 4));
        if r == 0.0 {
            ensure(p != 0.0, Er::Num)?;
            return ok(-(v + f) / p);
        }
        let q = p * (1.0 + r * t) / r;
        ok(((q - f) / (v + q)).ln() / (1.0 + r).ln())
    }),
    ("RATE", "期間,定期支払額,現在価値,[将来価値],[支払期日],[推定値]", "nnnnnn", |_, a| {
        let (n, p, v, f, t) = (a.n(0), a.n(1), a.n(2), a.n(3), ty(a, 4));
        ensure(n > 0.0, Er::Num)?;
        ok(solve(
            &|r| {
                if r.abs() < 1e-12 {
                    v + p * n + f
                } else {
                    let k = (1.0 + r).powf(n);
                    v * k + p * (1.0 + r * t) * (k - 1.0) / r + f
                }
            },
            a.nd(5, 0.1),
            -1.0,
        )?)
    }),
    ("IPMT", "利率,期,期間,現在価値,[将来価値],[支払期日]", "nnnnnn", |_, a| {
        ensure(a.n(1) >= 1.0 && a.n(1) < a.n(2) + 1.0, Er::Num)?;
        ok(ipmt(a.n(0), a.n(1), a.n(2), a.n(3), a.n(4), ty(a, 5)))
    }),
    ("PPMT", "利率,期,期間,現在価値,[将来価値],[支払期日]", "nnnnnn", |_, a| {
        ensure(a.n(1) >= 1.0 && a.n(1) < a.n(2) + 1.0, Er::Num)?;
        ok(pmt(a.n(0), a.n(2), a.n(3), a.n(4), ty(a, 5)) - ipmt(a.n(0), a.n(1), a.n(2), a.n(3), a.n(4), ty(a, 5)))
    }),
    ("CUMIPMT", "利率,期間,現在価値,開始期,終了期,支払期日", "nnnnnn", |_, a| {
        ensure(a.n(0) > 0.0 && a.n(1) > 0.0 && a.n(2) > 0.0 && a.n(3) >= 1.0 && a.n(3) <= a.n(4) && a.n(4) <= a.n(1), Er::Num)?;
        ok((a.n(3) as i64..=a.n(4) as i64).map(|k| ipmt(a.n(0), k as f64, a.n(1), a.n(2), 0.0, ty(a, 5))).sum::<f64>())
    }),
    ("CUMPRINC", "利率,期間,現在価値,開始期,終了期,支払期日", "nnnnnn", |_, a| {
        ensure(a.n(0) > 0.0 && a.n(1) > 0.0 && a.n(2) > 0.0 && a.n(3) >= 1.0 && a.n(3) <= a.n(4) && a.n(4) <= a.n(1), Er::Num)?;
        let p = pmt(a.n(0), a.n(1), a.n(2), 0.0, ty(a, 5));
        ok((a.n(3) as i64..=a.n(4) as i64).map(|k| p - ipmt(a.n(0), k as f64, a.n(1), a.n(2), 0.0, ty(a, 5))).sum::<f64>())
    }),
    ("ISPMT", "利率,期,期間,現在価値", "nnnn", |_, a| {
        ensure(a.n(2) != 0.0, Er::Div0)?;
        ok(a.n(3) * a.n(0) * (a.n(1) / a.n(2) - 1.0))
    }),
    ("NPV", "割引率,値1,[値2],...", "nr*", |c, a| {
        ensure(a.n(0) != -1.0, Er::Div0)?;
        ok(npv(a.n(0), &c.numv(&a[1..])?))
    }),
    ("IRR", "範囲,[推定値]", "rn", |c, a| {
        let v = c.numv(&a[..1])?;
        mixed(&v)?;
        ok(solve(&|r| npv(r, &v), a.nd(1, 0.1), -1.0)?)
    }),
    ("MIRR", "範囲,安全利率,危険利率", "rnn", |c, a| {
        let v = c.numv(&a[..1])?;
        ensure(v.iter().any(|x| *x > 0.0) && v.iter().any(|x| *x < 0.0), Er::Div0)?;
        let n = v.len() as f64;
        let p: Vec<f64> = v.iter().map(|x| x.max(0.0)).collect();
        let m: Vec<f64> = v.iter().map(|x| x.min(0.0)).collect();
        ok((-npv(a.n(2), &p) * (1.0 + a.n(2)).powf(n) / (npv(a.n(1), &m) * (1.0 + a.n(1)))).powf(1.0 / (n - 1.0)) - 1.0)
    }),
    ("XNPV", "割引率,キャッシュフロー,日付", "nrr", |c, a| {
        let (v, d) = xdates(c, &a[1], &a[2])?;
        ensure(a.n(0) > -1.0, Er::Num)?;
        ok(v.iter().zip(&d).map(|(x, t)| x / (1.0 + a.n(0)).powf((t - d[0]) / 365.0)).sum::<f64>())
    }),
    ("XIRR", "範囲,日付,[推定値]", "rrn", |c, a| {
        let (v, d) = xdates(c, &a[0], &a[1])?;
        mixed(&v)?;
        ok(solve(&|r| v.iter().zip(&d).map(|(x, t)| x / (1.0 + r).powf((t - d[0]) / 365.0)).sum(), a.nd(2, 0.1), -1.0)?)
    }),
    ("FVSCHEDULE", "元金,利率配列", "nr", |c, a| {
        let mut p = a.n(0);
        c.nums(&a[1..], &mut |r| p *= 1.0 + r)?;
        ok(p)
    }),
    ("EFFECT", "名目利率,複利計算回数", "nn", |_, a| {
        let n = a.n(1).trunc();
        ensure(a.n(0) > 0.0 && n >= 1.0, Er::Num)?;
        ok((1.0 + a.n(0) / n).powf(n) - 1.0)
    }),
    ("NOMINAL", "実効利率,複利計算回数", "nn", |_, a| {
        let n = a.n(1).trunc();
        ensure(a.n(0) > 0.0 && n >= 1.0, Er::Num)?;
        ok(((1.0 + a.n(0)).powf(1.0 / n) - 1.0) * n)
    }),
    ("RRI", "期間,現在価値,将来価値", "nnn", |_, a| {
        ensure(a.n(0) > 0.0 && a.n(1) != 0.0, Er::Num)?;
        ok((a.n(2) / a.n(1)).powf(1.0 / a.n(0)) - 1.0)
    }),
    ("PDURATION", "利率,現在価値,将来価値", "nnn", |_, a| {
        ensure(a.n(0) > 0.0 && a.n(1) > 0.0 && a.n(2) > 0.0, Er::Num)?;
        ok((a.n(2).ln() - a.n(1).ln()) / (1.0 + a.n(0)).ln())
    }),
    ("SLN", "取得価額,残存価額,耐用年数", "nnn", |_, a| {
        ensure(a.n(2) != 0.0, Er::Div0)?;
        ok((a.n(0) - a.n(1)) / a.n(2))
    }),
    ("SYD", "取得価額,残存価額,耐用年数,期", "nnnn", |_, a| {
        let (l, p) = (a.n(2), a.n(3));
        ensure(p >= 1.0 && p <= l, Er::Num)?;
        ok((a.n(0) - a.n(1)) * (l - p + 1.0) * 2.0 / (l * (l + 1.0)))
    }),
    ("DB", "取得価額,残存価額,耐用年数,期,[月]", "nnnnn", |_, a| {
        let (c, s, l, p, m) = (a.n(0), a.n(1), a.n(2), a.n(3).trunc(), a.nd(4, 12.0).trunc());
        ensure(c >= 0.0 && s >= 0.0 && l > 0.0 && p >= 1.0 && (1.0..=12.0).contains(&m) && p <= l.ceil() + (m < 12.0) as u8 as f64, Er::Num)?;
        if c == 0.0 {
            return ok(0.0);
        }
        let r = ((1.0 - (s / c).powf(1.0 / l)) * 1000.0).round() / 1000.0;
        let (mut t, mut d) = (0.0, 0.0);
        for k in 1..=p as i32 {
            d = if k == 1 {
                c * r * m / 12.0
            } else if k as f64 == l + 1.0 {
                (c - t) * r * (12.0 - m) / 12.0
            } else {
                (c - t) * r
            };
            t += d;
        }
        ok(d)
    }),
    ("DDB", "取得価額,残存価額,耐用年数,期,[率]", "nnnnn", |_, a| {
        ensure(a.n(0) >= 0.0 && a.n(1) >= 0.0 && a.n(2) > 0.0 && a.n(3) > 0.0 && a.n(3) <= a.n(2) && a.nd(4, 2.0) > 0.0, Er::Num)?;
        ok(ddb(a.n(0), a.n(1), a.n(2), a.n(3), a.nd(4, 2.0)))
    }),
    ("VDB", "取得価額,残存価額,耐用年数,開始期,終了期,[率],[切替なし]", "nnnnnnb", |_, a| {
        ensure(a.n(0) >= 0.0 && a.n(1) >= 0.0 && a.n(2) > 0.0 && a.n(3) >= 0.0 && a.n(3) <= a.n(4) && a.n(4) <= a.n(2) && a.n(4) < 1e6, Er::Num)?;
        ok(vdb(a.n(0), a.n(1), a.n(2), a.n(3), a.n(4), a.nd(5, 2.0), a.b(6)))
    }),
    ("AMORLINC", "取得価額,購入日,最初の期,残存価額,期,率,[基準]", "nnnnnnn", |_, a| amor(a, false)),
    ("AMORDEGRC", "取得価額,購入日,最初の期,残存価額,期,率,[基準]", "nnnnnnn", |_, a| amor(a, true)),
    ("DOLLARDE", "整数部と分子部,分母", "nn", |_, a| {
        let f = a.n(1).trunc();
        ensure(f >= 0.0, Er::Num)?;
        ensure(f > 0.0, Er::Div0)?;
        let x = a.n(0);
        ok(x.trunc() + x.fract() * 10f64.powf(f.log10().ceil()) / f)
    }),
    ("DOLLARFR", "小数値,分母", "nn", |_, a| {
        let f = a.n(1).trunc();
        ensure(f >= 0.0, Er::Num)?;
        ensure(f > 0.0, Er::Div0)?;
        let x = a.n(0);
        ok(x.trunc() + x.fract() * f / 10f64.powf(f.log10().ceil()))
    }),
    ("COUPNUM", "受渡日,満期日,頻度,[基準]", "nnnn", |_, a| {
        let (s, m, f, _) = bond(a, 0, 1, 2, 3)?;
        ok(coup(s, m, f).n)
    }),
    ("COUPPCD", "受渡日,満期日,頻度,[基準]", "nnnn", |_, a| {
        let (s, m, f, _) = bond(a, 0, 1, 2, 3)?;
        ok(coup(s, m, f).prev)
    }),
    ("COUPNCD", "受渡日,満期日,頻度,[基準]", "nnnn", |_, a| {
        let (s, m, f, _) = bond(a, 0, 1, 2, 3)?;
        ok(coup(s, m, f).next)
    }),
    ("COUPDAYBS", "受渡日,満期日,頻度,[基準]", "nnnn", |_, a| {
        let (s, m, f, b) = bond(a, 0, 1, 2, 3)?;
        ok(cparts(s, m, f, b).0)
    }),
    ("COUPDAYSNC", "受渡日,満期日,頻度,[基準]", "nnnn", |_, a| {
        let (s, m, f, b) = bond(a, 0, 1, 2, 3)?;
        ok(cparts(s, m, f, b).1)
    }),
    ("COUPDAYS", "受渡日,満期日,頻度,[基準]", "nnnn", |_, a| {
        let (s, m, f, b) = bond(a, 0, 1, 2, 3)?;
        ok(cparts(s, m, f, b).2)
    }),
    ("PRICE", "受渡日,満期日,利率,利回り,償還価額,頻度,[基準]", "nnnnnnn", |_, a| {
        let (s, m, f, b) = bond(a, 0, 1, 5, 6)?;
        ensure(a.n(2) >= 0.0 && a.n(3) >= 0.0 && a.n(4) > 0.0, Er::Num)?;
        ok(price(s, m, a.n(2), a.n(3), a.n(4), f, b))
    }),
    ("YIELD", "受渡日,満期日,利率,現在価値,償還価額,頻度,[基準]", "nnnnnnn", |_, a| {
        let (s, m, f, b) = bond(a, 0, 1, 5, 6)?;
        ensure(a.n(2) >= 0.0 && a.n(3) > 0.0 && a.n(4) > 0.0, Er::Num)?;
        ok(solve(&|y| price(s, m, a.n(2), y, a.n(4), f, b) - a.n(3), a.n(2).max(0.05), -1.0)?)
    }),
    ("DURATION", "受渡日,満期日,利率,利回り,頻度,[基準]", "nnnnnn", |_, a| ok(duration(a)?.0)),
    ("MDURATION", "受渡日,満期日,利率,利回り,頻度,[基準]", "nnnnnn", |_, a| {
        let (d, y, f) = duration(a)?;
        ok(d / (1.0 + y / f))
    }),
    ("DISC", "受渡日,満期日,現在価値,償還価額,[基準]", "nnnnn", |_, a| {
        let (s, m, b) = two(a, 4)?;
        ensure(a.n(2) > 0.0 && a.n(3) > 0.0, Er::Num)?;
        ok((a.n(3) - a.n(2)) / a.n(3) / yfrac(s, m, b)?)
    }),
    ("INTRATE", "受渡日,満期日,投資額,償還価額,[基準]", "nnnnn", |_, a| {
        let (s, m, b) = two(a, 4)?;
        ensure(a.n(2) > 0.0 && a.n(3) > 0.0, Er::Num)?;
        ok((a.n(3) - a.n(2)) / a.n(2) / yfrac(s, m, b)?)
    }),
    ("RECEIVED", "受渡日,満期日,投資額,割引率,[基準]", "nnnnn", |_, a| {
        let (s, m, b) = two(a, 4)?;
        ensure(a.n(2) > 0.0 && a.n(3) > 0.0, Er::Num)?;
        ok(a.n(2) / (1.0 - a.n(3) * yfrac(s, m, b)?))
    }),
    ("PRICEDISC", "受渡日,満期日,割引率,償還価額,[基準]", "nnnnn", |_, a| {
        let (s, m, b) = two(a, 4)?;
        ensure(a.n(2) > 0.0 && a.n(3) > 0.0, Er::Num)?;
        ok(a.n(3) - a.n(2) * a.n(3) * yfrac(s, m, b)?)
    }),
    ("YIELDDISC", "受渡日,満期日,現在価値,償還価額,[基準]", "nnnnn", |_, a| {
        let (s, m, b) = two(a, 4)?;
        ensure(a.n(2) > 0.0 && a.n(3) > 0.0, Er::Num)?;
        ok((a.n(3) / a.n(2) - 1.0) / yfrac(s, m, b)?)
    }),
    ("PRICEMAT", "受渡日,満期日,発行日,利率,利回り,[基準]", "nnnnnn", |_, a| {
        let (s, m, b) = two(a, 5)?;
        let i = a.n(2).floor();
        ensure(a.n(3) >= 0.0 && a.n(4) >= 0.0 && i <= s, Er::Num)?;
        let (im, sm, is) = (yfrac(i, m, b)?, yfrac(s, m, b)?, yfrac(i, s, b)?);
        ok((100.0 + im * a.n(3) * 100.0) / (1.0 + sm * a.n(4)) - is * a.n(3) * 100.0)
    }),
    ("YIELDMAT", "受渡日,満期日,発行日,利率,現在価値,[基準]", "nnnnnn", |_, a| {
        let (s, m, b) = two(a, 5)?;
        let i = a.n(2).floor();
        ensure(a.n(3) >= 0.0 && a.n(4) > 0.0 && i <= s, Er::Num)?;
        let (im, sm, is) = (yfrac(i, m, b)?, yfrac(s, m, b)?, yfrac(i, s, b)?);
        let d = a.n(4) / 100.0 + is * a.n(3);
        ok((1.0 + im * a.n(3) - d) / d / sm)
    }),
    ("TBILLEQ", "受渡日,満期日,割引率", "nnn", |_, a| {
        let d = a.n(1).floor() - a.n(0).floor();
        ensure(a.n(2) > 0.0 && d > 0.0 && d <= 366.0, Er::Num)?;
        if d <= 182.0 {
            return ok(365.0 * a.n(2) / (360.0 - a.n(2) * d));
        }
        let p = (100.0 - a.n(2) * 100.0 * d / 360.0) / 100.0;
        let t = d / if d == 366.0 { 366.0 } else { 365.0 };
        ok(2.0 * ((t * t - (2.0 * t - 1.0) * (1.0 - 1.0 / p)).sqrt() - t) / (2.0 * t - 1.0))
    }),
    ("TBILLPRICE", "受渡日,満期日,割引率", "nnn", |_, a| {
        let d = a.n(1).floor() - a.n(0).floor();
        ensure(a.n(2) > 0.0 && d > 0.0 && d <= 366.0, Er::Num)?;
        ok(100.0 * (1.0 - a.n(2) * d / 360.0))
    }),
    ("TBILLYIELD", "受渡日,満期日,現在価値", "nnn", |_, a| {
        let d = a.n(1).floor() - a.n(0).floor();
        ensure(a.n(2) > 0.0 && d > 0.0 && d <= 366.0, Er::Num)?;
        ok((100.0 - a.n(2)) / a.n(2) * 360.0 / d)
    }),
    ("ACCRINT", "発行日,最初の利払日,受渡日,利率,額面,頻度,[基準],[計算方式]", "nnnnnnnb", |_, a| {
        let (i, f1, s, f, b) = (a.n(0).floor(), a.n(1).floor(), a.n(2).floor(), a.n(5).trunc(), a.n(6) as i32);
        ensure(i < s && a.n(3) > 0.0 && a.n(4) > 0.0 && matches!(f as i32, 1 | 2 | 4) && (0..=4).contains(&b), Er::Num)?;
        let st = if a.bd(7, true) || s <= f1 { i } else { f1 };
        // 利払期ごとに区切って日割りを合計する
        let step = (12.0 / f) as i64;
        let mut k = 0i64;
        while shift(f1, step * k) < s {
            k += 1;
        }
        let mut t = 0.0;
        loop {
            let (p, n) = (shift(f1, step * (k - 1)), shift(f1, step * k));
            let (x, y) = (p.max(st), n.min(s));
            if y > x {
                t += dcount(x, y, b) / cdays(&Coup { prev: p, next: n, n: 0.0 }, f, b);
            }
            if p <= st {
                break;
            }
            k -= 1;
        }
        ok(a.n(4) * a.n(3) / f * t)
    }),
    ("ACCRINTM", "発行日,受渡日,利率,額面,[基準]", "nnnnn", |_, a| {
        ensure(a.n(0).floor() < a.n(1).floor() && a.n(2) > 0.0 && a.nd(3, 1000.0) > 0.0, Er::Num)?;
        ok(a.nd(3, 1000.0) * a.n(2) * yfrac(a.n(0).floor(), a.n(1).floor(), a.n(4) as i32)?)
    }),
    ("ODDFPRICE", "受渡日,満期日,発行日,最初の利払日,利率,利回り,償還価額,頻度,[基準]", "nnnnnnnnn", |_, a| {
        let (s, m, f, b) = bond(a, 0, 1, 7, 8)?;
        ensure(a.n(2) < s && s < a.n(3) && a.n(3) <= m, Er::Num)?;
        ok(oddf(s, m, a.n(2).floor(), a.n(3).floor(), a.n(4), a.n(5), a.n(6), f, b))
    }),
    ("ODDFYIELD", "受渡日,満期日,発行日,最初の利払日,利率,現在価値,償還価額,頻度,[基準]", "nnnnnnnnn", |_, a| {
        let (s, m, f, b) = bond(a, 0, 1, 7, 8)?;
        ensure(a.n(2) < s && s < a.n(3) && a.n(3) <= m && a.n(5) > 0.0, Er::Num)?;
        ok(solve(&|y| oddf(s, m, a.n(2).floor(), a.n(3).floor(), a.n(4), y, a.n(6), f, b) - a.n(5), a.n(4).max(0.05), -1.0)?)
    }),
    ("ODDLPRICE", "受渡日,満期日,最終利払日,利率,利回り,償還価額,頻度,[基準]", "nnnnnnnn", |_, a| {
        let (s, m, f, b) = bond(a, 0, 1, 6, 7)?;
        ensure(a.n(2) < s, Er::Num)?;
        let (dc, ac, ds) = oddl(s, m, a.n(2).floor(), f, b);
        let c = 100.0 * a.n(3) / f;
        ok((a.n(5) + dc * c) / (1.0 + ds * a.n(4) / f) - ac * c)
    }),
    ("ODDLYIELD", "受渡日,満期日,最終利払日,利率,現在価値,償還価額,頻度,[基準]", "nnnnnnnn", |_, a| {
        let (s, m, f, b) = bond(a, 0, 1, 6, 7)?;
        ensure(a.n(2) < s && a.n(4) > 0.0, Er::Num)?;
        let (dc, ac, ds) = oddl(s, m, a.n(2).floor(), f, b);
        let c = 100.0 * a.n(3) / f;
        let d = a.n(4) + ac * c;
        ok((a.n(5) + dc * c - d) / d * f / ds)
    }),
];
