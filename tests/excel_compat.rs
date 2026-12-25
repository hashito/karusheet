//! Excel 本体の計算結果（tests/expected.tsv）との突き合わせ。作り直しは tools/expected.ps1。
use karusheet::book::Book;
use karusheet::value::Value;

/// 仕様の違いが分かっていて、合わせないもの
const KNOWN: &[&str] = &[
    // 日本語版 Excel は "G/標準" しか受け付けないが、こちらは General も受け付ける
    "TEXT(1234,\"[DBNum1]General\")",
    "TEXT(1234,\"[DBNum2]General\")",
    "TEXT(12345.6789,\"General\")",
    // Formula2 では英語版の名前（DBCS / DOLLAR）になる
    "JIS(\"ｱｲｳ ABCｶﾞ\")",
    "YEN(1234.5,1)",
    // Excel 側の近似誤差（数表の値は 0.32992573）
    "BESSELJ(1.9,2)",
];

fn data() -> Book {
    let mut b = Book::new();
    b.edit("", |b| {
        for (r, l) in include_str!("data.tsv").lines().enumerate() {
            for (c, v) in l.split('\t').enumerate().filter(|x| !x.1.is_empty()) {
                b.set_input(0, r as u32, c as u16, v).unwrap();
            }
        }
    });
    b
}
#[test]
fn same_as_excel() {
    let mut b = data();
    let mut bad = vec![];
    let mut n = 0;
    for l in include_str!("expected.tsv").trim_start_matches('\u{feff}').lines() {
        let (f, want) = l.split_once('\t').unwrap();
        let (k, w) = want.split_once(':').unwrap();
        if k == "!" || KNOWN.contains(&f) {
            continue;
        }
        n += 1;
        let r = b.edit("", |b| b.set_input(0, 39, 25, &format!("={f}")));
        let got = if let Err(e) = r {
            format!("入力エラー {e}")
        } else {
            match b.sheets[0].val(39, 25) {
                Value::Num(x) => {
                    if k == "n" {
                        let y: f64 = w.parse().unwrap();
                        if (x - y).abs() <= y.abs().max(1e-9) * 1e-7 {
                            continue;
                        }
                    }
                    format!("n:{x}")
                }
                Value::Str(s) => format!("s:{s}"),
                Value::Bool(x) => format!("b:{}", if x { "TRUE" } else { "FALSE" }),
                Value::Err(e) => format!("x:{}", e.text()),
                _ => "e:".into(),
            }
        };
        if got != want {
            bad.push(format!("{f}\n     Excel {want}\n     自作  {got}"));
        }
    }
    assert!(bad.is_empty(), "{} / {n} 件が不一致\n{}", bad.len(), bad.join("\n"));
}
