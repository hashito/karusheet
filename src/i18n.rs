//! 画面の言語（日本語・英語）。
//!
//! 文言は `src/i18n/<言語>.txt` の「キー<TAB>文言」の表にまとめ、exe に埋め込む。
//! キーは日本語の原文。`i18n::t("保存")` は今の言語の文言を返し、表に無ければキーのまま返す。
//! 値を差し込む文言は `tf!("「{0}」がありません", name)` のように番号で書く（訳で順番を入れ替えられる）。
//! 言語を足すときは、表を 1 つ足して `LANGS` に並べる。
use std::collections::HashMap;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    Ja = 0,
    En = 1,
}
/// 言語ごとの (コード, 表示名, 表)
pub const LANGS: [(Lang, &str, &str, &str); 2] = [(Lang::Ja, "ja", "日本語", include_str!("i18n/ja.txt")), (Lang::En, "en", "English", include_str!("i18n/en.txt"))];

/// 0 = 日本語。画面の起動時に設定か Windows の表示言語で決める（ライブラリだけで使うときは日本語のまま）
static CUR: AtomicU8 = AtomicU8::new(0);

pub fn lang() -> Lang {
    if CUR.load(Ordering::Relaxed) == 1 {
        Lang::En
    } else {
        Lang::Ja
    }
}
pub fn set_lang(l: Lang) {
    CUR.store(l as u8, Ordering::Relaxed);
}
pub fn code(l: Lang) -> &'static str {
    LANGS[l as usize].1
}
pub fn from_code(s: &str) -> Option<Lang> {
    LANGS.iter().find(|x| x.1.eq_ignore_ascii_case(s)).map(|x| x.0)
}

fn unescape(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c != '\\' {
            o.push(c);
            continue;
        }
        match it.next() {
            Some('n') => o.push('\n'),
            Some('t') => o.push('\t'),
            Some('r') => o.push('\r'),
            Some(x) => o.push(x),
            None => o.push('\\'),
        }
    }
    o
}
/// 表を読む（キー → 文言）。空行と ## で始まる行は飛ばす
pub fn parse_table(src: &str) -> Vec<(String, String)> {
    src.lines().filter(|l| !l.is_empty() && !l.starts_with("##")).filter_map(|l| l.split_once('\t').map(|(k, v)| (unescape(k), unescape(v)))).collect()
}
type Table = HashMap<&'static str, &'static str>;
fn table(l: Lang) -> &'static Table {
    static T: [OnceLock<Table>; 2] = [OnceLock::new(), OnceLock::new()];
    T[l as usize].get_or_init(|| parse_table(LANGS[l as usize].3).into_iter().map(|(k, v)| (&*Box::leak(k.into_boxed_str()), &*Box::leak(v.into_boxed_str()))).collect())
}
/// 今の言語の文言
pub fn t(key: &str) -> &str {
    t_in(lang(), key)
}
/// 指定した言語の文言
pub fn t_in(l: Lang, key: &str) -> &str {
    if l == Lang::Ja {
        return key;
    }
    table(l).get(key).copied().unwrap_or(key)
}
/// 文言から AI 向けの英語の識別子を作る（英語の訳を camelCase に。例「シート名」→ sheetName）。
/// 言語を切り替えても変わらない。表に無い文言で英数字が無いときはそのまま返す
pub fn ident(key: &str) -> String {
    let en = t_in(Lang::En, key_of(key));
    let mut o = String::new();
    for (i, w) in en.split(|c: char| !c.is_ascii_alphanumeric()).filter(|w| !w.is_empty()).enumerate() {
        if i == 0 {
            o.push_str(&w.to_ascii_lowercase());
        } else {
            let mut c = w.chars();
            o.extend(c.next().map(|c| c.to_ascii_uppercase()));
            o.push_str(c.as_str());
        }
    }
    if o.is_empty() || o.starts_with(|c: char| c.is_ascii_digit()) {
        if o.is_empty() {
            key.trim().to_string()
        } else {
            format!("n{o}")
        }
    } else {
        o
    }
}
/// 並びの文言をまとめて訳す（選択肢の表など）
pub fn tv<'a>(v: &[&'a str]) -> Vec<&'a str> {
    v.iter().map(|s| t(s)).collect()
}
/// 今の言語の文言から、キー（日本語の原文）へ戻す。見つからなければそのまま
pub fn key_of(text: &str) -> &str {
    let l = lang();
    if l == Lang::Ja {
        return text;
    }
    static R: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    let r = R.get_or_init(|| table(Lang::En).iter().map(|(k, v)| (*v, *k)).collect());
    r.get(text).copied().unwrap_or(text)
}
/// どの言語の文言からでもキーへ戻す（AI が別の言語の見出しで選んだとき用）
pub fn key_any(text: &str) -> &str {
    static R: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    let r = R.get_or_init(|| table(Lang::En).iter().map(|(k, v)| (*v, *k)).collect());
    r.get(text).copied().unwrap_or(text)
}
/// `{0}` `{1}` … に値を入れる。`{{` `}}` は括弧そのもの
pub fn fill(tmpl: &str, args: &[&dyn std::fmt::Display]) -> String {
    let mut o = String::with_capacity(tmpl.len() + 16);
    let b = tmpl.as_bytes();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'{' if b.get(i + 1) == Some(&b'{') => {
                o.push('{');
                i += 2;
            }
            b'}' if b.get(i + 1) == Some(&b'}') => {
                o.push('}');
                i += 2;
            }
            b'{' => {
                let end = tmpl[i..].find('}').map(|e| i + e);
                match end.and_then(|e| tmpl[i + 1..e].parse::<usize>().ok().map(|n| (e, n))) {
                    Some((e, n)) => {
                        if let Some(a) = args.get(n) {
                            use std::fmt::Write;
                            let _ = write!(o, "{a}");
                        }
                        i = e + 1;
                    }
                    None => {
                        o.push('{');
                        i += 1;
                    }
                }
            }
            _ => {
                let s = &tmpl[i..];
                let c = s.chars().next().unwrap();
                o.push(c);
                i += c.len_utf8();
            }
        }
    }
    o
}
/// 訳してから値を入れる: `tf!("「{0}」がありません", name)`
#[macro_export]
macro_rules! tf {
    ($t:expr $(, $a:expr)* $(,)?) => {
        $crate::i18n::fill($crate::i18n::t($t), &[$(&$a as &dyn ::std::fmt::Display),*])
    };
}

/// 日本語の文字（ひらがな・カタカナ・漢字・全角記号）を含むか
pub fn has_japanese(s: &str) -> bool {
    s.chars().any(|c| matches!(c, '\u{3040}'..='\u{30FF}' | '\u{3400}'..='\u{9FFF}' | '\u{FF01}'..='\u{FF5E}' | '\u{3000}'..='\u{303F}'))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tables_have_the_same_keys_and_english_has_no_japanese() {
        let ja = parse_table(LANGS[0].3);
        let en = parse_table(LANGS[1].3);
        let jk: std::collections::BTreeSet<_> = ja.iter().map(|x| &x.0).collect();
        let ek: std::collections::BTreeSet<_> = en.iter().map(|x| &x.0).collect();
        assert_eq!(jk.len(), ja.len(), "ja.txt にキーの重複");
        assert_eq!(ek.len(), en.len(), "en.txt にキーの重複");
        let miss: Vec<_> = jk.difference(&ek).collect();
        let extra: Vec<_> = ek.difference(&jk).collect();
        assert!(miss.is_empty() && extra.is_empty(), "en に無い: {miss:?}\nen だけ: {extra:?}");
        let jp: Vec<_> = en.iter().filter(|(_, v)| has_japanese(v)).map(|x| &x.0).collect();
        assert!(jp.is_empty(), "英語の訳に日本語が残っている: {jp:?}");
        let empty: Vec<_> = en.iter().filter(|(k, v)| v.trim().is_empty() && !k.trim().is_empty()).map(|x| &x.0).collect();
        assert!(empty.is_empty(), "英語の訳が空: {empty:?}");
        // 差し込みの番号が揃っている
        for (k, v) in &en {
            let n = |s: &str| (0..10).filter(|i| s.contains(&format!("{{{i}}}"))).count();
            assert_eq!(n(k), n(v), "差し込みの数が違う: {k} / {v}");
        }
    }
    /// ソースの i18n::t("…") と tf!("…") の文言が、すべて表のキーにある（tools/i18n_check.py --write で揃える）
    #[test]
    fn every_source_string_is_in_the_table() {
        fn walk(d: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
            for e in std::fs::read_dir(d).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() {
                    walk(&p, out);
                } else if p.extension().is_some_and(|x| x == "rs") {
                    out.push(p);
                }
            }
        }
        let mut files = vec![];
        walk(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut files);
        let keys: std::collections::HashSet<String> = parse_table(LANGS[0].3).into_iter().map(|x| x.0).collect();
        let mut miss = vec![];
        for f in files {
            let t = std::fs::read_to_string(&f).unwrap();
            for pat in ["i18n::t(\"", "tf!(\""] {
                for (i, _) in t.match_indices(pat) {
                    let s = &t[i + pat.len()..];
                    let (mut v, mut it) = (String::new(), s.chars());
                    while let Some(c) = it.next() {
                        match c {
                            '"' => break,
                            '\\' => match it.next() {
                                Some('n') => v.push('\n'),
                                Some('t') => v.push('\t'),
                                Some('u') => {
                                    let h: String = it.by_ref().skip(1).take_while(|c| *c != '}').collect();
                                    v.extend(u32::from_str_radix(&h, 16).ok().and_then(char::from_u32));
                                }
                                Some(x) => v.push(x),
                                None => {}
                            },
                            c => v.push(c),
                        }
                    }
                    if !keys.contains(&v) && !f.ends_with("i18n.rs") {
                        miss.push(format!("{}: {v}", f.display()));
                    }
                }
            }
        }
        assert!(miss.is_empty(), "表に無い文言（python tools/i18n_check.py --write）:\n{}", miss.join("\n"));
    }
    #[test]
    fn fill_and_lookup() {
        assert_eq!(fill("「{0}」と{1}{{x}}", &[&"A", &3]), "「A」と3{x}");
        assert_eq!(fill("{1} of {0}", &[&"a", &"b"]), "b of a");
        assert_eq!(t_in(Lang::Ja, "保存"), "保存");
    }
}
