//! Kernel input subsystem (`evdev`-style unified event queue).
//!
//! All physical and virtual input sources (capacitive touch, GPIO buttons,
//! external keyboards, remote serial commands) push normalized [`InputEvent`]
//! records into a fixed-capacity ring buffer. Consumers (the GUI compositor or
//! active app) drain events without coupling to specific hardware drivers.

use super::sync::Mutex;

const QUEUE_CAPACITY: usize = 32;

/// Normalized input events delivered by kernel input drivers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputEvent {
    PointerDown { x: u16, y: u16 },
    PointerMove { x: u16, y: u16 },
    PointerUp,
    KeyChar(u8),
    KeyEnter,
    KeyBackspace,
    KeyEsc,
    ButtonPress(u8),
}

struct InputQueue {
    buf: [Option<InputEvent>; QUEUE_CAPACITY],
    head: usize,
    tail: usize,
    dropped: u32,
}

impl InputQueue {
    const fn new() -> Self {
        Self {
            buf: [None; QUEUE_CAPACITY],
            head: 0,
            tail: 0,
            dropped: 0,
        }
    }

    fn push(&mut self, event: InputEvent) {
        let next = (self.head + 1) % QUEUE_CAPACITY;
        if next == self.tail {
            self.dropped = self.dropped.saturating_add(1);
            return;
        }
        self.buf[self.head] = Some(event);
        self.head = next;
    }

    fn pop(&mut self) -> Option<InputEvent> {
        if self.head == self.tail {
            return None;
        }
        let ev = self.buf[self.tail].take();
        self.tail = (self.tail + 1) % QUEUE_CAPACITY;
        ev
    }

    fn len(&self) -> usize {
        (self.head + QUEUE_CAPACITY - self.tail) % QUEUE_CAPACITY
    }
}

static INPUT_QUEUE: Mutex<InputQueue> = Mutex::new(InputQueue::new());

/// Push a normalized event into the global kernel input queue.
pub fn push(event: InputEvent) {
    INPUT_QUEUE.with(|q| q.push(event));
}

/// Pop the oldest pending event, if any.
#[allow(dead_code)]
pub fn pop() -> Option<InputEvent> {
    INPUT_QUEUE.with(|q| q.pop())
}

/// Number of queued input events waiting to be consumed.
#[allow(dead_code)]
pub fn pending() -> usize {
    INPUT_QUEUE.with(|q| q.len())
}

/// Number of events dropped due to queue overflow.
#[allow(dead_code)]
pub fn dropped() -> u32 {
    INPUT_QUEUE.with(|q| q.dropped)
}
