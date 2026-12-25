//! シート保護のパスワード（SHA-512 の繰り返しハッシュと、旧形式の 16 ビット値）。
use crate::sheet::Protect;

const K: [u64; 80] = {
    // 素数の立方根の小数部から求める
    const fn cbrt_frac(p: u128) -> u64 {
        // floor(cbrt(p) * 2^64) の下位 64 ビット。p < 512 なので解は 2^67 未満
        let mut lo: u128 = 0;
        let mut hi: u128 = 1 << 67;
        while hi - lo > 1 {
            let m = (lo + hi) / 2;
            if le(m, p) {
                lo = m
            } else {
                hi = m
            }
        }
        lo as u64
    }
    /// m^3 <= p * 2^192 か
    const fn le(m: u128, p: u128) -> bool {
        const M: u128 = (1 << 64) - 1;
        let (a, b) = (m >> 64, m & M);
        // m^2 を 64 ビットずつ
        let bb = b * b;
        let ab = 2 * a * b;
        let s0 = bb & M;
        let t = (bb >> 64) + (ab & M);
        let s1 = t & M;
        let s2 = a * a + (ab >> 64) + (t >> 64);
        // m^2 * m
        let t0 = s0 * b;
        let t1 = s1 * b + (t0 >> 64);
        let t2 = s2 * b + (t1 >> 64);
        let u1 = (t1 & M) + s0 * a;
        let u2 = (t2 & M) + s1 * a + (u1 >> 64);
        let u3 = (t2 >> 64) + s2 * a + (u2 >> 64);
        let low = (t0 & M) | (u1 & M) | (u2 & M);
        u3 < p || (u3 == p && low == 0)
    }
    let mut k = [0u64; 80];
    let (mut n, mut i) = (2u128, 0);
    while i < 80 {
        let mut d = 2;
        let mut prime = true;
        while d * d <= n {
            if n % d == 0 {
                prime = false;
                break;
            }
            d += 1;
        }
        if prime {
            k[i] = cbrt_frac(n);
            i += 1;
        }
        n += 1;
    }
    k
};
pub fn sha512(d: &[u8]) -> [u8; 64] {
    let mut h: [u64; 8] = [0x6a09e667f3bcc908, 0xbb67ae8584caa73b, 0x3c6ef372fe94f82b, 0xa54ff53a5f1d36f1, 0x510e527fade682d1, 0x9b05688c2b3e6c1f, 0x1f83d9abfb41bd6b, 0x5be0cd19137e2179];
    let mut m = d.to_vec();
    m.push(0x80);
    while m.len() % 128 != 112 {
        m.push(0);
    }
    m.extend((d.len() as u128 * 8).to_be_bytes());
    for b in m.chunks_exact(128) {
        let mut w = [0u64; 80];
        for (x, c) in w.iter_mut().zip(b.chunks_exact(8)) {
            *x = u64::from_be_bytes(c.try_into().unwrap());
        }
        for i in 16..80 {
            let a = w[i - 15].rotate_right(1) ^ w[i - 15].rotate_right(8) ^ (w[i - 15] >> 7);
            let c = w[i - 2].rotate_right(19) ^ w[i - 2].rotate_right(61) ^ (w[i - 2] >> 6);
            w[i] = w[i - 16].wrapping_add(a).wrapping_add(w[i - 7]).wrapping_add(c);
        }
        let mut v = h;
        for i in 0..80 {
            let s1 = v[4].rotate_right(14) ^ v[4].rotate_right(18) ^ v[4].rotate_right(41);
            let t1 = v[7].wrapping_add(s1).wrapping_add((v[4] & v[5]) ^ (!v[4] & v[6])).wrapping_add(K[i]).wrapping_add(w[i]);
            let s0 = v[0].rotate_right(28) ^ v[0].rotate_right(34) ^ v[0].rotate_right(39);
            let t2 = s0.wrapping_add((v[0] & v[1]) ^ (v[0] & v[2]) ^ (v[1] & v[2]));
            v = [t1.wrapping_add(t2), v[0], v[1], v[2], v[3].wrapping_add(t1), v[4], v[5], v[6]];
        }
        for (a, b) in h.iter_mut().zip(v) {
            *a = a.wrapping_add(b);
        }
    }
    let mut o = [0; 64];
    for (c, x) in o.chunks_exact_mut(8).zip(h) {
        c.copy_from_slice(&x.to_be_bytes());
    }
    o
}
const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
pub fn b64(d: &[u8]) -> String {
    let mut o = String::new();
    for c in d.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            o.push(if i <= c.len() { B64[(n >> (18 - 6 * i) & 63) as usize] as char } else { '=' });
        }
    }
    o
}
pub fn unb64(s: &str) -> Vec<u8> {
    let (mut n, mut k, mut o) = (0u32, 0, vec![]);
    for c in s.bytes().filter_map(|c| B64.iter().position(|x| *x == c)) {
        n = n << 6 | c as u32;
        k += 6;
        if k >= 8 {
            k -= 8;
            o.push((n >> k) as u8);
        }
    }
    o
}
fn spin(pw: &str, salt: &[u8], n: u32) -> [u8; 64] {
    let mut b = salt.to_vec();
    b.extend(pw.encode_utf16().flat_map(u16::to_le_bytes));
    let mut h = sha512(&b);
    for i in 0..n {
        let mut x = h.to_vec();
        x.extend(i.to_le_bytes());
        h = sha512(&x);
    }
    h
}
fn legacy(pw: &str) -> u16 {
    let b: Vec<u8> = pw.encode_utf16().map(|c| if c & 255 != 0 { c as u8 } else { (c >> 8) as u8 }).collect();
    let mut h = 0u16;
    for c in b.iter().rev() {
        h = (h >> 14 & 1) | (h << 1 & 0x7FFF);
        h ^= *c as u16;
    }
    h = (h >> 14 & 1) | (h << 1 & 0x7FFF);
    h ^ b.len() as u16 ^ 0xCE4B
}
pub fn lock(pw: &str) -> Protect {
    let mut attrs = vec![];
    if !pw.is_empty() {
        // 利用者ごとに違う値であればよい（秘密にする必要はない）
        use std::hash::{BuildHasher, Hasher};
        let r = || std::collections::hash_map::RandomState::new().build_hasher().finish().to_le_bytes();
        let salt: Vec<u8> = r().into_iter().chain(r()).collect();
        attrs = vec![("algorithmName".into(), "SHA-512".into()), ("hashValue".into(), b64(&spin(pw, &salt, 100_000))), ("saltValue".into(), b64(&salt)), ("spinCount".into(), "100000".into())];
    }
    Protect { on: true, attrs }
}
impl Protect {
    fn get(&self, n: &str) -> Option<&str> {
        self.attrs.iter().find(|a| a.0.eq_ignore_ascii_case(n)).map(|a| &*a.1)
    }
    pub fn needs_password(&self) -> bool {
        self.get("hashValue").is_some() || self.get("password").is_some()
    }
    /// 一致するか。扱えない方式なら None
    pub fn check(&self, pw: &str) -> Option<bool> {
        if let Some(h) = self.get("hashValue") {
            if self.get("algorithmName") != Some("SHA-512") {
                return None;
            }
            let n = self.get("spinCount")?.parse::<u32>().ok()?.min(1_000_000);
            return Some(spin(pw, &unb64(self.get("saltValue")?), n)[..] == unb64(h)[..]);
        }
        Some(self.get("password").is_none_or(|p| u16::from_str_radix(p, 16) == Ok(legacy(pw))))
    }
}
#[test]
fn hashes() {
    let hex = |b: &[u8]| b.iter().map(|x| format!("{x:02x}")).collect::<String>();
    assert!(hex(&sha512(b"abc")).starts_with("ddaf35a193617abacc417349ae204131"));
    assert_eq!(unb64(&b64(b"hello")), b"hello");
    let p = lock("pass");
    assert_eq!((p.check("pass"), p.check("x")), (Some(true), Some(false)));
}
