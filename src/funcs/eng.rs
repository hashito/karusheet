use super::stat::{erf, erfc, gamma};
use super::*;
use std::f64::consts::PI;

// ───────── 進数変換（10桁・2の補数） ─────────
fn parse(s: &str, b: u32) -> Result<f64, Er> {
    let s = s.trim();
    ensure(s.len() <= 10, Er::Num)?;
    if s.is_empty() {
        return Ok(0.0);
    }
    let n = i64::from_str_radix(s, b).map_err(|_| Er::Num)?;
    let full = (b as i64).pow(10);
    Ok(if n >= full / 2 { n - full } else { n } as f64)
}
fn show(n: f64, b: u32, a: &[Value], i: usize) -> R {
    let full = (b as i64).pow(10);
    let n = n.trunc() as i64;
    ensure(n >= -full / 2 && n < full / 2, Er::Num)?;
    let v = if n < 0 { n + full } else { n };
    let s = match b {
        2 => format!("{v:b}"),
        8 => format!("{v:o}"),
        _ => format!("{v:X}"),
    };
    if a.has(i) && n >= 0 {
        let w = a.n(i).trunc();
        ensure(w >= s.len() as f64 && w <= 10.0, Er::Num)?;
        return ok(format!("{s:0>w$}", w = w as usize));
    }
    ok(s)
}
macro_rules! conv {
    ($n:literal, $f:literal, $t:literal) => {
        ($n, "数値,[桁数]", "sn", |_c, a| show(parse(&a.s(0), $f)?, $t, a, 1))
    };
}

// ───────── 複素数 ─────────
#[derive(Clone, Copy)]
struct Cx(f64, f64);
impl Cx {
    fn mul(self, o: Cx) -> Cx {
        Cx(self.0 * o.0 - self.1 * o.1, self.0 * o.1 + self.1 * o.0)
    }
    fn div(self, o: Cx) -> Result<Cx, Er> {
        let d = o.0 * o.0 + o.1 * o.1;
        ensure(d != 0.0, Er::Num)?;
        Ok(Cx((self.0 * o.0 + self.1 * o.1) / d, (self.1 * o.0 - self.0 * o.1) / d))
    }
    fn abs(self) -> f64 {
        self.0.hypot(self.1)
    }
    fn arg(self) -> f64 {
        self.1.atan2(self.0)
    }
    fn pow(self, n: f64) -> Cx {
        let (r, t) = (self.abs().powf(n), self.arg() * n);
        Cx(r * t.cos(), r * t.sin())
    }
    fn sin(self) -> Cx {
        Cx(self.0.sin() * self.1.cosh(), self.0.cos() * self.1.sinh())
    }
    fn cos(self) -> Cx {
        Cx(self.0.cos() * self.1.cosh(), -self.0.sin() * self.1.sinh())
    }
    fn sinh(self) -> Cx {
        Cx(self.0.sinh() * self.1.cos(), self.0.cosh() * self.1.sin())
    }
    fn cosh(self) -> Cx {
        Cx(self.0.cosh() * self.1.cos(), self.0.sinh() * self.1.sin())
    }
}
const ONE: Cx = Cx(1.0, 0.0);
fn cparse(v: &Value) -> Result<(Cx, char), Er> {
    let s = match v {
        Value::Num(n) => return Ok((Cx(*n, 0.0), 'i')),
        v => v.text()?,
    };
    let s = s.trim();
    if s.is_empty() {
        return Ok((Cx(0.0, 0.0), 'i'));
    }
    if let Ok(n) = s.parse::<f64>() {
        return Ok((Cx(n, 0.0), 'i'));
    }
    let u = s.chars().last().unwrap();
    ensure(u == 'i' || u == 'j', Er::Num)?;
    let b = &s[..s.len() - 1];
    // 虚部の符号の位置（指数の符号は除く）
    let p = b.char_indices().rev().find(|(i, c)| matches!(c, '+' | '-') && *i > 0 && !b[..*i].ends_with(['e', 'E'])).map(|x| x.0).unwrap_or(0);
    let (re, im) = b.split_at(p);
    let im = match im {
        "" | "+" => 1.0,
        "-" => -1.0,
        t => t.parse().map_err(|_| Er::Num)?,
    };
    let re = if re.is_empty() { 0.0 } else { re.parse().map_err(|_| Er::Num)? };
    Ok((Cx(re, im), u))
}
fn cshow(c: Cx, u: char) -> R {
    ensure(c.0.is_finite() && c.1.is_finite(), Er::Num)?;
    let g = crate::numfmt::general;
    if c.1 == 0.0 {
        return ok(g(c.0));
    }
    let im = if c.1 == 1.0 {
        String::new()
    } else if c.1 == -1.0 {
        "-".into()
    } else {
        g(c.1)
    };
    ok(if c.0 == 0.0 { format!("{im}{u}") } else { format!("{}{}{im}{u}", g(c.0), if c.1 > 0.0 { "+" } else { "" }) })
}
macro_rules! c1 {
    ($n:literal, $z:ident, $e:expr) => {
        ($n, "複素数", "e", |_c, a| {
            let ($z, u) = cparse(&a[0])?;
            cshow($e, u)
        })
    };
}
fn clist(c: &Ctx, a: &[Value]) -> Result<(Vec<Cx>, char), Er> {
    let mut v = vec![];
    let mut u = 'i';
    for x in a {
        c.each(x, &mut |y, _| {
            let (z, k) = cparse(y)?;
            if k == 'j' {
                u = 'j';
            }
            v.push(z);
            Ok(())
        })?;
    }
    Ok((v, u))
}

// ───────── ベッセル関数（数値積分） ─────────
fn integ(f: &dyn Fn(f64) -> f64, a: f64, b: f64, n: usize) -> f64 {
    // シンプソン則
    let h = (b - a) / n as f64;
    let s: f64 = (1..n).map(|i| f(a + h * i as f64) * if i % 2 == 1 { 4.0 } else { 2.0 }).sum();
    (f(a) + f(b) + s) * h / 3.0
}
fn besselj(x: f64, n: f64) -> f64 {
    integ(&|t| (n * t - x * t.sin()).cos(), 0.0, PI, 2000) / PI
}
fn bessely(x: f64, n: f64) -> f64 {
    let a = integ(&|t| (x * t.sin() - n * t).sin(), 0.0, PI, 4000) / PI;
    let s = if n % 2.0 == 0.0 { 1.0 } else { -1.0 };
    let top = (750.0 / x).asinh().min(60.0) + 1.0;
    a - integ(&|t| ((n * t - x * t.sinh()).exp()) + s * ((-n * t - x * t.sinh()).exp()), 0.0, top, 40000) / PI
}
fn besseli(x: f64, n: f64) -> f64 {
    let mut t = (x / 2.0).powf(n) / gamma(n + 1.0);
    let mut s = t;
    for k in 1..2000 {
        t *= x * x / 4.0 / (k as f64 * (k as f64 + n));
        s += t;
        if t.abs() < s.abs() * 1e-17 {
            break;
        }
    }
    s
}
fn besselk(x: f64, n: f64) -> f64 {
    let top = (750.0 / x).max(1.0).acosh() + 1.0;
    integ(&|t| (-x * t.cosh()).exp() * (n * t).cosh(), 0.0, top, 40000)
}

// ───────── 単位変換 ─────────
/// (単位, 種類, 基準単位への係数, 接頭辞を付けられるか 0/1/2=2進も)
#[rustfmt::skip]
const UNITS: &[(&str, u8, f64, u8)] = &[
    ("g",1,1.0,1),("sg",1,14593.902937206365,0),("lbm",1,453.59237,0),("u",1,1.66053906660e-24,1),("ozm",1,28.349523125,0),("grain",1,0.06479891,0),
    ("cwt",1,45359.237,0),("shweight",1,45359.237,0),("uk_cwt",1,50802.34544,0),("lcwt",1,50802.34544,0),("hweight",1,50802.34544,0),("stone",1,6350.29318,0),
    ("ton",1,907184.74,0),("uk_ton",1,1016046.9088,0),("LTON",1,1016046.9088,0),("brton",1,1016046.9088,0),
    ("m",2,1.0,1),("mi",2,1609.344,0),("Nmi",2,1852.0,0),("in",2,0.0254,0),("ft",2,0.3048,0),("yd",2,0.9144,0),("ang",2,1e-10,1),("ell",2,1.143,0),
    ("ly",2,9.46073047258080e15,1),("parsec",2,3.08567758128155e16,1),("pc",2,3.08567758128155e16,1),("Picapt",2,0.0254/72.0,0),("Pica",2,0.0254/72.0,0),("pica",2,0.0254/6.0,0),("survey_mi",2,1609.3472186944375,0),
    ("yr",3,31557600.0,0),("day",3,86400.0,0),("d",3,86400.0,0),("hr",3,3600.0,0),("mn",3,60.0,0),("min",3,60.0,0),("sec",3,1.0,1),("s",3,1.0,1),
    ("Pa",4,1.0,1),("p",4,1.0,1),("atm",4,101325.0,1),("at",4,101325.0,1),("mmHg",4,133.322,1),("psi",4,6894.757293168361,0),("Torr",4,133.32236842105263,0),
    ("N",5,1.0,1),("dyn",5,1e-5,1),("dy",5,1e-5,1),("lbf",5,4.4482216152605,0),("pond",5,0.00980665,1),
    ("J",6,1.0,1),("e",6,1e-7,1),("c",6,4.184,1),("cal",6,4.1868,1),("eV",6,1.602176634e-19,1),("ev",6,1.602176634e-19,1),("HPh",6,2_684_519.537_696_173,0),("hh",6,2_684_519.537_696_173,0),
    ("Wh",6,3600.0,1),("wh",6,3600.0,1),("flb",6,1.3558179483314,0),("BTU",6,1055.05585262,0),("btu",6,1055.05585262,0),
    ("HP",7,745.699_871_582_270_2,0),("h",7,745.699_871_582_270_2,0),("PS",7,735.49875,0),("W",7,1.0,1),("w",7,1.0,1),
    ("T",8,1.0,1),("ga",8,1e-4,1),
    ("l",10,1.0,1),("L",10,1.0,1),("lt",10,1.0,1),("tsp",10,0.00492892159375,0),("tspm",10,0.005,0),("tbs",10,0.01478676478125,0),("oz",10,0.0295735295625,0),("cup",10,0.2365882365,0),
    ("pt",10,0.473176473,0),("us_pt",10,0.473176473,0),("uk_pt",10,0.56826125,0),("qt",10,0.946352946,0),("uk_qt",10,1.1365225,0),("gal",10,3.785411784,0),("uk_gal",10,4.54609,0),
    ("ang3",10,1e-27,1),("ang^3",10,1e-27,1),("barrel",10,158.987294928,0),("bushel",10,35.23907016688,0),("ft3",10,28.316846592,0),("ft^3",10,28.316846592,0),("in3",10,0.016387064,0),("in^3",10,0.016387064,0),
    ("ly3",10,8.46786664623715e50,0),("ly^3",10,8.46786664623715e50,0),("m3",10,1000.0,1),("m^3",10,1000.0,1),("mi3",10,4168181825440.5796,0),("mi^3",10,4168181825440.5796,0),
    ("yd3",10,764.554857984,0),("yd^3",10,764.554857984,0),("Nmi3",10,6352182208000.0,0),("Nmi^3",10,6352182208000.0,0),("Picapt3",10,4.390395661867e-8,0),("GRT",10,2831.6846592,0),("regton",10,2831.6846592,0),("MTON",10,1132.67386368,0),
    ("uk_acre",11,4046.8564224,0),("us_acre",11,4046.872609874252,0),("ang2",11,1e-20,1),("ang^2",11,1e-20,1),("ar",11,100.0,1),("ft2",11,0.09290304,0),("ft^2",11,0.09290304,0),("ha",11,10000.0,0),
    ("in2",11,0.00064516,0),("in^2",11,0.00064516,0),("ly2",11,8.95054210748189e31,0),("ly^2",11,8.95054210748189e31,0),("m2",11,1.0,1),("m^2",11,1.0,1),("Morgen",11,2500.0,0),("mi2",11,2589988.110336,0),("mi^2",11,2589988.110336,0),
    ("Nmi2",11,3429904.0,0),("Nmi^2",11,3429904.0,0),("yd2",11,0.83612736,0),("yd^2",11,0.83612736,0),
    ("bit",12,1.0,2),("byte",12,8.0,2),
    ("admkn",13,0.514773333333333,0),("kn",13,1852.0/3600.0,0),("m/h",13,1.0/3600.0,1),("m/hr",13,1.0/3600.0,1),("m/s",13,1.0,1),("m/sec",13,1.0,1),("mph",13,0.44704,0),
];
#[rustfmt::skip]
const PRE: &[(&str, f64)] = &[("Y",1e24),("Z",1e21),("E",1e18),("P",1e15),("T",1e12),("G",1e9),("M",1e6),("k",1e3),("h",1e2),("da",1e1),("e",1e1),("d",1e-1),("c",1e-2),("m",1e-3),("u",1e-6),("n",1e-9),("p",1e-12),("f",1e-15),("a",1e-18),("z",1e-21),("y",1e-24)];
const BPRE: &[(&str, i32)] = &[("Yi", 80), ("Zi", 70), ("Ei", 60), ("Pi", 50), ("Ti", 40), ("Gi", 30), ("Mi", 20), ("ki", 10)];
fn unit(s: &str) -> Option<(u8, f64)> {
    if let Some(u) = UNITS.iter().find(|u| u.0 == s) {
        return Some((u.1, u.2));
    }
    for (p, k) in BPRE {
        if let Some(u) = s.strip_prefix(p).and_then(|r| UNITS.iter().find(|u| u.0 == r && u.3 == 2)) {
            return Some((u.1, u.2 * 2f64.powi(*k)));
        }
    }
    for (p, k) in PRE {
        if let Some(u) = s.strip_prefix(p).and_then(|r| UNITS.iter().find(|u| u.0 == r && u.3 > 0)) {
            let e = if u.0.ends_with('2') {
                2
            } else if u.0.ends_with('3') {
                3
            } else {
                1
            };
            return Some((u.1, u.2 * k.powi(e)));
        }
    }
    None
}
fn temp(s: &str) -> Option<u8> {
    match s {
        "C" | "cel" => Some(0),
        "F" | "fah" => Some(1),
        "K" | "kel" => Some(2),
        "Rank" => Some(3),
        "Reau" => Some(4),
        _ => None,
    }
}
fn bits(x: f64) -> Result<u64, Er> {
    ensure((0.0..281474976710656.0).contains(&x) && x.fract() == 0.0, Er::Num)?;
    Ok(x as u64)
}
fn shl(x: f64, n: f64) -> R {
    let b = bits(x)? as f64;
    ensure(n.abs() <= 53.0, Er::Num)?;
    let r = (b * 2f64.powi(n as i32)).floor();
    ensure(r < 281474976710656.0, Er::Num)?;
    ok(r)
}
const EURO: &[(&str, f64, i32)] = &[
    ("EUR", 1.0, 2),
    ("ATS", 13.7603, 2),
    ("BEF", 40.3399, 0),
    ("DEM", 1.95583, 2),
    ("ESP", 166.386, 0),
    ("FIM", 5.94573, 2),
    ("FRF", 6.55957, 2),
    ("GRD", 340.75, 0),
    ("IEP", 0.787564, 2),
    ("ITL", 1936.27, 0),
    ("LUF", 40.3399, 0),
    ("NLG", 2.20371, 2),
    ("PTE", 200.482, 0),
    ("SIT", 239.64, 2),
];

pub const T: &[Row] = &[
    ("BIN2DEC", "数値", "s", |_, a| ok(parse(&a.s(0), 2)?)),
    ("OCT2DEC", "数値", "s", |_, a| ok(parse(&a.s(0), 8)?)),
    ("HEX2DEC", "数値", "s", |_, a| ok(parse(&a.s(0), 16)?)),
    ("DEC2BIN", "数値,[桁数]", "nn", |_, a| show(a.n(0), 2, a, 1)),
    ("DEC2OCT", "数値,[桁数]", "nn", |_, a| show(a.n(0), 8, a, 1)),
    ("DEC2HEX", "数値,[桁数]", "nn", |_, a| show(a.n(0), 16, a, 1)),
    conv!("BIN2OCT", 2, 8),
    conv!("BIN2HEX", 2, 16),
    conv!("OCT2BIN", 8, 2),
    conv!("OCT2HEX", 8, 16),
    conv!("HEX2BIN", 16, 2),
    conv!("HEX2OCT", 16, 8),
    ("BITAND", "数値1,数値2", "nn", |_, a| ok((bits(a.n(0))? & bits(a.n(1))?) as f64)),
    ("BITOR", "数値1,数値2", "nn", |_, a| ok((bits(a.n(0))? | bits(a.n(1))?) as f64)),
    ("BITXOR", "数値1,数値2", "nn", |_, a| ok((bits(a.n(0))? ^ bits(a.n(1))?) as f64)),
    ("BITLSHIFT", "数値,移動数", "nn", |_, a| shl(a.n(0), a.n(1).trunc())),
    ("BITRSHIFT", "数値,移動数", "nn", |_, a| shl(a.n(0), -a.n(1).trunc())),
    ("DELTA", "数値1,[数値2]", "nn", |_, a| ok((a.n(0) == a.n(1)) as u8 as f64)),
    ("GESTEP", "数値,[しきい値]", "nn", |_, a| ok((a.n(0) >= a.n(1)) as u8 as f64)),
    ("ERF", "下限,[上限]", "nn", |_, a| ok(if a.has(1) { erf(a.n(1)) - erf(a.n(0)) } else { erf(a.n(0)) })),
    f1!("ERF.PRECISE", x, erf(x)),
    f1!("ERFC", x, erfc(x)),
    f1!("ERFC.PRECISE", x, erfc(x)),
    ("BESSELJ", "x,n", "nn", |_, a| {
        ensure(a.n(1) >= 0.0, Er::Num)?;
        ok(besselj(a.n(0), a.n(1).trunc()))
    }),
    ("BESSELY", "x,n", "nn", |_, a| {
        ensure(a.n(1) >= 0.0 && a.n(0) > 0.0, Er::Num)?;
        ok(bessely(a.n(0), a.n(1).trunc()))
    }),
    ("BESSELI", "x,n", "nn", |_, a| {
        ensure(a.n(1) >= 0.0, Er::Num)?;
        ok(besseli(a.n(0), a.n(1).trunc()))
    }),
    ("BESSELK", "x,n", "nn", |_, a| {
        ensure(a.n(1) >= 0.0 && a.n(0) > 0.0, Er::Num)?;
        ok(besselk(a.n(0), a.n(1).trunc()))
    }),
    ("CONVERT", "数値,変換前単位,変換後単位", "nss", |_, a| {
        let (x, f, t) = (a.n(0), a.s(1), a.s(2));
        if let (Some(p), Some(q)) = (temp(&f), temp(&t)) {
            let k = match p {
                0 => x + 273.15,
                1 => (x + 459.67) / 1.8,
                2 => x,
                3 => x / 1.8,
                _ => x * 1.25 + 273.15,
            };
            let r = match q {
                0 => k - 273.15,
                1 => k * 1.8 - 459.67,
                2 => k,
                3 => k * 1.8,
                _ => (k - 273.15) * 0.8,
            };
            return ok(if p == q { x } else { super::math::round_to(r, 12, 0) });
        }
        let (p, q) = (unit(&f).ok_or(Er::NA)?, unit(&t).ok_or(Er::NA)?);
        ensure(p.0 == q.0, Er::NA)?;
        ok(x * p.1 / q.1)
    }),
    ("COMPLEX", "実数,虚数,[虚数単位]", "nns", |_, a| {
        let u = if a.has(2) { a.s(2).to_string() } else { "i".into() };
        ensure(u == "i" || u == "j", Er::Value)?;
        cshow(Cx(a.n(0), a.n(1)), u.chars().next().unwrap())
    }),
    ("IMREAL", "複素数", "e", |_, a| ok(cparse(&a[0])?.0 .0)),
    ("IMAGINARY", "複素数", "e", |_, a| ok(cparse(&a[0])?.0 .1)),
    ("IMABS", "複素数", "e", |_, a| ok(cparse(&a[0])?.0.abs())),
    ("IMARGUMENT", "複素数", "e", |_, a| {
        let z = cparse(&a[0])?.0;
        ensure(z.abs() != 0.0, Er::Div0)?;
        ok(z.arg())
    }),
    c1!("IMCONJUGATE", z, Cx(z.0, -z.1)),
    c1!("IMSIN", z, z.sin()),
    c1!("IMCOS", z, z.cos()),
    c1!("IMTAN", z, z.sin().div(z.cos())?),
    c1!("IMSINH", z, z.sinh()),
    c1!("IMCOSH", z, z.cosh()),
    c1!("IMSEC", z, ONE.div(z.cos())?),
    c1!("IMCSC", z, ONE.div(z.sin())?),
    c1!("IMCOT", z, z.cos().div(z.sin())?),
    c1!("IMSECH", z, ONE.div(z.cosh())?),
    c1!("IMCSCH", z, ONE.div(z.sinh())?),
    c1!("IMEXP", z, Cx(z.0.exp() * z.1.cos(), z.0.exp() * z.1.sin())),
    c1!("IMLN", z, {
        ensure(z.abs() != 0.0, Er::Num)?;
        Cx(z.abs().ln(), z.arg())
    }),
    c1!("IMLOG10", z, {
        ensure(z.abs() != 0.0, Er::Num)?;
        Cx(z.abs().log10(), z.arg() / 10f64.ln())
    }),
    c1!("IMLOG2", z, {
        ensure(z.abs() != 0.0, Er::Num)?;
        Cx(z.abs().log2(), z.arg() / 2f64.ln())
    }),
    c1!("IMSQRT", z, z.pow(0.5)),
    ("IMPOWER", "複素数,数値", "en", |_, a| {
        let (z, u) = cparse(&a[0])?;
        cshow(z.pow(a.n(1)), u)
    }),
    ("IMSUB", "複素数1,複素数2", "ee", |_, a| {
        let ((p, u), (q, w)) = (cparse(&a[0])?, cparse(&a[1])?);
        cshow(Cx(p.0 - q.0, p.1 - q.1), if u == 'j' { u } else { w })
    }),
    ("IMDIV", "複素数1,複素数2", "ee", |_, a| {
        let ((p, u), (q, w)) = (cparse(&a[0])?, cparse(&a[1])?);
        cshow(p.div(q)?, if u == 'j' { u } else { w })
    }),
    ("IMSUM", "複素数1,[複素数2],...", "r*", |c, a| {
        let (v, u) = clist(c, a)?;
        cshow(v.iter().fold(Cx(0.0, 0.0), |p, q| Cx(p.0 + q.0, p.1 + q.1)), u)
    }),
    ("IMPRODUCT", "複素数1,[複素数2],...", "r*", |c, a| {
        let (v, u) = clist(c, a)?;
        cshow(v.iter().fold(ONE, |p, q| p.mul(*q)), u)
    }),
    ("EUROCONVERT", "数値,変換元,変換先,[全精度],[三角換算精度]", "nssbn", |_, a| {
        let f = |s: &str| EURO.iter().find(|e| e.0.eq_ignore_ascii_case(s)).ok_or(Er::Value);
        let (p, q) = (f(&a.s(1))?, f(&a.s(2))?);
        let mut e = a.n(0) / p.1;
        if a.has(4) && p.0 != "EUR" {
            e = super::math::round_to(e, a.n(4) as i32, 0);
        }
        let r = if p.0 == q.0 { a.n(0) } else { e * q.1 };
        ok(if a.b(3) { r } else { super::math::round_to(r, q.2, 0) })
    }),
];
