//! ワークシート関数の一覧表と、引数の取り出し。
use crate::eval::{Ctx, R};
use crate::value::*;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::LazyLock;

mod date;
mod eng;
mod fin;
mod info;
mod lookup;
mod math;
pub mod regex;
mod stat;
mod text;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Lazy {
    No,
    If,
    IfError,
    IfNa,
    Ifs,
    Switch,
    Choose,
    Let,
    Lambda,
}
pub type F = fn(&Ctx, &[Value]) -> R;
/// 名前, 引数の説明, 引数の型, 本体
/// 型: n数値 s文字列 b論理値 v値(エラー可) e値(エラーは伝える) r範囲や配列のまま。末尾の * の数だけ最後の組を繰り返す。
pub type Row = (&'static str, &'static str, &'static str, F);

pub struct FnDef {
    pub name: &'static str,
    /// 引数の並び（日本語の原文。表示は sig() で今の言語に）
    pub args: &'static str,
    pub cat: &'static str,
    spec: &'static [u8],
    rep: usize,
    pub lazy: Lazy,
    pub min: u8,
    pub max: u8,
    pub f: F,
}
impl FnDef {
    /// 「名前(引数,…)」を今の言語で
    pub fn sig(&self) -> String {
        format!("{}({})", self.name, crate::i18n::t(self.args))
    }
}
impl FnDef {
    pub fn kind(&self, i: usize) -> u8 {
        if i < self.spec.len() {
            self.spec[i]
        } else if self.rep > 0 {
            self.spec[self.spec.len() - self.rep + (i - self.spec.len()) % self.rep]
        } else {
            b'r'
        }
    }
}

fn never(_: &Ctx, _: &[Value]) -> R {
    Err(Er::Value)
}
const LOGIC: &[(&str, &str, Lazy)] = &[
    ("IF", "論理式,[真の場合],[偽の場合]", Lazy::If),
    ("IFERROR", "値,エラーの場合の値", Lazy::IfError),
    ("IFNA", "値,NAの場合の値", Lazy::IfNa),
    ("IFS", "論理式1,値1,...", Lazy::Ifs),
    ("SWITCH", "式,値1,結果1,...", Lazy::Switch),
    ("CHOOSE", "インデックス,値1,...", Lazy::Choose),
    ("LET", "名前1,値1,計算,...", Lazy::Let),
    ("LAMBDA", "引数または計算,...", Lazy::Lambda),
];

static ALL: LazyLock<Vec<FnDef>> = LazyLock::new(|| {
    let mut v = vec![];
    let mut add = |cat, n, sig: &'static str, spec: &'static str, lazy, f| {
        let s = spec.trim_end_matches('*');
        let many = sig.contains("...");
        let ps: Vec<&str> = sig.split(',').filter(|p| !p.is_empty() && *p != "...").collect();
        v.push(FnDef {
            name: n,
            args: sig,
            cat,
            spec: s.as_bytes(),
            rep: spec.len() - s.len(),
            lazy,
            min: ps.iter().filter(|p| !p.starts_with('[')).count() as u8,
            max: if many { 255 } else { ps.len() as u8 },
            f,
        });
    };
    for (n, sig, l) in LOGIC {
        add("論理", *n, sig, "", *l, never as F);
    }
    let groups: [(&str, &[Row]); 12] = [
        ("数学/三角", math::T),
        ("統計", stat::T),
        ("文字列", text::T),
        ("日付/時刻", date::T),
        ("検索/行列", lookup::T),
        ("論理", info::LOGIC),
        ("情報", info::T),
        ("財務", fin::T),
        ("エンジニアリング", eng::T),
        ("データベース", stat::DB),
        ("互換性", stat::COMPAT),
        ("Web", text::WEB),
    ];
    for (cat, t) in groups {
        for (n, sig, spec, f) in t {
            add(cat, *n, sig, spec, Lazy::No, *f);
        }
    }
    v
});
static INDEX: LazyLock<HashMap<&'static str, u16>> = LazyLock::new(|| ALL.iter().enumerate().map(|(i, f)| (f.name, i as u16)).collect());

pub fn all() -> &'static [FnDef] {
    &ALL
}
pub fn lookup(n: &str) -> Option<u16> {
    INDEX.get(n).copied()
}
pub fn volatile(f: u16) -> bool {
    matches!(all()[f as usize].name, "NOW" | "TODAY" | "RAND" | "RANDBETWEEN" | "RANDARRAY" | "OFFSET" | "INDIRECT" | "INFO" | "CELL")
}

/// Excel 2010 以降に増えた関数は、ファイル上では _xlfn. を付ける決まり
#[rustfmt::skip]
const NEW: &[&str] = &[
    "ACOT","ACOTH","AGGREGATE","ARABIC","BASE","BETA.DIST","BETA.INV","BINOM.DIST","BINOM.DIST.RANGE","BINOM.INV","BITAND","BITLSHIFT","BITOR","BITRSHIFT","BITXOR",
    "CEILING.MATH","CHISQ.DIST","CHISQ.DIST.RT","CHISQ.INV","CHISQ.INV.RT","CHISQ.TEST","COMBINA","CONCAT","CONFIDENCE.NORM","CONFIDENCE.T","COT","COTH","COVARIANCE.P","COVARIANCE.S",
    "CSC","CSCH","DAYS","DECIMAL","ENCODEURL","ERF.PRECISE","ERFC.PRECISE","EXPON.DIST","F.DIST","F.DIST.RT","F.INV","F.INV.RT","F.TEST","FILTERXML","FLOOR.MATH",
    "FORECAST.ETS","FORECAST.ETS.CONFINT","FORECAST.ETS.SEASONALITY","FORECAST.ETS.STAT","FORECAST.LINEAR","FORMULATEXT","GAMMA","GAMMA.DIST","GAMMA.INV","GAMMALN.PRECISE","GAUSS",
    "HYPGEOM.DIST","IFNA","IFS","IMCOSH","IMCOT","IMCSC","IMCSCH","IMSEC","IMSECH","IMSINH","IMTAN","ISFORMULA","ISOWEEKNUM","LOGNORM.DIST","LOGNORM.INV","MAXIFS","MINIFS","MODE.MULT","MODE.SNGL","MUNIT",
    "NEGBINOM.DIST","NORM.DIST","NORM.INV","NORM.S.DIST","NORM.S.INV","NUMBERVALUE","PDURATION","PERCENTILE.EXC","PERCENTILE.INC","PERCENTRANK.EXC","PERCENTRANK.INC","PERMUTATIONA","PHI","POISSON.DIST",
    "QUARTILE.EXC","QUARTILE.INC","RANK.AVG","RANK.EQ","RRI","SEC","SECH","SHEET","SHEETS","SKEW.P","STDEV.P","STDEV.S","SWITCH","T.DIST","T.DIST.2T","T.DIST.RT","T.INV","T.INV.2T","T.TEST","TEXTJOIN",
    "UNICHAR","UNICODE","VAR.P","VAR.S","WEBSERVICE","WEIBULL.DIST","XOR","Z.TEST","XLOOKUP","XMATCH","UNIQUE","SORTBY","SEQUENCE","RANDARRAY","LET","LAMBDA","MAP","REDUCE","SCAN","MAKEARRAY","BYROW","BYCOL","ISOMITTED",
    "VSTACK","HSTACK","TOROW","TOCOL","WRAPROWS","WRAPCOLS","TAKE","DROP","CHOOSEROWS","CHOOSECOLS","EXPAND","TEXTBEFORE","TEXTAFTER","TEXTSPLIT","VALUETOTEXT","ARRAYTOTEXT","REGEXTEST","REGEXEXTRACT","REGEXREPLACE",
    "GROUPBY","PIVOTBY","PERCENTOF","TRIMRANGE","IMAGE",
];
pub fn file_prefix(n: &str) -> &'static str {
    if n == "FILTER" || n == "SORT" {
        "_xlfn._xlws."
    } else if NEW.contains(&n) {
        "_xlfn."
    } else {
        ""
    }
}

// ───────── 引数の取り出し ─────────
pub trait Args {
    fn get_(&self, i: usize) -> Option<&Value>;
    fn has(&self, i: usize) -> bool {
        !matches!(self.get_(i), None | Some(Value::Missing))
    }
    fn n(&self, i: usize) -> f64 {
        match self.get_(i) {
            Some(Value::Num(n)) => *n,
            _ => 0.0,
        }
    }
    fn nd(&self, i: usize, d: f64) -> f64 {
        if self.has(i) {
            self.n(i)
        } else {
            d
        }
    }
    /// カンマだけで省略したときは 0、引数自体がないときは既定値
    fn nz(&self, i: usize, d: f64) -> f64 {
        if self.get_(i).is_some() {
            self.n(i)
        } else {
            d
        }
    }
    fn s(&self, i: usize) -> Rc<str> {
        match self.get_(i) {
            Some(Value::Str(s)) => s.clone(),
            _ => "".into(),
        }
    }
    fn b(&self, i: usize) -> bool {
        matches!(self.get_(i), Some(Value::Bool(true)))
    }
    fn bd(&self, i: usize, d: bool) -> bool {
        if self.has(i) {
            self.b(i)
        } else {
            d
        }
    }
    fn v(&self, i: usize) -> Value {
        self.get_(i).cloned().unwrap_or(Value::Missing)
    }
}
impl Args for [Value] {
    fn get_(&self, i: usize) -> Option<&Value> {
        self.get(i)
    }
}

pub fn ok<T: Into<Value>>(v: T) -> R {
    match v.into() {
        Value::Err(e) => Err(e),
        v => Ok(v),
    }
}
pub fn ensure(c: bool, e: Er) -> Result<(), Er> {
    if c {
        Ok(())
    } else {
        Err(e)
    }
}

/// 数値1つ→数値1つ の関数
macro_rules! f1 {
    ($n:literal, $x:ident, $e:expr) => {
        ($n, "数値", "n", |_c, a| {
            let $x = a.n(0);
            ok($e)
        })
    };
}
pub(crate) use f1;
