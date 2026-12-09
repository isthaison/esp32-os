//! Kernel print macros, backed by the serial console.

/// Print formatted text to the console (no newline).
#[macro_export]
macro_rules! kprint {
    ($($arg:tt)*) => {
        $crate::drivers::console::print_fmt(format_args!($($arg)*))
    };
}

/// Print formatted text to the console, followed by CRLF.
#[macro_export]
macro_rules! kprintln {
    () => {
        $crate::drivers::console::print_fmt(format_args!("\r\n"))
    };
    ($($arg:tt)*) => {
        $crate::drivers::console::print_fmt(format_args!("{}\r\n", format_args!($($arg)*)))
    };
}
