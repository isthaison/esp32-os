//! Per-app isolated state store and Mini-VM for ESP32-OS `.eapp` packages.
//!
//! Inspired by React Native's per-app JS state (`useState` + event handlers),
//! each running app owns up to [`MAX_STATE_VARS`] named integer state variables
//! and executes declarative `ON|<event>|<stmt>;<stmt>` handlers without
//! requiring a heavy JS engine in firmware.

use core::fmt::Write;

use crate::kernel::sync::Mutex;

pub const MAX_STATE_VARS: usize = 16;
pub const MAX_KEY_LEN: usize = 16;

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
}

impl AppVmState {
    const fn new() -> Self {
        Self {
            app_id: [0; 24],
            app_id_len: 0,
            entries: [StateEntry::empty(); MAX_STATE_VARS],
        }
    }

    fn clear(&mut self) {
        for e in &mut self.entries {
            *e = StateEntry::empty();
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
        for e in &mut self.entries {
            if e.used && e.key_str() == key {
                e.value = val;
                return;
            }
        }
        for e in &mut self.entries {
            if !e.used {
                e.used = true;
                e.key[..kb.len()].copy_from_slice(kb);
                e.key_len = kb.len();
                e.value = val;
                return;
            }
        }
    }
}

static VM: Mutex<AppVmState> = Mutex::new(AppVmState::new());

/// Initialize (or keep if already active) per-app state from `STATE|key=val` lines.
pub fn ensure_initialized(app_id: &str, script: &str) {
    VM.with(|vm| {
        let cur = core::str::from_utf8(&vm.app_id[..vm.app_id_len]).unwrap_or("");
        if cur == app_id {
            return;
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
                    let init = v.trim().parse::<i32>().unwrap_or(0);
                    vm.set(k.trim(), init);
                }
            }
        }
    });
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

/// Format a named state variable into `out`. Returns `true` if found.
pub fn resolve_var<W: Write>(key: &str, out: &mut W) -> bool {
    if let Some(v) = get_var(key) {
        let _ = write!(out, "{}", v);
        true
    } else {
        false
    }
}

/// Evaluate a simple arithmetic/boolean expression against app state:
/// supports literals (`42`, `-5`), variables (`shots`), `!var`, and `a+b`, `a-b`, `a*b`, `a/b`, `a%b`.
pub fn eval_expr(expr: &str) -> i32 {
    let e = expr.trim();
    if let Some(inner) = e.strip_prefix('!') {
        return if eval_atom(inner) == 0 { 1 } else { 0 };
    }
    // Check binary operators (skip index 0 so negative numbers like -5 parse as atoms)
    for (op_ch, op_fn) in [
        ('+', (|a: i32, b: i32| a.saturating_add(b)) as fn(i32, i32) -> i32),
        ('-', |a, b| a.saturating_sub(b)),
        ('*', |a, b| a.saturating_mul(b)),
        ('/', |a, b| if b == 0 { 0 } else { a / b }),
        ('%', |a, b| if b == 0 { 0 } else { a % b }),
    ] {
        if let Some(pos) = e[1..].find(op_ch) {
            let idx = pos + 1;
            let lhs = eval_atom(&e[..idx]);
            let rhs = eval_atom(&e[idx + 1..]);
            return op_fn(lhs, rhs);
        }
    }
    eval_atom(e)
}

fn eval_atom(token: &str) -> i32 {
    let t = token.trim();
    if let Ok(n) = t.parse::<i32>() {
        return n;
    }
    get_var(t).unwrap_or(0)
}

fn eval_cond(cond: &str) -> bool {
    let c = cond.trim();
    if let Some((l, r)) = c.split_once("==") {
        return eval_expr(l) == eval_expr(r);
    }
    if let Some((l, r)) = c.split_once("!=") {
        return eval_expr(l) != eval_expr(r);
    }
    if let Some((l, r)) = c.split_once(">=") {
        return eval_expr(l) >= eval_expr(r);
    }
    if let Some((l, r)) = c.split_once("<=") {
        return eval_expr(l) <= eval_expr(r);
    }
    if let Some((l, r)) = c.split_once('>') {
        return eval_expr(l) > eval_expr(r);
    }
    if let Some((l, r)) = c.split_once('<') {
        return eval_expr(l) < eval_expr(r);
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
            let val = eval_expr(expr);
            set_var(key.trim(), val);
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
