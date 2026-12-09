//! The graphical user interface.
//!
//! The GUI is a normal cooperative task: [`start`] spawns it, and it redraws
//! the panel about ten times per second. Rendering is split into reusable
//! components:
//!
//! * [`canvas`]  - clipped drawing primitives and bitmap text,
//! * [`theme`]   - the colour palette,
//! * [`screens`] - dashboard, app launcher, tasks and about pages,
//! * [`log`]     - a mirror of the serial console shown on the dashboard.
//!
//! Screens are switched from the serial shell (`ui <n>`, `ui next`) or by
//! touching the footer. The launcher can start and stop independent demo tasks.

pub mod canvas;
pub mod log;
pub mod screens;
pub mod theme;

use crate::drivers::display::{Display, HEIGHT, WIDTH};
use crate::kernel::{executor, heap, sync::Mutex, time};

pub(super) const MAX_APP_COUNTERS: usize = 8;

/// The pages the GUI can show.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Dashboard,
    Tasks,
    About,
    Apps,
}

impl Screen {
    /// All screens, in cycle order.
    pub const ALL: [Screen; 4] = [
        Screen::Dashboard,
        Screen::Tasks,
        Screen::About,
        Screen::Apps,
    ];

    /// Zero-based position in [`Screen::ALL`].
    pub fn index(self) -> usize {
        match self {
            Screen::Dashboard => 0,
            Screen::Tasks => 1,
            Screen::About => 2,
            Screen::Apps => 3,
        }
    }

    /// Name used by the shell.
    pub fn name(self) -> &'static str {
        match self {
            Screen::Dashboard => "dashboard",
            Screen::Tasks => "tasks",
            Screen::About => "about",
            Screen::Apps => "apps",
        }
    }

    /// The screen shown after pressing TAB.
    pub fn next(self) -> Screen {
        Screen::ALL[(self.index() + 1) % Screen::ALL.len()]
    }

    /// Parse a shell argument (`1`..=`4` or a screen name).
    pub fn from_arg(text: &str) -> Option<Screen> {
        match text {
            "1" | "dash" | "dashboard" | "home" => Some(Screen::Dashboard),
            "2" | "tasks" | "ps" => Some(Screen::Tasks),
            "3" | "about" | "info" => Some(Screen::About),
            "4" | "apps" | "launcher" => Some(Screen::Apps),
            _ => None,
        }
    }
}

struct UiState {
    screen: Screen,
    enabled: bool,
    frames: u64,
    history: [u8; screens::HISTORY],
    history_len: usize,
    last_sample_ms: u64,
    touch_ready: bool,
}

impl UiState {
    const fn new() -> Self {
        Self {
            screen: Screen::Dashboard,
            enabled: true,
            frames: 0,
            history: [0; screens::HISTORY],
            history_len: 0,
            last_sample_ms: 0,
            touch_ready: false,
        }
    }
}

static STATE: Mutex<UiState> = Mutex::new(UiState::new());

/// Spawn the GUI task. Called once, after the panel has been initialised.
pub fn start(display: Display, touch: Option<crate::drivers::touch::Touch>) {
    STATE.with(|state| state.touch_ready = touch.is_some());
    let _ = executor::spawn("gui", run(display, touch));
}

/// Advance to the next screen (`ui next` or the touch footer).
pub fn next_screen() {
    STATE.with(|state| state.screen = state.screen.next());
}

/// Jump to a specific screen.
pub fn set_screen(screen: Screen) {
    STATE.with(|state| state.screen = screen);
}

/// Enable or disable rendering (the panel keeps showing the last frame).
pub fn set_enabled(enabled: bool) -> bool {
    STATE.with(|state| {
        state.enabled = enabled;
        state.enabled
    })
}

/// `(current screen, rendering enabled, frames drawn)`.
pub fn status() -> (Screen, bool, u64) {
    STATE.with(|state| (state.screen, state.enabled, state.frames))
}

async fn run(mut display: Display, mut touch: Option<crate::drivers::touch::Touch>) {
    let mut first_frame = true;
    let mut backlight_on = false;

    loop {
        let touch_result = touch.as_mut().map(|driver| driver.poll());
        match touch_result {
            Some(Ok(Some(point))) => handle_touch(point.x, point.y),
            Some(Ok(None)) | None => {}
            Some(Err(error)) => {
                STATE.with(|state| state.touch_ready = false);
                touch = None;
                kprintln!(
                    "touch: GT911 polling failed ({:?}); touch input disabled",
                    error
                );
            }
        }

        let (screen, enabled) = STATE.with(|state| (state.screen, state.enabled));

        if enabled {
            // Draw into the back buffer while the DMA scans the front one.
            display.wait_vsync();

            {
                let buffer = display.framebuffer();
                let mut canvas = canvas::Canvas::new(buffer, WIDTH, HEIGHT);

                if first_frame {
                    screens::splash(&mut canvas);
                    first_frame = false;
                } else {
                    let frame = snapshot(screen);
                    screens::draw(&mut canvas, &frame);
                }
            }

            display.present();

            if !backlight_on {
                display.backlight_on();
                backlight_on = true;
            }

            STATE.with(|state| state.frames = state.frames.wrapping_add(1));
        }

        time::sleep_ms(80).await;
    }
}

/// Capture everything the screens need for one frame.
fn snapshot(screen: Screen) -> screens::Frame {
    let heap = heap::stats();
    let tasks = executor::EXECUTOR.task_info();
    let spawned = executor::EXECUTOR.spawned();
    let alive = executor::EXECUTOR.alive();
    let now_ms = time::millis();
    let touch_ready = STATE.with(|state| state.touch_ready);

    let percent = if heap.total == 0 {
        0
    } else {
        (heap.used * 100 / heap.total) as u8
    };

    let (history, history_len) = STATE.with(|state| {
        // Sample twice a second; the sparkline then covers ~24 seconds.
        if state.history_len == 0 || now_ms.saturating_sub(state.last_sample_ms) >= 500 {
            if state.history_len < screens::HISTORY {
                state.history[state.history_len] = percent;
                state.history_len += 1;
            } else {
                state.history.copy_within(1..screens::HISTORY, 0);
                state.history[screens::HISTORY - 1] = percent;
            }
            state.last_sample_ms = now_ms;
        }

        let mut copy = [0u8; screens::HISTORY];
        copy[..state.history_len].copy_from_slice(&state.history[..state.history_len]);
        (copy, state.history_len)
    });

    screens::Frame {
        screen,
        now_ms,
        heap,
        tasks,
        spawned,
        alive,
        history,
        history_len,
        touch_ready,
    }
}

fn handle_touch(x: u16, y: u16) {
    if x >= WIDTH as u16 || y >= HEIGHT as u16 {
        return;
    }

    // The P4 Function-EV board's touch BSP mirrors both axes for this panel.
    let x = WIDTH as i32 - 1 - x as i32;
    let y = HEIGHT as i32 - 1 - y as i32;
    let footer_y = HEIGHT as i32 - 40;
    let current = STATE.with(|state| state.screen);

    if y >= footer_y {
        let dot_start = WIDTH as i32 - 20 - Screen::ALL.len() as i32 * 20;
        if x >= dot_start {
            let index = ((x - dot_start) / 20) as usize;
            if let Some(screen) = Screen::ALL.get(index) {
                set_screen(*screen);
            }
        } else {
            next_screen();
        }
        return;
    }

    match current {
        Screen::Apps => launcher_touch(x, y),
        Screen::Tasks => stop_task_touch(y),
        Screen::Dashboard | Screen::About => {}
    }
}

fn launcher_touch(x: i32, y: i32) {
    const TILE_W: i32 = 320;
    const TILE_H: i32 = 128;
    const TILE_X: [i32; 3] = [20, 352, 684];
    const TILE_Y: [i32; 2] = [164, 310];

    let column = TILE_X
        .iter()
        .position(|left| x >= *left && x < *left + TILE_W);
    let row = TILE_Y.iter().position(|top| y >= *top && y < *top + TILE_H);
    let (Some(column), Some(row)) = (column, row) else {
        return;
    };

    match (row, column) {
        (0, 0) | (1, 2) => set_screen(Screen::Dashboard),
        (0, 1) => set_screen(Screen::Tasks),
        (0, 2) => set_screen(Screen::About),
        (1, 0) => {
            let running = executor::EXECUTOR
                .task_info()
                .iter()
                .filter(|task| task.name == "app-counter" && task.state != "finished")
                .count();
            if running < MAX_APP_COUNTERS {
                let index = executor::EXECUTOR.spawned() as u32 + 1;
                let _ = executor::spawn("app-counter", crate::apps::counter(index, 1000));
            } else {
                kprintln!("apps: app-counter limit ({}) reached", MAX_APP_COUNTERS);
            }
        }
        (1, 1) => {
            if let Some(task) = executor::EXECUTOR
                .task_info()
                .into_iter()
                .filter(|task| task.name == "app-counter" && task.state != "finished")
                .max_by_key(|task| task.id)
            {
                executor::EXECUTOR.kill(task.id);
            }
        }
        _ => {}
    }
}

fn stop_task_touch(y: i32) {
    const FIRST_ROW_Y: i32 = 207;
    const ROW_H: i32 = 25;

    if y < FIRST_ROW_Y {
        return;
    }

    let offset = y - FIRST_ROW_Y;
    let row = (offset / ROW_H) as usize;
    if offset % ROW_H < 22 && row < 11 {
        if let Some(task) = executor::EXECUTOR.task_info().into_iter().nth(row) {
            if task.name == "app-counter" && task.state != "finished" {
                executor::EXECUTOR.kill(task.id);
            }
        }
    }
}
