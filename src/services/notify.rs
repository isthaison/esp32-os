//! OS Notification Center service (`notify:*`, `{notif_count}`, `{notif_unread}`, `{notif_latest}`).
//!
//! Zero-heap fixed-capacity ring buffer storing up to [`MAX_NOTIFS`] notifications
//! for the Notification Center shade, Lock Screen preview cards, React Native apps,
//! and the serial shell (`svc call notify push:Title:Body`).

use core::fmt::Write;

use crate::kernel::sync::Mutex;
use crate::kernel::{app_vm, time};

use super::OsService;

pub const MAX_NOTIFS: usize = 8;

#[derive(Clone, Copy)]
pub struct Notification {
    pub used: bool,
    pub read: bool,
    pub title: [u8; 24],
    pub title_len: usize,
    pub body: [u8; 48],
    pub body_len: usize,
    pub time_str: [u8; 8],
    pub time_len: usize,
}

impl Notification {
    pub const fn empty() -> Self {
        Self {
            used: false,
            read: false,
            title: [0; 24],
            title_len: 0,
            body: [0; 48],
            body_len: 0,
            time_str: [0; 8],
            time_len: 0,
        }
    }

    pub fn title_str(&self) -> &str {
        core::str::from_utf8(&self.title[..self.title_len]).unwrap_or("")
    }

    pub fn body_str(&self) -> &str {
        core::str::from_utf8(&self.body[..self.body_len]).unwrap_or("")
    }

    pub fn time_str(&self) -> &str {
        core::str::from_utf8(&self.time_str[..self.time_len]).unwrap_or("")
    }
}

struct NotifyStore {
    items: [Notification; MAX_NOTIFS],
    count: usize,
}

impl NotifyStore {
    const fn new() -> Self {
        Self {
            items: [Notification::empty(); MAX_NOTIFS],
            count: 0,
        }
    }
}

static STORE: Mutex<NotifyStore> = Mutex::new(NotifyStore::new());

fn format_now_hhmm(out: &mut [u8; 8]) -> usize {
    let mut b = super::StackBuf::<8>::new();
    if let Some((h, m, _)) = time::wall_hms() {
        let _ = write!(b, "{:02}:{:02}", h, m);
    } else {
        let s = time::seconds();
        let _ = write!(b, "{:02}:{:02}", (s / 3600) % 24, (s / 60) % 60);
    }
    let bytes = b.as_str().as_bytes();
    out[..bytes.len()].copy_from_slice(bytes);
    bytes.len()
}

/// Push a new notification to the top of the Notification Center (newest first).
pub fn push(title: &str, body: &str) {
    let mut item = Notification::empty();
    item.used = true;
    item.read = false;
    item.title_len = super::copy_utf8_prefix(title.trim(), &mut item.title);
    item.body_len = super::copy_utf8_prefix(body.trim(), &mut item.body);

    item.time_len = format_now_hhmm(&mut item.time_str);

    STORE.with(|st| {
        let limit = st.count.min(MAX_NOTIFS - 1);
        for i in (0..limit).rev() {
            st.items[i + 1] = st.items[i];
        }
        st.items[0] = item;
        if st.count < MAX_NOTIFS {
            st.count += 1;
        }
    });

    #[cfg(feature = "has-display")]
    crate::gui::mark_dirty();
}

pub fn clear_all() {
    STORE.with(|st| {
        for it in &mut st.items {
            *it = Notification::empty();
        }
        st.count = 0;
    });
    #[cfg(feature = "has-display")]
    crate::gui::mark_dirty();
}

/// Remove a single notification by index (e.g. swipe-left to dismiss in Notification Center).
pub fn remove_at(idx: usize) -> bool {
    let removed = STORE.with(|st| {
        if idx >= st.count {
            return false;
        }
        for i in idx..st.count - 1 {
            st.items[i] = st.items[i + 1];
        }
        st.items[st.count - 1] = Notification::empty();
        st.count -= 1;
        true
    });
    #[cfg(feature = "has-display")]
    if removed {
        crate::gui::mark_dirty();
    }
    removed
}

pub fn mark_all_read() {
    let changed = STORE.with(|st| {
        let mut any = false;
        for it in &mut st.items[..st.count] {
            if !it.read {
                it.read = true;
                any = true;
            }
        }
        any
    });
    #[cfg(feature = "has-display")]
    if changed {
        crate::gui::mark_dirty();
    }
    #[cfg(not(feature = "has-display"))]
    let _ = changed;
}

/// Mark a single notification as read by index. Returns `true` if its state changed from unread to read.
pub fn mark_read_at(idx: usize) -> bool {
    let changed = STORE.with(|st| {
        if idx >= st.count || st.items[idx].read {
            return false;
        }
        st.items[idx].read = true;
        true
    });
    #[cfg(feature = "has-display")]
    if changed {
        crate::gui::mark_dirty();
    }
    changed
}

/// Dismiss a single notification by numeric index (`"0"`, `"#0 ..."`) or matching `"Title. Body"` text.
pub fn dismiss(query: &str) -> bool {
    let q = query.trim();
    if q.is_empty() {
        return false;
    }
    if let Some(after_hash) = q.strip_prefix('#') {
        if let Ok(idx) = after_hash.split_whitespace().next().unwrap_or("").parse::<usize>() {
            return remove_at(idx);
        }
    } else if q.bytes().all(|b| b.is_ascii_digit()) {
        if let Ok(idx) = q.parse::<usize>() {
            return remove_at(idx);
        }
    }
    let idx_opt = STORE.with(|st| {
        for (idx, it) in st.items[..st.count].iter().enumerate() {
            let mut full = super::StackBuf::<80>::new();
            let _ = write!(full, "{}. {}", it.title_str(), it.body_str());
            let s = full.as_str();
            if s == q || s.starts_with(q) || (q.len() >= 3 && s.contains(q)) {
                return Some(idx);
            }
        }
        None
    });
    match idx_opt {
        Some(idx) => remove_at(idx),
        None => false,
    }
}

pub fn unread_count() -> usize {
    STORE.with(|st| st.items[..st.count].iter().filter(|it| it.used && !it.read).count())
}

pub fn snapshot() -> ([Notification; MAX_NOTIFS], usize) {
    STORE.with(|st| (st.items, st.count))
}

pub fn is_dnd() -> bool {
    crate::kernel::config::current().dnd_enabled != 0
}

pub fn toggle_dnd() -> bool {
    let next = !is_dnd();
    crate::kernel::config::set_dnd(next);
    #[cfg(feature = "has-display")]
    crate::gui::mark_dirty();
    next
}

/// Speak the latest notification out loud via ES8311 Formant TTS.
pub fn speak_latest() -> &'static str {
    let (items, count) = snapshot();
    if count == 0 {
        return "No notifications";
    }
    let title = items[0].title_str();
    let body = items[0].body_str();
    #[cfg(feature = "drv-audio-es8311")]
    {
        let mut msg = super::StackBuf::<80>::new();
        let _ = write!(msg, "{}. {}", title, body);
        let _ = crate::drivers::audio::speak_text(msg.as_str());
    }
    #[cfg(not(feature = "drv-audio-es8311"))]
    {
        let _ = (title, body);
    }
    "Spoke latest alert"
}

pub struct NotifyService;

impl OsService for NotifyService {
    fn name(&self) -> &'static str {
        "notify"
    }

    fn kind(&self) -> &'static str {
        "system"
    }

    fn detail(&self) -> &'static str {
        "OS Notification Center"
    }

    fn resolve_var(&self, tag: &str, out: &mut dyn Write) -> bool {
        match tag {
            "notif_count" => {
                let n = STORE.with(|st| st.count);
                let _ = write!(out, "{}", n);
                true
            }
            "notif_unread" => {
                let _ = write!(out, "{}", unread_count());
                true
            }
            "notif_latest" => {
                let (items, count) = snapshot();
                if count > 0 {
                    let _ = write!(out, "{}: {}", items[0].title_str(), items[0].body_str());
                } else {
                    let _ = out.write_str("No notifications");
                }
                true
            }
            "dnd_state" => {
                let _ = out.write_str(if is_dnd() { "On" } else { "Off" });
                true
            }
            _ => false,
        }
    }

    fn call(&self, cmd: &str) -> Option<&'static str> {
        if let Some(rest) = cmd.strip_prefix("push:") {
            let (raw_title, raw_body) = rest.split_once(':').unwrap_or(("Notice", rest));
            let mut tbuf = super::StackBuf::<32>::new();
            let mut bbuf = super::StackBuf::<64>::new();
            super::resolve_or_expand(raw_title, &mut tbuf);
            super::resolve_or_expand(raw_body, &mut bbuf);
            push(tbuf.as_str(), bbuf.as_str());
            return if is_dnd() { None } else { Some("Notification sent") };
        }
        if let Some(arg) = cmd.strip_prefix("dismiss:") {
            let key_or_lit = arg.trim();
            let mut buf = [0u8; app_vm::MAX_STR_LEN];
            let (is_key, target) = match app_vm::read_str(key_or_lit, &mut buf) {
                Some(n) => (true, core::str::from_utf8(&buf[..n]).unwrap_or("").trim()),
                None => (false, key_or_lit),
            };
            if dismiss(target) {
                if is_key {
                    app_vm::set_str(key_or_lit, "");
                }
                return Some("Notification dismissed");
            }
            return Some("Select an alert first");
        }
        match cmd {
            "mark_read" => {
                mark_all_read();
                Some("All alerts marked read")
            }
            "clear" => {
                clear_all();
                Some("Notifications cleared")
            }
            "dnd" => {
                let on = toggle_dnd();
                Some(if on { "Do Not Disturb ON" } else { "Do Not Disturb OFF" })
            }
            "open" => {
                #[cfg(feature = "has-display")]
                crate::gui::set_notif_shade(true);
                None
            }
            "speak" => Some(speak_latest()),
            _ => None,
        }
    }
}
