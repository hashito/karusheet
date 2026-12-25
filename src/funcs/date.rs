use super::*;
use crate::numfmt::*;

fn chk(n: f64) -> Result<f64, Er> {
    ensure((0.0..2958466.0).contains(&n), Er::Num)?;
    Ok(n.floor())
}
fn secs(n: f64) -> i64 {
    (n.rem_euclid(1.0) * 86400.0 + 1e-6).round() as i64 % 86400
}
pub fn edate(s: f64, m: i64) -> f64 {
    let (y, mo, d) = ymd(s);
    let t = serial(y, mo + m, 1);
    let (y2, m2, _) = ymd(t);
    serial(y2, m2, d.min(month_days(y2, m2)))
}
pub fn days360(a: f64, b: f64, eu: bool) -> f64 {
    let ((y1, m1, mut d1), (y2, m2, mut d2)) = (ymd(a), ymd(b));
    let last = |y: i64, m: i64, d: i64| m == 2 && d == month_days(y, m);
    if eu {
        d1 = d1.min(30);
        d2 = d2.min(30);
    } else {
        if last(y1, m1, d1) {
            d1 = 30;
        }
        if d2 == 31 && d1 >= 30 {
            d2 = 30;
        }
        d1 = d1.min(30);
    }
    ((y2 - y1) * 360 + (m2 - m1) * 30 + d2 - d1) as f64
}
/// 財務関数の 30/360（米国式: 両端が2月末なら両方 30 日扱い）
pub fn yearfrac(a: f64, b: f64, basis: i32) -> Result<f64, Er> {
    let (a, b) = if a <= b { (a, b) } else { (b, a) };
    let ((y1, m1, d1), (y2, m2, d2)) = (ymd(a), ymd(b));
    Ok(match basis {
        0 => {
            let last = |y: i64, m: i64, d: i64| m == 2 && d == month_days(y, m);
            let (mut e1, mut e2) = (d1, d2);
            if last(y1, m1, d1) && last(y2, m2, d2) {
                e2 = 30;
            }
            if last(y1, m1, d1) {
                e1 = 30;
            }
            if e2 == 31 && e1 >= 30 {
                e2 = 30;
            }
            e1 = e1.min(30);
            ((y2 - y1) * 360 + (m2 - m1) * 30 + e2 - e1) as f64 / 360.0
        }
        1 => {
            let within = y1 == y2 || (y2 == y1 + 1 && (m1 > m2 || (m1 == m2 && d1 >= d2)));
            let len = if within {
                let f29 = |y: i64| is_leap(y) && serial(y, 2, 29) >= a && serial(y, 2, 29) <= b;
                if (y1 == y2 && is_leap(y1)) || f29(y1) || f29(y2) {
                    366.0
                } else {
                    365.0
                }
            } else {
                (serial(y2 + 1, 1, 1) - serial(y1, 1, 1)) / (y2 - y1 + 1) as f64
            };
            (b - a) / len
        }
        2 => (b - a) / 360.0,
        3 => (b - a) / 365.0,
        4 => days360(a, b, true) / 360.0,
        _ => return Err(Er::Num),
    })
}
/// 週末の曜日（月曜始まりの7つ）
fn weekend(c: &Ctx, v: &Value) -> Result<[bool; 7], Er> {
    let mut w = [false; 7];
    match c.deref(v.clone()) {
        Value::Missing | Value::Empty => {
            w[5] = true;
            w[6] = true;
        }
        Value::Str(s) => {
            ensure(s.len() == 7 && s.bytes().all(|b| b == b'0' || b == b'1') && s.contains('0'), Er::Value)?;
            for (i, b) in s.bytes().enumerate() {
                w[i] = b == b'1';
            }
        }
        v => {
            let n = v.num()? as usize;
            match n {
                1..=7 => {
                    w[(n + 4) % 7] = true;
                    w[(n + 5) % 7] = true;
                }
                11..=17 => w[(n - 11 + 6) % 7] = true,
                _ => return Err(Er::Num),
            }
        }
    }
    Ok(w)
}
fn holidays(c: &Ctx, v: &Value) -> Result<Vec<i64>, Er> {
    if matches!(v, Value::Missing) {
        return Ok(vec![]);
    }
    let mut o = vec![];
    c.each(v, &mut |x, _| {
        o.push(x.num()?.floor() as i64);
        Ok(())
    })?;
    o.sort();
    o.dedup();
    Ok(o)
}
fn off(d: i64, w: &[bool; 7], h: &[i64]) -> bool {
    w[(d - 2).rem_euclid(7) as usize] || h.binary_search(&d).is_ok()
}
fn networkdays(a: f64, b: f64, w: [bool; 7], h: Vec<i64>) -> R {
    let (s, e, g) = if a <= b { (a, b, 1.0) } else { (b, a, -1.0) };
    ok(g * (chk(s)? as i64..=chk(e)? as i64).filter(|d| !off(*d, &w, &h)).count() as f64)
}
fn workday(s: f64, n: f64, w: [bool; 7], h: Vec<i64>) -> R {
    let mut d = chk(s)? as i64;
    let st = if n < 0.0 { -1 } else { 1 };
    let mut k = n.trunc().abs() as i64;
    while k > 0 {
        d += st;
        ensure((0..2958466).contains(&d), Er::Num)?;
        if !off(d, &w, &h) {
            k -= 1;
        }
    }
    ok(d as f64)
}
fn weeknum(s: f64, t: i32) -> R {
    let s = chk(s)?;
    if t == 21 {
        return ok(isoweek(s));
    }
    let st = match t {
        1 | 17 => 0,
        2 | 11 => 1,
        12..=16 => t as i64 - 10,
        _ => return Err(Er::Num),
    };
    let j = serial(ymd(s).0, 1, 1);
    ok(((s - j) as i64 + (weekday(j) - st).rem_euclid(7)) as f64 / 7.0).map(|v| Value::Num(v.num().unwrap().floor() + 1.0))
}
pub fn isoweek(s: f64) -> f64 {
    let th = s - ((weekday(s) + 6) % 7) as f64 + 3.0;
    ((th - serial(ymd(th).0, 1, 1)) / 7.0).floor() + 1.0
}

pub const T: &[Row] = &[
    ("TODAY", "", "", |_, _| ok(crate::now_serial().floor())),
    ("NOW", "", "", |_, _| ok(crate::now_serial())),
    ("DATE", "年,月,日", "nnn", |_, a| {
        let y = a.n(0).trunc();
        let y = if (0.0..1900.0).contains(&y) { y + 1900.0 } else { y };
        ensure((1900.0..10000.0).contains(&y) && a.n(1).abs() < 1e6 && a.n(2).abs() < 1e8, Er::Num)?;
        let s = serial(y as i64, a.n(1).floor() as i64, a.n(2).floor() as i64);
        ok(chk(s)?)
    }),
    ("TIME", "時,分,秒", "nnn", |_, a| {
        let t = a.n(0).trunc() * 3600.0 + a.n(1).trunc() * 60.0 + a.n(2).trunc();
        ensure(t >= 0.0, Er::Num)?;
        ok((t / 86400.0).fract())
    }),
    ("DATEVALUE", "日付文字列", "s", |_, a| match parse_number(&a.s(0)) {
        Some((n, Some(f))) if is_date(f) => ok(n.floor()),
        _ => Err(Er::Value),
    }),
    ("TIMEVALUE", "時刻文字列", "s", |_, a| match parse_number(&a.s(0)) {
        Some((n, Some(f))) if is_date(f) => ok(n.fract()),
        _ => Err(Er::Value),
    }),
    ("YEAR", "シリアル値", "n", |_, a| ok(ymd(chk(a.n(0))?).0 as f64)),
    ("MONTH", "シリアル値", "n", |_, a| ok(ymd(chk(a.n(0))?).1 as f64)),
    ("DAY", "シリアル値", "n", |_, a| ok(ymd(chk(a.n(0))?).2 as f64)),
    ("HOUR", "シリアル値", "n", |_, a| {
        ensure(a.n(0) >= 0.0, Er::Num)?;
        ok((secs(a.n(0)) / 3600) as f64)
    }),
    ("MINUTE", "シリアル値", "n", |_, a| {
        ensure(a.n(0) >= 0.0, Er::Num)?;
        ok((secs(a.n(0)) / 60 % 60) as f64)
    }),
    ("SECOND", "シリアル値", "n", |_, a| {
        ensure(a.n(0) >= 0.0, Er::Num)?;
        ok((secs(a.n(0)) % 60) as f64)
    }),
    ("WEEKDAY", "シリアル値,[種類]", "nn", |_, a| {
        let w = weekday(chk(a.n(0))?);
        ok(match a.nd(1, 1.0) as i64 {
            1 | 17 => w + 1,
            2 | 11 => (w + 6) % 7 + 1,
            3 => (w + 6) % 7,
            t @ 12..=16 => (w - (t - 10)).rem_euclid(7) + 1,
            _ => return Err(Er::Num),
        } as f64)
    }),
    ("WEEKNUM", "シリアル値,[週の基準]", "nn", |_, a| weeknum(a.n(0), a.nd(1, 1.0) as i32)),
    ("ISOWEEKNUM", "日付", "n", |_, a| ok(isoweek(chk(a.n(0))?))),
    ("DAYS", "終了日,開始日", "nn", |_, a| ok(chk(a.n(0))? - chk(a.n(1))?)),
    ("DAYS360", "開始日,終了日,[方式]", "nnb", |_, a| ok(days360(chk(a.n(0))?, chk(a.n(1))?, a.b(2)))),
    ("EDATE", "開始日,月", "nn", |_, a| ok(chk(edate(chk(a.n(0))?, a.n(1).trunc() as i64))?)),
    ("EOMONTH", "開始日,月", "nn", |_, a| {
        let (y, m, _) = ymd(chk(a.n(0))?);
        ok(chk(serial(y, m + a.n(1).trunc() as i64 + 1, 0))?)
    }),
    ("YEARFRAC", "開始日,終了日,[基準]", "nnn", |_, a| ok(yearfrac(chk(a.n(0))?, chk(a.n(1))?, a.n(2) as i32)?)),
    ("DATEDIF", "開始日,終了日,単位", "nns", |_, a| {
        let (s, e) = (chk(a.n(0))?, chk(a.n(1))?);
        ensure(s <= e, Er::Num)?;
        let ((y1, m1, d1), (y2, m2, d2)) = (ymd(s), ymd(e));
        let months = (y2 - y1) * 12 + m2 - m1 - (d2 < d1) as i64;
        ok(match a.s(2).to_uppercase().as_str() {
            "D" => e - s,
            "M" => months as f64,
            "Y" => (months / 12) as f64,
            "YM" => (months % 12) as f64,
            "MD" => {
                if d2 >= d1 {
                    (d2 - d1) as f64
                } else {
                    e - serial(y2, m2 - 1, d1)
                }
            }
            "YD" => {
                let t = serial(y1 + if (m2, d2) < (m1, d1) { 1 } else { 0 }, m2, d2);
                t - s
            }
            _ => return Err(Er::Num),
        })
    }),
    ("NETWORKDAYS", "開始日,終了日,[祭日]", "nnr", |c, a| networkdays(a.n(0), a.n(1), weekend(c, &Value::Missing)?, holidays(c, &a.v(2))?)),
    ("NETWORKDAYS.INTL", "開始日,終了日,[週末],[祭日]", "nnrr", |c, a| networkdays(a.n(0), a.n(1), weekend(c, &a.v(2))?, holidays(c, &a.v(3))?)),
    ("WORKDAY", "開始日,日数,[祭日]", "nnr", |c, a| workday(a.n(0), a.n(1), weekend(c, &Value::Missing)?, holidays(c, &a.v(2))?)),
    ("WORKDAY.INTL", "開始日,日数,[週末],[祭日]", "nnrr", |c, a| workday(a.n(0), a.n(1), weekend(c, &a.v(2))?, holidays(c, &a.v(3))?)),
    ("DATESTRING", "シリアル値", "n", |_, a| ok(format_num(chk(a.n(0))?, "gggee\"年\"mm\"月\"dd\"日\"").text)),
];
