//! Print helpers that ignore write errors (invalid handle, redirected console
//! closed, GUI mode NUL device, ...). Never panic on broken pipes.

use std::fmt::Arguments;
use std::io::Write;

pub fn out(args: Arguments<'_>) {
    let mut handle = std::io::stdout().lock();
    let _ = handle.write_fmt(args);
    let _ = handle.write_all(b"\n");
    let _ = handle.flush();
}

pub fn err(args: Arguments<'_>) {
    let mut handle = std::io::stderr().lock();
    let _ = handle.write_fmt(args);
    let _ = handle.write_all(b"\n");
    let _ = handle.flush();
}

#[macro_export]
macro_rules! outln {
    ($($arg:tt)*) => {
        $crate::log::out(format_args!($($arg)*))
    };
}

#[macro_export]
macro_rules! errln {
    ($($arg:tt)*) => {
        $crate::log::err(format_args!($($arg)*))
    };
}
