use esp_hal::peripherals::Peripherals;
use esp_hal::peripherals::RTC_TIMER;
use esp_hal::rtc_cntl::Rtc;

pub fn init() -> Peripherals {
    disable_lp_watchdog_before_clock_init();
    log_early(b"p4-v01: LP watchdog disabled\r\n");
    enable_branch_predictor();
    log_early(b"p4-v01: entering HAL init\r\n");
    let peripherals = esp_hal::init(esp_hal::Config::default());
    log_early(b"p4-v01: HAL init complete\r\n");
    peripherals
}

pub fn disable_lp_watchdog_before_clock_init() {
    // The bootloader may leave the LP watchdog running. Disable it before HAL
    // clock setup, which can take longer on early P4 silicon.
    // SAFETY: this temporary token is dropped before `esp_hal::init` takes the
    // peripheral set, so there is no concurrent or lasting owner.
    let mut rtc = unsafe { Rtc::new(RTC_TIMER::steal()) };
    rtc.rwdt.disable();
}

pub fn log_early(message: &[u8]) {
    unsafe extern "C" {
        fn esp_rom_uart_tx_one_char(byte: u8) -> i32;
    }

    for &byte in message {
        // SAFETY: the P4 ROM UART routine is supplied by the esp-rom-sys linker script.
        unsafe {
            esp_rom_uart_tx_one_char(byte);
        }
    }
}

pub fn enable_branch_predictor() {
    const MHCR_RS: u32 = 1 << 4;
    const MHCR_BFE: u32 = 1 << 5;
    const MHCR_BTB: u32 = 1 << 12;

    log_early(b"p4-v01: before branch-predictor CSR\r\n");
    unsafe {
        core::arch::asm!("csrrs x0, 0x7c1, {0}", in(reg) MHCR_RS | MHCR_BFE | MHCR_BTB);
    }
    log_early(b"p4-v01: after branch-predictor CSR\r\n");
}
