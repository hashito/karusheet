//! `karusheet.exe ai --headless` を実際に起動して確かめる（かる AI 操作・プロトコル 1）。
#![cfg(windows)]
use karusheet::json::Json;
use std::process::Command;

fn exe() -> Command {
    Command::new(env!("CARGO_BIN_EXE_karusheet"))
}
/// 標準出力の JSON の行
fn lines(o: &std::process::Output) -> Vec<Json> {
    String::from_utf8_lossy(&o.stdout).lines().filter(|l| l.starts_with('{')).map(|l| Json::parse(l).unwrap_or_else(|e| panic!("{e}: {l}"))).collect()
}

#[test]
fn headless_write_formula_read_save_reopen() {
    let dir = std::env::temp_dir().join(format!("karusheet-ai-cli-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let book = dir.join("集計.xlsx");
    let _ = std::fs::remove_file(&book);
    let p = book.to_string_lossy().replace('\\', "\\\\");
    let steps = format!(
        r#"[
  {{"method":"hello"}},
  {{"method":"write","params":{{"target":"A1:B3","values":[["品名","数"],["りんご",3],["みかん",5]]}}}},
  ["write", {{"target":"B4","values":[["=SUM(B2:B3)"]],"format":{{"bold":true}}}}],
  {{"method":"run","params":{{"id":"renamesheet","args":{{"sheetName":"Sales"}}}}}},
  {{"method":"saveAs","params":{{"path":"{p}"}}}}
]"#
    );
    let sf = dir.join("steps.json");
    std::fs::write(&sf, steps).unwrap();
    let o = exe().args(["ai", "--headless", "--script"]).arg(&sf).output().unwrap();
    let v = lines(&o);
    assert_eq!(v.len(), 5, "{}", String::from_utf8_lossy(&o.stdout));
    assert!(v.iter().all(|x| x.get("ok") == Some(&Json::Bool(true))), "{}", String::from_utf8_lossy(&o.stdout));
    assert_eq!(v[0].get("result").unwrap().get("protocol"), Some(&Json::Num(1.0)));
    assert!(o.status.success());
    // 開き直して読む
    let o = exe().args(["ai", "--headless", "--file"]).arg(&book).args(["read", r#"{"target":"Sales!A1:B4"}"#]).output().unwrap();
    let v = lines(&o);
    let r = v.last().unwrap().get("result").unwrap();
    assert_eq!(r.get("values").unwrap().dump(), r#"[["品名","数"],["りんご",3],["みかん",5],[null,8]]"#);
    assert_eq!(r.get("formulas").unwrap().as_arr().unwrap()[3].dump(), r#"[null,"=SUM(B2:B3)"]"#);
    assert_eq!(r.get("formats").unwrap().as_arr().unwrap()[3].as_arr().unwrap()[1].get("bold"), Some(&Json::Bool(true)));
    // 引用符の無い JSON（PowerShell 5.1 が落とした形）と、足りない値の need
    let o = exe().args(["ai", "--headless", "run", "{id:defname}"]).output().unwrap();
    let e = lines(&o).pop().unwrap();
    assert_eq!(o.status.code(), Some(1));
    assert_eq!(e.get("error").unwrap().str("code"), Some("missing_args"), "{}", e.dump());
    // 既にあるファイルは overwrite が要る
    let o = exe().args(["ai", "--headless", "saveAs"]).arg(format!(r#"{{"path":"{p}"}}"#)).output().unwrap();
    assert_eq!(lines(&o).pop().unwrap().get("error").unwrap().str("code"), Some("missing_args"));
    // help
    let o = exe().args(["ai", "help"]).output().unwrap();
    assert!(String::from_utf8_lossy(&o.stdout).contains("プロトコル 1"));
    let _ = std::fs::remove_dir_all(&dir);
}
