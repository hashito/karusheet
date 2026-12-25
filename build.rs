//! マニフェストを埋め込み、アイコンを描いて資源ファイル（.res）を作る。
use std::{env, fs, path::Path};

/// 点 p と線分 a-b の距離
fn seg(p: (f32, f32), a: (f32, f32), b: (f32, f32)) -> f32 {
    let (vx, vy) = (b.0 - a.0, b.1 - a.1);
    let t = (((p.0 - a.0) * vx + (p.1 - a.1) * vy) / (vx * vx + vy * vy)).clamp(0.0, 1.0);
    (p.0 - a.0 - vx * t).hypot(p.1 - a.1 - vy * t)
}
/// 「シ」の 3 画（フォントを使わず線で描く）。座標は 0〜1、太さは丸い端の線
fn shi(p: (f32, f32)) -> bool {
    let w = 0.052;
    if seg(p, (0.29, 0.29), (0.40, 0.355)) < w || seg(p, (0.235, 0.455), (0.35, 0.52)) < w {
        return true;
    }
    // 左下から右上へ払う画: 2 次ベジエを細かい線分で
    let (a, c, b) = ((0.30, 0.775), (0.60, 0.70), (0.775, 0.275));
    let at = |t: f32| {
        let u = 1.0 - t;
        (u * u * a.0 + 2.0 * u * t * c.0 + t * t * b.0, u * u * a.1 + 2.0 * u * t * c.1 + t * t * b.1)
    };
    (0..24).any(|i| seg(p, at(i as f32 / 24.0), at((i + 1) as f32 / 24.0)) < w)
}
/// 藍（#4F5BD5）の角丸に、白い「シ」。かるシリーズ共通の印。4x4 の平均でなめらかにする
fn pixel(x: f32, y: f32) -> [f32; 4] {
    let (w, rad) = (0.94, 0.2);
    let (dx, dy) = ((x - 0.5).abs() - w / 2.0 + rad, (y - 0.5).abs() - w / 2.0 + rad);
    if dx.max(0.0).hypot(dy.max(0.0)) > rad {
        return [0.0; 4];
    }
    if shi((x, y)) {
        [1.0, 1.0, 1.0, 1.0]
    } else {
        [0x4F as f32 / 255.0, 0x5B as f32 / 255.0, 0xD5 as f32 / 255.0, 1.0]
    }
}
/// n×n の上から順の RGBA
fn rgba(n: usize) -> Vec<u8> {
    let mut o = vec![];
    for y in 0..n {
        for x in 0..n {
            let mut s = [0f32; 4];
            for k in 0..16 {
                let p = pixel((x as f32 + (k % 4) as f32 / 4.0 + 0.125) / n as f32, (y as f32 + (k / 4) as f32 / 4.0 + 0.125) / n as f32);
                (0..3).for_each(|i| s[i] += p[i] * p[3]);
                s[3] += p[3];
            }
            let a = s[3].max(1e-6);
            o.extend([0, 1, 2].map(|i| (s[i] / a * 255.0) as u8));
            o.push((s[3] / 16.0 * 255.0) as u8);
        }
    }
    o
}
fn crc(d: &[u8]) -> u32 {
    let mut c = !0u32;
    for b in d {
        c ^= *b as u32;
        for _ in 0..8 {
            c = if c & 1 > 0 { 0xEDB88320 ^ (c >> 1) } else { c >> 1 };
        }
    }
    !c
}
/// 大きいアイコンは PNG にして小さくする
fn png(n: usize) -> Vec<u8> {
    let px = rgba(n);
    let mut raw = vec![];
    for row in px.chunks(n * 4) {
        raw.push(0);
        raw.extend(row);
    }
    let mut o = vec![0x89, b'P', b'N', b'G', 13, 10, 0x1a, 10];
    let mut chunk = |k: &[u8], d: &[u8]| {
        o.extend((d.len() as u32).to_be_bytes());
        let mut c = k.to_vec();
        c.extend(d);
        o.extend(&c);
        o.extend(crc(&c).to_be_bytes());
    };
    let mut h = vec![];
    h.extend((n as u32).to_be_bytes());
    h.extend((n as u32).to_be_bytes());
    h.extend([8, 6, 0, 0, 0]);
    chunk(b"IHDR", &h);
    chunk(b"IDAT", &miniz_oxide::deflate::compress_to_vec_zlib(&raw, 9));
    chunk(b"IEND", &[]);
    o
}
fn image(n: usize) -> Vec<u8> {
    if n >= 128 {
        return png(n);
    }
    let mut o: Vec<u8> = vec![];
    for v in [40u32, n as u32, n as u32 * 2] {
        o.extend(v.to_le_bytes());
    }
    o.extend([1, 0, 32, 0]);
    o.extend([0; 24]);
    for y in (0..n).rev() {
        for x in 0..n {
            let mut s = [0f32; 4];
            for k in 0..16 {
                let p = pixel((x as f32 + (k % 4) as f32 / 4.0 + 0.125) / n as f32, (y as f32 + (k / 4) as f32 / 4.0 + 0.125) / n as f32);
                (0..3).for_each(|i| s[i] += p[i] * p[3]);
                s[3] += p[3];
            }
            let a = s[3].max(1e-6);
            o.extend([2, 1, 0].map(|i| (s[i] / a * 255.0) as u8));
            o.push((s[3] / 16.0 * 255.0) as u8);
        }
    }
    o.extend(vec![0; n.div_ceil(32) * 4 * n]);
    o
}
fn res(kind: u16, id: u16, d: &[u8]) -> Vec<u8> {
    let mut o = vec![];
    o.extend((d.len() as u32).to_le_bytes());
    o.extend(32u32.to_le_bytes());
    for v in [0xFFFF, kind, 0xFFFF, id] {
        o.extend(v.to_le_bytes());
    }
    o.extend([0; 4]);
    o.extend([0x30, 0x10, 0x11, 0x04]);
    o.extend([0; 8]);
    o.extend(d);
    o.resize(o.len().div_ceil(4) * 4, 0);
    o
}
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=app.manifest");
    if env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("msvc") {
        return;
    }
    let dir = env::var("CARGO_MANIFEST_DIR").unwrap();
    let mut out = res(0, 0, &[]);
    let sizes = [16usize, 20, 24, 32, 48, 64, 128, 256];
    let mut group = vec![0, 0, 1, 0, sizes.len() as u8, 0];
    for (i, n) in sizes.iter().enumerate() {
        let d = image(*n);
        group.extend([*n as u8, *n as u8, 0, 0, 1, 0, 32, 0]);
        group.extend((d.len() as u32).to_le_bytes());
        group.extend((i as u16 + 1).to_le_bytes());
        out.extend(res(3, i as u16 + 1, &d));
    }
    out.extend(res(14, 1, &group));
    let p = Path::new(&env::var("OUT_DIR").unwrap()).join("icon.res");
    fs::write(&p, out).unwrap();
    println!("cargo:rustc-link-arg-bins={}", p.display());
    println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
    println!("cargo:rustc-link-arg-bins=/MANIFESTINPUT:{dir}/app.manifest");
    // 入れ子の深い数式でも落ちないよう、スタックを広めに取る
    println!("cargo:rustc-link-arg-bins=/STACK:67108864");
}
