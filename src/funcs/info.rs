use super::*;

fn scalar(c: &Ctx, v: &Value) -> Value {
    match v {
        Value::Ref(g) if g.is_cell() => c.cell(g.sheet, g.r1, g.c1),
        Value::Ref(_) | Value::Refs(_) => c.deref(v.clone()),
        v => v.clone(),
    }
}
fn logic(c: &Ctx, a: &[Value], f: &mut dyn FnMut(bool)) -> Result<(), Er> {
    let mut any = false;
    for x in a {
        c.each(x, &mut |v, r| {
            match v {
                Value::Bool(b) => f(*b),
                Value::Num(n) => f(*n != 0.0),
                Value::Err(e) => return Err(*e),
                _ if r => return Ok(()),
                v => f(v.boolean()?),
            }
            any = true;
            Ok(())
        })?;
    }
    ensure(any, Er::Value)
}

pub const LOGIC: &[Row] = &[
    ("AND", "論理式1,[論理式2],...", "r*", |c, a| {
        let mut r = true;
        logic(c, a, &mut |b| r &= b)?;
        ok(r)
    }),
    ("OR", "論理式1,[論理式2],...", "r*", |c, a| {
        let mut r = false;
        logic(c, a, &mut |b| r |= b)?;
        ok(r)
    }),
    ("XOR", "論理式1,[論理式2],...", "r*", |c, a| {
        let mut r = false;
        logic(c, a, &mut |b| r ^= b)?;
        ok(r)
    }),
    ("NOT", "論理式", "b", |_, a| ok(!a.b(0))),
    ("TRUE", "", "", |_, _| ok(true)),
    ("FALSE", "", "", |_, _| ok(false)),
    ("MAP", "配列1,ラムダ,...", "r*", |c, a| {
        let (f, xs) = a.split_last().unwrap();
        let v: Vec<Rc<Arr>> = xs.iter().map(|x| c.arr(x)).collect::<Result<_, _>>()?;
        let (h, w) = (v.iter().map(|x| x.rows).max().unwrap(), v.iter().map(|x| x.cols).max().unwrap());
        let mut o = Vec::with_capacity(h * w);
        for r in 0..h {
            for k in 0..w {
                let p: Vec<Value> = v.iter().map(|x| if r < x.rows && k < x.cols { x.at(r, k).clone() } else { Value::Err(Er::NA) }).collect();
                o.push(one(c, c.call(f, &p)));
            }
        }
        ok(Arr::new(h, w, o))
    }),
    ("REDUCE", "[初期値],配列,ラムダ", "rrr", |c, a| {
        let v = c.arr(&a[1])?;
        let mut it = v.data.iter();
        let mut acc = if a.has(0) { a.v(0) } else { it.next().cloned().unwrap_or_default() };
        for x in it {
            acc = c.call(&a[2], &[acc, x.clone()]);
        }
        Ok(acc)
    }),
    ("SCAN", "[初期値],配列,ラムダ", "rrr", |c, a| {
        let v = c.arr(&a[1])?;
        let mut acc = a.has(0).then(|| c.deref(a.v(0)));
        let mut o = Vec::with_capacity(v.data.len());
        for x in &v.data {
            let n = match acc.take() {
                Some(p) => one(c, c.call(&a[2], &[p, x.clone()])),
                None => x.clone(),
            };
            o.push(n.clone());
            acc = Some(n);
        }
        ok(Arr::new(v.rows, v.cols, o))
    }),
    ("BYROW", "配列,ラムダ", "rr", |c, a| {
        let v = c.arr(&a[0])?;
        ok(Arr::col_vec((0..v.rows).map(|r| one(c, c.call(&a[1], &[Arr::new(1, v.cols, v.row(r).to_vec()).into()]))).collect()))
    }),
    ("BYCOL", "配列,ラムダ", "rr", |c, a| {
        let v = c.arr(&a[0])?.transpose();
        ok(Arr::from_rows(vec![(0..v.rows).map(|r| one(c, c.call(&a[1], &[Arr::col_vec(v.row(r).to_vec()).into()]))).collect()]))
    }),
    ("MAKEARRAY", "行数,列数,ラムダ", "nnr", |c, a| {
        let (h, w) = (a.n(0) as usize, a.n(1) as usize);
        ensure(h > 0 && w > 0 && h * w <= 2_000_000, Er::Value)?;
        let mut o = Vec::with_capacity(h * w);
        for r in 1..=h {
            for k in 1..=w {
                o.push(one(c, c.call(&a[2], &[(r as f64).into(), (k as f64).into()])));
            }
        }
        ok(Arr::new(h, w, o))
    }),
];
fn one(c: &Ctx, v: Value) -> Value {
    match c.deref(v) {
        Value::Arr(_) | Value::Lambda(_) => Value::Err(Er::Calc),
        Value::Empty | Value::Missing => Value::Num(0.0),
        v => v,
    }
}

/// IS 系: 値ひとつを見て真偽を返す
macro_rules! is {
    ($n:literal, $p:pat $(if $g:expr)?) => {
        ($n, "テストの対象", "v", |_c, a| ok(matches!(&a[0], $p $(if $g)?)))
    };
}

pub const T: &[Row] = &[
    is!("ISBLANK", Value::Empty),
    is!("ISERROR", Value::Err(_)),
    is!("ISERR", Value::Err(e) if *e != Er::NA),
    is!("ISNA", Value::Err(Er::NA)),
    is!("ISNUMBER", Value::Num(_)),
    is!("ISTEXT", Value::Str(_)),
    ("ISNONTEXT", "テストの対象", "v", |_, a| ok(!matches!(a[0], Value::Str(_)))),
    is!("ISLOGICAL", Value::Bool(_)),
    ("ISEVEN", "数値", "n", |_, a| ok(a.n(0).trunc() % 2.0 == 0.0)),
    ("ISODD", "数値", "n", |_, a| ok(a.n(0).trunc() % 2.0 != 0.0)),
    ("ISREF", "テストの対象", "r", |_, a| ok(matches!(a[0], Value::Ref(_) | Value::Refs(_)))),
    ("ISFORMULA", "参照", "r", |c, a| {
        let Value::Ref(g) = &a[0] else { return Err(Er::Value) };
        let s = c.sh(g.sheet).ok_or(Er::Ref)?;
        let g = c.clip(*g);
        let mut o = vec![];
        for r in g.r1..=g.r2 {
            for k in g.c1..=g.c2 {
                o.push(Value::Bool(s.get(r, k).is_some_and(|x| x.f.is_some())));
            }
        }
        ok(Arr::new(g.rows(), g.cols(), o))
    }),
    ("ISOMITTED", "引数", "r", |_, a| ok(matches!(a[0], Value::Missing))),
    ("N", "値", "r", |c, a| {
        let v = scalar(c, &a[0]);
        let v = if let Value::Arr(x) = &v { x.data[0].clone() } else { v };
        match v {
            Value::Num(n) => ok(n),
            Value::Bool(b) => ok(b as u8 as f64),
            Value::Err(e) => Err(e),
            _ => ok(0.0),
        }
    }),
    ("NA", "", "", |_, _| Err(Er::NA)),
    ("TYPE", "値", "r", |c, a| {
        ok(match scalar(c, &a[0]) {
            Value::Str(_) => 2.0,
            Value::Bool(_) => 4.0,
            Value::Err(_) => 16.0,
            Value::Arr(_) => 64.0,
            Value::Lambda(_) => 128.0,
            _ => 1.0,
        })
    }),
    ("ERROR.TYPE", "エラー値", "v", |_, a| match &a[0] {
        Value::Err(e) => ok(match e {
            Er::Spill => 9.0,
            Er::Calc => 14.0,
            e => *e as u8 as f64 + 1.0,
        }),
        _ => Err(Er::NA),
    }),
    ("SHEET", "[値]", "r", |c, a| {
        let id = match a.v(0) {
            Value::Ref(g) => g.sheet,
            Value::Missing => c.sheet,
            v => c.book.sheet_by_name(&v.text()?).ok_or(Er::NA)?.id,
        };
        ok(c.book.sheets.iter().position(|s| s.id == id).ok_or(Er::Ref)? as f64 + 1.0)
    }),
    ("SHEETS", "[参照]", "r", |c, a| {
        ok(match a.v(0) {
            Value::Refs(l) => l.len() as f64,
            Value::Ref(_) => 1.0,
            _ => c.book.sheets.len() as f64,
        })
    }),
    ("INFO", "検査の種類", "s", |c, a| match a.s(0).to_lowercase().as_str() {
        "numfile" => ok(c.book.sheets.len() as f64),
        "osversion" => ok("Windows (64-bit) NT 10.00"),
        "recalc" => ok(if c.book.manual { "手動" } else { "自動" }),
        "release" => ok("16.0"),
        "system" => ok("pcdos"),
        "directory" => ok(c.book.dir()),
        "origin" => ok("$A:$A$1"),
        _ => Err(Er::Value),
    }),
    ("CELL", "検査の種類,[対象範囲]", "sr", |c, a| {
        let g = match a.v(1) {
            Value::Ref(g) => g,
            Value::Missing => Range::cell(c.sheet, c.r, c.c),
            Value::Err(e) => return Err(e),
            _ => return Err(Er::Value),
        };
        let s = c.sh(g.sheet).ok_or(Er::Ref)?;
        let st = c.book.styles.get(s.style_at(g.r1, g.c1));
        let v = s.val(g.r1, g.c1);
        match a.s(0).to_lowercase().as_str() {
            "address" => {
                let t = Range::cell(g.sheet, g.r1, g.c1).abs_a1();
                ok(if g.sheet == c.sheet { t } else { format!("{}!{t}", crate::formula::quote_sheet(&s.name)) })
            }
            "row" => ok(g.r1 as f64 + 1.0),
            "col" => ok(g.c1 as f64 + 1.0),
            "contents" => Ok(if v.is_empty() { Value::Num(0.0) } else { v }),
            "type" => ok(match v {
                Value::Empty => "b",
                Value::Str(_) => "l",
                _ => "v",
            }),
            "width" => ok(s.colinfo.get(&g.c1).and_then(|i| i.width).unwrap_or(s.def_w).round() as f64),
            "protect" => ok(st.locked as u8 as f64),
            "filename" => ok(format!("{}\\[{}]{}", c.book.dir(), c.book.file_name(), s.name)),
            "prefix" => ok(match (&v, st.ha) {
                (Value::Str(_), crate::style::HA::Right) => "\"",
                (Value::Str(_), crate::style::HA::Center) => "^",
                (Value::Str(_), crate::style::HA::Fill) => "\\",
                (Value::Str(_), _) => "'",
                _ => "",
            }),
            "color" => ok(st.fmt.to_lowercase().contains("[red]") as u8 as f64),
            "parentheses" => ok(st.fmt.contains('(') as u8 as f64),
            "format" => {
                let f = &st.fmt;
                let d = f.split(';').next().unwrap_or("").split_once('.').map_or(0, |x| x.1.chars().take_while(|c| *c == '0').count());
                ok(if &**f == "General" {
                    "G".into()
                } else if crate::numfmt::is_date(f) {
                    if f.contains('h') { "D9" } else { "D4" }.to_string()
                } else if f.contains('%') {
                    format!("P{d}")
                } else if f.contains("E+") {
                    format!("S{d}")
                } else if f.contains(['¥', '$']) {
                    format!("C{d}")
                } else if f.contains(',') {
                    format!(",{d}")
                } else {
                    format!("F{d}")
                })
            }
            _ => Err(Er::Value),
        }
    }),
];
