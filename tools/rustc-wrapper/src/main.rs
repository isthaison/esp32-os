//! A `rustc` wrapper that makes host builds work without Visual Studio.
//!
//! The Espressif Xtensa toolchain is a MSVC-hosted toolchain, but this machine
//! has no MSVC linker. Cargo needs a working host linker for build scripts and
//! proc macros. This wrapper:
//!
//! * forwards embedded (Xtensa and RISC-V) compilations straight to `rustc`;
//! * adds `lld-link` + a NuGet-sourced MSVC/Windows SDK sysroot for host units.
//!
//! The sysroot and `lld-link.exe` live next to this executable:
//!
//! ```text
//! .tools/
//!   bin/rustc-wrapper.exe   <- this program
//!   lld-link.exe            <- copy of rust-lld.exe, named for lld-link flavour
//!   msvc-sysroot/
//!     crt/lib/x86_64/*.lib
//!     sdk/lib/um/x86_64/*.lib
//!     sdk/lib/ucrt/x86_64/*.lib
//! ```

use std::env;
use std::process::{exit, Command};

const XTENSA_TARGET: &str = "xtensa-esp32s3-none-elf";
const RISCV_TARGET: &str = "riscv32imafc-unknown-none-elf";
const RISCV_IDF_TARGET: &str = "riscv32imafc-esp-espidf";

fn main() {
    let mut args = env::args_os();
    let _wrapper = args.next();
    let real_rustc = match args.next() {
        Some(rustc) => rustc,
        None => {
            eprintln!("rustc-wrapper: missing rustc path argument");
            exit(2);
        }
    };
    let rest: Vec<_> = args.collect();

    let is_embedded = rest.iter().any(|arg| {
        let arg = arg.to_string_lossy();
        arg.contains(XTENSA_TARGET) || arg.contains(RISCV_TARGET) || arg.contains(RISCV_IDF_TARGET)
    });

    let mut command = Command::new(real_rustc);

    if !is_embedded {
        let exe = env::current_exe().expect("cannot locate wrapper executable");
        let bin = exe.parent().expect("wrapper has no parent directory");
        let tools = bin.parent().expect("wrapper is not inside .tools/bin");
        let sysroot = tools.join("msvc-sysroot");
        let linker = tools.join("lld-link.exe");

        command.arg(format!("-Clinker={}", linker.display()));
        for dir in [
            sysroot.join("crt/lib/x86_64"),
            sysroot.join("sdk/lib/um/x86_64"),
            sysroot.join("sdk/lib/ucrt/x86_64"),
        ] {
            command.arg(format!("-Lnative={}", dir.display()));
        }
    }

    let status = command.args(&rest).status().unwrap_or_else(|error| {
        eprintln!("rustc-wrapper: failed to run rustc: {error}");
        exit(1);
    });

    exit(status.code().unwrap_or(1));
}
