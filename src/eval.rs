//! 数式の評価。Book は読むだけで、結果の書き込みは book.rs 側で行う。
use crate::book::Book;
use crate::formula::*;
use crate::funcs::{self, Lazy};
use crate::sheet::{Cell as SCell, Sheet};
use crate::value::*;
use std::cell::{Cell, RefCell};
use std::cmp::Ordering;
use std::rc::Rc;

pub type R = Result<Value, Er>;
pub type Env = Vec<(Rc<str>, Value)>;

pub struct Ctx<'a> {
    pub book: &'a Book,
    pub sheet: u16,
    pub r: u32,
    pub c: u16,
    /// 動的参照の先に未計算セルがあったとき、先に計算してほしい範囲
    pub need: Cell<Option<Range>>,
    pub legacy: bool,
    depth: Cell<u32>,
    pub names: RefCell<Vec<Rc<str>>>,
}

impl<'a> Ctx<'a> {
    pub fn new(book: &'a Book, sheet: u16, r: u32, c: u16) -> Ctx<'a> {
        Ctx { book, sheet, r, c, need: Cell::new(None), legacy: false, depth: Cell::new(0), names: RefCell::new(vec![]) }
    }
    pub fn sh(&self, id: u16) -> Option<&'a Sheet> {
        self.book.sheet(id)
    }
    pub fn cell(&self, s: u16, r: u32, c: u16) -> Value {
        self.sh(s).map_or(Value::Err(Er::Ref), |x| x.val(r, c))
    }
    /// 動的に決まった参照。先に計算が必要なら控えておく
    pub fn touch(&self, g: Range) {
        if self.need.get().is_none() && self.book.dirty_in(&g, Some((self.sheet, self.r, self.c))).is_some() {
            self.need.set(Some(g));
        }
    }
    /// 列全体などの巨大な範囲を、使っている行・列までに縮める
    pub fn clip(&self, g: Range) -> Range {
        if g.r2 < MAX_ROW && g.c2 < MAX_COL {
            return g;
        }
        let (mr, mc) = self.book.extent();
        let mut g = g;
        if g.r2 == MAX_ROW {
            g.r2 = mr.max(g.r1);
        }
        if g.c2 == MAX_COL {
            g.c2 = mc.max(g.c1);
        }
        g
    }
    pub fn to_arr(&self, g: Range) -> Rc<Arr> {
        let g = self.clip(g);
        let (h, w) = (g.rows(), g.cols());
        if h.saturating_mul(w) > 20_000_000 {
            return Rc::new(Arr::new(1, 1, vec![Value::Err(Er::Num)]));
        }
        let mut d = vec![Value::Empty; h * w];
        if let Some(s) = self.sh(g.sheet) {
            for (r, c, x) in s.iter(g) {
                d[(r - g.r1) as usize * w + (c - g.c1) as usize] = x.v.clone();
            }
        } else {
            d.fill(Value::Err(Er::Ref));
        }
        Rc::new(Arr::new(h, w, d))
    }
    /// 参照を値（1セルならその値、複数なら配列）にする
    pub fn deref(&self, v: Value) -> Value {
        match v {
            Value::Ref(g) if g.is_cell() => self.cell(g.sheet, g.r1, g.c1),
            Value::Ref(g) if self.legacy => self.intersect(g),
            Value::Ref(g) => Value::Arr(self.to_arr(g)),
            Value::Refs(_) => Value::Err(Er::Value),
            v => v,
        }
    }
    /// 暗黙の共通部分
    fn intersect(&self, g: Range) -> Value {
        if g.is_cell() {
            return self.cell(g.sheet, g.r1, g.c1);
        }
        if g.c1 == g.c2 && self.r >= g.r1 && self.r <= g.r2 {
            return self.cell(g.sheet, self.r, g.c1);
        }
        if g.r1 == g.r2 && self.c >= g.c1 && self.c <= g.c2 {
            return self.cell(g.sheet, g.r1, self.c);
        }
        Value::Err(Er::Value)
    }
    pub fn arr(&self, v: &Value) -> Result<Rc<Arr>, Er> {
        match v {
            Value::Ref(g) => Ok(self.to_arr(*g)),
            Value::Arr(a) => Ok(a.clone()),
            Value::Err(e) => Err(*e),
            Value::Refs(_) => Err(Er::Value),
            v => Ok(Rc::new(Arr::new(1, 1, vec![v.clone()]))),
        }
    }
    /// 引数の全要素を見る。第2引数は「セル参照・配列由来か」。空セルは飛ばす
    pub fn each(&self, v: &Value, f: &mut dyn FnMut(&Value, bool) -> Result<(), Er>) -> Result<(), Er> {
        match v {
            Value::Ref(g) => {
                let s = self.sh(g.sheet).ok_or(Er::Ref)?;
                for (_, _, x) in s.iter(*g) {
                    if !matches!(x.v, Value::Empty) {
                        f(&x.v, true)?;
                    }
                }
                Ok(())
            }
            Value::Refs(l) => l.iter().try_for_each(|g| self.each(&Value::Ref(*g), f)),
            Value::Arr(a) => a.data.iter().try_for_each(|x| f(x, true)),
            v => f(v, false),
        }
    }
    /// 数値だけを順に渡す（参照内の文字・論理値は無視、直接の引数は数値化）
    pub fn nums(&self, args: &[Value], f: &mut dyn FnMut(f64)) -> Result<(), Er> {
        for a in args {
            self.each(a, &mut |v, r| {
                match v {
                    Value::Num(n) => f(*n),
                    Value::Err(e) => return Err(*e),
                    _ if r => {}
                    v => f(v.num()?),
                }
                Ok(())
            })?;
        }
        Ok(())
    }
    pub fn numv(&self, args: &[Value]) -> Result<Vec<f64>, Er> {
        let mut v = vec![];
        self.nums(args, &mut |n| v.push(n))?;
        Ok(v)
    }
    /// 範囲内のセルを、非表示判定つきで渡す（SUBTOTAL / AGGREGATE 用）
    pub fn cells(&self, g: Range, f: &mut dyn FnMut(u32, &SCell) -> Result<(), Er>) -> Result<(), Er> {
        let s = self.sh(g.sheet).ok_or(Er::Ref)?;
        for (r, _, x) in s.iter(g) {
            f(r, x)?;
        }
        Ok(())
    }

    pub fn call(&self, f: &Value, args: &[Value]) -> Value {
        let Value::Lambda(l) = f else {
            return Value::Err(if let Value::Err(e) = f { *e } else { Er::Value });
        };
        if let Some(b) = l.builtin {
            return self.apply(b, args.to_vec());
        }
        if args.len() > l.params.len() {
            return Value::Err(Er::Value);
        }
        if self.depth.get() > 900 {
            return Value::Err(Er::Num);
        }
        let mut env = l.env.clone();
        for (i, p) in l.params.iter().enumerate() {
            env.push((p.clone(), args.get(i).cloned().unwrap_or(Value::Missing)));
        }
        self.depth.set(self.depth.get() + 1);
        let v = self.eval(&l.body, &mut env);
        self.depth.set(self.depth.get() - 1);
        v
    }

    fn resolve(&self, s: &Sh, a: &RefA, b: &RefA) -> Value {
        let (Some((r1, c1)), Some((r2, c2))) = (a.at((self.r, self.c)), b.at((self.r, self.c))) else { return Value::Err(Er::Ref) };
        match s {
            Sh::Own => Value::Ref(Range::new(self.sheet, r1, c1, r2, c2)),
            Sh::One(i) if self.sh(*i).is_some() => Value::Ref(Range::new(*i, r1, c1, r2, c2)),
            Sh::One(_) => Value::Err(Er::Ref),
            Sh::Span(x, y) => match self.book.span(*x, *y) {
                Some(v) => Value::Refs(Rc::new(v.into_iter().map(|i| Range::new(i, r1, c1, r2, c2)).collect())),
                None => Value::Err(Er::Ref),
            },
        }
    }
    fn refs(v: Value) -> Result<Vec<Range>, Er> {
        match v {
            Value::Ref(g) => Ok(vec![g]),
            Value::Refs(l) => Ok(l.to_vec()),
            Value::Err(e) => Err(e),
            _ => Err(Er::Value),
        }
    }

    pub fn eval(&self, e: &Expr, env: &mut Env) -> Value {
        match e {
            Expr::Num(n) => Value::Num(f64::from_bits(*n)),
            Expr::Str(s) => Value::Str(s.clone()),
            Expr::Bool(b) => Value::Bool(*b),
            Expr::Err(e) => Value::Err(*e),
            Expr::Missing => Value::Missing,
            Expr::Cell(s, a) => self.resolve(s, a, a),
            Expr::Range(s, a, b) => self.resolve(s, a, b),
            Expr::Paren(a) => self.eval(a, env),
            Expr::Bin(op, a, b) => {
                let x = self.eval(a, env);
                let x = self.deref(x);
                let y = self.eval(b, env);
                let y = self.deref(y);
                self.bin(*op, &x, &y)
            }
            Expr::Neg(a) => self.unary(a, env, &|n| -n),
            Expr::Pct(a) => self.unary(a, env, &|n| n / 100.0),
            Expr::Plus(a) => {
                let v = self.eval(a, env);
                self.deref(v)
            }
            Expr::At(a) => match self.eval(a, env) {
                Value::Ref(g) => self.intersect(g),
                Value::Arr(a) => a.data[0].clone(),
                Value::Refs(_) => Value::Err(Er::Value),
                v => v,
            },
            Expr::Spill(a) => match self.eval(a, env) {
                Value::Ref(g) if g.is_cell() => {
                    let Some(s) = self.sh(g.sheet) else { return Value::Err(Er::Ref) };
                    match s.spills.get(&(g.r1, g.c1)) {
                        Some((h, w)) => Value::Ref(Range::new(g.sheet, g.r1, g.c1, g.r1 + h - 1, g.c1 + w - 1)),
                        None if s.get(g.r1, g.c1).is_some_and(|x| x.f.is_some()) => Value::Ref(g),
                        None => Value::Err(Er::Ref),
                    }
                }
                Value::Err(e) => Value::Err(e),
                _ => Value::Err(Er::Ref),
            },
            Expr::Array(rows) => {
                let d: Vec<Value> = rows.iter().flatten().map(|x| self.eval(x, env)).collect();
                Arr::new(rows.len(), rows[0].len(), d).into()
            }
            Expr::Union(v) => {
                let mut o = vec![];
                for x in v {
                    match Self::refs(self.eval(x, env)) {
                        Ok(l) => o.extend(l),
                        Err(e) => return Value::Err(e),
                    }
                }
                Value::Refs(Rc::new(o))
            }
            Expr::Inter(a, b) => {
                let (x, y) = (self.eval(a, env), self.eval(b, env));
                let (x, y) = match (Self::refs(x), Self::refs(y)) {
                    (Ok(x), Ok(y)) => (x, y),
                    (Err(e), _) | (_, Err(e)) => return Value::Err(e),
                };
                let o: Vec<Range> = x.iter().flat_map(|p| y.iter().filter_map(|q| p.intersect(q))).collect();
                match o.len() {
                    0 => Value::Err(Er::Null),
                    1 => Value::Ref(o[0]),
                    _ => Value::Refs(Rc::new(o)),
                }
            }
            Expr::Colon(a, b) => match (self.eval(a, env), self.eval(b, env)) {
                (Value::Ref(x), Value::Ref(y)) if x.sheet == y.sheet => {
                    let g = x.union(&y);
                    self.touch(g);
                    Value::Ref(g)
                }
                (Value::Err(e), _) | (_, Value::Err(e)) => Value::Err(e),
                _ => Value::Err(Er::Ref),
            },
            Expr::Table { name, part, c1, c2 } => match self.book.table_ref(self.sheet, self.r, self.c, name, *part, c1.as_deref(), c2.as_deref()) {
                Ok(g) => Value::Ref(g),
                Err(e) => Value::Err(e),
            },
            Expr::Name(s, n) => self.name(s, n, env),
            Expr::Func(f, a) => self.func(*f, a, env),
            Expr::Call(f, a) => {
                let g = self.eval(f, env);
                let args: Vec<Value> = a.iter().map(|x| self.eval(x, env)).collect();
                match g {
                    Value::Err(Er::Name) => Value::Err(Er::Name),
                    g => self.call(&g, &args),
                }
            }
        }
    }
    fn name(&self, s: &Sh, n: &Rc<str>, env: &mut Env) -> Value {
        if *s == Sh::Own {
            if let Some((_, v)) = env.iter().rev().find(|(k, _)| k.eq_ignore_ascii_case(n)) {
                return v.clone();
            }
        }
        let scope = if let Sh::One(i) = s { *i } else { self.sheet };
        if let Some(d) = self.book.find_name(n, scope) {
            if self.names.borrow().len() > 64 {
                return Value::Err(Er::Ref);
            }
            self.names.borrow_mut().push(n.clone());
            let v = self.eval(&d.f.ast, &mut vec![]);
            self.names.borrow_mut().pop();
            return v;
        }
        // テーブル名だけの参照、関数名だけの参照
        if let Ok(g) = self.book.table_ref(self.sheet, self.r, self.c, n, 0, None, None) {
            return Value::Ref(g);
        }
        if let Some(b) = funcs::lookup(&n.to_uppercase()) {
            return Value::Lambda(Rc::new(Lambda { params: vec![], body: Expr::Missing, env: vec![], builtin: Some(b) }));
        }
        Value::Err(Er::Name)
    }
    fn unary(&self, a: &Expr, env: &mut Env, f: &dyn Fn(f64) -> f64) -> Value {
        let v = self.eval(a, env);
        let one = |v: &Value| v.num().map_or_else(Value::Err, |n| f(n).into());
        match self.deref(v) {
            Value::Arr(a) => Arr::new(a.rows, a.cols, a.data.iter().map(one).collect()).into(),
            v => one(&v),
        }
    }
    pub fn bin(&self, op: Op, x: &Value, y: &Value) -> Value {
        if let (Value::Arr(_), _) | (_, Value::Arr(_)) = (x, y) {
            return broadcast(&[x.clone(), y.clone()], &|v| bin1(op, &v[0], &v[1]));
        }
        bin1(op, x, y)
    }

    fn func(&self, f: u16, a: &[Expr], env: &mut Env) -> Value {
        let d = &funcs::all()[f as usize];
        match d.lazy {
            Lazy::No => {
                let args: Vec<Value> = a.iter().map(|x| self.eval(x, env)).collect();
                self.apply(f, args)
            }
            Lazy::If => {
                let c = self.eval(&a[0], env);
                let c = self.deref(c);
                if let Value::Arr(_) = c {
                    let mut b = |i: usize, def: bool| match a.get(i) {
                        Some(Expr::Missing) => Value::Num(0.0),
                        Some(e) => {
                            let v = self.eval(e, env);
                            self.deref(v)
                        }
                        None => Value::Bool(def),
                    };
                    let (t, e) = (b(1, true), b(2, false));
                    return broadcast(&[c, t, e], &|v| match v[0].boolean() {
                        Ok(true) => v[1].clone(),
                        Ok(false) => v[2].clone(),
                        Err(e) => Value::Err(e),
                    });
                }
                match c.boolean() {
                    Err(e) => Value::Err(e),
                    Ok(b) => match a.get(if b { 1 } else { 2 }) {
                        Some(Expr::Missing) => Value::Num(0.0),
                        Some(e) => self.eval(e, env),
                        None => Value::Bool(b),
                    },
                }
            }
            Lazy::IfError | Lazy::IfNa => {
                let na = matches!(d.lazy, Lazy::IfNa);
                let bad = |v: &Value| matches!(v, Value::Err(e) if !na || *e == Er::NA);
                let raw = self.eval(&a[0], env);
                let v = self.deref(raw.clone());
                if let Value::Arr(x) = &v {
                    if !x.data.iter().any(bad) {
                        return raw;
                    }
                    let e = self.eval(&a[1], env);
                    let e = self.deref(e);
                    return broadcast(&[v, e], &|p| if bad(&p[0]) { p[1].clone() } else { p[0].clone() });
                }
                if bad(&v) {
                    self.eval(&a[1], env)
                } else if v.is_empty() {
                    Value::Num(0.0)
                } else {
                    v
                }
            }
            Lazy::Ifs => {
                if !a.len().is_multiple_of(2) {
                    return Value::Err(Er::NA);
                }
                let mut rest: Option<Vec<(Value, Value)>> = None;
                for p in a.chunks(2) {
                    let c = self.eval(&p[0], env);
                    let c = self.deref(c);
                    if rest.is_some() || matches!(c, Value::Arr(_)) {
                        let v = self.eval(&p[1], env);
                        rest.get_or_insert_with(Vec::new).push((c, self.deref(v)));
                        continue;
                    }
                    match c.boolean() {
                        Ok(true) => return self.eval(&p[1], env),
                        Ok(false) => {}
                        Err(e) => return Value::Err(e),
                    }
                }
                let Some(rest) = rest else { return Value::Err(Er::NA) };
                let flat: Vec<Value> = rest.into_iter().flat_map(|(a, b)| [a, b]).collect();
                broadcast(&flat, &|v| {
                    for p in v.chunks(2) {
                        match p[0].boolean() {
                            Ok(true) => return p[1].clone(),
                            Ok(false) => {}
                            Err(e) => return Value::Err(e),
                        }
                    }
                    Value::Err(Er::NA)
                })
            }
            Lazy::Switch => {
                let x = self.eval(&a[0], env);
                let x = self.deref(x);
                if let Value::Arr(_) = x {
                    let mut v = vec![x];
                    for e in &a[1..] {
                        let t = self.eval(e, env);
                        v.push(self.deref(t));
                    }
                    return broadcast(&v, &|v| {
                        let r = &v[1..];
                        for p in r.chunks(2) {
                            if p.len() == 1 {
                                return p[0].clone();
                            }
                            if v[0].cmp_op(&p[0]) == Ordering::Equal {
                                return p[1].clone();
                            }
                        }
                        Value::Err(Er::NA)
                    });
                }
                if let Value::Err(e) = x {
                    return Value::Err(e);
                }
                for p in a[1..].chunks(2) {
                    if p.len() == 1 {
                        return self.eval(&p[0], env);
                    }
                    let k = self.eval(&p[0], env);
                    if x.cmp_op(&self.deref(k)) == Ordering::Equal {
                        return self.eval(&p[1], env);
                    }
                }
                Value::Err(Er::NA)
            }
            Lazy::Choose => {
                let i = self.eval(&a[0], env);
                let i = self.deref(i);
                if let Value::Arr(_) = i {
                    let mut v = vec![i];
                    for e in &a[1..] {
                        let t = self.eval(e, env);
                        v.push(self.deref(t));
                    }
                    return broadcast(&v, &|v| match v[0].num() {
                        Ok(n) if n >= 1.0 && (n as usize) < v.len() => v[n as usize].clone(),
                        Ok(_) => Value::Err(Er::Value),
                        Err(e) => Value::Err(e),
                    });
                }
                match i.num() {
                    Ok(n) if n >= 1.0 && (n as usize) < a.len() => self.eval(&a[n as usize], env),
                    Ok(_) => Value::Err(Er::Value),
                    Err(e) => Value::Err(e),
                }
            }
            Lazy::Let => {
                if a.len().is_multiple_of(2) {
                    return Value::Err(Er::Value);
                }
                let n = env.len();
                for p in a[..a.len() - 1].chunks(2) {
                    let Expr::Name(_, k) = &p[0] else {
                        env.truncate(n);
                        return Value::Err(Er::Name);
                    };
                    let v = self.eval(&p[1], env);
                    env.push((k.clone(), v));
                }
                let v = self.eval(&a[a.len() - 1], env);
                env.truncate(n);
                v
            }
            Lazy::Lambda => {
                let mut params = vec![];
                for p in &a[..a.len() - 1] {
                    match p {
                        Expr::Name(_, k) => params.push(k.clone()),
                        // [省略可能] の引数
                        Expr::Table { name, c1: Some(k), .. } if name.is_empty() => params.push(k.clone()),
                        _ => return Value::Err(Er::Value),
                    }
                }
                Value::Lambda(Rc::new(Lambda { params, body: a[a.len() - 1].clone(), env: env.clone(), builtin: None }))
            }
        }
    }

    /// 評価済みの引数で関数を呼ぶ。仕様文字列に従って型をそろえ、配列は要素ごとに展開する。
    pub fn apply(&self, f: u16, mut args: Vec<Value>) -> Value {
        let d = &funcs::all()[f as usize];
        if d.lazy as u8 != Lazy::No as u8 {
            // IF などを関数名だけで渡した場合
            if let (Lazy::If, [c, t, e]) = (d.lazy, &args[..]) {
                return broadcast(&[self.deref(c.clone()), self.deref(t.clone()), self.deref(e.clone())], &|v| match v[0].boolean() {
                    Ok(b) => v[if b { 1 } else { 2 }].clone(),
                    Err(e) => Value::Err(e),
                });
            }
            return Value::Err(Er::Value);
        }
        if args.len() < d.min as usize || args.len() > d.max as usize {
            return Value::Err(Er::Value);
        }
        let mut lift = false;
        for (i, a) in args.iter_mut().enumerate() {
            if d.kind(i) != b'r' {
                if let Value::Ref(_) | Value::Refs(_) = a {
                    *a = self.deref(std::mem::take(a));
                }
                lift |= matches!(a, Value::Arr(_));
            }
        }
        if !lift {
            return self.one(d, args);
        }
        let idx: Vec<usize> = (0..args.len()).filter(|i| d.kind(*i) != b'r').collect();
        let lifted: Vec<Value> = idx.iter().map(|i| args[*i].clone()).collect();
        broadcast(&lifted, &|v| {
            let mut a = args.clone();
            for (k, i) in idx.iter().enumerate() {
                a[*i] = v[k].clone();
            }
            match self.one(d, a) {
                Value::Ref(g) => self.cell(g.sheet, g.r1, g.c1),
                Value::Arr(a) => a.data[0].clone(),
                v => v,
            }
        })
    }
    fn one(&self, d: &funcs::FnDef, mut args: Vec<Value>) -> Value {
        for (i, a) in args.iter_mut().enumerate() {
            if matches!(a, Value::Missing) {
                continue;
            }
            let r = match d.kind(i) {
                b'n' if matches!(a, Value::Num(_)) => continue,
                b'n' => a.num().map(Value::Num),
                b's' if matches!(a, Value::Str(_)) => continue,
                b's' => a.text().map(Value::Str),
                b'b' => a.boolean().map(Value::Bool),
                b'e' => match a {
                    Value::Err(e) => Err(*e),
                    _ => continue,
                },
                _ => continue,
            };
            match r {
                Ok(v) => *a = v,
                Err(e) => return Value::Err(e),
            }
        }
        (d.f)(self, &args).unwrap_or_else(Value::Err)
    }

    /// セルに入れる最終的な値にする
    pub fn finish(&self, f: &Formula) -> Value {
        let fix = |v: Value| match v {
            Value::Empty | Value::Missing => Value::Num(0.0),
            Value::Lambda(_) => Value::Err(Er::Calc),
            Value::Arr(_) | Value::Ref(_) | Value::Refs(_) => Value::Err(Er::Calc),
            v => v,
        };
        let v = self.eval(&f.ast, &mut vec![]);
        match self.deref(v) {
            Value::Arr(_) if f.legacy && !self.legacy => {
                let mut c = Ctx::new(self.book, self.sheet, self.r, self.c);
                c.legacy = true;
                let v = c.finish(f);
                self.need.set(self.need.get().or(c.need.get()));
                match v {
                    Value::Arr(a) => a.data[0].clone(),
                    v => v,
                }
            }
            Value::Arr(a) => match Rc::try_unwrap(a) {
                Ok(a) => Value::Arr(Rc::new(Arr::new(a.rows, a.cols, a.data.into_iter().map(fix).collect()))),
                Err(a) => Value::Arr(Rc::new(Arr::new(a.rows, a.cols, a.data.iter().cloned().map(fix).collect()))),
            },
            v => fix(v),
        }
    }
}

/// 配列どうしの大きさを合わせて要素ごとに計算する
pub fn broadcast(v: &[Value], f: &dyn Fn(&[Value]) -> Value) -> Value {
    let (mut h, mut w) = (1, 1);
    for x in v {
        if let Value::Arr(a) = x {
            h = h.max(a.rows);
            w = w.max(a.cols);
        }
    }
    let mut d = Vec::with_capacity(h * w);
    let mut buf = v.to_vec();
    for r in 0..h {
        for c in 0..w {
            for (i, x) in v.iter().enumerate() {
                if let Value::Arr(a) = x {
                    buf[i] = a.bc(r, c);
                }
            }
            d.push(match f(&buf) {
                Value::Arr(a) => a.data[0].clone(),
                v => v,
            });
        }
    }
    Arr::new(h, w, d).into()
}

pub fn power(a: f64, b: f64) -> R {
    if a == 0.0 && b == 0.0 {
        return Err(Er::Num);
    }
    if a == 0.0 && b < 0.0 {
        return Err(Er::Div0);
    }
    if a < 0.0 && b.fract() != 0.0 {
        // -8^(1/3) のような奇数乗根は Excel でも計算できる
        let k = (1.0 / b).round();
        if (1.0 / b - k).abs() < 1e-12 && k % 2.0 != 0.0 {
            return Ok((-(-a).powf(b)).into());
        }
        return Err(Er::Num);
    }
    Ok(if b.fract() == 0.0 && b.abs() < 1024.0 { a.powi(b as i32) } else { a.powf(b) }.into())
}

pub fn bin1(op: Op, x: &Value, y: &Value) -> Value {
    if let Value::Err(e) = x {
        return Value::Err(*e);
    }
    if let Value::Err(e) = y {
        return Value::Err(*e);
    }
    let arith = |f: &dyn Fn(f64, f64) -> R| match (x.num(), y.num()) {
        (Ok(a), Ok(b)) => f(a, b).unwrap_or_else(Value::Err),
        (Err(e), _) | (_, Err(e)) => Value::Err(e),
    };
    // 桁落ちで残ったごく小さな誤差は 0 とみなす（Excel と同じ）
    let snap = |r: f64, a: f64| if r != 0.0 && r.abs() < a.abs() * 8.9e-16 { 0.0 } else { r };
    match op {
        Op::Add => arith(&|a, b| Ok(snap(a + b, a).into())),
        Op::Sub => arith(&|a, b| Ok(snap(a - b, a).into())),
        Op::Mul => arith(&|a, b| Ok((a * b).into())),
        Op::Div => arith(&|a, b| if b == 0.0 { Err(Er::Div0) } else { Ok((a / b).into()) }),
        Op::Pow => arith(&power),
        Op::Cat => match (x.text(), y.text()) {
            (Ok(a), Ok(b)) if a.len() + b.len() > 100_000 => Value::Err(Er::Value),
            (Ok(a), Ok(b)) => format!("{a}{b}").into(),
            (Err(e), _) | (_, Err(e)) => Value::Err(e),
        },
        _ => {
            if matches!(x, Value::Lambda(_)) || matches!(y, Value::Lambda(_)) {
                return Value::Err(Er::Value);
            }
            let o = x.cmp_op(y);
            Value::Bool(match op {
                Op::Eq => o == Ordering::Equal,
                Op::Ne => o != Ordering::Equal,
                Op::Lt => o == Ordering::Less,
                Op::Le => o != Ordering::Greater,
                Op::Gt => o == Ordering::Greater,
                _ => o != Ordering::Less,
            })
        }
    }
}

// ───────── 検索条件（COUNTIF・フィルターなど） ─────────
pub enum Crit {
    Num(u8, f64),
    Text(u8, String, bool),
    Bool(bool),
    Err(Er),
    Blank,
    NotBlank,
    Empty,
}
pub fn wild(s: &str) -> bool {
    s.contains(['*', '?', '~'])
}
/// `*` `?` `~` を使う一致判定（大文字小文字は区別しない）
pub fn like(p: &str, s: &str) -> bool {
    let p: Vec<char> = p.chars().flat_map(char::to_lowercase).collect();
    let s: Vec<char> = s.chars().flat_map(char::to_lowercase).collect();
    let (mut i, mut j) = (0, 0);
    let mut back: Option<(usize, usize)> = None;
    while j < s.len() {
        if i < p.len() && p[i] == '*' {
            back = Some((i, j));
            i += 1;
            continue;
        }
        if i < p.len() {
            let esc = p[i] == '~' && i + 1 < p.len() && matches!(p[i + 1], '*' | '?' | '~');
            let ch = if esc { p[i + 1] } else { p[i] };
            if (p[i] == '?' && !esc) || ch == s[j] {
                i += 1 + esc as usize;
                j += 1;
                continue;
            }
        }
        match back {
            Some((bi, bj)) => {
                back = Some((bi, bj + 1));
                i = bi + 1;
                j = bj + 1;
            }
            None => return false,
        }
    }
    p[i..].iter().all(|c| *c == '*')
}
impl Crit {
    /// 演算子番号: 0 = , 1 <>, 2 <, 3 <=, 4 >, 5 >=
    pub fn parse(v: &Value) -> Crit {
        let s = match v {
            Value::Num(n) => return Crit::Num(0, *n),
            Value::Bool(b) => return Crit::Bool(*b),
            Value::Err(e) => return Crit::Err(*e),
            Value::Str(s) => s.clone(),
            _ => return Crit::Num(0, 0.0),
        };
        let (op, rest, given) = if let Some(r) = s.strip_prefix("<>") {
            (1, r, true)
        } else if let Some(r) = s.strip_prefix("<=") {
            (3, r, true)
        } else if let Some(r) = s.strip_prefix(">=") {
            (5, r, true)
        } else if let Some(r) = s.strip_prefix('<') {
            (2, r, true)
        } else if let Some(r) = s.strip_prefix('>') {
            (4, r, true)
        } else if let Some(r) = s.strip_prefix('=') {
            (0, r, true)
        } else {
            (0, &*s, false)
        };
        if rest.is_empty() {
            return match (op, given) {
                (0, true) => Crit::Empty,
                (0, false) => Crit::Blank,
                _ => Crit::NotBlank,
            };
        }
        if let Some((n, _)) = crate::numfmt::parse_number(rest) {
            return Crit::Num(op, n);
        }
        if op == 0 {
            if rest.eq_ignore_ascii_case("TRUE") {
                return Crit::Bool(true);
            }
            if rest.eq_ignore_ascii_case("FALSE") {
                return Crit::Bool(false);
            }
            if let Some(e) = Er::parse(rest) {
                return Crit::Err(e);
            }
        }
        Crit::Text(op, rest.into(), wild(rest))
    }
    pub fn test(&self, v: &Value) -> bool {
        let ord = |op: u8, o: Ordering| match op {
            0 => o == Ordering::Equal,
            1 => o != Ordering::Equal,
            2 => o == Ordering::Less,
            3 => o != Ordering::Greater,
            4 => o == Ordering::Greater,
            _ => o != Ordering::Less,
        };
        match self {
            Crit::Num(op, n) => match v {
                Value::Num(x) => ord(*op, x.partial_cmp(n).unwrap_or(Ordering::Equal)),
                Value::Str(s) if *op <= 1 => {
                    let eq = crate::numfmt::parse_number(s).is_some_and(|x| x.0 == *n);
                    eq == (*op == 0)
                }
                _ => *op == 1,
            },
            Crit::Text(op, t, w) => match v {
                Value::Str(s) if *op <= 1 => (if *w { like(t, s) } else { cmp_text(t, s) == Ordering::Equal }) == (*op == 0),
                Value::Str(s) => ord(*op, cmp_text(s, t)),
                _ => *op == 1,
            },
            Crit::Bool(b) => matches!(v, Value::Bool(x) if x == b),
            Crit::Err(e) => matches!(v, Value::Err(x) if x == e),
            Crit::Blank => v.is_empty() || matches!(v, Value::Str(s) if s.is_empty()),
            Crit::Empty => v.is_empty(),
            Crit::NotBlank => !v.is_empty(),
        }
    }
}
