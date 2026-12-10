//! Hardware-specific glue: system timer setup, idle and reset.
//!
//! Everything that differs between the supported chips is behind `cfg` here.

use core::cell::RefCell;

use critical_section::Mutex;
use esp_hal::time::Duration;
use esp_hal::timer::PeriodicTimer;
use esp_hal::timer::timg::{Timer, TimerGroup};

use crate::kernel::time::TICK_HZ;

static SCHED_TIMER: Mutex<RefCell<Option<PeriodicTimer<'static, esp_hal::Blocking>>>> =
    Mutex::new(RefCell::new(None));

/// Timer interrupt handler. Runs every scheduler tick.
#[esp_hal::handler]
fn timer_tick() {
    critical_section::with(|cs| {
        if let Some(timer) = SCHED_TIMER.borrow_ref_mut(cs).as_mut() {
            timer.clear_interrupt();
        }
    });
    crate::kernel::time::on_tick();
}

/// Start the `TICK_HZ` scheduler tick on TIMG0/T0.
pub fn start_timer(timg0: esp_hal::peripherals::TIMG0<'static>) {
    let timer_group = TimerGroup::new(timg0);
    let timer: Timer<'static> = timer_group.timer0;

    let mut timer = PeriodicTimer::new(timer);
    timer.set_interrupt_handler(timer_tick);

    let period = Duration::from_micros(1_000_000 / TICK_HZ);
    timer
        .start(period)
        .expect("failed to arm the scheduler timer");
    timer.listen();

    critical_section::with(|cs| {
        *SCHED_TIMER.borrow_ref_mut(cs) = Some(timer);
    });

    enable_interrupts();
}

/// The startup code runs with maskable interrupts disabled.
fn enable_interrupts() {
    // SAFETY: called once during boot, after the timer handler is installed.
    unsafe {
        #[cfg(feature = "chip-esp32s3")]
        {
            esp_hal::xtensa_lx::interrupt::enable();
            // Mask Xtensa internal CCOMPARE0/1/2 timer interrupts (bits 6, 15, 16)
            // *after* `enable()` so CCOUNT wrap-around at ~17.9 s does not fire an
            // unhandled Level-5 interrupt.
            esp_hal::xtensa_lx::interrupt::disable_mask((1 << 6) | (1 << 15) | (1 << 16));
        }

        #[cfg(feature = "chip-esp32p4")]
        esp_hal::riscv::interrupt::enable();
    }
}

/// Idle the CPU for a short while. Called when there is nothing to do.
pub fn idle(delay: &esp_hal::delay::Delay) {
    delay.delay_micros(200);
}

/// Reset the chip (and therefore reboot the kernel).
pub fn reboot() -> ! {
    esp_hal::system::software_reset()
}
