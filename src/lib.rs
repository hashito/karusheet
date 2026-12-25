#![allow(clippy::too_many_arguments, clippy::type_complexity, clippy::nonminimal_bool, clippy::needless_range_loop, clippy::result_unit_err)]
pub mod book;
pub mod cond;
pub mod data;
pub mod eval;
pub mod formula;
pub mod funcs;
pub mod i18n;
pub mod io;
pub mod json;
pub mod numfmt;
pub mod ops;
pub mod platform;
pub mod sheet;
pub mod style;
pub mod value;
pub mod xml;

/// 現在の日時（シリアル値）
pub fn now_serial() -> f64 {
    let (y, m, d, s) = platform::local_time();
    numfmt::serial(y, m, d) + s / 86400.0
}
