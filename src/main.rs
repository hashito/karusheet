#![cfg_attr(windows, windows_subsystem = "windows")]
#![allow(clippy::too_many_arguments, clippy::type_complexity, clippy::needless_range_loop)]
#[cfg(windows)]
mod ui;

#[cfg(windows)]
fn main() {
    ui::run();
}
#[cfg(not(windows))]
fn main() {
    eprintln!("かるシートは Windows 専用です。");
}
