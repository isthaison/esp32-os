//! Per-app isolated state store and Mini-VM for ESP32-OS `.eapp` packages.
//!
//! Inspired by React Native's per-app JS state (`useState` + event handlers),
//! each running app owns up to [`MAX_STATE_VARS`] named integer state variables
//! and executes declarative `ON|<event>|<stmt>;<stmt>` handlers without
//! requiring a heavy JS engine in firmware.

use core::fmt::Write;
use core::sync::atomic::{AtomicBool, Ordering};

use crate::kernel::sync::Mutex;

pub const MAX_STATE_VARS: usize = 16;
pub const MAX_KEY_LEN: usize = 16;
pub const MAX_STR_VARS: usize = 4;
pub const MAX_STR_LEN: usize = 64;
pub const MAX_MEMOS: usize = 8;
pub const MAX_EXPR_LEN: usize = 48;
pub const MAX_TIMERS: usize = 4;

static HAS_TIMERS: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Copy)]
struct MemoEntry {
    used: bool,
    key: [u8; MAX_KEY_LEN],
    key_len: usize,
    expr: [u8; MAX_EXPR_LEN],
    expr_len: usize,
}

impl MemoEntry {
    const fn empty() -> Self {
        Self {
            used: false,
            key: [0; MAX_KEY_LEN],
            key_len: 0,
            expr: [0; MAX_EXPR_LEN],
            expr_len: 0,
        }
    }

    fn key_str(&self) -> &str {
        core::str::from_utf8(&self.key[..self.key_len]).unwrap_or("")
    }

    fn expr_str(&self) -> &str {
        core::str::from_utf8(&self.expr[..self.expr_len]).unwrap_or("")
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

    fn val_str(&self) -> &str {
        core::str::from_utf8(&self.val[..self.val_len]).unwrap_or("")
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
    timer_armed: [bool; MAX_TIMERS],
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
            timer_armed: [false; MAX_TIMERS],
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
        self.timer_armed = [false; MAX_TIMERS];
        HAS_TIMERS.store(false, Ordering::Relaxed);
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
                return;
            }
        }
        for m in &mut self.memos {
            if !m.used {
                m.used = true;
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
        let tb = text.as_bytes();
        let tn = tb.len().min(MAX_STR_LEN);
        for (idx, s) in self.strs.iter_mut().enumerate() {
            if s.used && s.key_str() == key {
                if s.val_len != tn || &s.val[..tn] != &tb[..tn] {
                    s.val[..tn].copy_from_slice(&tb[..tn]);
                    s.val_len = tn;
                    self.dirty_mask |= 1u32 << (MAX_STATE_VARS + idx);
                }
                return;
            }
        }
        for (idx, s) in self.strs.iter_mut().enumerate() {
            if !s.used {
                s.used = true;
                s.key[..kb.len()].copy_from_slice(kb);
                s.key_len = kb.len();
                s.val[..tn].copy_from_slice(&tb[..tn]);
                s.val_len = tn;
                self.dirty_mask |= 1u32 << (MAX_STATE_VARS + idx);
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
                    self.dirty_mask |= 1u32 << (MAX_STATE_VARS + idx);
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
                self.dirty_mask |= 1u32 << (MAX_STATE_VARS + idx);
                return;
            }
        }
    }

    fn pop_str_char(&mut self, key: &str) {
        for (idx, s) in self.strs.iter_mut().enumerate() {
            if s.used && s.key_str() == key {
                if s.val_len > 0 {
                    s.val_len -= 1;
                    self.dirty_mask |= 1u32 << (MAX_STATE_VARS + idx);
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
                    self.dirty_mask |= 1u32 << idx;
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
                self.dirty_mask |= 1u32 << idx;
                return;
            }
        }
    }
}

static VM: Mutex<AppVmState> = Mutex::new(AppVmState::new());

/// Initialize (or keep if already active) per-app state from `STATE|`, `MEMO|`, and `TIMER|` lines.
/// Returns `true` if a new app was freshly mounted (so `EFFECT|mount|...` hooks should run).
pub fn ensure_initialized(app_id: &str, script: &str) -> bool {
    VM.with(|vm| {
        let cur = core::str::from_utf8(&vm.app_id[..vm.app_id_len]).unwrap_or("");
        if cur == app_id {
            return false;
        }
        vm.clear();
        let b = app_id.as_bytes();
        let n = b.len().min(vm.app_id.len());
        vm.app_id[..n].copy_from_slice(&b[..n]);
        vm.app_id_len = n;
        // Pre-seed legacy var0..var3 slots for compatibility with EspPkg v1 scripts
        vm.set("var0", 0);
        vm.set("var1", 0);
        let mut has_timers = false;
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
            } else if line.starts_with("TIMER|") {
                has_timers = true;
            }
        }
        vm.dirty_mask = 0;
        HAS_TIMERS.store(has_timers, Ordering::Relaxed);
        true
    })
}

/// Fast atomic check whether the active app declared any `TIMER|` (`useInterval` / `setInterval`) hooks.
pub fn has_timers() -> bool {
    HAS_TIMERS.load(Ordering::Relaxed)
}

/// Check if timer slot `idx` is due to fire at `now_ms` for `interval_ms`.
pub fn check_timer(idx: usize, now_ms: u64, interval_ms: u64) -> bool {
    if idx >= MAX_TIMERS {
        return false;
    }
    let period = interval_ms.max(50);
    VM.with(|vm| {
        if !vm.timer_armed[idx] {
            vm.timer_armed[idx] = true;
            vm.timer_last_ms[idx] = now_ms;
            return false;
        }
        if now_ms.saturating_sub(vm.timer_last_ms[idx]) >= period {
            vm.timer_last_ms[idx] = now_ms;
            true
        } else {
            false
        }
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
    if d.is_empty() || d == "mount" {
        return false;
    }
    VM.with(|vm| {
        for dep in d.split(',') {
            let dep = dep.trim();
            if dep.is_empty() {
                continue;
            }
            for (idx, e) in vm.entries.iter().enumerate() {
                if e.used && e.key_str() == dep && (dirty_mask & (1u32 << idx)) != 0 {
                    return true;
                }
            }
            for (idx, s) in vm.strs.iter().enumerate() {
                if s.used && s.key_str() == dep && (dirty_mask & (1u32 << (MAX_STATE_VARS + idx))) != 0 {
                    return true;
                }
            }
        }
        false
    })
}

fn read_memo_expr(key: &str, buf: &mut [u8; MAX_EXPR_LEN]) -> Option<usize> {
    VM.with(|vm| {
        for m in &vm.memos {
            if m.used && m.key_str() == key {
                let n = m.expr_len.min(MAX_EXPR_LEN);
                buf[..n].copy_from_slice(&m.expr[..n]);
                return Some(n);
            }
        }
        None
    })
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
    let mut ebuf = [0u8; MAX_EXPR_LEN];
    if let Some(en) = read_memo_expr(key, &mut ebuf) {
        let expr = core::str::from_utf8(&ebuf[..en]).unwrap_or("");
        let val = eval_expr_depth(expr, 1);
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

fn eval_expr_depth(expr: &str, depth: u8) -> i32 {
    if depth > 4 {
        return 0;
    }
    let e = expr.trim();
    if let Some(inner) = e.strip_prefix('!') {
        return if eval_atom_depth(inner, depth) == 0 { 1 } else { 0 };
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
            let lhs = eval_atom_depth(&e[..idx], depth);
            let rhs = eval_atom_depth(&e[idx + 1..], depth);
            return op_fn(lhs, rhs);
        }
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
        let mut ebuf = [0u8; MAX_EXPR_LEN];
        if let Some(en) = read_memo_expr(t, &mut ebuf) {
            let expr = core::str::from_utf8(&ebuf[..en]).unwrap_or("");
            return eval_expr_depth(expr, depth + 1);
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

/// Evaluate a boolean condition against per-app VM state (supports `||`, `&&`, `!`,
/// `==`, `!=`, `>=`, `<=`, `>`, `<`, string equality, and numeric/string truthiness).
pub fn eval_cond(cond: &str) -> bool {
    let mut c = cond.trim();
    if c.starts_with('(') && c.ends_with(')') && c.len() >= 2 {
        let inner = &c[1..c.len() - 1];
        if !inner.contains('(') && !inner.contains(')') {
            c = inner.trim();
        }
    }
    if let Some((l, r)) = c.split_once("||") {
        return eval_cond(l) || eval_cond(r);
    }
    if let Some((l, r)) = c.split_once("&&") {
        return eval_cond(l) && eval_cond(r);
    }
    if let Some((l, r)) = c.split_once("==") {
        let mut lb = [0u8; MAX_STR_LEN];
        let mut rb = [0u8; MAX_STR_LEN];
        let ls = eval_str_operand(l, &mut lb);
        let rs = eval_str_operand(r, &mut rb);
        if ls.is_some() || rs.is_some() {
            return ls.unwrap_or("") == rs.unwrap_or("");
        }
        return eval_expr(l) == eval_expr(r);
    }
    if let Some((l, r)) = c.split_once("!=") {
        let mut lb = [0u8; MAX_STR_LEN];
        let mut rb = [0u8; MAX_STR_LEN];
        let ls = eval_str_operand(l, &mut lb);
        let rs = eval_str_operand(r, &mut rb);
        if ls.is_some() || rs.is_some() {
            return ls.unwrap_or("") != rs.unwrap_or("");
        }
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
