//! docs/excel_functions.txt（Excel の関数一覧）のうち、実装していない関数を調べる。
use karusheet::funcs;

/// わざと実装しない関数（外部のサービスやデータ モデルが要るもの）
const LEFT_OUT: &[&str] = &[
    "CUBEKPIMEMBER",
    "CUBEMEMBER",
    "CUBEMEMBERPROPERTY",
    "CUBERANKEDMEMBER",
    "CUBESET",
    "CUBESETCOUNT",
    "CUBEVALUE",
    "WEBSERVICE",
    "FILTERXML",
    "STOCKHISTORY",
    "TRANSLATE",
    "DETECTLANGUAGE",
    "IMAGE",
    "COPILOT",
    "PY",
    "RTD",
    "CALL",
    "REGISTER.ID",
    "EUROCONVERT",
    "ENTITY",
    "FIELDVALUE",
];

#[test]
fn every_excel_function_is_known() {
    let list = include_str!("../docs/excel_functions.txt");
    let mut missing = vec![];
    let mut n = 0;
    for line in list.lines() {
        let Some((_, names)) = line.split_once(':') else { continue };
        for f in names.split_whitespace() {
            n += 1;
            if funcs::lookup(f).is_none() && LEFT_OUT.contains(&f) {
                println!("対象外: {f}");
            }
            if funcs::lookup(f).is_none() && !LEFT_OUT.contains(&f) {
                missing.push(f);
            }
        }
    }
    println!("{n} 関数中、未実装 {} 個: {}", missing.len(), missing.join(" "));
    assert!(missing.is_empty(), "未実装: {missing:?}");
}
