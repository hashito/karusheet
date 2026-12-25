//! ファイルの読み書き。
pub mod chart;
pub mod crypt;
pub mod csv;
pub mod read;
pub mod write;
pub mod zip;

use crate::book::Book;
use crate::i18n;
use std::path::Path;

/// 列幅（文字数）とファイル上の幅の差
pub const PAD: f32 = 0.625;
pub const NS_MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
pub const NS_REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

pub fn open(p: &Path) -> Result<Book, String> {
    let b = std::fs::read(p).map_err(|e| crate::tf!("ファイルを開けません。\n{0}\n{1}", p.display(), e))?;
    let ext = p.extension().map_or(String::new(), |e| e.to_string_lossy().to_lowercase());
    let mut k = if b.starts_with(b"PK") {
        read::load(&b)?
    } else if b.starts_with(&[0xD0, 0xCF, 0x11, 0xE0]) {
        return Err(i18n::t("このファイルは開けません。\nパスワードで暗号化されたブックか、古い形式（.xls）です。作成したアプリで暗号化を外すか、.xlsx 形式で保存し直してください。").into());
    } else {
        let name = p.file_stem().map_or("Sheet1".into(), |s| s.to_string_lossy().chars().filter(|c| !":\\/?*[]".contains(*c)).take(31).collect::<String>());
        csv::load(&b, &name, ext == "tsv" || ext == "txt")
    };
    k.path = Some(p.into());
    k.modified = false;
    Ok(k)
}
/// 途中で失敗しても元のファイルを壊さないよう、別名に書いてから置き換える
pub fn write_file(p: &Path, data: &[u8]) -> Result<(), String> {
    let err = |e: std::io::Error| crate::tf!("保存できません。\n{0}\n{1}\n\nほかのアプリで開いていないか確認してください。", p.display(), e);
    let mut t = p.as_os_str().to_owned();
    t.push(".karutmp");
    let t = std::path::PathBuf::from(t);
    std::fs::write(&t, data).map_err(err)?;
    if let Err(e) = std::fs::rename(&t, p) {
        let _ = std::fs::remove_file(&t);
        return Err(err(e));
    }
    Ok(())
}
pub fn save(b: &mut Book, p: &Path, sjis: bool) -> Result<(), String> {
    let ext = p.extension().map_or(String::new(), |e| e.to_string_lossy().to_lowercase());
    let d = match &*ext {
        "csv" => csv::save(b, ',', sjis),
        "tsv" | "txt" => csv::save(b, '\t', sjis),
        _ => write::save(b)?,
    };
    write_file(p, &d)?;
    b.path = Some(p.into());
    b.modified = false;
    Ok(())
}
