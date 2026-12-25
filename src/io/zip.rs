//! zip の読み書き（xlsx に必要な分だけ）。
use std::collections::BTreeMap;

/// 展開後の上限。細工されたファイル（zip 爆弾）でメモリを使い切らないため
const LIMIT: usize = 512 << 20;
/// 1 つのファイルから展開する合計の上限（1 部品の上限と同じ 512MB）
const TOTAL: usize = 512 << 20;

pub struct Zip<'a> {
    data: &'a [u8],
    files: BTreeMap<String, (usize, usize, usize, u16)>,
    used: std::cell::Cell<usize>,
}
fn u16_(b: &[u8], i: usize) -> Option<usize> {
    Some(u16::from_le_bytes(b.get(i..i + 2)?.try_into().ok()?) as usize)
}
fn u32_(b: &[u8], i: usize) -> Option<usize> {
    Some(u32::from_le_bytes(b.get(i..i + 4)?.try_into().ok()?) as usize)
}
impl<'a> Zip<'a> {
    pub fn open(data: &'a [u8]) -> Option<Zip<'a>> {
        let lo = data.len().saturating_sub(66_000);
        let e = (lo..data.len().saturating_sub(21)).rev().find(|i| data[*i..].starts_with(b"PK\x05\x06"))?;
        let (n, mut p) = (u16_(data, e + 10)?, u32_(data, e + 16)?);
        let mut files = BTreeMap::new();
        for _ in 0..n {
            if !data.get(p..)?.starts_with(b"PK\x01\x02") {
                return None;
            }
            let (m, c, u) = (u16_(data, p + 10)?, u32_(data, p + 20)?, u32_(data, p + 24)?);
            let (a, x, k, off) = (u16_(data, p + 28)?, u16_(data, p + 30)?, u16_(data, p + 32)?, u32_(data, p + 42)?);
            let name = String::from_utf8_lossy(data.get(p + 46..p + 46 + a)?).replace('\\', "/").to_lowercase();
            files.insert(name.trim_start_matches('/').into(), (off, c, u, m as u16));
            p += 46 + a + x + k;
        }
        Some(Zip { data, files, used: Default::default() })
    }
    pub fn has(&self, n: &str) -> bool {
        self.files.contains_key(&n.to_lowercase())
    }
    pub fn names(&self) -> impl Iterator<Item = &String> {
        self.files.keys()
    }
    pub fn get(&self, n: &str) -> Option<Vec<u8>> {
        let &(off, c, u, m) = self.files.get(&n.to_lowercase())?;
        let s = off + 30 + u16_(self.data, off + 26)? + u16_(self.data, off + 28)?;
        let d = self.data.get(s..s.checked_add(c)?)?;
        match m {
            0 => Some(d.to_vec()),
            8 => {
                let room = TOTAL.saturating_sub(self.used.get());
                let v = miniz_oxide::inflate::decompress_to_vec_with_limit(d, u.saturating_add(64).min(LIMIT).min(room)).ok()?;
                self.used.set(self.used.get() + v.len());
                Some(v)
            }
            _ => None,
        }
    }
    pub fn text(&self, n: &str) -> Option<String> {
        let b = self.get(n)?;
        if b.starts_with(&[0xFF, 0xFE]) {
            let w: Vec<u16> = b[2..].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
            return Some(String::from_utf16_lossy(&w));
        }
        // BOM は写し直さずに外す
        let mut b = b;
        if b.starts_with(&[0xEF, 0xBB, 0xBF]) {
            b.drain(..3);
        }
        Some(String::from_utf8(b).unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into()))
    }
}

#[derive(Default)]
pub struct Writer {
    out: Vec<u8>,
    dir: Vec<u8>,
    n: u16,
}
fn crc(d: &[u8]) -> u32 {
    static T: std::sync::OnceLock<[[u32; 256]; 4]> = std::sync::OnceLock::new();
    let t = T.get_or_init(|| {
        let mut t = [[0u32; 256]; 4];
        for i in 0..256 {
            let mut c = i as u32;
            for _ in 0..8 {
                c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
            }
            t[0][i] = c;
        }
        for i in 0..256 {
            for k in 1..4 {
                t[k][i] = (t[k - 1][i] >> 8) ^ t[0][(t[k - 1][i] & 255) as usize];
            }
        }
        t
    });
    let mut c = !0u32;
    let mut it = d.chunks_exact(4);
    for w in &mut it {
        c ^= u32::from_le_bytes([w[0], w[1], w[2], w[3]]);
        c = t[3][(c & 255) as usize] ^ t[2][(c >> 8 & 255) as usize] ^ t[1][(c >> 16 & 255) as usize] ^ t[0][(c >> 24) as usize];
    }
    for b in it.remainder() {
        c = t[0][((c ^ *b as u32) & 255) as usize] ^ (c >> 8);
    }
    !c
}
impl Writer {
    pub fn add(&mut self, name: &str, data: &[u8]) {
        let off = self.out.len() as u32;
        let stored = name.ends_with(".png") || name.ends_with(".jpeg") || name.ends_with(".gif");
        let z = if stored { data.to_vec() } else { miniz_oxide::deflate::compress_to_vec(data, if data.len() > 4 << 20 { 3 } else { 6 }) };
        let mut h = vec![];
        // 更新日時は 1980/1/1 に固定（同じ内容なら同じファイルになる）
        for v in [20u16, 0x0800, if stored { 0 } else { 8 }, 0, 0x21] {
            h.extend(v.to_le_bytes());
        }
        for v in [crc(data), z.len() as u32, data.len() as u32] {
            h.extend(v.to_le_bytes());
        }
        h.extend((name.len() as u16).to_le_bytes());
        h.extend(0u16.to_le_bytes());
        self.out.extend(b"PK\x03\x04");
        self.out.extend(&h);
        self.out.extend(name.as_bytes());
        self.out.extend(&z);
        self.dir.extend(b"PK\x01\x02\x14\x00");
        self.dir.extend(&h);
        self.dir.extend([0u8; 10]);
        self.dir.extend(off.to_le_bytes());
        self.dir.extend(name.as_bytes());
        self.n += 1;
    }
    pub fn finish(mut self) -> Vec<u8> {
        let off = self.out.len() as u32;
        self.out.extend(&self.dir);
        self.out.extend(b"PK\x05\x06\0\0\0\0");
        self.out.extend(self.n.to_le_bytes());
        self.out.extend(self.n.to_le_bytes());
        self.out.extend((self.dir.len() as u32).to_le_bytes());
        self.out.extend(off.to_le_bytes());
        self.out.extend([0, 0]);
        self.out
    }
}
