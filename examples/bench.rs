//! 大きなデータでの速度の目安: cargo run --release --example bench
//! ほかの作業で混んでいても比べられるよう、CPU 時間も出す。
use karusheet::{book::Book, io};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::FILETIME;
use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
fn cpu() -> Duration {
    let mut t = [FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 }; 4];
    let p = t.as_mut_ptr();
    unsafe { GetProcessTimes(GetCurrentProcess(), p, p.add(1), p.add(2), p.add(3)) };
    let n = |f: FILETIME| (f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64;
    Duration::from_nanos((n(t[2]) + n(t[3])) * 100)
}
fn time<T>(name: &str, f: impl FnOnce() -> T) -> T {
    let (w, c) = (Instant::now(), cpu());
    let r = f();
    println!("{name}: CPU {:?} / 実時間 {:?}", cpu() - c, w.elapsed());
    r
}
fn main() {
    let mut b = Book::new();
    time("入力 100万セル（数式20万）", || {
        b.edit("", |b| {
            for r in 0..100_000u32 {
                for c in 0..8u16 {
                    b.set_input(0, r, c, &((r * 7 + c as u32) % 1000).to_string()).unwrap();
                }
                b.set_input(0, r, 8, &format!("=SUM(A{0}:H{0})", r + 1)).unwrap();
                b.set_input(0, r, 9, &format!("=I{}*2+1", r + 1)).unwrap();
            }
        })
    });
    time("1セル編集", || b.edit("", |b| b.set_input(0, 0, 0, "5").unwrap()));
    time("元に戻す", || b.do_undo());
    time("全部を再計算", || b.calculate(true));
    let d = time("xlsx を作る", || io::write::save(&b).unwrap());
    println!("  {} KB", d.len() / 1024);
    let c = time("xlsx を読む", || io::read::load(&d).unwrap());
    assert_eq!(c.shown(c.cur(), 99_999, 9), b.shown(b.cur(), 99_999, 9));
}
