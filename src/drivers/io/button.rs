//! Active-low GPIO button driver (e.g. onboard BOOT key on GPIO0).

use esp_hal::gpio::{AnyPin, Input, InputConfig, Pull};

use crate::kernel::time;

pub struct Button {
    input: Input<'static>,
    was_pressed: bool,
}

impl Button {
    /// Configure `pin` as an input with internal pull-up.
    pub fn new(pin: u8) -> Self {
        let input = Input::new(
            unsafe { AnyPin::steal(pin) },
            InputConfig::default().with_pull(Pull::Up),
        );
        Self {
            input,
            was_pressed: false,
        }
    }

    /// Returns `true` once per physical press (active-low).
    pub fn poll_press(&mut self) -> bool {
        let pressed = self.input.is_low();
        if pressed && !self.was_pressed {
            self.was_pressed = true;
            true
        } else if !pressed {
            self.was_pressed = false;
            false
        } else {
            false
        }
    }
}

/// Cooperative background task that polls the onboard button and cycles GUI screens.
pub async fn task(pin: u8) {
    let mut btn = Button::new(pin);
    loop {
        if btn.poll_press() {
            crate::kernel::input::push(crate::kernel::input::InputEvent::ButtonPress(pin));
            #[cfg(feature = "has-display")]
            crate::gui::next_screen();
            #[cfg(not(feature = "has-display"))]
            kprintln!("[button] BOOT pressed");
        }
        time::sleep_ms(40).await;
    }
}
