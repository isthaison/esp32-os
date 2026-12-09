//! esp32-os — a small bare-metal operating system kernel for the ESP32-S3 and
//! ESP32-P4.
//!
//! Architecture at a glance:
//!
//! * `kernel`     — sync primitives, heap, time, tasks, cooperative scheduler
//! * `board`      — per-board configuration (console, pins, LED, button...)
//! * `drivers`    — hardware drivers (buffered UART/USB-Serial-JTAG console)
//! * `shell`      — interactive serial shell
//! * `apps`       — kernel tasks (heartbeat, counters, sleepers)
//! * `platform`   — timer setup, idle, reset
//!
//! The kernel does not use an RTOS: `esp-hal` provides the chip support
//! (startup, peripheral drivers) and this crate provides the kernel on top.

#![no_std]
#![no_main]
#![feature(alloc_error_handler)]

extern crate alloc;

#[macro_use]
mod macros;

mod apps;
mod board;
mod drivers;
#[cfg(feature = "chip-esp32p4")]
mod gui;
mod kernel;
#[cfg(feature = "chip-esp32p4")]
mod p4_v01;
mod platform;
mod shell;

#[cfg(feature = "chip-esp32s3")]
use esp_hal::clock::CpuClock;
use esp_hal::delay::Delay;
use esp_hal::gpio::AnyPin;
use esp_hal::main;
use esp_hal::uart::Uart;
use esp_hal::usb::usb_serial_jtag::UsbSerialJtag;

// Installs the panic handler (prints a backtrace via esp-println).
use esp_backtrace as _;

esp_bootloader_esp_idf::esp_app_desc!();

// Exactly one chip must be selected. Board features select the chip for you.
#[cfg(all(feature = "chip-esp32s3", feature = "chip-esp32p4"))]
compile_error!("enable only one chip feature: chip-esp32s3 or chip-esp32p4");

#[cfg(not(any(feature = "chip-esp32s3", feature = "chip-esp32p4")))]
compile_error!(
    "no chip selected: build with --features board-s3-devkitc-1 or board-p4-function-ev"
);

/// Called if the heap runs out of memory.
#[alloc_error_handler]
fn alloc_error(layout: core::alloc::Layout) -> ! {
    kprintln!(
        "\x1b[31mKERNEL PANIC: out of memory (layout: {:?})\x1b[0m",
        layout
    );
    loop {
        core::hint::spin_loop();
    }
}

/// Type-erase a GPIO chosen by the board profile.
///
/// # Safety
///
/// Board profiles must only name pins that exist on the selected chip. The
/// original `Peripherals` pin tokens are never used afterwards.
fn board_pin(number: u8, role: &str) -> AnyPin<'static> {
    let _ = role;
    unsafe { AnyPin::steal(number) }
}

/// Push pending console output to the hardware, blocking until it is sent.
///
/// Used at boot before a driver that can take a while, so the user sees the
/// progress messages even if that driver then fails or hangs.
#[allow(dead_code)]
fn flush_console() {
    let delay = Delay::new();
    for _ in 0..10_000 {
        drivers::console::flush();
        if !drivers::console::has_pending() {
            break;
        }
        delay.delay_micros(50);
    }
}

#[main]
fn main() -> ! {
    #[cfg(feature = "chip-esp32p4")]
    let peripherals = p4_v01::init();
    #[cfg(feature = "chip-esp32s3")]
    let peripherals = esp_hal::init(esp_hal::Config::default().with_cpu_clock(CpuClock::max()));
    #[cfg(feature = "chip-esp32p4")]
    p4_v01::log_early(b"p4-v01: peripheral tokens acquired\r\n");

    // Kernel subsystems.
    kernel::heap::init();
    #[cfg(feature = "chip-esp32p4")]
    p4_v01::log_early(b"p4-v01: heap ready\r\n");

    // Console: UART0 or the native USB-Serial-JTAG, as the board dictates.
    match board::BOARD.console {
        board::ConsoleKind::Uart => {
            #[cfg(feature = "chip-esp32p4")]
            p4_v01::log_early(b"p4-v01: before UART init\r\n");
            let pins = board::BOARD
                .uart
                .expect("board profile declares UART console without UART pins");
            let tx: AnyPin<'static> = board_pin(pins.tx, "UART TX");
            let rx: AnyPin<'static> = board_pin(pins.rx, "UART RX");
            let uart = Uart::new(peripherals.UART0, drivers::console::default_config())
                .expect("failed to configure UART0")
                .with_rx(rx)
                .with_tx(tx);
            drivers::console::init_uart(uart);
            #[cfg(feature = "chip-esp32p4")]
            p4_v01::log_early(b"p4-v01: UART ready\r\n");
        }
        board::ConsoleKind::UsbSerialJtag => {
            drivers::console::init_usb_serial_jtag(UsbSerialJtag::new(peripherals.USB_DEVICE));
        }
    }
    kprintln!("boot: HAL and console ready");
    drivers::console::flush();

    #[cfg(feature = "chip-esp32p4")]
    p4_v01::log_early(b"p4-v01: before timer init\r\n");
    platform::start_timer(peripherals.TIMG0);
    #[cfg(feature = "chip-esp32p4")]
    p4_v01::log_early(b"p4-v01: timer ready\r\n");

    shell::banner();
    kprintln!(
        "heap: {} KiB | tick: {} Hz | {} tasks spawned",
        kernel::heap::HEAP_SIZE / 1024,
        kernel::time::TICK_HZ,
        kernel::executor::EXECUTOR.spawned()
    );

    // Boot tasks.
    kernel::executor::spawn("heartbeat", apps::heartbeat());
    kernel::executor::spawn("housekeeping", apps::housekeeping());

    // Bring the panel up after the console so a display failure is reported on
    // the serial port and the shell stays usable.
    #[cfg(feature = "chip-esp32p4")]
    {
        let profile = board::BOARD
            .display
            .expect("the ESP32-P4 board profile must declare its panel");
        kprintln!(
            "display: initialising {}x{} MIPI-DSI panel...",
            profile.width,
            profile.height
        );
        flush_console();

        match drivers::display::Display::init(
            peripherals.PSRAM,
            peripherals.MIPI_DSI,
            peripherals.VDMA_CH0,
            profile,
        ) {
            Ok(display) => {
                let touch = match board::BOARD.touch {
                    Some(profile) => match drivers::touch::Touch::init(peripherals.I2C0, profile) {
                        Ok(touch) => {
                            kprintln!(
                                "touch: GT911 ready on I2C GPIO{}/GPIO{}",
                                profile.sda,
                                profile.scl
                            );
                            Some(touch)
                        }
                        Err(reason) => {
                            kprintln!("touch: unavailable ({})", reason);
                            None
                        }
                    },
                    None => None,
                };
                gui::start(display, touch);
                kprintln!("display: video streaming from PSRAM framebuffers");
            }
            Err(reason) => kprintln!(
                "display: unavailable ({}); continuing with the serial console",
                reason
            ),
        }
        flush_console();
    }

    shell::prompt();

    let delay = Delay::new();

    // Kernel main loop: run ready tasks, poll the console, flush output, idle.
    loop {
        let ran = kernel::executor::run_ready();
        shell::poll();
        drivers::console::flush();

        if ran == 0 && !drivers::console::has_pending() {
            platform::idle(&delay);
        }
    }
}
