//! OS に頼る小さな機能（時刻・文字コード）。
#[cfg(windows)]
mod w {
    use windows_sys::Win32::Globalization::{MultiByteToWideChar, WideCharToMultiByte};
    use windows_sys::Win32::System::SystemInformation::GetLocalTime;
    pub fn local_time() -> (i64, i64, i64, f64) {
        let mut t = unsafe { std::mem::zeroed() };
        unsafe { GetLocalTime(&mut t) };
        let s = t.wHour as f64 * 3600.0 + t.wMinute as f64 * 60.0 + t.wSecond as f64 + t.wMilliseconds as f64 / 1000.0;
        (t.wYear as i64, t.wMonth as i64, t.wDay as i64, s)
    }
    pub fn decode(b: &[u8], cp: u32) -> String {
        if b.is_empty() || b.len() > i32::MAX as usize {
            return String::new();
        }
        unsafe {
            let n = MultiByteToWideChar(cp, 0, b.as_ptr(), b.len() as i32, std::ptr::null_mut(), 0);
            let mut v = vec![0u16; n.max(0) as usize];
            MultiByteToWideChar(cp, 0, b.as_ptr(), b.len() as i32, v.as_mut_ptr(), n);
            String::from_utf16_lossy(&v)
        }
    }
    pub fn encode(s: &str, cp: u32) -> Vec<u8> {
        let w: Vec<u16> = s.encode_utf16().collect();
        if w.is_empty() || w.len() > i32::MAX as usize {
            return vec![];
        }
        unsafe {
            let n = WideCharToMultiByte(cp, 0, w.as_ptr(), w.len() as i32, std::ptr::null_mut(), 0, std::ptr::null(), std::ptr::null_mut());
            let mut v = vec![0u8; n.max(0) as usize];
            WideCharToMultiByte(cp, 0, w.as_ptr(), w.len() as i32, v.as_mut_ptr(), n, std::ptr::null(), std::ptr::null_mut());
            v
        }
    }
}
#[cfg(not(windows))]
mod w {
    pub fn local_time() -> (i64, i64, i64, f64) {
        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64());
        let (y, m, d) = crate::numfmt::civil_from_days((t / 86400.0) as i64);
        (y, m, d, t % 86400.0)
    }
    pub fn decode(b: &[u8], _: u32) -> String {
        String::from_utf8_lossy(b).into()
    }
    pub fn encode(s: &str, _: u32) -> Vec<u8> {
        s.as_bytes().to_vec()
    }
}
pub use w::*;
pub const SJIS: u32 = 932;

/// CODE 関数の番号。全角文字は JIS コード
pub fn to_sjis(c: char) -> Option<u32> {
    let b = encode(&c.to_string(), SJIS);
    match b[..] {
        [x] if x != b'?' => Some(x as u32),
        [x, y] => {
            let (x, y) = (x as u32, y as u32);
            let h = (x - if x >= 0xE0 { 0xC1 } else { 0x81 }) * 2 + 0x21;
            Some(if y >= 0x9F { (h + 1) << 8 | (y - 0x7E) } else { h << 8 | (y - if y >= 0x80 { 0x20 } else { 0x1F }) })
        }
        _ => None,
    }
}
pub fn from_sjis(n: u32) -> Option<char> {
    let b = if n < 256 {
        vec![n as u8]
    } else {
        let (h, l) = (n >> 8, n & 255);
        if !(0x21..=0x7E).contains(&h) || !(0x21..=0x7E).contains(&l) {
            return None;
        }
        let x = (h - 0x21) / 2 + if h >= 0x5F { 0xC1 } else { 0x81 };
        let y = if h % 2 == 0 { l + 0x7E } else { l + if l >= 0x60 { 0x20 } else { 0x1F } };
        vec![x as u8, y as u8]
    };
    decode(&b, SJIS).chars().next()
}
