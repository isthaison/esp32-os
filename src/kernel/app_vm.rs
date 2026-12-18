//! Per-app isolated state store and Mini-VM for ESP32-OS `.eapp` packages.
//!
//! Inspired by React Native's per-app JS state (`useState` + event handlers),
//! each running app owns up to [`MAX_STATE_VARS`] named integer state variables
//! and executes declarative `ON|<event>|<stmt>;<stmt>` handlers without
//! requiring a heavy JS engine in firmware.

use core::fmt::Write;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use crate::kernel::sync::Mutex;

pub const MAX_STATE_VARS: usize = 16;
pub const MAX_KEY_LEN: usize = 16;
pub const MAX_STR_VARS: usize = 4;
pub const MAX_STR_LEN: usize = 64;
pub const MAX_MEMOS: usize = 8;
pub const MAX_EXPR_LEN: usize = 48;
pub const MAX_TIMERS: usize = 4;
pub const MAX_UNMOUNT_LEN: usize = 96;

static HAS_TIMERS: AtomicBool = AtomicBool::new(false);
static NEXT_TIMER_DUE_MS: AtomicU32 = AtomicU32::new(0);
static WATCHED_EFFECT_MASK: AtomicU32 = AtomicU32::new(0);

#[derive(Clone, Copy)]
struct MemoEntry {
    used: bool,
    valid: bool,
    key: [u8; MAX_KEY_LEN],
    key_len: usize,
    expr: [u8; MAX_EXPR_LEN],
    expr_len: usize,
    deps_mask: u32,
    cached_val: i32,
}

impl MemoEntry {
    const fn empty() -> Self {
        Self {
            used: false,
            valid: false,
            key: [0; MAX_KEY_LEN],
            key_len: 0,
            expr: [0; MAX_EXPR_LEN],
            expr_len: 0,
            deps_mask: 0,
            cached_val: 0,
        }
    }

    fn key_str(&self) -> &str {
        core::str::from_utf8(&self.key[..self.key_len]).unwrap_or("")
    }
}

#[derive(Clone, Copy)]
struct StrEntry {
    used: bool,
    key: [u8; MAX_KEY_LEN],
    key_len: usize,
    val: [u8; MAX_STR_LEN],
    val_len: usize,
}

impl StrEntry {
    const fn empty() -> Self {
        Self {
            used: false,
            key: [0; MAX_KEY_LEN],
            key_len: 0,
            val: [0; MAX_STR_LEN],
            val_len: 0,
        }
    }

    fn key_str(&self) -> &str {
        core::str::from_utf8(&self.key[..self.key_len]).unwrap_or("")
    }
}

#[derive(Clone, Copy)]
struct StateEntry {
    used: bool,
    key: [u8; MAX_KEY_LEN],
    key_len: usize,
    value: i32,
}

impl StateEntry {
    const fn empty() -> Self {
        Self {
            used: false,
            key: [0; MAX_KEY_LEN],
            key_len: 0,
            value: 0,
        }
    }

    fn key_str(&self) -> &str {
        core::str::from_utf8(&self.key[..self.key_len]).unwrap_or("")
    }
}

struct AppVmState {
    app_id: [u8; 24],
    app_id_len: usize,
    entries: [StateEntry; MAX_STATE_VARS],
    strs: [StrEntry; MAX_STR_VARS],
    memos: [MemoEntry; MAX_MEMOS],
    dirty_mask: u32,
    timer_last_ms: [u64; MAX_TIMERS],
    timer_intervals: [u64; MAX_TIMERS],
    timer_armed: [bool; MAX_TIMERS],
    timer_count: usize,
    unmount_stmts: [u8; MAX_UNMOUNT_LEN],
    unmount_len: usize,
    pending_unmount: [u8; MAX_UNMOUNT_LEN],
    pending_unmount_len: usize,
    mount_pending: bool,
}

impl AppVmState {
    const fn new() -> Self {
        Self {
            app_id: [0; 24],
            app_id_len: 0,
            entries: [StateEntry::empty(); MAX_STATE_VARS],
            strs: [StrEntry::empty(); MAX_STR_VARS],
            memos: [MemoEntry::empty(); MAX_MEMOS],
            dirty_mask: 0,
            timer_last_ms: [0; MAX_TIMERS],
            timer_intervals: [0; MAX_TIMERS],
            timer_armed: [false; MAX_TIMERS],
            timer_count: 0,
            unmount_stmts: [0; MAX_UNMOUNT_LEN],
            unmount_len: 0,
            pending_unmount: [0; MAX_UNMOUNT_LEN],
            pending_unmount_len: 0,
            mount_pending: false,
        }
    }

    fn clear(&mut self) {
        for e in &mut self.entries {
            *e = StateEntry::empty();
        }
        for s in &mut self.strs {
            *s = StrEntry::empty();
        }
        for m in &mut self.memos {
            *m = MemoEntry::empty();
        }
        self.dirty_mask = 0;
        self.timer_last_ms = [0; MAX_TIMERS];
        self.timer_intervals = [0; MAX_TIMERS];
        self.timer_armed = [false; MAX_TIMERS];
        self.timer_count = 0;
        self.unmount_len = 0;
        HAS_TIMERS.store(false, Ordering::Relaxed);
        NEXT_TIMER_DUE_MS.store(0, Ordering::Relaxed);
        WATCHED_EFFECT_MASK.store(0, Ordering::Relaxed);
    }

    fn mark_dirty_bit(&mut self, bit: u32) {
        self.dirty_mask |= bit;
        for m in &mut self.memos {
            if m.used && (m.deps_mask & bit) != 0 {
                m.valid = false;
            }
        }
    }

    fn bit_for_key(&self, key: &str) -> u32 {
        for (idx, e) in self.entries.iter().enumerate() {
            if e.used && e.key_str() == key {
                return 1u32 << idx;
            }
        }
        for (idx, s) in self.strs.iter().enumerate() {
            if s.used && s.key_str() == key {
                return 1u32 << (MAX_STATE_VARS + idx);
            }
        }
        0
    }

    fn mask_for_deps(&self, deps: &str) -> u32 {
        let d = deps.trim();
        if d == "*" {
            return u32::MAX;
        }
        if d.is_empty() || d == "mount" || d == "unmount" {
            return 0;
        }
        let mut mask = 0u32;
        for dep in d.split(',') {
            let dep = dep.trim();
            if !dep.is_empty() {
                mask |= self.bit_for_key(dep);
            }
        }
        mask
    }

    fn compute_memo_deps(&mut self) {
        // Pass 1: direct state/string identifier dependencies in each memo expression.
        let mut masks = [0u32; MAX_MEMOS];
        for (mi, m) in self.memos.iter().enumerate() {
            if !m.used {
                continue;
            }
            let expr = core::str::from_utf8(&m.expr[..m.expr_len]).unwrap_or("");
            let mut mask = 0u32;
            for tok in expr.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')) {
                if !tok.is_empty() {
                    mask |= self.bit_for_key(tok);
                }
            }
            masks[mi] = mask;
        }
        // Pass 2: propagate transitive dependencies when memo B references memo A.
        for mi in 0..MAX_MEMOS {
            if !self.memos[mi].used {
                continue;
            }
            let expr = core::str::from_utf8(&self.memos[mi].expr[..self.memos[mi].expr_len]).unwrap_or("");
            let mut extra = 0u32;
            for tok in expr.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')) {
                if !tok.is_empty() {
                    for (mj, other) in self.memos.iter().enumerate() {
                        if mj != mi && other.used && other.key_str() == tok {
                            extra |= masks[mj];
                        }
                    }
                }
            }
            self.memos[mi].deps_mask = masks[mi] | extra;
            self.memos[mi].valid = false;
        }
    }

    fn update_next_timer_due(&self, now_ms: u64) {
        if self.timer_count == 0 {
            NEXT_TIMER_DUE_MS.store(0, Ordering::Relaxed);
            return;
        }
        let mut min_due = u64::MAX;
        for i in 0..self.timer_count {
            let due = if self.timer_armed[i] {
                self.timer_last_ms[i].saturating_add(self.timer_intervals[i])
            } else {
                now_ms
            };
            if due < min_due {
                min_due = due;
            }
        }
        let due32 = (min_due as u32).max(1);
        NEXT_TIMER_DUE_MS.store(due32, Ordering::Relaxed);
    }

    fn set_memo(&mut self, key: &str, expr: &str) {
        let kb = key.as_bytes();
        let eb = expr.as_bytes();
        if kb.is_empty() || kb.len() > MAX_KEY_LEN || eb.is_empty() || eb.len() > MAX_EXPR_LEN {
            return;
        }
        for m in &mut self.memos {
            if m.used && m.key_str() == key {
                m.expr[..eb.len()].copy_from_slice(eb);
                m.expr_len = eb.len();
                m.valid = false;
                return;
            }
        }
        for m in &mut self.memos {
            if !m.used {
                m.used = true;
                m.valid = false;
                m.key[..kb.len()].copy_from_slice(kb);
                m.key_len = kb.len();
                m.expr[..eb.len()].copy_from_slice(eb);
                m.expr_len = eb.len();
                return;
            }
        }
    }

    fn set_str(&mut self, key: &str, text: &str) {
        let kb = key.as_bytes();
        if kb.is_empty() || kb.len() > MAX_KEY_LEN {
            return;
        }
        let mut tn = text.len().min(MAX_STR_LEN);
        while tn > 0 && !text.is_char_boundary(tn) {
            tn -= 1;
        }
        let tb = &text.as_bytes()[..tn];
        for (idx, s) in self.strs.iter_mut().enumerate() {
            if s.used && s.key_str() == key {
                if s.val_len != tn || &s.val[..tn] != tb {
                    s.val[..tn].copy_from_slice(tb);
                    s.val_len = tn;
                    self.mark_dirty_bit(1u32 << (MAX_STATE_VARS + idx));
                }
                return;
            }
        }
        for (idx, s) in self.strs.iter_mut().enumerate() {
            if !s.used {
                s.used = true;
                s.key[..kb.len()].copy_from_slice(kb);
                s.key_len = kb.len();
                s.val[..tn].copy_from_slice(tb);
                s.val_len = tn;
                self.mark_dirty_bit(1u32 << (MAX_STATE_VARS + idx));
                return;
            }
        }
    }

    fn push_str_char(&mut self, key: &str, ch: u8) {
        let kb = key.as_bytes();
        if kb.is_empty() || kb.len() > MAX_KEY_LEN {
            return;
        }
        for (idx, s) in self.strs.iter_mut().enumerate() {
            if s.used && s.key_str() == key {
                if s.val_len < MAX_STR_LEN {
                    s.val[s.val_len] = ch;
                    s.val_len += 1;
                    self.mark_dirty_bit(1u32 << (MAX_STATE_VARS + idx));
                }
                return;
            }
        }
        for (idx, s) in self.strs.iter_mut().enumerate() {
            if !s.used {
                s.used = true;
                s.key[..kb.len()].copy_from_slice(kb);
                s.key_len = kb.len();
                s.val[0] = ch;
                s.val_len = 1;
                self.mark_dirty_bit(1u32 << (MAX_STATE_VARS + idx));
                return;
            }
        }
    }

    fn pop_str_char(&mut self, key: &str) {
        for (idx, s) in self.strs.iter_mut().enumerate() {
            if s.used && s.key_str() == key {
                if s.val_len > 0 {
                    // Step past any UTF-8 continuation bytes so backspace pops one full code point.
                    while s.val_len > 0 && (s.val[s.val_len - 1] & 0xC0) == 0x80 {
                        s.val_len -= 1;
                    }
                    if s.val_len > 0 {
                        s.val_len -= 1;
                    }
                    self.mark_dirty_bit(1u32 << (MAX_STATE_VARS + idx));
                }
                return;
            }
        }
    }

    fn get(&self, key: &str) -> Option<i32> {
        for e in &self.entries {
            if e.used && e.key_str() == key {
                return Some(e.value);
            }
        }
        None
    }

    fn set(&mut self, key: &str, val: i32) {
        let kb = key.as_bytes();
        if kb.is_empty() || kb.len() > MAX_KEY_LEN {
            return;
        }
        for (idx, e) in self.entries.iter_mut().enumerate() {
            if e.used && e.key_str() == key {
                if e.value != val {
                    e.value = val;
                    self.mark_dirty_bit(1u32 << idx);
                }
                return;
            }
        }
        for (idx, e) in self.entries.iter_mut().enumerate() {
            if !e.used {
                e.used = true;
                e.key[..kb.len()].copy_from_slice(kb);
                e.key_len = kb.len();
                e.value = val;
                self.mark_dirty_bit(1u32 << idx);
                return;
            }
        }
    }
}

static VM: Mutex<AppVmState> = Mutex::new(AppVmState::new());

/// Initialize (or keep if already active) per-app state from `STATE|`, `MEMO|`, `TIMER|`, and `EFFECT|` lines.
/// Preserves the previous app's `EFFECT|unmount|...` in `pending_unmount` and sets `mount_pending = true`
/// so `fabric.rs` executes lifecycle hooks cleanly on the first frame.
pub fn ensure_initialized(app_id: &str, script: &str) {
    VM.with(|vm| {
        let cur = core::str::from_utf8(&vm.app_id[..vm.app_id_len]).unwrap_or("");
        if cur == app_id {
            return;
        }
        let prev_len = vm.unmount_len.min(MAX_UNMOUNT_LEN);
        if prev_len > 0 {
            let mut tmp = [0u8; MAX_UNMOUNT_LEN];
            tmp[..prev_len].copy_from_slice(&vm.unmount_stmts[..prev_len]);
            vm.pending_unmount[..prev_len].copy_from_slice(&tmp[..prev_len]);
            vm.pending_unmount_len = prev_len;
        }
        vm.clear();
        let b = app_id.as_bytes();
        let n = b.len().min(vm.app_id.len());
        vm.app_id[..n].copy_from_slice(&b[..n]);
        vm.app_id_len = n;
        // Pre-seed legacy var0..var3 slots for compatibility with EspPkg v1 scripts
        vm.set("var0", 0);
        vm.set("var1", 0);
        for line in script.lines() {
            let line = line.trim();
            if let Some(rest) = line.strip_prefix("STATE|") {
                if let Some((k, v)) = rest.split_once('=') {
                    let v_trim = v.trim();
                    if let Ok(init) = v_trim.parse::<i32>() {
                        vm.set(k.trim(), init);
                    } else {
                        vm.set_str(k.trim(), v_trim.trim_matches('"'));
                    }
                }
            } else if let Some(rest) = line.strip_prefix("MEMO|") {
                if let Some((k, expr)) = rest.split_once('=') {
                    vm.set_memo(k.trim(), expr.trim());
                }
            } else if let Some(rest) = line.strip_prefix("TIMER|") {
                if vm.timer_count < MAX_TIMERS {
                    let ms = rest
                        .split('|')
                        .next()
                        .and_then(|s| s.trim().parse::<u64>().ok())
                        .unwrap_or(1000)
                        .max(50);
                    vm.timer_intervals[vm.timer_count] = ms;
                    vm.timer_count += 1;
                }
            } else if let Some(body) = line.strip_prefix("EFFECT|unmount|") {
                let bb = body.trim().as_bytes();
                let bn = bb.len().min(MAX_UNMOUNT_LEN);
                vm.unmount_stmts[..bn].copy_from_slice(&bb[..bn]);
                vm.unmount_len = bn;
            }
        }
        // Resolve memo dependency bitmasks & watched EFFECT bitmask now that all STATE slots exist.
        vm.compute_memo_deps();
        let mut watched_effects = 0u32;
        for line in script.lines() {
            let line = line.trim();
            if let Some(rest) = line.strip_prefix("EFFECT|") {
                if let Some((deps, _)) = rest.split_once('|') {
                    watched_effects |= vm.mask_for_deps(deps);
                }
            }
        }
        vm.dirty_mask = 0;
        vm.mount_pending = true;
        HAS_TIMERS.store(vm.timer_count > 0, Ordering::Relaxed);
        NEXT_TIMER_DUE_MS.store(0, Ordering::Relaxed);
        WATCHED_EFFECT_MASK.store(watched_effects, Ordering::Relaxed);
    })
}

/// Take pending app lifecycle transitions: returns `(prev_unmount_len, mount_pending)`.
pub fn take_lifecycle(unmount_out: &mut [u8; MAX_UNMOUNT_LEN]) -> (usize, bool) {
    VM.with(|vm| {
        let ulen = vm.pending_unmount_len.min(MAX_UNMOUNT_LEN);
        if ulen > 0 {
            unmount_out[..ulen].copy_from_slice(&vm.pending_unmount[..ulen]);
            vm.pending_unmount_len = 0;
        }
        let mounted = vm.mount_pending;
        vm.mount_pending = false;
        (ulen, mounted)
    })
}

/// Force re-initialization on relaunching the same app while preserving its `EFFECT|unmount|...` hook.
pub fn prepare_relaunch() {
    VM.with(|vm| {
        vm.app_id_len = 0;
    });
}

/// Lock-free O(1) check whether any active app timer is currently due at `now_ms`.
/// Avoids heap allocations, mutex locks, and script scans on 95%+ of idle GUI ticks.
pub fn has_due_timer(now_ms: u64) -> bool {
    if !HAS_TIMERS.load(Ordering::Relaxed) {
        return false;
    }
    let due = NEXT_TIMER_DUE_MS.load(Ordering::Relaxed);
    if due == 0 {
        return true; // Not armed yet — let first tick arm timers
    }
    ((now_ms as u32).wrapping_sub(due) as i32) >= 0
}

/// Lock-free O(1) bitmask of state slots watched by any reactive `EFFECT|` hook.
pub fn watched_effect_mask() -> u32 {
    WATCHED_EFFECT_MASK.load(Ordering::Relaxed)
}

/// Check if timer slot `idx` is due to fire at `now_ms` for `interval_ms`, updating `NEXT_TIMER_DUE_MS`.
pub fn check_timer(idx: usize, now_ms: u64, interval_ms: u64) -> bool {
    if idx >= MAX_TIMERS {
        return false;
    }
    let period = interval_ms.max(50);
    VM.with(|vm| {
        vm.timer_intervals[idx] = period;
        if idx >= vm.timer_count {
            vm.timer_count = idx + 1;
        }
        let fired = if !vm.timer_armed[idx] {
            vm.timer_armed[idx] = true;
            vm.timer_last_ms[idx] = now_ms;
            false
        } else if now_ms.saturating_sub(vm.timer_last_ms[idx]) >= period {
            vm.timer_last_ms[idx] = now_ms;
            true
        } else {
            false
        };
        vm.update_next_timer_due(now_ms);
        fired
    })
}

/// Atomically read and clear the bitmask of state variables modified since the last check.
pub fn take_dirty_mask() -> u32 {
    VM.with(|vm| {
        let m = vm.dirty_mask;
        vm.dirty_mask = 0;
        m
    })
}

/// Return `true` if `deps` (e.g. `"count,armed"` or `"*"`) intersects `dirty_mask`.
pub fn deps_match_mask(deps: &str, dirty_mask: u32) -> bool {
    if dirty_mask == 0 {
        return false;
    }
    let d = deps.trim();
    if d == "*" {
        return true;
    }
    if d.is_empty() || d == "mount" || d == "unmount" {
        return false;
    }
    VM.with(|vm| (vm.mask_for_deps(d) & dirty_mask) != 0)
}

/// Evaluate a `useMemo` key with O(1) cached value lookup; recomputes only when invalidated by a dependency change.
fn eval_memo_cached(key: &str, depth: u8) -> Option<i32> {
    let mut ebuf = [0u8; MAX_EXPR_LEN];
    enum Lookup {
        Hit(i32),
        Miss(usize),
        NotFound,
    }
    let lookup = VM.with(|vm| {
        for m in &vm.memos {
            if m.used && m.key_str() == key {
                if m.valid {
                    return Lookup::Hit(m.cached_val);
                }
                let n = m.expr_len.min(MAX_EXPR_LEN);
                ebuf[..n].copy_from_slice(&m.expr[..n]);
                return Lookup::Miss(n);
            }
        }
        Lookup::NotFound
    });
    match lookup {
        Lookup::Hit(v) => Some(v),
        Lookup::NotFound => None,
        Lookup::Miss(en) => {
            let expr = core::str::from_utf8(&ebuf[..en]).unwrap_or("");
            let val = eval_expr_depth(expr, depth + 1);
            VM.with(|vm| {
                for m in &mut vm.memos {
                    if m.used && m.key_str() == key {
                        m.cached_val = val;
                        m.valid = true;
                        break;
                    }
                }
            });
            Some(val)
        }
    }
}

/// Reset VM state (e.g., when switching apps).
#[allow(dead_code)]
pub fn reset() {
    VM.with(|vm| {
        vm.app_id_len = 0;
        vm.clear();
    });
}

/// Read a named state variable (returns `None` if not defined).
pub fn get_var(key: &str) -> Option<i32> {
    VM.with(|vm| vm.get(key))
}

/// Set a named state variable.
pub fn set_var(key: &str, val: i32) {
    VM.with(|vm| vm.set(key, val));
}

/// Read a named string state variable into `buf`, returning its byte length.
pub fn read_str(key: &str, buf: &mut [u8; MAX_STR_LEN]) -> Option<usize> {
    VM.with(|vm| {
        for s in &vm.strs {
            if s.used && s.key_str() == key {
                let n = s.val_len.min(MAX_STR_LEN);
                buf[..n].copy_from_slice(&s.val[..n]);
                return Some(n);
            }
        }
        None
    })
}

/// Set a named string state variable.
pub fn set_str(key: &str, text: &str) {
    VM.with(|vm| vm.set_str(key, text));
}

/// Append one ASCII byte to a named string state variable.
pub fn push_str_char(key: &str, ch: u8) {
    VM.with(|vm| vm.push_str_char(key, ch));
}

/// Delete the last byte from a named string state variable.
pub fn pop_str_char(key: &str) {
    VM.with(|vm| vm.pop_str_char(key));
}

/// Format a named state or `useMemo` variable (integer or string) into `out`. Returns `true` if found.
pub fn resolve_var<W: Write>(key: &str, out: &mut W) -> bool {
    if let Some(v) = get_var(key) {
        let _ = write!(out, "{}", v);
        return true;
    }
    let mut buf = [0u8; MAX_STR_LEN];
    if let Some(n) = read_str(key, &mut buf) {
        let s = core::str::from_utf8(&buf[..n]).unwrap_or("");
        let _ = out.write_str(s);
        return true;
    }
    if let Some(val) = eval_memo_cached(key, 0) {
        let _ = write!(out, "{}", val);
        return true;
    }
    false
}

/// Evaluate a simple arithmetic/boolean expression against app state:
/// supports literals (`42`, `-5`), variables (`shots`), `useMemo` keys, `!var`, and `a+b`, `a-b`, `a*b`, `a/b`, `a%b`.
pub fn eval_expr(expr: &str) -> i32 {
    eval_expr_depth(expr, 0)
}

/// Strip balanced outer parentheses (e.g. `((a + b))` -> `a + b`), preserving `(a) || (b)`.
fn strip_outer_parens(mut s: &str) -> &str {
    loop {
        let t = s.trim();
        if !(t.starts_with('(') && t.ends_with(')') && t.len() >= 2) {
            return t;
        }
        let b = t.as_bytes();
        let mut pdepth = 0i32;
        let mut quote: Option<u8> = None;
        let mut wraps_all = true;
        for (i, &c) in b.iter().enumerate() {
            if let Some(q) = quote {
                if c == q {
                    quote = None;
                }
                continue;
            }
            if c == b'"' || c == b'\'' {
                quote = Some(c);
            } else if c == b'(' {
                pdepth += 1;
            } else if c == b')' {
                pdepth -= 1;
                if pdepth == 0 && i + 1 < b.len() {
                    wraps_all = false;
                    break;
                }
            }
        }
        if wraps_all && pdepth == 0 {
            s = &t[1..t.len() - 1];
        } else {
            return t;
        }
    }
}

/// Find the first top-level occurrence of `op` outside `(...)` parentheses and string quotes.
fn split_top_level_op<'a>(s: &'a str, op: &str) -> Option<(&'a str, &'a str)> {
    let b = s.as_bytes();
    let ob = op.as_bytes();
    if ob.is_empty() || b.len() < ob.len() {
        return None;
    }
    let mut pdepth = 0i32;
    let mut quote: Option<u8> = None;
    let mut i = 0usize;
    while i + ob.len() <= b.len() {
        let c = b[i];
        if let Some(q) = quote {
            if c == q {
                quote = None;
            }
            i += 1;
            continue;
        }
        if c == b'"' || c == b'\'' {
            quote = Some(c);
            i += 1;
            continue;
        }
        if c == b'(' {
            pdepth += 1;
            i += 1;
            continue;
        }
        if c == b')' {
            pdepth -= 1;
            i += 1;
            continue;
        }
        if pdepth == 0 && &b[i..i + ob.len()] == ob {
            return Some((&s[..i], &s[i + ob.len()..]));
        }
        i += 1;
    }
    None
}

/// Split a top-level `cond ? then_expr : else_expr` ternary outside `(...)` and quotes.
pub(crate) fn split_top_level_ternary(s: &str) -> Option<(&str, &str, &str)> {
    let b = s.as_bytes();
    let mut pdepth = 0i32;
    let mut quote: Option<u8> = None;
    let mut q_pos: Option<usize> = None;
    let mut nested_q = 0usize;
    for (i, &c) in b.iter().enumerate() {
        if let Some(q) = quote {
            if c == q {
                quote = None;
            }
            continue;
        }
        match c {
            b'"' | b'\'' => quote = Some(c),
            b'(' => pdepth += 1,
            b')' => pdepth = (pdepth - 1).max(0),
            b'?' if pdepth == 0 => {
                if q_pos.is_none() {
                    q_pos = Some(i);
                } else {
                    nested_q += 1;
                }
            }
            b':' if pdepth == 0 && q_pos.is_some() => {
                if nested_q > 0 {
                    nested_q -= 1;
                } else {
                    let qp = q_pos?;
                    return Some((&s[..qp], &s[qp + 1..i], &s[i + 1..]));
                }
            }
            _ => {}
        }
    }
    None
}

fn eval_expr_depth(expr: &str, depth: u8) -> i32 {
    if depth > 12 {
        return 0;
    }
    let e = strip_outer_parens(expr);
    if e.is_empty() {
        return 0;
    }
    // Lowest precedence: inline ternary `cond ? then_expr : else_expr`
    if let Some((cond, t_br, f_br)) = split_top_level_ternary(e) {
        return if eval_cond(cond) {
            eval_expr_depth(t_br, depth + 1)
        } else {
            eval_expr_depth(f_br, depth + 1)
        };
    }
    // Pass 1: lowest-precedence `+` / `-` scanned right-to-left for left-associativity
    let bytes = e.as_bytes();
    let mut pdepth = 0i32;
    let mut i = bytes.len();
    while i > 0 {
        i -= 1;
        let b = bytes[i];
        if b == b')' {
            pdepth += 1;
            continue;
        }
        if b == b'(' {
            pdepth -= 1;
            continue;
        }
        if pdepth == 0 && i > 0 && (b == b'+' || b == b'-') {
            // Skip unary sign immediately following another operator (e.g. `2*-5`)
            let prev = bytes[..i].iter().rev().find(|c| !c.is_ascii_whitespace()).copied();
            if matches!(prev, None | Some(b'+') | Some(b'-') | Some(b'*') | Some(b'/') | Some(b'%') | Some(b'(')) {
                continue;
            }
            let lhs = eval_expr_depth(&e[..i], depth + 1);
            let rhs = eval_expr_depth(&e[i + 1..], depth + 1);
            return if b == b'+' { lhs.saturating_add(rhs) } else { lhs.saturating_sub(rhs) };
        }
    }
    // Pass 2: higher-precedence `*` / `/` / `%` scanned right-to-left for left-associativity
    pdepth = 0;
    i = bytes.len();
    while i > 0 {
        i -= 1;
        let b = bytes[i];
        if b == b')' {
            pdepth += 1;
            continue;
        }
        if b == b'(' {
            pdepth -= 1;
            continue;
        }
        if pdepth == 0 && i > 0 && (b == b'*' || b == b'/' || b == b'%') {
            let lhs = eval_expr_depth(&e[..i], depth + 1);
            let rhs = eval_expr_depth(&e[i + 1..], depth + 1);
            return match b {
                b'*' => lhs.saturating_mul(rhs),
                b'/' => if rhs == 0 { 0 } else { lhs.saturating_div(rhs) },
                _ => if rhs == 0 || (lhs == i32::MIN && rhs == -1) { 0 } else { lhs % rhs },
            };
        }
    }
    if let Some(inner) = e.strip_prefix('!') {
        return if eval_expr_depth(inner, depth + 1) == 0 { 1 } else { 0 };
    }
    if let Some(inner) = e.strip_prefix('-') {
        return eval_expr_depth(inner, depth + 1).saturating_neg();
    }
    if let Some(inner) = e.strip_prefix('+') {
        return eval_expr_depth(inner, depth + 1);
    }
    eval_atom_depth(e, depth)
}

fn eval_atom_depth(token: &str, depth: u8) -> i32 {
    let t = token.trim();
    if t == "true" {
        return 1;
    }
    if t == "false" {
        return 0;
    }
    if let Ok(n) = t.parse::<i32>() {
        return n;
    }
    if let Some(v) = get_var(t) {
        return v;
    }
    let mut sbuf = [0u8; MAX_STR_LEN];
    if let Some(n) = read_str(t, &mut sbuf) {
        return if n > 0 { 1 } else { 0 };
    }
    if depth < 4 {
        if let Some(val) = eval_memo_cached(t, depth) {
            return val;
        }
    }
    0
}

fn eval_str_operand<'a>(tok: &'a str, buf: &'a mut [u8; MAX_STR_LEN]) -> Option<&'a str> {
    let t = tok.trim();
    if (t.starts_with('"') && t.ends_with('"') && t.len() >= 2)
        || (t.starts_with('\'') && t.ends_with('\'') && t.len() >= 2)
    {
        return Some(&t[1..t.len() - 1]);
    }
    if let Some(n) = read_str(t, buf) {
        return Some(core::str::from_utf8(&buf[..n]).unwrap_or(""));
    }
    None
}

fn eval_eq(l: &str, r: &str) -> bool {
    let mut lb = [0u8; MAX_STR_LEN];
    let mut rb = [0u8; MAX_STR_LEN];
    let ls = eval_str_operand(l, &mut lb);
    let rs = eval_str_operand(r, &mut rb);
    if ls.is_some() || rs.is_some() {
        return ls.unwrap_or("") == rs.unwrap_or("");
    }
    eval_expr(l) == eval_expr(r)
}

/// Return `true` when `expr` contains arithmetic/unary ops and every identifier is a known state var, memo, or boolean literal.
pub(crate) fn is_numeric_expr(expr: &str) -> bool {
    let s = expr.trim();
    if s.is_empty() || !s.bytes().any(|b| matches!(b, b'+' | b'-' | b'*' | b'/' | b'%' | b'!')) {
        return false;
    }
    VM.with(|vm| {
        s.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
            .filter(|tok| !tok.is_empty())
            .all(|tok| {
                tok == "true"
                    || tok == "false"
                    || tok.bytes().all(|b| b.is_ascii_digit())
                    || vm.get(tok).is_some()
                    || vm.memos.iter().any(|m| m.used && m.key_str() == tok)
            })
    })
}

/// Evaluate a boolean condition against per-app VM state (supports `||`, `&&`, `!`,
/// `==`, `!=`, `>=`, `<=`, `>`, `<`, string equality, parenthesized groups, and truthiness).
pub fn eval_cond(cond: &str) -> bool {
    let c = strip_outer_parens(cond);
    if let Some((l, r)) = split_top_level_op(c, "||") {
        return eval_cond(l) || eval_cond(r);
    }
    if let Some((l, r)) = split_top_level_op(c, "&&") {
        return eval_cond(l) && eval_cond(r);
    }
    if let Some((l, r)) = split_top_level_op(c, "==") {
        return eval_eq(l, r);
    }
    if let Some((l, r)) = split_top_level_op(c, "!=") {
        return !eval_eq(l, r);
    }
    if let Some((l, r)) = split_top_level_op(c, ">=") {
        return eval_expr(l) >= eval_expr(r);
    }
    if let Some((l, r)) = split_top_level_op(c, "<=") {
        return eval_expr(l) <= eval_expr(r);
    }
    if let Some((l, r)) = split_top_level_op(c, ">") {
        return eval_expr(l) > eval_expr(r);
    }
    if let Some((l, r)) = split_top_level_op(c, "<") {
        return eval_expr(l) < eval_expr(r);
    }
    if let Some(inner) = c.strip_prefix('!') {
        return !eval_cond(inner);
    }
    eval_expr(c) != 0
}

/// Outcome of executing one Mini-VM statement.
pub enum VmEffect<'a> {
    Handled,
    Toast(&'a str),
    CallNative(&'a str),
    GoHome,
}

/// Execute a single Mini-VM statement (`set`, `inc`, `dec`, `toggle`, `if ... then ...`, `call`, `toast:`, `home`).
pub fn exec_stmt<'a>(stmt: &'a str) -> VmEffect<'a> {
    let s = stmt.trim();
    if s.is_empty() {
        return VmEffect::Handled;
    }
    if s == "home" {
        return VmEffect::GoHome;
    }
    if let Some(msg) = s.strip_prefix("toast:") {
        return VmEffect::Toast(msg);
    }
    if let Some(rest) = s.strip_prefix("if ") {
        if let Some((cond, body)) = rest.split_once(" then ") {
            if eval_cond(cond) {
                return exec_stmt(body);
            }
            return VmEffect::Handled;
        }
    }
    if let Some(rest) = s.strip_prefix("set ") {
        if let Some((key, expr)) = rest.split_once('=') {
            let k = key.trim();
            let e = expr.trim();
            if (e.starts_with('"') && e.ends_with('"') && e.len() >= 2)
                || (e.starts_with('\'') && e.ends_with('\'') && e.len() >= 2)
            {
                set_str(k, &e[1..e.len() - 1]);
                return VmEffect::Handled;
            }
            let mut sbuf = [0u8; MAX_STR_LEN];
            if let Some(n) = read_str(e, &mut sbuf) {
                let src = core::str::from_utf8(&sbuf[..n]).unwrap_or("");
                set_str(k, src);
                return VmEffect::Handled;
            }
            let val = eval_expr(e);
            set_var(k, val);
            return VmEffect::Handled;
        }
        if let Some((key, expr)) = rest.split_once(' ') {
            let val = eval_expr(expr);
            set_var(key.trim(), val);
            return VmEffect::Handled;
        }
    }
    if let Some(key) = s.strip_prefix("inc ") {
        let k = key.trim();
        let cur = get_var(k).unwrap_or(0);
        set_var(k, cur.saturating_add(1));
        return VmEffect::Handled;
    }
    if let Some(key) = s.strip_prefix("dec ") {
        let k = key.trim();
        let cur = get_var(k).unwrap_or(0);
        set_var(k, cur.saturating_sub(1));
        return VmEffect::Handled;
    }
    if let Some(key) = s.strip_prefix("toggle ") {
        let k = key.trim();
        let cur = get_var(k).unwrap_or(0);
        set_var(k, if cur == 0 { 1 } else { 0 });
        return VmEffect::Handled;
    }
    if let Some(target) = s.strip_prefix("call ") {
        return VmEffect::CallNative(target.trim());
    }
    // Legacy EspPkg v1 short actions
    match s {
        "inc0" => {
            let cur = get_var("var0").unwrap_or(0);
            set_var("var0", cur.saturating_add(1));
            VmEffect::Handled
        }
        "dec0" => {
            let cur = get_var("var0").unwrap_or(0);
            set_var("var0", cur.saturating_sub(1));
            VmEffect::Handled
        }
        "reset0" => {
            set_var("var0", 0);
            VmEffect::Handled
        }
        "inc1" => {
            let cur = get_var("var1").unwrap_or(0);
            set_var("var1", cur.saturating_add(1));
            VmEffect::Handled
        }
        "dec1" => {
            let cur = get_var("var1").unwrap_or(0);
            set_var("var1", cur.saturating_sub(1));
            VmEffect::Handled
        }
        "toggle0" => {
            let cur = get_var("var0").unwrap_or(0);
            set_var("var0", if cur == 0 { 1 } else { 0 });
            VmEffect::Handled
        }
        "toggle1" => {
            let cur = get_var("var1").unwrap_or(0);
            set_var("var1", if cur == 0 { 1 } else { 0 });
            VmEffect::Handled
        }
        _ => VmEffect::CallNative(s),
    }
}
