//! Mini-Fabric Component Tree Parser, Renderer & Event Router.
//!
//! Parses `.eapp` component trees (compiled from React-style `App.tsx` or
//! hand-authored), runs [`super::layout::LayoutTree`] (Mini-Yoga Flexbox),
//! renders standard ESP32-OS widgets, and dispatches touch events through
//! [`crate::kernel::app_vm`] + [`crate::services`].

use alloc::vec;
use alloc::vec::Vec;
use core::fmt::Write;
use core::sync::atomic::{AtomicI32, AtomicU8, Ordering};

use crate::kernel::app_vm::{self, VmEffect};
use crate::kernel::pkg;
use crate::kernel::sync::Mutex;

static APP_SCROLL: AtomicI32 = AtomicI32::new(0);
static LIST_SCROLL: AtomicI32 = AtomicI32::new(0);
static GRID_SCROLL: AtomicI32 = AtomicI32::new(0);
static RECENT_SCROLL: AtomicI32 = AtomicI32::new(0);
static KB_MODE: AtomicU8 = AtomicU8::new(0);

struct FocusState {
    key: [u8; app_vm::MAX_KEY_LEN],
    len: usize,
    masked: bool,
}

static FOCUS: Mutex<FocusState> = Mutex::new(FocusState {
    key: [0; app_vm::MAX_KEY_LEN],
    len: 0,
    masked: false,
});

const MAX_NAV_DEPTH: usize = 6;
const MAX_SCR_NAME: usize = 16;

struct NavStack {
    names: [[u8; MAX_SCR_NAME]; MAX_NAV_DEPTH],
    lens: [u8; MAX_NAV_DEPTH],
    depth: usize,
}

static NAV_STACK: Mutex<NavStack> = Mutex::new(NavStack {
    names: [[0; MAX_SCR_NAME]; MAX_NAV_DEPTH],
    lens: [0; MAX_NAV_DEPTH],
    depth: 0,
});

fn nav_depth() -> usize {
    NAV_STACK.with(|n| n.depth)
}

fn nav_top(out: &mut [u8; MAX_SCR_NAME]) -> usize {
    NAV_STACK.with(|n| {
        if n.depth == 0 {
            return 0;
        }
        let idx = n.depth - 1;
        let len = (n.lens[idx] as usize).min(MAX_SCR_NAME);
        out[..len].copy_from_slice(&n.names[idx][..len]);
        len
    })
}

fn clear_scroll_and_focus() {
    APP_SCROLL.store(0, Ordering::Relaxed);
    LIST_SCROLL.store(0, Ordering::Relaxed);
    GRID_SCROLL.store(0, Ordering::Relaxed);
    RECENT_SCROLL.store(0, Ordering::Relaxed);
    FOCUS.with(|f| f.len = 0);
}

fn nav_push(name: &str) {
    let b = name.as_bytes();
    let len = b.len().min(MAX_SCR_NAME);
    if len == 0 {
        return;
    }
    let pushed = NAV_STACK.with(|n| {
        if n.depth > 0 {
            let top_len = (n.lens[n.depth - 1] as usize).min(MAX_SCR_NAME);
            if &n.names[n.depth - 1][..top_len] == &b[..len] {
                return false;
            }
        }
        if n.depth < MAX_NAV_DEPTH {
            let idx = n.depth;
            n.names[idx][..len].copy_from_slice(&b[..len]);
            n.lens[idx] = len as u8;
            n.depth += 1;
            true
        } else {
            false
        }
    });
    if pushed {
        clear_scroll_and_focus();
        super::super::trigger_transition(super::super::anim::TransitionKind::NavPush);
    }
}

fn nav_pop() -> bool {
    let popped = NAV_STACK.with(|n| {
        if n.depth > 0 {
            n.depth -= 1;
            true
        } else {
            false
        }
    });
    if popped {
        clear_scroll_and_focus();
        super::super::trigger_transition(super::super::anim::TransitionKind::NavPop);
    }
    popped
}

/// Pop the top `<Navigator>` sub-screen with `NavPop` transition if one is open.
pub fn nav_pop_if_any() -> bool {
    nav_pop()
}

/// Reset vertical scroll offset, navigation stack, and input focus when launching a new app.
pub fn reset_scroll() {
    clear_scroll_and_focus();
    NAV_STACK.with(|n| n.depth = 0);
}

/// Whether an `<TextInput>` inside `AppHost` is currently focused.
pub fn has_focused_input() -> bool {
    FOCUS.with(|f| f.len > 0)
}

/// Clear active `<TextInput>` focus. Returns `true` if one was focused.
pub fn cancel_input() -> bool {
    FOCUS.with(|f| {
        if f.len > 0 {
            f.len = 0;
            true
        } else {
            false
        }
    })
}

fn is_focused(key: &str) -> bool {
    FOCUS.with(|f| f.len > 0 && core::str::from_utf8(&f.key[..f.len]).unwrap_or("") == key)
}

fn set_focus(key: &str, masked: bool) {
    let b = key.as_bytes();
    let n = b.len().min(app_vm::MAX_KEY_LEN);
    FOCUS.with(|f| {
        f.key[..n].copy_from_slice(&b[..n]);
        f.len = n;
        f.masked = masked;
    });
}

static SCRIPT_SCRATCH: Mutex<[u8; pkg::MAX_CODE_SIZE]> = Mutex::new([0u8; pkg::MAX_CODE_SIZE]);

fn with_active_script<R>(f: impl FnOnce(&str, &str) -> R) -> Option<R> {
    SCRIPT_SCRATCH.with(|buf| {
        let (title_buf, title_len, code_len, _) = pkg::active_snapshot(buf)?;
        let fallback_title = core::str::from_utf8(&title_buf[..title_len.min(pkg::MAX_TITLE_LEN)])
            .unwrap_or("App");
        let script = core::str::from_utf8(&buf[..code_len]).unwrap_or("");
        Some(f(fallback_title, script))
    })
}

/// Forward a keyboard event (BLE / USB-Serial / `kbd`) to the focused `<TextInput>`.
pub fn on_keyboard_event(ev: components::KeyboardEvent) -> bool {
    let mut kbuf = [0u8; app_vm::MAX_KEY_LEN];
    let klen = FOCUS.with(|f| {
        if f.len == 0 {
            return 0;
        }
        kbuf[..f.len].copy_from_slice(&f.key[..f.len]);
        f.len
    });
    if klen == 0 {
        return false;
    }
    let key = core::str::from_utf8(&kbuf[..klen]).unwrap_or("");
    match ev {
        components::KeyboardEvent::Mode(m) => KB_MODE.store(m, Ordering::Relaxed),
        components::KeyboardEvent::Char(ch) => app_vm::push_str_char(key, ch),
        components::KeyboardEvent::Backspace => app_vm::pop_str_char(key),
        components::KeyboardEvent::Submit => {
            FOCUS.with(|f| f.len = 0);
            KB_MODE.store(0, Ordering::Relaxed);
        }
    }
    if app_vm::watched_effect_mask() != 0 {
        let _ = with_active_script(|_, script| flush_dep_effects(script));
    }
    mark_dirty();
    true
}

fn kb_bounds(height: i32) -> (i32, i32) {
    let bottom = height - FOOTER - 4;
    let kb_h = if is_compact(height) { 118 } else if height < 420 { 150 } else { 196 };
    ((bottom - kb_h).max(top_bar_h(height) + 40), bottom)
}

use super::layout::{FlexDir, LayoutNode, LayoutTree, MAX_NODES};
use super::super::canvas::{Canvas, FmtBuf, tail_px, truncate, truncate_px};
use super::super::components::{self, ButtonStyle, TextAlign, TextProps, TextStyle};
use super::super::icons::{self, Icon};
use super::super::screens::{FOOTER, Frame, MARGIN, is_compact, top_bar_h};
use super::super::theme;
use super::super::{mark_dirty, show_toast};
use crate::services;

#[derive(Clone, Copy)]
enum NodeKind<'a> {
    Container { bg: &'a str, radius: i32, action: &'a str },
    Header { title: &'a str, sub: &'a str },
    Card { title: &'a str, body: &'a str },
    Stat { l1: &'a str, v1: &'a str, l2: &'a str, v2: &'a str },
    Text { body: &'a str, scale: i32, color: &'a str, align: TextAlign },
    View { provider: &'a str },
    AppGrid,
    Dock { apps: &'a str },
    RecentList,
    List { source: &'a str, target_key: &'a str },
    Button { label: &'a str, action: &'a str, style: ButtonStyle },
    Chip { label: &'a str, action: &'a str, active: bool },
    Toggle { label: &'a str, state_key: &'a str, action: &'a str },
    Progress { label: &'a str, state_key: &'a str, max_val: i32 },
    Slider { label: &'a str, state_key: &'a str, min_val: u32, max_val: u32, on_change: &'a str },
    TextInput { label: &'a str, state_key: &'a str, placeholder: &'a str, masked: bool },
    Spacer,
}

struct ComponentTree<'a> {
    layout: LayoutTree,
    kinds: Vec<NodeKind<'a>>,
    root: usize,
}

fn parse_btn_style(s: Option<&str>, action: &str) -> ButtonStyle {
    match s {
        Some("secondary") => ButtonStyle::Secondary,
        Some("danger") => ButtonStyle::Danger,
        Some("primary") => ButtonStyle::Primary,
        _ => {
            if action == "home" {
                ButtonStyle::Secondary
            } else if action == "power:reboot" {
                ButtonStyle::Danger
            } else {
                ButtonStyle::Primary
            }
        }
    }
}

fn parse_i32_prop(s: Option<&str>, default: i32) -> i32 {
    s.and_then(|v| v.trim().parse::<i32>().ok()).unwrap_or(default)
}

fn parse_color_token(s: &str) -> Option<theme::Color> {
    let s = s.trim();
    if s.is_empty() || s == "transparent" {
        return None;
    }
    if let Some(hex) = s.strip_prefix('#') {
        if hex.len() == 6 {
            let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
            let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
            let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
            return Some(theme::rgb(r, g, b));
        }
    }
    let p = theme::current();
    match s {
        "card" | "surface" => Some(p.surface),
        "surface_hi" => Some(p.surface_hi),
        "bg" => Some(p.bg),
        "accent" => Some(p.accent),
        "text" => Some(p.text),
        "muted" | "dim" => Some(p.text_dim),
        "faint" => Some(p.text_faint),
        "white" => Some(theme::rgb(255, 255, 255)),
        "black" => Some(theme::rgb(0, 0, 0)),
        "blue" => Some(theme::BLUE),
        "green" | "success" => Some(theme::GREEN),
        "orange" | "amber" => Some(theme::AMBER),
        "red" | "danger" => Some(theme::RED),
        "purple" | "indigo" => Some(theme::PURPLE),
        "teal" => Some(theme::TEAL),
        "gray" => Some(theme::rgb(142, 142, 147)),
        _ => None,
    }
}

fn parse_text_align(s: Option<&str>) -> TextAlign {
    match s.map(|v| v.trim()) {
        Some("center") => TextAlign::Center,
        Some("right") => TextAlign::Right,
        _ => TextAlign::Left,
    }
}

fn state_key_from_token(tok: &str) -> &str {
    match tok.trim() {
        "0" => "var0",
        "1" => "var1",
        "2" => "var2",
        "3" => "var3",
        other => other,
    }
}

fn find_closing_brace(s: &str) -> Option<usize> {
    let mut quote: Option<u8> = None;
    let mut depth = 0usize;
    for (i, &b) in s.as_bytes().iter().enumerate() {
        if let Some(q) = quote {
            if b == q {
                quote = None;
            }
            continue;
        }
        match b {
            b'"' | b'\'' => quote = Some(b),
            b'{' => depth += 1,
            b'}' => {
                if depth == 0 {
                    return Some(i);
                }
                depth -= 1;
            }
            _ => {}
        }
    }
    None
}

fn write_ternary_branch(chosen: &str, out: &mut FmtBuf<96>, depth: u8) {
    let trimmed = chosen.trim();
    if depth < 6 {
        if let Some((cond, t_br, f_br)) = app_vm::split_top_level_ternary(trimmed) {
            let sub = if app_vm::eval_cond(cond) { t_br } else { f_br };
            write_ternary_branch(sub, out, depth + 1);
            return;
        }
    }
    if (trimmed.starts_with('"') && trimmed.ends_with('"') && trimmed.len() >= 2)
        || (trimmed.starts_with('\'') && trimmed.ends_with('\'') && trimmed.len() >= 2)
    {
        let _ = out.write_str(&trimmed[1..trimmed.len() - 1]);
        return;
    }
    let is_ident = !trimmed.is_empty()
        && (trimmed.as_bytes()[0].is_ascii_alphabetic() || trimmed.as_bytes()[0] == b'_')
        && trimmed.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
    if is_ident && (app_vm::resolve_var(trimmed, out) || services::resolve_var(trimmed, out)) {
        return;
    }
    if app_vm::is_numeric_expr(trimmed) {
        let _ = write!(out, "{}", app_vm::eval_expr(trimmed));
        return;
    }
    let _ = out.write_str(chosen);
}

/// Format `{key}` templates and `{cond?then:else}` ternaries by querying per-app `app_vm` state first, then OS `services`.
pub fn format_template(raw: &str, out: &mut FmtBuf<96>) {
    let mut rest = raw;
    while !rest.is_empty() {
        if let Some(pos) = rest.find('{') {
            let _ = out.write_str(&rest[..pos]);
            let after = &rest[pos + 1..];
            if let Some(end) = find_closing_brace(after) {
                let tag = &after[..end];
                if let Some((cond, t_val, f_val)) = app_vm::split_top_level_ternary(tag) {
                    let chosen = if app_vm::eval_cond(cond) { t_val } else { f_val };
                    write_ternary_branch(chosen, out, 0);
                    rest = &after[end + 1..];
                    continue;
                }
                if !app_vm::resolve_var(tag, out) && !services::resolve_var(tag, out) {
                    let _ = write!(out, "{{{}}}", tag);
                }
                rest = &after[end + 1..];
                continue;
            }
        }
        let _ = out.write_str(rest);
        break;
    }
}

/// Expand `{var}` templates in `raw`, fit within `max_px` using Prompt glyph widths, and draw left-aligned.
fn draw_template_left(
    canvas: &mut Canvas,
    x: i32,
    y: i32,
    max_px: i32,
    raw: &str,
    color: theme::Color,
) {
    let mut fmt = FmtBuf::<96>::new();
    format_template(raw, &mut fmt);
    let fit = truncate_px(fmt.as_str(), max_px.max(24), 1);
    canvas.text(x, y, fit, 1, color);
}

/// Parse `.eapp` source into a Flexbox [`ComponentTree`].
fn build_tree<'a>(script: &'a str, fallback_title: &'a str, height: i32) -> ComponentTree<'a> {
    let compact = is_compact(height);
    let mut tree = ComponentTree {
        layout: LayoutTree::new(),
        kinds: vec![NodeKind::Spacer; MAX_NODES],
        root: 0,
    };

    // Root vertical Flexbox container
    let root = tree
        .layout
        .add_node(LayoutNode::container(FlexDir::Column, if compact { 4 } else { 8 }, 0, 1, 0))
        .unwrap_or(0);
    tree.kinds[root] = NodeKind::Container { bg: "", radius: 0, action: "" };
    tree.root = root;

    let mut stack = [0usize; 8];
    let mut depth = 1usize;
    stack[0] = root;

    // Collect legacy flat `B|label|action` buttons into an auto-row at the bottom
    let mut legacy_btns: [(&'a str, &'a str); 8] = [("", ""); 8];
    let mut legacy_btn_count = 0usize;
    let mut has_header = false;

    // Multi-screen navigation filter (`SCR|name|title|sub` .. `ENDSCR`)
    let multi_screen = script.starts_with("SCR|") || script.contains("\nSCR|");
    let mut target_buf = [0u8; MAX_SCR_NAME];
    let target_len = nav_top(&mut target_buf);
    let target_scr = core::str::from_utf8(&target_buf[..target_len]).unwrap_or("");
    let mut in_active_scr = !multi_screen;
    let mut matched_any_scr = false;
    // Conditional JSX rendering stack (`IF|cond`, `ELSE`, `ENDIF`):
    // Each frame stores (parent_active, branch_active, took_true).
    let mut cond_stack: [(bool, bool, bool); 8] = [(true, true, false); 8];
    let mut cond_depth = 0usize;

    for line in script.lines() {
        let line = line.trim();
        if line.is_empty()
            || line.starts_with('#')
            || line.starts_with("ON|")
            || line.starts_with("STATE|")
            || line.starts_with("MEMO|")
            || line.starts_with("EFFECT|")
            || line.starts_with("TIMER|")
            || line.starts_with("ICON|")
        {
            continue;
        }
        if let Some(rest) = line.strip_prefix("SCR|") {
            let mut sp = rest.split('|');
            let name = sp.next().unwrap_or("");
            let title = sp.next().unwrap_or(fallback_title);
            let sub = sp.next().unwrap_or("");
            let is_match = if target_len > 0 {
                name == target_scr
            } else {
                !matched_any_scr
            };
            in_active_scr = is_match;
            cond_depth = 0;
            if is_match {
                matched_any_scr = true;
                has_header = true;
                let h = if compact { 26 } else { 36 };
                if let Some(id) = tree.layout.add_node(LayoutNode::leaf(0, h)) {
                    tree.kinds[id] = NodeKind::Header { title, sub };
                    tree.layout.add_child(root, id);
                }
            }
            continue;
        }
        if line == "ENDSCR" {
            in_active_scr = false;
            depth = 1;
            cond_depth = 0;
            continue;
        }
        if !in_active_scr {
            continue;
        }
        if let Some(cond) = line.strip_prefix("IF|") {
            if cond_depth < cond_stack.len() {
                let parent_act = cond_depth == 0 || cond_stack[cond_depth - 1].1;
                let res = if parent_act { app_vm::eval_cond(cond) } else { false };
                cond_stack[cond_depth] = (parent_act, parent_act && res, res);
                cond_depth += 1;
            }
            continue;
        }
        if line == "ELSE" {
            if cond_depth > 0 {
                let top = &mut cond_stack[cond_depth - 1];
                if top.0 {
                    top.1 = !top.2;
                    top.2 = true;
                }
            }
            continue;
        }
        if line == "ENDIF" {
            if cond_depth > 0 {
                cond_depth -= 1;
            }
            continue;
        }
        if cond_depth > 0 && !cond_stack[cond_depth - 1].1 {
            continue;
        }
        let parent = stack[depth - 1];
        let mut parts = line.split('|');
        match parts.next() {
            Some("COL") => {
                // COL|gap|flex|height|[width]|[pad]|[bg]|[radius]|[action]
                let gap = parse_i32_prop(parts.next(), if compact { 4 } else { 8 });
                let flex = parse_i32_prop(parts.next(), 0);
                let h = parse_i32_prop(parts.next(), 0);
                let w = parse_i32_prop(parts.next(), 0);
                let pad = parse_i32_prop(parts.next(), 0);
                let bg = parts.next().unwrap_or("");
                let radius = parse_i32_prop(parts.next(), 0);
                let action = parts.next().unwrap_or("");
                let parent_row = tree.layout.nodes[parent].dir == FlexDir::Row;
                let (fixed_main, fixed_cross) = if parent_row { (w, h) } else { (h, w) };
                if let Some(id) = tree.layout.add_node(
                    LayoutNode::container(FlexDir::Column, gap, pad, flex, fixed_main)
                        .with_cross(fixed_cross),
                ) {
                    tree.kinds[id] = NodeKind::Container { bg, radius, action };
                    tree.layout.add_child(parent, id);
                    if depth < stack.len() {
                        stack[depth] = id;
                        depth += 1;
                    }
                }
            }
            Some("ROW") => {
                // ROW|gap|flex|height|[width]|[pad]|[bg]|[radius]|[action]
                let gap = parse_i32_prop(parts.next(), 8);
                let flex = parse_i32_prop(parts.next(), 0);
                let h = parse_i32_prop(parts.next(), if compact { 28 } else { 36 });
                let w = parse_i32_prop(parts.next(), 0);
                let pad = parse_i32_prop(parts.next(), 0);
                let bg = parts.next().unwrap_or("");
                let radius = parse_i32_prop(parts.next(), 0);
                let action = parts.next().unwrap_or("");
                let parent_row = tree.layout.nodes[parent].dir == FlexDir::Row;
                let (fixed_main, fixed_cross) = if parent_row { (w, h) } else { (h, w) };
                if let Some(id) = tree.layout.add_node(
                    LayoutNode::container(FlexDir::Row, gap, pad, flex, fixed_main)
                        .with_cross(fixed_cross),
                ) {
                    tree.kinds[id] = NodeKind::Container { bg, radius, action };
                    tree.layout.add_child(parent, id);
                    if depth < stack.len() {
                        stack[depth] = id;
                        depth += 1;
                    }
                }
            }
            Some("END") => {
                if depth > 1 {
                    depth -= 1;
                }
            }
            Some("H") => {
                let title = parts.next().unwrap_or(fallback_title);
                let sub = parts.next().unwrap_or("");
                has_header = true;
                if !title.is_empty() {
                    let h = if compact { 26 } else { 36 };
                    if let Some(id) = tree.layout.add_node(LayoutNode::leaf(0, h)) {
                        tree.kinds[id] = NodeKind::Header { title, sub };
                        tree.layout.add_child(parent, id);
                    }
                }
            }
            Some("C" | "CARD") => {
                let title = parts.next().unwrap_or("Info");
                let body = parts.next().unwrap_or("");
                let flex = parse_i32_prop(parts.next(), 0);
                let h = if flex > 0 { 0 } else if compact { 40 } else { 56 };
                if let Some(id) = tree.layout.add_node(LayoutNode::leaf(flex, h)) {
                    tree.kinds[id] = NodeKind::Card { title, body };
                    tree.layout.add_child(parent, id);
                }
            }
            Some("STAT") => {
                let l1 = parts.next().unwrap_or("");
                let v1 = parts.next().unwrap_or("");
                let l2 = parts.next().unwrap_or("");
                let v2 = parts.next().unwrap_or("");
                let h = if compact { 40 } else { 56 };
                if let Some(id) = tree.layout.add_node(LayoutNode::leaf(0, h)) {
                    tree.kinds[id] = NodeKind::Stat { l1, v1, l2, v2 };
                    tree.layout.add_child(parent, id);
                }
            }
            Some("TEXT") => {
                // TEXT|body|scale|[color]|[align]|[flex]|[width]
                let body = parts.next().unwrap_or("");
                let scale = parse_i32_prop(parts.next(), 1).clamp(1, 3);
                let color = parts.next().unwrap_or("");
                let align = parse_text_align(parts.next());
                let flex = parse_i32_prop(parts.next(), 0);
                let w = parse_i32_prop(parts.next(), 0);
                let h = scale * 10 + 6;
                let parent_row = tree.layout.nodes[parent].dir == FlexDir::Row;
                let node = if parent_row {
                    LayoutNode::leaf(flex, w)
                } else {
                    LayoutNode::leaf(flex, if flex > 0 { 0 } else { h })
                };
                if let Some(id) = tree.layout.add_node(node) {
                    tree.kinds[id] = NodeKind::Text { body, scale, color, align };
                    tree.layout.add_child(parent, id);
                }
            }
            Some("V" | "VIEW") => {
                let provider = parts.next().unwrap_or("");
                let flex = parse_i32_prop(parts.next(), 1).max(1);
                if let Some(id) = tree.layout.add_node(LayoutNode::leaf(flex, 0)) {
                    tree.kinds[id] = NodeKind::View { provider };
                    tree.layout.add_child(parent, id);
                }
            }
            Some("BTN") => {
                // BTN|label|action|[style]|[flex]
                let label = parts.next().unwrap_or("OK");
                let action = parts.next().unwrap_or("");
                let style = parse_btn_style(parts.next(), action);
                let flex = parse_i32_prop(parts.next(), 1);
                let h = if compact { 28 } else { 34 };
                let in_row = tree.layout.nodes[parent].dir == FlexDir::Row;
                let node = if in_row {
                    LayoutNode::leaf(flex.max(1), 0)
                } else {
                    LayoutNode::leaf(0, h)
                };
                if let Some(id) = tree.layout.add_node(node) {
                    tree.kinds[id] = NodeKind::Button { label, action, style };
                    tree.layout.add_child(parent, id);
                }
            }
            Some("CHIP") => {
                // CHIP|Label1|act1|Label2|act2... -> expands into a Flexbox Row of chips
                let row_h = if compact { 26 } else { 32 };
                if let Some(row_id) = tree
                    .layout
                    .add_node(LayoutNode::container(FlexDir::Row, 8, 0, 0, row_h))
                {
                    tree.kinds[row_id] = NodeKind::Container { bg: "", radius: 0, action: "" };
                    tree.layout.add_child(parent, row_id);
                    let mut idx = 0usize;
                    while idx < 4 {
                        let Some(lbl) = parts.next() else { break };
                        let act = parts.next().unwrap_or("");
                        if let Some(cid) = tree.layout.add_node(LayoutNode::leaf(1, 0)) {
                            tree.kinds[cid] = NodeKind::Chip {
                                label: lbl,
                                action: act,
                                active: idx == 0,
                            };
                            tree.layout.add_child(row_id, cid);
                        }
                        idx += 1;
                    }
                }
            }
            Some("BROW") => {
                // BROW|Label1=act1[=style]|Label2=act2... -> expands into a Flexbox Row of buttons
                let row_h = if compact { 28 } else { 34 };
                if let Some(row_id) = tree
                    .layout
                    .add_node(LayoutNode::container(FlexDir::Row, 8, 0, 0, row_h))
                {
                    tree.kinds[row_id] = NodeKind::Container { bg: "", radius: 0, action: "" };
                    tree.layout.add_child(parent, row_id);
                    for token in parts.take(4) {
                        let (label, action, sty) = if let Some((l, r)) = token.split_once('=') {
                            if let Some((a, s)) = r.rsplit_once('=') {
                                (l, a, Some(s))
                            } else {
                                (l, r, None)
                            }
                        } else {
                            let mut sp = token.splitn(3, ':');
                            (sp.next().unwrap_or("OK"), sp.next().unwrap_or(""), sp.next())
                        };
                        if let Some(bid) = tree.layout.add_node(LayoutNode::leaf(1, 0)) {
                            tree.kinds[bid] = NodeKind::Button {
                                label,
                                action,
                                style: parse_btn_style(sty, action),
                            };
                            tree.layout.add_child(row_id, bid);
                        }
                    }
                }
            }
            Some("G") => {
                // G|apps|[flex] or G|recent|[flex]
                let kind_tok = parts.next().unwrap_or("apps");
                let flex = parse_i32_prop(parts.next(), 1).max(1);
                if let Some(id) = tree.layout.add_node(LayoutNode::leaf(flex, 0)) {
                    tree.kinds[id] = if kind_tok == "recent" {
                        NodeKind::RecentList
                    } else {
                        NodeKind::AppGrid
                    };
                    tree.layout.add_child(parent, id);
                }
            }
            Some("DOCK") => {
                let apps = parts.next().unwrap_or("wifi,store,files,settings");
                let h = if compact { 46 } else if height >= 420 { 82 } else { 62 };
                if let Some(id) = tree.layout.add_node(LayoutNode::leaf(0, h)) {
                    tree.kinds[id] = NodeKind::Dock { apps };
                    tree.layout.add_child(parent, id);
                }
            }
            Some("L") => {
                // L|<source>|<target_key>|[flex]
                let source = parts.next().unwrap_or("wifi_aps");
                let target_key = parts.next().unwrap_or("");
                let flex = parse_i32_prop(parts.next(), 1).max(1);
                if let Some(id) = tree.layout.add_node(LayoutNode::leaf(flex, 0)) {
                    tree.kinds[id] = NodeKind::List { source, target_key };
                    tree.layout.add_child(parent, id);
                }
            }
            Some("T" | "TOG") => {
                let label = parts.next().unwrap_or("Switch");
                let state_key = state_key_from_token(parts.next().unwrap_or("0"));
                let action = parts.next().unwrap_or("");
                let h = if compact { 32 } else { 44 };
                if let Some(id) = tree.layout.add_node(LayoutNode::leaf(0, h)) {
                    tree.kinds[id] = NodeKind::Toggle { label, state_key, action };
                    tree.layout.add_child(parent, id);
                }
            }
            Some("P" | "BAR") => {
                let label = parts.next().unwrap_or("Progress");
                let state_key = state_key_from_token(parts.next().unwrap_or("0"));
                let max_val = parse_i32_prop(parts.next(), 100).max(1);
                if let Some(id) = tree.layout.add_node(LayoutNode::leaf(0, 30)) {
                    tree.kinds[id] = NodeKind::Progress {
                        label,
                        state_key,
                        max_val,
                    };
                    tree.layout.add_child(parent, id);
                }
            }
            Some("SLD") => {
                // SLD|label|state_key|min|max|[on_change_prefix]
                let label = parts.next().unwrap_or("Slider");
                let state_key = state_key_from_token(parts.next().unwrap_or("0"));
                let min_val = parse_i32_prop(parts.next(), 0).max(0) as u32;
                let max_val = parse_i32_prop(parts.next(), 100).max(min_val as i32 + 1) as u32;
                let on_change = parts.next().unwrap_or("");
                let h = if compact { 38 } else { 56 };
                if let Some(id) = tree.layout.add_node(LayoutNode::leaf(0, h)) {
                    tree.kinds[id] = NodeKind::Slider {
                        label,
                        state_key,
                        min_val,
                        max_val,
                        on_change,
                    };
                    tree.layout.add_child(parent, id);
                }
            }
            Some("INP") => {
                // INP|label|state_key|placeholder|[secure]
                let label = parts.next().unwrap_or("Input");
                let state_key = state_key_from_token(parts.next().unwrap_or("text"));
                let placeholder = parts.next().unwrap_or("Type here...");
                let masked = parts.next().map(|v| v.trim() == "1").unwrap_or(false);
                let h = if compact { 38 } else { 48 };
                if let Some(id) = tree.layout.add_node(LayoutNode::leaf(0, h)) {
                    tree.kinds[id] = NodeKind::TextInput {
                        label,
                        state_key,
                        placeholder,
                        masked,
                    };
                    tree.layout.add_child(parent, id);
                }
            }
            Some("SPACER") => {
                let flex = parse_i32_prop(parts.next(), 1).max(1);
                if let Some(id) = tree.layout.add_node(LayoutNode::leaf(flex, 0)) {
                    tree.kinds[id] = NodeKind::Spacer;
                    tree.layout.add_child(parent, id);
                }
            }
            Some("B") => {
                if legacy_btn_count < legacy_btns.len() {
                    let label = parts.next().unwrap_or("OK");
                    let action = parts.next().unwrap_or("");
                    legacy_btns[legacy_btn_count] = (label, action);
                    legacy_btn_count += 1;
                }
            }
            _ => {}
        }
    }

    // Legacy `B|...` buttons packed cleanly into responsive rows at bottom of root Col
    if legacy_btn_count > 0 {
        let per_row = if legacy_btn_count >= 3 { 3 } else { legacy_btn_count };
        let mut idx = 0usize;
        while idx < legacy_btn_count {
            let row_h = if compact { 28 } else { 34 };
            if let Some(row_id) = tree
                .layout
                .add_node(LayoutNode::container(FlexDir::Row, 8, 0, 0, row_h))
            {
                tree.kinds[row_id] = NodeKind::Container { bg: "", radius: 0, action: "" };
                tree.layout.add_child(root, row_id);
                let end = (idx + per_row).min(legacy_btn_count);
                for &(label, action) in &legacy_btns[idx..end] {
                    if let Some(bid) = tree.layout.add_node(LayoutNode::leaf(1, 0)) {
                        tree.kinds[bid] = NodeKind::Button {
                            label,
                            action,
                            style: parse_btn_style(None, action),
                        };
                        tree.layout.add_child(row_id, bid);
                    }
                }
            }
            idx += per_row;
        }
    }

    // Never show an empty black screen if an app script had no parseable UI nodes
    if tree.layout.nodes[root].child_count == 0 {
        if let Some(id) = tree.layout.add_node(LayoutNode::leaf(0, if compact { 28 } else { 44 })) {
            tree.kinds[id] = NodeKind::Header {
                title: fallback_title,
                sub: "EspApp",
            };
            tree.layout.add_child(root, id);
        }
        if let Some(id) = tree.layout.add_node(LayoutNode::leaf(0, 56)) {
            tree.kinds[id] = NodeKind::Card {
                title: "Notice",
                body: "Reinstall package from Store or SDK",
            };
            tree.layout.add_child(root, id);
        }
    }

    let _ = has_header;
    tree
}

fn viewport_bounds(width: i32, height: i32) -> (i32, i32, i32, i32) {
    let top = top_bar_h(height) + if is_compact(height) { 4 } else { 12 };
    let h = (height - FOOTER - top - 6).max(60);
    (MARGIN, top, (width - 2 * MARGIN).max(120), h)
}

fn content_max_scroll(tree: &ComponentTree<'_>, vp: (i32, i32, i32, i32)) -> i32 {
    let mut max_bottom = vp.1;
    for i in (0..tree.layout.count).rev() {
        let (_, y, _, h) = tree.layout.nodes[i].rect;
        if y + h > max_bottom {
            max_bottom = y + h;
        }
    }
    (max_bottom - (vp.1 + vp.3)).max(0)
}

fn apply_scroll_step(slot: &AtomicI32, max_scroll: i32, delta_y: i32) -> bool {
    if max_scroll <= 0 {
        return false;
    }
    let cur = slot.load(Ordering::Relaxed).clamp(0, max_scroll);
    let next = (cur - delta_y).clamp(0, max_scroll);
    slot.store(next, Ordering::Relaxed);
    next != cur
}

fn draw_scrollbar(
    canvas: &mut Canvas,
    track_x: i32,
    y: i32,
    h: i32,
    total_h: i32,
    scroll: i32,
    max_scroll: i32,
) {
    if max_scroll <= 0 || h <= 24 {
        return;
    }
    canvas.round_rect(track_x, y, 4, h, 2, theme::surface_hi());
    let thumb_h = (h * h / total_h.max(1)).clamp(16, h);
    let thumb_y = y + (h - thumb_h) * scroll / max_scroll;
    canvas.round_rect(track_x, thumb_y, 4, thumb_h, 2, theme::accent());
}

/// Scroll the active `.eapp` (or a scrollable `<List>` / `<RecentList>` / `<AppGrid>`) vertically by `delta_y` pixels.
pub fn scroll_by(start_x: i32, start_y: i32, delta_y: i32, width: i32, height: i32) -> bool {
    if has_focused_input() {
        return false;
    }
    with_active_script(|fallback_title, script| {
        let vp = viewport_bounds(width, height);
        let mut tree = build_tree(script, fallback_title, height);
        tree.layout.compute(tree.root, vp);
        let max_s = content_max_scroll(&tree, vp);
        let app_scroll = APP_SCROLL.load(Ordering::Relaxed).clamp(0, max_s);

        for i in (0..tree.layout.count).rev() {
            match tree.kinds[i] {
                NodeKind::AppGrid => {
                    let r = tree.layout.nodes[i].rect;
                    let grid_rect = (r.0, r.1 - app_scroll, r.2, r.3);
                    if components::hit_rect(start_x, start_y, grid_rect, 4) {
                        let total = collect_home_apps().1;
                        let max_gs = app_grid_max_scroll(grid_rect, total);
                        if apply_scroll_step(&GRID_SCROLL, max_gs, delta_y) {
                            return true;
                        }
                    }
                }
                NodeKind::RecentList => {
                    let r = tree.layout.nodes[i].rect;
                    let rec_rect = (r.0, r.1 - app_scroll, r.2, r.3);
                    if components::hit_rect(start_x, start_y, rec_rect, 4) {
                        let (row_h, gap) = recent_list_metrics(rec_rect.3);
                        let count = pkg::recent_list().1;
                        let max_rs = components::scroll_list_metrics(rec_rect.3, count, row_h, gap).max_scroll;
                        if apply_scroll_step(&RECENT_SCROLL, max_rs, delta_y) {
                            return true;
                        }
                    }
                }
                NodeKind::List { source, .. } => {
                    let r = tree.layout.nodes[i].rect;
                    let list_rect = (r.0, r.1 - app_scroll, r.2, r.3);
                    if components::hit_rect(start_x, start_y, list_rect, 4) {
                        let (row_h, gap) = list_row_metrics(list_rect.3);
                        let count = list_item_count(source);
                        let max_ls = components::scroll_list_metrics(list_rect.3, count, row_h, gap).max_scroll;
                        if apply_scroll_step(&LIST_SCROLL, max_ls, delta_y) {
                            return true;
                        }
                    }
                }
                _ => {}
            }
        }

        apply_scroll_step(&APP_SCROLL, max_s, delta_y)
    })
    .unwrap_or(false)
}

fn has_event_handler(script: &str, event: &str) -> bool {
    if event.is_empty() {
        return false;
    }
    for line in script.lines() {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix("ON|") {
            if let Some((name, _)) = rest.split_once('|') {
                if name == event {
                    return true;
                }
            }
        }
    }
    false
}

#[inline]
fn slider_track_rect(rect: (i32, i32, i32, i32)) -> (i32, i32, i32, i32) {
    (rect.0, rect.1 + 14, rect.2, (rect.3 - 14).max(28))
}

fn apply_slider_change(
    script: &str,
    state_key: &str,
    on_change: &str,
    val: u32,
    interactive_toast: bool,
) {
    app_vm::set_var(state_key, val as i32);
    if !on_change.is_empty() {
        if has_event_handler(script, on_change) {
            dispatch_event(script, on_change);
            return;
        }
        if !interactive_toast && on_change == "display:bright" {
            super::super::set_brightness_live(val as u8);
        } else if on_change.matches(':').count() == 1 {
            let mut cmd = FmtBuf::<48>::new();
            let _ = write!(cmd, "{}:{}", on_change, val);
            if let Some(Some(toast)) = services::dispatch(cmd.as_str()) {
                if interactive_toast {
                    show_toast(toast);
                }
            }
        } else if let Some(Some(toast)) = services::dispatch(on_change) {
            if interactive_toast {
                show_toast(toast);
            }
        }
    }
    flush_dep_effects(script);
    mark_dirty();
}

/// Dispatch a 1:1 finger drag inside any `<NativeView provider="..." />` surface.
pub fn try_drag_view(
    start_x: i32,
    start_y: i32,
    step_dx: i32,
    step_dy: i32,
    width: i32,
    height: i32,
) -> bool {
    if has_focused_input() {
        return false;
    }
    with_active_script(|fallback_title, script| {
        ensure_app_mounted(fallback_title, script);

        let vp = viewport_bounds(width, height);
        let mut tree = build_tree(script, fallback_title, height);
        tree.layout.compute(tree.root, vp);
        let max_s = content_max_scroll(&tree, vp);
        let scroll = APP_SCROLL.load(Ordering::Relaxed).clamp(0, max_s);

        for i in (0..tree.layout.count).rev() {
            if let NodeKind::View { provider } = tree.kinds[i] {
                let r = tree.layout.nodes[i].rect;
                let rect = (r.0, r.1 - scroll, r.2, r.3);
                if rect.1 + rect.3 <= vp.1 || rect.1 >= vp.1 + vp.3 {
                    continue;
                }
                if components::hit_rect(start_x, start_y, rect, 0) {
                    if services::drag_view(provider, rect, step_dx, step_dy) {
                        mark_dirty();
                        return true;
                    }
                    return false;
                }
            }
        }
        false
    })
    .unwrap_or(false)
}

/// Smoothly drag any `<Slider>` inside the active `.eapp`. Returns `(hit, changed)`.
pub fn try_drag_slider(start_x: i32, start_y: i32, cur_x: i32, width: i32, height: i32) -> (bool, bool) {
    if has_focused_input() {
        return (false, false);
    }
    with_active_script(|fallback_title, script| {
        ensure_app_mounted(fallback_title, script);

        let vp = viewport_bounds(width, height);
        if start_y < vp.1 || start_y >= vp.1 + vp.3 {
            return (false, false);
        }
        let mut tree = build_tree(script, fallback_title, height);
        tree.layout.compute(tree.root, vp);
        let max_s = content_max_scroll(&tree, vp);
        let scroll = APP_SCROLL.load(Ordering::Relaxed).clamp(0, max_s);

        for i in (0..tree.layout.count).rev() {
            if let NodeKind::Slider {
                state_key,
                min_val,
                max_val,
                on_change,
                ..
            } = tree.kinds[i]
            {
                let r = tree.layout.nodes[i].rect;
                let track_rect = slider_track_rect((r.0, r.1 - scroll, r.2, r.3));
                if track_rect.1 + track_rect.3 <= vp.1 || track_rect.1 >= vp.1 + vp.3 {
                    continue;
                }
                if components::slider_hit(start_x, start_y, track_rect) {
                    let val = components::slider_value(cur_x, track_rect, min_val, max_val);
                    let prev = services::live_slider_value(on_change)
                        .or_else(|| app_vm::get_var(state_key))
                        .unwrap_or(-1);
                    if prev != val as i32 {
                        apply_slider_change(script, state_key, on_change, val, false);
                        return (true, true);
                    }
                    return (true, false);
                }
            }
        }
        (false, false)
    })
    .unwrap_or((false, false))
}

/// Render the active `.eapp` using the Mini-Yoga Flexbox + Mini-Fabric pipeline.
pub fn draw(canvas: &mut Canvas, frame: &Frame) {
    let width = canvas.width();
    let height = canvas.height();
    if with_active_script(|fallback_title, script| {
        ensure_app_mounted(fallback_title, script);
        draw_script(canvas, frame, width, height, fallback_title, script);
    })
    .is_none()
    {
        components::screen_header(
            canvas,
            MARGIN,
            top_bar_h(height) + 20,
            "App Host",
            "No installed app active",
        );
    }
}

fn draw_script(
    canvas: &mut Canvas,
    frame: &Frame,
    width: i32,
    height: i32,
    fallback_title: &str,
    script: &str,
) {

    let vp = viewport_bounds(width, height);
    let mut tree = build_tree(script, fallback_title, height);
    tree.layout.compute(tree.root, vp);
    let max_s = content_max_scroll(&tree, vp);
    let scroll = APP_SCROLL.load(Ordering::Relaxed).clamp(0, max_s);

    // Paint iPhone iOS 18 midnight-indigo-ocean gradient wallpaper on Home Screen
    let (aid_buf, aid_len) = pkg::active_id();
    if core::str::from_utf8(&aid_buf[..aid_len]).ok() == Some("launcher") {
        draw_ios_wallpaper(canvas, width, height);
    }

    let mut header_idx: Option<usize> = None;
    let mut header_h = 0i32;
    for i in 0..tree.layout.count {
        if matches!(tree.kinds[i], NodeKind::Header { .. }) {
            header_idx = Some(i);
            let hr = tree.layout.nodes[i].rect;
            if hr.2 > 0 && hr.3 > 0 {
                header_h = hr.3;
            }
            break;
        }
    }
    let content_top = if header_h > 0 { vp.1 + header_h + 2 } else { vp.1 };
    let content_bottom = vp.1 + vp.3;
    let (tx, ty) = frame.trans_offset;
    let kb_open = has_focused_input();
    let bg_press = if kb_open { None } else { frame.press_pos };

    canvas.with_clip((0, content_top, width, (content_bottom - content_top).max(0)), |canvas| {
        for i in 0..tree.layout.count {
            if matches!(tree.kinds[i], NodeKind::Header { .. }) {
                continue;
            }
            let raw_rect = tree.layout.nodes[i].rect;
            let rect = (raw_rect.0 + tx, raw_rect.1 - scroll + ty, raw_rect.2, raw_rect.3);
            let (x, y, w, h) = rect;
            if w <= 0 || h <= 0 || y + h <= content_top || y >= content_bottom {
                continue;
            }
            match tree.kinds[i] {
            NodeKind::Spacer | NodeKind::Header { .. } => {}
            NodeKind::Container { bg, radius, action } => {
                if let Some(mut col) = parse_color_token(bg) {
                    let pressed = !action.is_empty() && components::is_pressed(bg_press, rect, 2);
                    if pressed {
                        col = if bg == "card" || bg == "surface" {
                            theme::surface_hi()
                        } else {
                            Canvas::lerp_color(col, theme::rgb(255, 255, 255), 40)
                        };
                    }
                    let r = radius.clamp(0, (h / 2).min(w / 2));
                    if bg == "card" || bg == "surface" {
                        draw_smoked_surface(canvas, x, y, w, h, r, pressed);
                    } else {
                        canvas.round_rect(x, y, w, h, r, col);
                    }
                }
            }
            NodeKind::Card { title, body } => {
                let mut tfmt = FmtBuf::<96>::new();
                format_template(title, &mut tfmt);
                let mut fmt = FmtBuf::<96>::new();
                format_template(body, &mut fmt);
                components::card(canvas, x, y, w, h, tfmt.as_str(), theme::accent(), false);
                components::text(
                    canvas,
                    x + 14,
                    y + (h / 2).max(18),
                    truncate_px(fmt.as_str(), (w - 28).max(24), 1),
                    TextProps {
                        align: TextAlign::Left,
                        ..TextProps::new(TextStyle::Body)
                    },
                );
            }
            NodeKind::Stat { l1, v1, l2, v2 } => {
                let mut f1 = FmtBuf::<96>::new();
                let mut f2 = FmtBuf::<96>::new();
                format_template(v1, &mut f1);
                format_template(v2, &mut f2);
                let (r1, r2) = stat_card_rects(rect);
                let max_val_px = (r1.2 - 28).max(20);
                components::card(
                    canvas,
                    r1.0,
                    r1.1,
                    r1.2,
                    r1.3,
                    l1,
                    theme::accent(),
                    components::is_pressed(bg_press, r1, 2),
                );
                canvas.text(
                    r1.0 + 14,
                    r1.1 + (r1.3 / 2).max(18),
                    truncate_px(f1.as_str(), max_val_px, 1),
                    1,
                    theme::text(),
                );
                components::card(
                    canvas,
                    r2.0,
                    r2.1,
                    r2.2,
                    r2.3,
                    l2,
                    theme::BLUE,
                    components::is_pressed(bg_press, r2, 2),
                );
                canvas.text(
                    r2.0 + 14,
                    r2.1 + (r2.3 / 2).max(18),
                    truncate_px(f2.as_str(), max_val_px, 1),
                    1,
                    theme::text(),
                );
            }
            NodeKind::Text { body, scale, color, align } => {
                let mut fmt = FmtBuf::<96>::new();
                format_template(body, &mut fmt);
                let col = parse_color_token(color).unwrap_or_else(theme::text);
                let ty = y + (h - 8 * scale).max(0) / 2;
                let txt = truncate_px(fmt.as_str(), w, scale);
                match align {
                    TextAlign::Left => {
                        canvas.text(x, ty, txt, scale, col);
                    }
                    TextAlign::Center => {
                        canvas.text_center(x + w / 2, ty, txt, scale, col);
                    }
                    TextAlign::Right => {
                        canvas.text_right(x + w, ty, txt, scale, col);
                    }
                }
            }
            NodeKind::View { provider } => {
                let _ = services::draw_view(provider, canvas, rect, frame.now_ms);
            }
            NodeKind::AppGrid => {
                draw_app_grid(canvas, rect, bg_press);
            }
            NodeKind::Dock { apps } => {
                draw_ios_dock(canvas, rect, apps, bg_press);
            }
            NodeKind::RecentList => {
                draw_recent_list(canvas, rect, bg_press);
            }
            NodeKind::List { source, .. } => {
                draw_dynamic_list(canvas, rect, source, bg_press);
            }
            NodeKind::Button { label, style, .. } => {
                let mut fmt = FmtBuf::<96>::new();
                format_template(label, &mut fmt);
                let pressed = components::is_pressed(bg_press, rect, 4);
                components::button(canvas, rect, fmt.as_str(), style, pressed);
            }
            NodeKind::Chip { label, active, .. } => {
                let mut fmt = FmtBuf::<96>::new();
                format_template(label, &mut fmt);
                let pressed = components::is_pressed(bg_press, rect, 4);
                components::chip(canvas, rect, fmt.as_str(), active, pressed);
            }
            NodeKind::Toggle { label, state_key, .. } => {
                let on = app_vm::get_var(state_key).unwrap_or(0) != 0;
                let pressed = components::is_pressed(bg_press, rect, 2);
                draw_smoked_surface(canvas, x, y, w, h, 14, pressed);
                draw_template_left(canvas, x + 14, y + (h - 8) / 2, w - 84, label, theme::text());
                let sw_rect = (x + w - 62, y + (h - 26) / 2, 48, 26);
                let track_col = if on { theme::GREEN } else { theme::surface_hi() };
                canvas.round_rect(sw_rect.0, sw_rect.1, sw_rect.2, sw_rect.3, 13, track_col);
                let knob_x = if on { sw_rect.0 + sw_rect.2 - 24 } else { sw_rect.0 + 2 };
                canvas.round_rect(knob_x, sw_rect.1 + 2, 22, 22, 11, theme::rgb(255, 255, 255));
            }
            NodeKind::Progress {
                label,
                state_key,
                max_val,
            } => {
                let raw_val = app_vm::get_var(state_key).unwrap_or_else(|| {
                    let mut vbuf = FmtBuf::<24>::new();
                    if app_vm::resolve_var(state_key, &mut vbuf)
                        || services::resolve_var(state_key, &mut vbuf)
                    {
                        let s = vbuf.as_str().trim();
                        let digits_end = s
                            .bytes()
                            .enumerate()
                            .take_while(|&(i, b)| b.is_ascii_digit() || (i == 0 && b == b'-'))
                            .count();
                        if digits_end > 0 {
                            return s[..digits_end].parse::<i32>().unwrap_or(0);
                        }
                    }
                    0
                });
                let val = raw_val.clamp(0, max_val);
                let mut pct_s = FmtBuf::<12>::new();
                if max_val == 100 {
                    let _ = write!(pct_s, "{}%", val);
                } else {
                    let _ = write!(pct_s, "{}/{}", val, max_val);
                }
                let bar_col = if state_key == "heap_pct" {
                    if val >= 85 {
                        theme::RED
                    } else if val >= 65 {
                        theme::AMBER
                    } else {
                        theme::GREEN
                    }
                } else if state_key == "battery" {
                    if val <= 20 {
                        theme::RED
                    } else if val <= 45 {
                        theme::AMBER
                    } else {
                        theme::GREEN
                    }
                } else {
                    theme::accent()
                };
                let pct_w = Canvas::text_width(pct_s.as_str(), 1);
                draw_template_left(canvas, x + 2, y, w - pct_w - 12, label, theme::text_dim());
                canvas.text_right(x + w - 2, y, pct_s.as_str(), 1, bar_col);
                let track_y = y + 14;
                canvas.round_rect(x, track_y, w, 14, 7, theme::surface_hi());
                let fill_w = (w * val / max_val).clamp(0, w);
                if fill_w > 0 {
                    canvas.round_rect(x, track_y, fill_w.max(14.min(w)), 14, 7, bar_col);
                }
            }
            NodeKind::Slider {
                label,
                state_key,
                min_val,
                max_val,
                on_change,
            } => {
                let live = services::live_slider_value(on_change);
                let raw_val = live.or_else(|| app_vm::get_var(state_key)).unwrap_or(min_val as i32);
                let val = (raw_val.max(0) as u32).clamp(min_val, max_val);
                let mut val_s = FmtBuf::<12>::new();
                let _ = write!(val_s, "{}", val);
                let val_w = Canvas::text_width(val_s.as_str(), 1);
                draw_template_left(canvas, x + 2, y, w - val_w - 12, label, theme::text_dim());
                canvas.text_right(x + w - 2, y, val_s.as_str(), 1, theme::text());
                let track_rect = slider_track_rect((x, y, w, h));
                let active = components::is_pressed(bg_press, track_rect, 6);
                components::slider(canvas, track_rect, val, min_val, max_val, theme::accent(), active);
            }
            NodeKind::TextInput {
                label,
                state_key,
                placeholder,
                masked,
            } => {
                draw_template_left(canvas, x, y, w, label, theme::text_dim());
                let field_rect = (x, y + 12, w, (h - 12).max(24));
                let mut buf = [0u8; app_vm::MAX_STR_LEN];
                let len = app_vm::read_str(state_key, &mut buf).unwrap_or(0);
                let val = core::str::from_utf8(&buf[..len]).unwrap_or("");
                components::text_field(
                    canvas,
                    field_rect,
                    val,
                    placeholder,
                    is_focused(state_key),
                    masked,
                );
            }
        }
        }
    });

    // Draw pinned iOS 18 Navigation Bar last cleanly above clipped scroll viewport
    let mut header_bottom_off = 0i32;
    if let Some(hi) = header_idx {
        if let NodeKind::Header { title, sub } = tree.kinds[hi] {
            let (x, y, w, h) = tree.layout.nodes[hi].rect;
            header_bottom_off = h + 4;
            if w > 0 && h > 0 {
                if scroll > 0 {
                    canvas.hline(0, vp.1 + h + 1, width, theme::divider());
                }
                let compact = is_compact(height);
                // Tactile Slate Back/Home Capsule Pill
                let pill_w = if compact { 64 } else { 78 };
                let pill_h = if compact { 22 } else { 30 };
                let pill_y = y + (h - pill_h) / 2;
                let pill_rect = (x, pill_y, pill_w, pill_h);
                let back_pressed = components::is_pressed(bg_press, pill_rect, 4);
                let pill_tint = if back_pressed {
                    theme::surface_hi()
                } else {
                    theme::surface()
                };
                canvas.liquid_glass(x, pill_y, pill_w, pill_h, pill_h / 2, pill_tint, 255);
                let back_col = if back_pressed { theme::text() } else { theme::BLUE };
                let back_lbl = if nav_depth() > 0 { "< Back" } else { "< Home" };
                canvas.text_center(x + pill_w / 2, pill_y + (pill_h - 8) / 2, back_lbl, 1, back_col);
                let t_scale = if compact { 1 } else { 2 };
                // Subtle iOS parallax title slide during horizontal navigation transitions
                let mut tfmt = FmtBuf::<96>::new();
                format_template(title, &mut tfmt);
                let title_fit = truncate_px(tfmt.as_str(), (w - 2 * pill_w - 16).max(32), t_scale);
                let title_cx = x + w / 2 + tx / 2;
                canvas.text_center(title_cx, y + (h - 8 * t_scale) / 2, title_fit, t_scale, theme::text());
                if !sub.is_empty() && !compact {
                    let mut sfmt = FmtBuf::<96>::new();
                    format_template(sub, &mut sfmt);
                    let title_right = title_cx + Canvas::text_width(title_fit, t_scale) / 2;
                    let avail = (x + w - 4) - (title_right + 12);
                    if avail >= 48 && !sfmt.as_str().is_empty() {
                        let max_px = (avail - 18).max(36).min(w / 3);
                        let sub_txt = truncate_px(sfmt.as_str(), max_px, 1);
                        let sub_w = (Canvas::text_width(sub_txt, 1) + 18).min(avail);
                        if !sub_txt.is_empty() && sub_w <= avail {
                            let sx = x + w - sub_w;
                            let sy = y + (h - 24) / 2;
                            canvas.liquid_glass(sx, sy, sub_w, 24, 12, pill_tint, 255);
                            canvas.text_center(sx + sub_w / 2, sy + 8, sub_txt, 1, theme::text());
                        } else if !sub_txt.is_empty() {
                            canvas.text_right(x + w - 4, y + (h - 8) / 2, sub_txt, 1, theme::text_dim());
                        }
                    }
                }
            }
        }
    }

    if max_s > 0 {
        let sb_y = vp.1 + header_bottom_off;
        let sb_h = (vp.3 - header_bottom_off).max(0);
        draw_scrollbar(canvas, vp.0 + vp.2 + 5, sb_y, sb_h, vp.3 + max_s, scroll, max_s);
    }

    // Tactile Slate on-screen touch QWERTY keyboard overlay (1-instruction 50% dim scrim)
    if kb_open {
        let (kb_top, kb_bottom) = kb_bounds(height);
        let panel_top = kb_top - 34;
        canvas.fill_rect_alpha(0, 0, width, panel_top, theme::rgb(0, 0, 0), 128);
        canvas.liquid_glass(4, panel_top, width - 8, kb_bottom - panel_top + 4, 16, theme::surface(), 255);

        let mut kbuf = [0u8; app_vm::MAX_KEY_LEN];
        let (klen, masked) = FOCUS.with(|f| {
            kbuf[..f.len].copy_from_slice(&f.key[..f.len]);
            (f.len, f.masked)
        });
        let key = core::str::from_utf8(&kbuf[..klen]).unwrap_or("");
        let mut vbuf = [0u8; app_vm::MAX_STR_LEN];
        let vlen = app_vm::read_str(key, &mut vbuf).unwrap_or(0);
        let raw_val = core::str::from_utf8(&vbuf[..vlen]).unwrap_or("");
        let mut dots = FmtBuf::<64>::new();
        let shown_src = if masked {
            for _ in 0..raw_val.chars().count().min(64) {
                let _ = dots.write_char('*');
            }
            dots.as_str()
        } else {
            raw_val
        };
        let mut prefix = FmtBuf::<24>::new();
        let _ = write!(prefix, "{}: ", key);
        let max_px = (width - 2 * (MARGIN + 4)).max(40);
        let val_avail = (max_px - Canvas::text_width(prefix.as_str(), 1) - Canvas::text_width("_", 1)).max(16);
        let mut preview = FmtBuf::<96>::new();
        let _ = write!(preview, "{}{}_", prefix.as_str(), tail_px(shown_src, val_avail, 1));
        canvas.text(MARGIN + 4, panel_top + 10, truncate_px(preview.as_str(), max_px, 1), 1, theme::text());

        components::keyboard(
            canvas,
            width,
            kb_top,
            kb_bottom,
            MARGIN,
            KB_MODE.load(Ordering::Relaxed),
            "DONE",
            frame.press_pos,
        );
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum LoopCtrl {
    Next,
    Break,
    Continue,
}

const MAX_LOOP_ITERS: usize = 256;
const MAX_LOOP_DEPTH: u8 = 4;

fn run_vm_statement(stmt: &str, acted: &mut bool) -> LoopCtrl {
    let s = stmt.trim();
    if s.is_empty() {
        return LoopCtrl::Next;
    }
    if s == "break" {
        return LoopCtrl::Break;
    }
    if s == "continue" {
        return LoopCtrl::Continue;
    }
    if let Some(rest) = s.strip_prefix("if ") {
        if let Some((cond, body)) = rest.split_once(" then ") {
            if app_vm::eval_cond(cond) {
                return run_vm_statement(body, acted);
            }
            return LoopCtrl::Next;
        }
    }
    if s == "nav:back" {
        *acted = true;
        if !nav_pop() {
            let _ = services::sys::open_rn_app("launcher");
        }
        return LoopCtrl::Next;
    }
    if let Some(target) = s.strip_prefix("nav:") {
        *acted = true;
        nav_push(target);
        return LoopCtrl::Next;
    }
    *acted = true;
    match app_vm::exec_stmt(s) {
        VmEffect::Handled => {}
        VmEffect::GoHome => {
            let _ = services::sys::open_rn_app("launcher");
        }
        VmEffect::Toast(msg) => {
            if msg.contains('{') {
                let mut fmt = FmtBuf::<96>::new();
                format_template(msg, &mut fmt);
                show_toast(fmt.as_str());
            } else {
                show_toast(msg);
            }
        }
        VmEffect::CallNative(target) => {
            if let Some(toast) = services::dispatch(target) {
                if let Some(msg) = toast {
                    show_toast(msg);
                }
            }
        }
    }
    LoopCtrl::Next
}

/// Execute a semicolon-separated Mini-VM script block with nested `while <cond>;...;end`,
/// `break`, and `continue` support (bounded to `MAX_LOOP_ITERS` iterations & `MAX_LOOP_DEPTH` nesting).
fn run_vm_block(script: &str, depth: u8, acted: &mut bool) -> LoopCtrl {
    if depth > MAX_LOOP_DEPTH {
        return LoopCtrl::Next;
    }
    let bytes = script.as_bytes();
    let len = bytes.len();
    let mut pos = 0usize;
    while pos < len {
        let mut end = pos;
        while end < len && bytes[end] != b';' {
            end += 1;
        }
        let stmt = script[pos..end].trim();
        let next_pos = if end < len { end + 1 } else { len };

        if let Some(cond) = stmt.strip_prefix("while ") {
            // Find matching `end` statement at this nesting level
            let body_start = next_pos;
            let mut scan = next_pos;
            let mut nest = 1usize;
            let mut body_end = len;
            let mut after_end = len;
            while scan < len {
                let mut seg_end = scan;
                while seg_end < len && bytes[seg_end] != b';' {
                    seg_end += 1;
                }
                let seg = script[scan..seg_end].trim();
                let seg_next = if seg_end < len { seg_end + 1 } else { len };
                if seg.starts_with("while ") {
                    nest += 1;
                } else if seg == "end" {
                    nest -= 1;
                    if nest == 0 {
                        body_end = scan;
                        after_end = seg_next;
                        break;
                    }
                }
                scan = seg_next;
            }
            let body = &script[body_start..body_end];
            let cond = cond.trim();
            for _ in 0..MAX_LOOP_ITERS {
                if !app_vm::eval_cond(cond) {
                    break;
                }
                match run_vm_block(body, depth + 1, acted) {
                    LoopCtrl::Next | LoopCtrl::Continue => {}
                    LoopCtrl::Break => break,
                }
            }
            pos = after_end;
            continue;
        }

        if stmt == "end" {
            pos = next_pos;
            continue;
        }

        match run_vm_statement(stmt, acted) {
            LoopCtrl::Next => {}
            ctrl => return ctrl,
        }
        pos = next_pos;
    }
    LoopCtrl::Next
}

fn run_mount_effects(script: &str) {
    let mut acted = false;
    for line in script.lines() {
        let line = line.trim();
        if let Some(body) = line.strip_prefix("EFFECT|mount|") {
            let _ = run_vm_block(body, 0, &mut acted);
        }
    }
    let _ = app_vm::take_dirty_mask();
}

fn ensure_app_mounted(fallback_title: &str, script: &str) {
    let (id_buf, id_len) = pkg::active_id();
    let app_id = if id_len > 0 {
        core::str::from_utf8(&id_buf[..id_len]).unwrap_or(fallback_title)
    } else {
        fallback_title
    };
    app_vm::ensure_initialized(app_id, script);
    let mut prev_unmount = [0u8; app_vm::MAX_UNMOUNT_LEN];
    let (unmount_len, mounted) = app_vm::take_lifecycle(&mut prev_unmount);
    if unmount_len > 0 {
        let stmts = core::str::from_utf8(&prev_unmount[..unmount_len]).unwrap_or("");
        let mut acted = false;
        let _ = run_vm_block(stmts, 0, &mut acted);
    }
    if mounted {
        run_mount_effects(script);
    }
}

fn flush_dep_effects(script: &str) {
    let watched = app_vm::watched_effect_mask();
    if watched == 0 {
        let _ = app_vm::take_dirty_mask();
        return;
    }
    for _ in 0..2 {
        let dirty = app_vm::take_dirty_mask();
        if (dirty & watched) == 0 {
            break;
        }
        let mut acted = false;
        for line in script.lines() {
            let line = line.trim();
            if let Some(rest) = line.strip_prefix("EFFECT|") {
                if let Some((deps, body)) = rest.split_once('|') {
                    if app_vm::deps_match_mask(deps, dirty) {
                        let _ = run_vm_block(body, 0, &mut acted);
                    }
                }
            }
        }
    }
}

/// Advance any `TIMER|<ms>|<stmts>` (`useInterval` / `setInterval`) hooks and in-flight `fetch()` requests.
/// Fast-paths with lock-free atomic checks when idle (0 allocs, 0 locks).
pub fn tick(now_ms: u64) {
    if services::locale::poll_alarm() {
        mark_dirty();
    }
    if services::net::poll_fetch() {
        if app_vm::watched_effect_mask() != 0 {
            let _ = with_active_script(|_, script| flush_dep_effects(script));
        }
        mark_dirty();
    }
    if !app_vm::has_due_timer(now_ms) {
        return;
    }
    let _ = with_active_script(|fallback_title, script| {
        ensure_app_mounted(fallback_title, script);

        let mut fired = false;
        let mut timer_idx = 0usize;
        for line in script.lines() {
            let line = line.trim();
            if let Some(rest) = line.strip_prefix("TIMER|") {
                if let Some((ms_s, body)) = rest.split_once('|') {
                    let interval_ms = ms_s.trim().parse::<u64>().unwrap_or(1000);
                    if app_vm::check_timer(timer_idx, now_ms, interval_ms) {
                        let mut acted = false;
                        let _ = run_vm_block(body, 0, &mut acted);
                        if acted {
                            fired = true;
                        }
                    }
                }
                timer_idx += 1;
                if timer_idx >= app_vm::MAX_TIMERS {
                    break;
                }
            }
        }
        if fired {
            flush_dep_effects(script);
            mark_dirty();
        }
    });
}

fn dispatch_event(script: &str, event: &str) {
    let mut acted = false;
    for line in script.lines() {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix("ON|") {
            if let Some((name, body)) = rest.split_once('|') {
                if name == event {
                    let _ = run_vm_block(body, 0, &mut acted);
                    flush_dep_effects(script);
                    mark_dirty();
                    return;
                }
            }
        }
    }
    let _ = run_vm_statement(event, &mut acted);
    flush_dep_effects(script);
    mark_dirty();
}

/// Hit-test the Flexbox tree and dispatch the tapped widget's event via `app_vm`.
pub fn on_touch(x: i32, y: i32, width: i32, height: i32) {
    // Intercept taps on the on-screen touch keyboard overlay first when an input is focused
    if has_focused_input() {
        let (kb_top, kb_bottom) = kb_bounds(height);
        if y >= kb_top - 32 && y <= kb_bottom + 4 {
            if let Some(ev) = components::keyboard_touch(
                x,
                y,
                width,
                kb_top,
                kb_bottom,
                MARGIN,
                KB_MODE.load(Ordering::Relaxed),
                "DONE",
            ) {
                let _ = on_keyboard_event(ev);
            }
            return;
        }
        // Tapping outside the keyboard dismisses focus cleanly
        let _ = cancel_input();
    }

    let _ = with_active_script(|fallback_title, script| {
        ensure_app_mounted(fallback_title, script);
        on_touch_script(x, y, width, height, fallback_title, script);
    });
}

fn on_touch_script(x: i32, y: i32, width: i32, height: i32, fallback_title: &str, script: &str) {
    let vp = viewport_bounds(width, height);
    if y < vp.1 || y >= vp.1 + vp.3 {
        return;
    }
    let mut tree = build_tree(script, fallback_title, height);
    tree.layout.compute(tree.root, vp);
    let max_s = content_max_scroll(&tree, vp);
    let scroll = APP_SCROLL.load(Ordering::Relaxed).clamp(0, max_s);

    // Pinned Navigation Header intercepts taps first so scrolled rows behind it cannot be tapped
    let mut content_top = vp.1;
    let content_bottom = vp.1 + vp.3;
    for i in 0..tree.layout.count {
        if matches!(tree.kinds[i], NodeKind::Header { .. }) {
            let hrect = tree.layout.nodes[i].rect;
            if hrect.2 > 0 && hrect.3 > 0 {
                content_top = hrect.1 + hrect.3;
            }
            if y < content_top {
                if components::hit_rect(x, y, hrect, 4) && x < hrect.0 + 90 {
                    if !nav_pop() {
                        let _ = services::sys::open_rn_app("launcher");
                    } else {
                        mark_dirty();
                    }
                }
                return;
            }
            break;
        }
    }

    for i in (0..tree.layout.count).rev() {
        if matches!(tree.kinds[i], NodeKind::Header { .. }) {
            continue;
        }
        let raw_rect = tree.layout.nodes[i].rect;
        let rect = (raw_rect.0, raw_rect.1 - scroll, raw_rect.2, raw_rect.3);
        if rect.1 + rect.3 <= content_top || rect.1 >= content_bottom {
            continue;
        }
        if !components::hit_rect(x, y, rect, 4) {
            continue;
        }
        match tree.kinds[i] {
            NodeKind::Header { .. } => {
                if x < rect.0 + 90 {
                    let _ = services::sys::open_rn_app("launcher");
                    return;
                }
            }
            NodeKind::Button { action, .. } | NodeKind::Chip { action, .. } => {
                dispatch_event(script, action);
                return;
            }
            NodeKind::Toggle { state_key, action, .. } => {
                let cur = app_vm::get_var(state_key).unwrap_or(0);
                app_vm::set_var(state_key, if cur == 0 { 1 } else { 0 });
                if action.is_empty() {
                    flush_dep_effects(script);
                    mark_dirty();
                } else {
                    dispatch_event(script, action);
                }
                return;
            }
            NodeKind::Slider {
                state_key,
                min_val,
                max_val,
                on_change,
                ..
            } => {
                let track_rect = slider_track_rect(rect);
                let val = components::slider_value(x, track_rect, min_val, max_val);
                apply_slider_change(script, state_key, on_change, val, true);
                return;
            }
            NodeKind::TextInput { state_key, masked, .. } => {
                set_focus(state_key, masked);
                show_toast("Keyboard ready (touch or BLE)");
                mark_dirty();
                return;
            }
            NodeKind::Stat { l1, l2, .. } => {
                let (r1, r2) = stat_card_rects(rect);
                let target = if components::hit_rect(x, y, r1, 2) {
                    Some(stat_target_app(l1))
                } else if components::hit_rect(x, y, r2, 2) {
                    Some(stat_target_app(l2))
                } else {
                    None
                };
                if let Some(app_id) = target {
                    if let Some(msg) = services::sys::open_rn_app(app_id) {
                        show_toast(msg);
                    }
                    return;
                }
            }
            NodeKind::AppGrid => {
                touch_app_grid(x, y, rect);
                return;
            }
            NodeKind::Dock { apps } => {
                touch_ios_dock(x, y, rect, apps);
                return;
            }
            NodeKind::RecentList => {
                touch_recent_list(x, y, rect);
                return;
            }
            NodeKind::List { source, target_key } => {
                touch_dynamic_list(x, y, rect, source, target_key);
                return;
            }
            NodeKind::View { provider } => {
                if services::touch_view(provider, rect, x, y) {
                    mark_dirty();
                    return;
                }
            }
            NodeKind::Container { action, .. } if !action.is_empty() => {
                dispatch_event(script, action);
                return;
            }
            _ => {}
        }
    }
}

fn stat_card_rects(rect: (i32, i32, i32, i32)) -> ((i32, i32, i32, i32), (i32, i32, i32, i32)) {
    let (x, y, w, h) = rect;
    let gap = 8;
    let cw = (w - gap) / 2;
    ((x, y, cw, h), (x + cw + gap, y, cw, h))
}

fn stat_target_app(label: &str) -> &'static str {
    if label.eq_ignore_ascii_case("Storage") || label.eq_ignore_ascii_case("Flash") {
        "files"
    } else if label.eq_ignore_ascii_case("Battery") {
        "power"
    } else if label.eq_ignore_ascii_case("Heap") {
        "sysmon"
    } else {
        "wifi"
    }
}

fn icon_from_hint(hint: Option<&str>) -> Icon {
    match hint {
        Some("camera") => Icon::Camera,
        Some("volume") => Icon::Volume,
        Some("bell") => Icon::Bell,
        Some("brightness") => Icon::Brightness,
        Some("lock") => Icon::Lock,
        Some("chip") => Icon::Chip,
        Some("play") => Icon::Play,
        Some("stop") => Icon::Stop,
        Some("info") => Icon::Info,
        Some("trash") => Icon::Trash,
        Some("check") => Icon::Check,
        Some("globe") => Icon::Globe,
        Some("power") => Icon::Power,
        Some("control") => Icon::Control,
        Some("map") => Icon::Map,
        Some("search") => Icon::Search,
        Some("oslogo") => Icon::OsLogo,
        Some("dashboard") => Icon::Dashboard,
        Some("wifi") => Icon::Wifi,
        Some("bluetooth") => Icon::Bluetooth,
        Some("folder") => Icon::Folder,
        Some("gear") => Icon::Gear,
        Some("calc") => Icon::Calc,
        Some("note") => Icon::Note,
        _ => Icon::Tasks,
    }
}

fn draw_ios_wallpaper(canvas: &mut Canvas, _width: i32, _height: i32) {
    // MCU-first solid Obsidian/Paper Slate canvas (single fast memset, high contrast)
    canvas.clear(theme::bg());
}

fn draw_ios_squircle(
    canvas: &mut Canvas,
    cx: i32,
    y: i32,
    size: i32,
    icon: Icon,
    fill: theme::Color,
    label: Option<&str>,
    max_label_px: i32,
    pressed: bool,
) {
    // Crisp tactile press-in feedback (shrink 4px & dim slightly, zero drop-shadow/gradient overhead)
    let (draw_size, draw_y) = if pressed { ((size - 4).max(24), y + 2) } else { (size, y) };
    let x = cx - draw_size / 2;
    let r = (draw_size / 4).clamp(10, 16);
    let base = if pressed {
        Canvas::lerp_color(fill, theme::rgb(0, 0, 0), 42)
    } else {
        fill
    };
    canvas.round_rect(x, draw_y, draw_size, draw_size, r, base);
    let iscale = if draw_size >= 50 { 2 } else { 1 };
    let g = 16 * iscale;
    icons::draw(canvas, cx - g / 2, draw_y + (draw_size - g) / 2, icon, iscale, theme::rgb(255, 255, 255));
    if let Some(txt) = label {
        let t = truncate_px(txt, max_label_px, 1);
        canvas.text_center(cx, y + size + 6, t, 1, theme::text());
    }
}

fn app_grid_metrics(rect: (i32, i32, i32, i32)) -> (usize, i32, i32, i32) {
    let (_, _, w, h) = rect;
    let compact = h < 180;
    let cols = if w < 300 { 3 } else if w < 520 { 4 } else if w < 760 { 5 } else { 6 };
    let icon_s = if compact { 34 } else if h >= 280 { 60 } else { 48 };
    let cell_w = (w / cols as i32).max(icon_s + 12);
    let cell_h = icon_s + if compact { 18 } else { 28 };
    (cols, icon_s, cell_w, cell_h)
}

fn fallback_icon_hint(eid: &str) -> Option<&'static str> {
    match eid {
        "pomodoro" | "alarm" | "time" => Some("bell"),
        "theme" | "dimmer" => Some("brightness"),
        "about" | "store" => Some("oslogo"),
        "mixer" | "piano" | "voice" | "metronome" => Some("volume"),
        "notes" => Some("note"),
        "calc" => Some("calc"),
        "switches" | "hwlab" => Some("control"),
        "sysmon" | "diag" => Some("dashboard"),
        "power" => Some("power"),
        "language" => Some("globe"),
        "weather" | "wifi" => Some("wifi"),
        "bluetooth" => Some("bluetooth"),
        "camera" => Some("camera"),
        "maps" => Some("map"),
        "sensorlog" => Some("tasks"),
        "files" => Some("folder"),
        "settings" => Some("gear"),
        _ => None,
    }
}

fn resolve_app_badge(id: &str) -> (Icon, theme::Color) {
    if let Some(m) = pkg::system_app_meta(id) {
        return (icon_from_hint(Some(m.icon)), theme::Color(m.color));
    }
    let col = pkg::list()
        .iter()
        .find(|e| e.id_str() == id)
        .map(|e| theme::Color(e.color))
        .unwrap_or(theme::BLUE);
    (
        icon_from_hint(pkg::icon_hint(id).or_else(|| fallback_icon_hint(id))),
        col,
    )
}

type HomeAppEntry = ([u8; pkg::MAX_ID_LEN], usize, [u8; pkg::MAX_TITLE_LEN], usize, u16, Icon);

fn collect_home_apps() -> (alloc::vec::Vec<HomeAppEntry>, usize) {
    let mut out = alloc::vec::Vec::new();
    let pkgs = pkg::list();

    // 1. Add built-in iOS System Apps (always present on Home Screen)
    for sys in pkg::SYSTEM_APPS {
        if !sys.show_on_home || out.len() >= pkg::MAX_PACKAGES {
            continue;
        }
        let mut id_b = [0u8; pkg::MAX_ID_LEN];
        let ilen = sys.id.len().min(pkg::MAX_ID_LEN);
        id_b[..ilen].copy_from_slice(&sys.id.as_bytes()[..ilen]);
        let mut t_b = [0u8; pkg::MAX_TITLE_LEN];
        let tlen = sys.title.len().min(pkg::MAX_TITLE_LEN);
        t_b[..tlen].copy_from_slice(&sys.title.as_bytes()[..tlen]);
        out.push((id_b, ilen, t_b, tlen, sys.color, icon_from_hint(Some(sys.icon))));
    }

    // 2. Append installed Flash /apps (skipping any ID already shown from SYSTEM_APPS)
    for entry in pkgs.iter() {
        if out.len() >= pkg::MAX_PACKAGES {
            break;
        }
        let eid = entry.id_str();
        let dup = out
            .iter()
            .any(|it| core::str::from_utf8(&it.0[..it.1]).ok() == Some(eid));
        if dup || eid == "launcher" {
            continue;
        }
        out.push((
            entry.id,
            entry.id_len as usize,
            entry.title,
            entry.title_len as usize,
            entry.color,
            icon_from_hint(pkg::icon_hint(eid).or_else(|| fallback_icon_hint(eid))),
        ));
    }
    let count = out.len();
    (out, count)
}

fn app_grid_max_scroll(rect: (i32, i32, i32, i32), total: usize) -> i32 {
    let (_, _, _, vh) = rect;
    let (cols, _, _, cell_h) = app_grid_metrics(rect);
    let rows = total.div_ceil(cols.max(1));
    let total_h = (rows as i32) * cell_h + 12;
    (total_h - vh).max(0)
}

fn draw_app_grid(canvas: &mut Canvas, rect: (i32, i32, i32, i32), press: Option<(i32, i32)>) {
    let (vx, vy, vw, vh) = rect;
    let (items, total) = collect_home_apps();
    let (cols, icon_s, cell_w, cell_h) = app_grid_metrics(rect);
    let max_scroll = app_grid_max_scroll(rect, total);
    let scroll = GRID_SCROLL.load(Ordering::Relaxed).clamp(0, max_scroll);
    let max_label_px = (cell_w - 6).max(36);
    canvas.with_clip(rect, |canvas| {
        for idx in 0..total {
            let col = (idx % cols) as i32;
            let row = (idx / cols) as i32;
            let cx = vx + col * cell_w + cell_w / 2;
            let cy = vy + row * cell_h + 8 - scroll;
            if cy + cell_h <= vy || cy >= vy + vh {
                continue;
            }
            let ix = cx - icon_s / 2;
            let pressed = components::is_pressed(press, (ix, cy, icon_s, icon_s), 6);
            let title = core::str::from_utf8(&items[idx].2[..items[idx].3]).unwrap_or("App");
            draw_ios_squircle(
                canvas,
                cx,
                cy,
                icon_s,
                items[idx].5,
                theme::Color(items[idx].4),
                Some(title),
                max_label_px,
                pressed,
            );
        }
    });
    let rows = total.div_ceil(cols.max(1));
    let total_h = ((rows as i32) * cell_h + 12).max(1);
    draw_scrollbar(canvas, vx + vw - 4, vy + 4, vh - 8, total_h, scroll, max_scroll);
}

fn touch_app_grid(x: i32, y: i32, rect: (i32, i32, i32, i32)) {
    let (vx, vy, vw, vh) = rect;
    if x < vx || x >= vx + vw || y < vy || y >= vy + vh {
        return;
    }
    let (cols, _, cell_w, cell_h) = app_grid_metrics(rect);
    let (items, total) = collect_home_apps();
    let max_scroll = app_grid_max_scroll(rect, total);
    let scroll = GRID_SCROLL.load(Ordering::Relaxed).clamp(0, max_scroll);
    let col = ((x - vx) / cell_w).max(0) as usize;
    let rel_y = y - vy - 8 + scroll;
    if rel_y < 0 || col >= cols {
        return;
    }
    let row = (rel_y / cell_h) as usize;
    let idx = row * cols + col;
    if idx < total {
        let id = core::str::from_utf8(&items[idx].0[..items[idx].1]).unwrap_or("");
        if !id.is_empty() {
            if let Some(msg) = services::sys::open_rn_app(id) {
                show_toast(msg);
            }
        }
    }
}

fn draw_ios_dock(
    canvas: &mut Canvas,
    rect: (i32, i32, i32, i32),
    apps_csv: &str,
    press: Option<(i32, i32)>,
) {
    let (rx, ry, rw, rh) = rect;
    let dock_w = rw.min(if rh >= 72 { 440 } else { 280 });
    let dx = rx + (rw - dock_w) / 2;
    let dock_bg = theme::surface();
    let rad = (rh / 2).clamp(18, 28);
    canvas.liquid_glass(dx, ry, dock_w, rh, rad, dock_bg, 255);

    let mut ids = [""; 6];
    let mut n = 0usize;
    for part in apps_csv.split(',') {
        let p = part.trim();
        if !p.is_empty() && n < ids.len() {
            ids[n] = p;
            n += 1;
        }
    }
    if n == 0 {
        return;
    }
    let icon_s = (rh - 20).clamp(32, 58);
    let slot_w = dock_w / n as i32;
    let iy = ry + (rh - icon_s) / 2;
    for (i, id) in ids[..n].iter().enumerate() {
        let cx = dx + i as i32 * slot_w + slot_w / 2;
        let (icon, col) = resolve_app_badge(id);
        let pressed = components::is_pressed(press, (cx - icon_s / 2, iy, icon_s, icon_s), 6);
        draw_ios_squircle(canvas, cx, iy, icon_s, icon, col, None, 0, pressed);
    }
}

fn touch_ios_dock(x: i32, y: i32, rect: (i32, i32, i32, i32), apps_csv: &str) {
    let (rx, ry, rw, rh) = rect;
    let dock_w = rw.min(if rh >= 72 { 440 } else { 280 });
    let dx = rx + (rw - dock_w) / 2;
    if x < dx || x >= dx + dock_w || y < ry || y >= ry + rh {
        return;
    }
    let mut ids = [""; 6];
    let mut n = 0usize;
    for part in apps_csv.split(',') {
        let p = part.trim();
        if !p.is_empty() && n < ids.len() {
            ids[n] = p;
            n += 1;
        }
    }
    if n == 0 {
        return;
    }
    let slot_w = (dock_w / n as i32).max(1);
    let idx = ((x - dx) / slot_w) as usize;
    if let Some(&id) = ids.get(idx) {
        if let Some(msg) = services::sys::open_rn_app(id) {
            show_toast(msg);
        }
    }
}

fn draw_smoked_surface(
    canvas: &mut Canvas,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    r: i32,
    pressed: bool,
) {
    let tint = if pressed {
        theme::surface_hi()
    } else {
        theme::surface()
    };
    canvas.smoked_card(x, y, w, h, r, tint, 255);
}

fn recent_list_metrics(vh: i32) -> (i32, i32) {
    let row_h = if vh < 180 { 30 } else { 44 };
    (row_h, 8)
}

fn draw_recent_list(canvas: &mut Canvas, rect: (i32, i32, i32, i32), press: Option<(i32, i32)>) {
    let (vx, vy, vw, vh) = rect;
    let (recent, count) = pkg::recent_list();
    if count == 0 {
        draw_smoked_surface(canvas, vx, vy, vw, vh, 14, false);
        canvas.text_center(
            vx + vw / 2,
            vy + vh / 2 - 4,
            "No recent React Native apps",
            1,
            theme::text_dim(),
        );
        return;
    }
    let (row_h, gap) = recent_list_metrics(vh);
    let metrics = components::scroll_list_metrics(vh, count, row_h, gap);
    let scroll = RECENT_SCROLL.load(Ordering::Relaxed).clamp(0, metrics.max_scroll);
    let item_w = if metrics.max_scroll > 0 { vw - 8 } else { vw };
    let (close_w, close_h) = if row_h >= 40 { (32, 30) } else { (26, 24) };
    canvas.with_clip((vx, vy, item_w, vh), |canvas| {
        for i in 0..count {
            let ry = vy + (i as i32) * metrics.row_step - scroll;
            if ry + row_h <= vy || ry >= vy + vh {
                continue;
            }
            let id = core::str::from_utf8(&recent[i].0[..recent[i].1]).unwrap_or("app");
            let row_rect = (vx, ry, item_w, row_h);
            let close_r = (vx + item_w - close_w - 8, ry + (row_h - close_h) / 2, close_w, close_h);
            let close_pressed = components::is_pressed(press, close_r, 2);
            let pressed = components::is_pressed(press, row_rect, 2) && !close_pressed;
            draw_smoked_surface(canvas, vx, ry, item_w, row_h, 14, pressed);
            let (icon, badge_col) = resolve_app_badge(id);
            let text_x = if row_h >= 40 {
                let bx = vx + 8;
                let by = ry + (row_h - 28) / 2;
                canvas.round_rect(bx, by, 28, 28, 7, badge_col);
                icons::draw(canvas, bx + 6, by + 6, icon, 1, theme::rgb(255, 255, 255));
                bx + 36
            } else {
                vx + 14
            };
            let max_px = (close_r.0 - text_x - 8).max(24);
            canvas.text(
                text_x,
                ry + (row_h - 8) / 2,
                truncate_px(id, max_px, 1),
                1,
                theme::text(),
            );
            components::button(
                canvas,
                close_r,
                "X",
                ButtonStyle::Danger,
                close_pressed,
            );
        }
    });
    let total_h = (count as i32) * metrics.row_step - gap;
    draw_scrollbar(canvas, vx + vw - 4, vy, vh, total_h, scroll, metrics.max_scroll);
}

fn touch_recent_list(x: i32, y: i32, rect: (i32, i32, i32, i32)) {
    let (vx, _, vw, vh) = rect;
    let (recent, count) = pkg::recent_list();
    let (row_h, gap) = recent_list_metrics(vh);
    let metrics = components::scroll_list_metrics(vh, count, row_h, gap);
    let scroll = RECENT_SCROLL.load(Ordering::Relaxed).clamp(0, metrics.max_scroll);
    let item_w = if metrics.max_scroll > 0 { vw - 8 } else { vw };
    let close_w = if row_h >= 40 { 32 } else { 26 };
    let Some(i) = components::scroll_list_hit(x, y, rect, count, row_h, gap, scroll) else {
        return;
    };
    let id = core::str::from_utf8(&recent[i].0[..recent[i].1]).unwrap_or("");
    if !id.is_empty() {
        if x >= vx + item_w - close_w - 12 {
            pkg::recent_remove(id);
            mark_dirty();
        } else if let Some(msg) = services::sys::open_rn_app(id) {
            show_toast(msg);
        }
    }
}

fn list_row_metrics(vh: i32) -> (i32, i32) {
    let row_h = if vh < 150 {
        26
    } else if vh < 200 {
        34
    } else {
        44
    };
    (row_h, 6)
}

fn list_item_count(source: &str) -> usize {
    match source {
        "wifi_aps" => {
            #[cfg(feature = "chip-esp32p4")]
            { crate::drivers::wifi::aps().1 }
            #[cfg(all(not(feature = "chip-esp32p4"), feature = "drv-wifi-s3"))]
            { crate::drivers::wifi_s3::aps().1 }
            #[cfg(not(any(feature = "chip-esp32p4", feature = "drv-wifi-s3")))]
            { 0 }
        }
        "ble_devices" => {
            #[cfg(feature = "chip-esp32p4")]
            { crate::drivers::ble::devices().1 }
            #[cfg(all(not(feature = "chip-esp32p4"), feature = "drv-ble-s3"))]
            { crate::drivers::ble_s3::devices().1 }
            #[cfg(not(any(feature = "chip-esp32p4", feature = "drv-ble-s3")))]
            { 0 }
        }
        "pkg_remote" => pkg::remote_catalog().1,
        "pkg_installed" => pkg::list().len(),
        "fs_files" => crate::kernel::storage::list().iter().flatten().count(),
        "sd_files" => {
            if crate::drivers::sdcard::info().mounted {
                crate::drivers::sdcard::list().1
            } else {
                0
            }
        }
        "tasks" => crate::kernel::executor::EXECUTOR.task_info().len(),
        "services" => crate::kernel::service::list().iter().flatten().count(),
        "dmesg" => crate::kernel::dmesg::recent_lines(32).len(),
        "notifs" => crate::services::notify::snapshot().1,
        "gpio_pins" => crate::drivers::gpio_ports::list().len(),
        "i2c_devs" => crate::services::i2c::cached().1,
        _ => 0,
    }
}

fn draw_dynamic_list(
    canvas: &mut Canvas,
    rect: (i32, i32, i32, i32),
    source: &str,
    press: Option<(i32, i32)>,
) {
    let (vx, vy, vw, vh) = rect;
    let (row_h, gap) = list_row_metrics(vh);
    let total_count = list_item_count(source);
    let metrics = components::scroll_list_metrics(vh, total_count, row_h, gap);
    let scroll = LIST_SCROLL.load(Ordering::Relaxed).clamp(0, metrics.max_scroll);
    let item_w = if metrics.max_scroll > 0 { vw - 8 } else { vw };

    canvas.with_clip((vx, vy, item_w, vh), |canvas| {
    match source {
        "wifi_aps" => {
            #[cfg(feature = "chip-esp32p4")]
            let (aps, count) = crate::drivers::wifi::aps();
            #[cfg(all(not(feature = "chip-esp32p4"), feature = "drv-wifi-s3"))]
            let (aps, count) = crate::drivers::wifi_s3::aps();
            #[cfg(not(any(feature = "chip-esp32p4", feature = "drv-wifi-s3")))]
            let (aps, count): ([u8; 0], usize) = ([], 0);

            if count == 0 {
                draw_smoked_surface(canvas, vx, vy, vw, vh, 14, false);
                canvas.text_center(vx + vw / 2, vy + vh / 2 - 4, "Tap Scan APs to discover networks", 1, theme::text_dim());
                return;
            }
            #[cfg(any(feature = "chip-esp32p4", feature = "drv-wifi-s3"))]
            for (i, ap) in aps[..count].iter().enumerate() {
                let ry = vy + (i as i32) * metrics.row_step - scroll;
                if ry + row_h <= vy || ry >= vy + vh {
                    continue;
                }
                let rr = (vx, ry, item_w, row_h);
                let mut meta = FmtBuf::<24>::new();
                let _ = write!(meta, "CH{} {}dBm", ap.channel, ap.rssi);
                let col = if ap.rssi >= -65 { theme::GREEN } else if ap.rssi >= -82 { theme::AMBER } else { theme::text_dim() };
                components::list_row(canvas, rr, ap.ssid_str(), meta.as_str(), col, components::is_pressed(press, rr, 2));
            }
            #[cfg(not(any(feature = "chip-esp32p4", feature = "drv-wifi-s3")))]
            let _ = (aps, press);
        }
        "ble_devices" => {
            #[cfg(feature = "chip-esp32p4")]
            let (devs, count) = crate::drivers::ble::devices();
            #[cfg(all(not(feature = "chip-esp32p4"), feature = "drv-ble-s3"))]
            let (devs, count) = crate::drivers::ble_s3::devices();
            #[cfg(not(any(feature = "chip-esp32p4", feature = "drv-ble-s3")))]
            let (devs, count): ([u8; 0], usize) = ([], 0);

            if count == 0 {
                draw_smoked_surface(canvas, vx, vy, vw, vh, 14, false);
                canvas.text_center(vx + vw / 2, vy + vh / 2 - 4, "Tap Scan BLE to discover devices", 1, theme::text_dim());
                return;
            }
            #[cfg(feature = "chip-esp32p4")]
            for (i, d) in devs[..count].iter().enumerate() {
                let ry = vy + (i as i32) * metrics.row_step - scroll;
                if ry + row_h <= vy || ry >= vy + vh {
                    continue;
                }
                let rr = (vx, ry, item_w, row_h);
                let mut label = FmtBuf::<32>::new();
                let nlen = (d.name_len as usize).min(d.name.len());
                if let Ok(s) = core::str::from_utf8(&d.name[..nlen]) {
                    if !s.is_empty() {
                        let _ = label.write_str(s);
                    }
                }
                if label.as_str().is_empty() {
                    let _ = write!(
                        label,
                        "{:02X}:{:02X}:{:02X}:{:02X}:{:02X}:{:02X}",
                        d.addr[0], d.addr[1], d.addr[2], d.addr[3], d.addr[4], d.addr[5]
                    );
                }
                let mut meta = FmtBuf::<16>::new();
                let _ = write!(meta, "{}dBm", d.rssi);
                let col = if d.rssi >= -65 { theme::GREEN } else { theme::BLUE };
                components::list_row(canvas, rr, label.as_str(), meta.as_str(), col, components::is_pressed(press, rr, 2));
            }
            #[cfg(all(not(feature = "chip-esp32p4"), feature = "drv-ble-s3"))]
            for (i, d) in devs[..count].iter().enumerate() {
                let ry = vy + (i as i32) * metrics.row_step - scroll;
                if ry + row_h <= vy || ry >= vy + vh {
                    continue;
                }
                let rr = (vx, ry, item_w, row_h);
                let mut label = FmtBuf::<32>::new();
                let nm = d.name_str();
                if !nm.is_empty() {
                    let _ = label.write_str(nm);
                } else if let Some(vendor) = d.manufacturer_id.and_then(crate::drivers::ble_s3::manufacturer_name) {
                    let _ = write!(label, "{} ({:02X}:{:02X})", vendor, d.addr[4], d.addr[5]);
                } else {
                    let _ = write!(
                        label,
                        "{:02X}:{:02X}:{:02X}:{:02X}:{:02X}:{:02X}",
                        d.addr[0], d.addr[1], d.addr[2], d.addr[3], d.addr[4], d.addr[5]
                    );
                }
                let is_conn = matches!(
                    crate::drivers::ble_s3::connection_state(),
                    crate::drivers::ble_s3::BleConnectionState::Connected { addr, .. } if addr == d.addr
                );
                let mut meta = FmtBuf::<20>::new();
                if is_conn {
                    let _ = write!(meta, "Conn {}dBm", d.rssi);
                } else {
                    let _ = write!(meta, "{}dBm", d.rssi);
                }
                let col = if is_conn || d.rssi >= -65 { theme::GREEN } else { theme::BLUE };
                components::list_row(canvas, rr, label.as_str(), meta.as_str(), col, components::is_pressed(press, rr, 2));
            }
            #[cfg(not(any(feature = "chip-esp32p4", feature = "drv-ble-s3")))]
            let _ = (devs, press);
        }
        "pkg_remote" => {
            let (remote, count, status) = pkg::remote_catalog();
            if count == 0 {
                draw_smoked_surface(canvas, vx, vy, vw, vh, 14, false);
                canvas.text_center(vx + vw / 2, vy + vh / 2 - 4, status, 1, theme::text_dim());
                return;
            }
            for (i, item) in remote.iter().take(count).enumerate() {
                let ry = vy + (i as i32) * metrics.row_step - scroll;
                if ry + row_h <= vy || ry >= vy + vh {
                    continue;
                }
                let installed = pkg::is_installed(item.id_str());
                let p = theme::current();
                let btn_w = 68;
                let btn_r = (vx + item_w - btn_w - 8, ry + 4, btn_w, (row_h - 8).max(20));
                let btn_pressed = components::is_pressed(press, btn_r, 3);
                let row_pressed = components::is_pressed(press, (vx, ry, item_w, row_h), 2) && !btn_pressed;
                draw_smoked_surface(canvas, vx, ry, item_w, row_h, 14, row_pressed);
                let title_fit = truncate_px(item.title_str(), (item_w - btn_w - 28).max(32), 1);
                let ty = ry + (row_h - 8) / 2;
                canvas.text(vx + 14, ty, title_fit, 1, p.text);
                let desc = item.desc_str();
                if !desc.is_empty() && item_w >= 300 {
                    let desc_x = vx + 14 + Canvas::text_width(title_fit, 1) + 12;
                    let desc_max = (btn_r.0 - 10) - desc_x;
                    if desc_max >= 48 {
                        canvas.text(desc_x, ty, truncate_px(desc, desc_max, 1), 1, p.text_dim);
                    }
                }
                components::button(
                    canvas,
                    btn_r,
                    if installed { "OPEN" } else { "GET" },
                    if installed { ButtonStyle::Secondary } else { ButtonStyle::Primary },
                    btn_pressed,
                );
            }
        }
        "pkg_installed" => {
            let list = pkg::list();
            let mut drawn = 0usize;
            for entry in list.iter() {
                let ry = vy + (drawn as i32) * metrics.row_step - scroll;
                drawn += 1;
                if ry + row_h <= vy || ry >= vy + vh {
                    continue;
                }
                let rr = (vx, ry, item_w, row_h);
                components::list_row(
                    canvas,
                    rr,
                    entry.id_str(),
                    entry.title_str(),
                    theme::accent(),
                    components::is_pressed(press, rr, 2),
                );
            }
            if drawn == 0 {
                draw_smoked_surface(canvas, vx, vy, vw, vh, 14, false);
                canvas.text_center(vx + vw / 2, vy + vh / 2 - 4, "No /apps installed yet", 1, theme::text_dim());
            }
        }
        "fs_files" => {
            let files = crate::kernel::storage::list();
            let mut drawn = 0usize;
            for entry in files.iter().flatten() {
                let ry = vy + (drawn as i32) * metrics.row_step - scroll;
                drawn += 1;
                if ry + row_h <= vy || ry >= vy + vh {
                    continue;
                }
                let rr = (vx, ry, item_w, row_h);
                let mut meta = FmtBuf::<16>::new();
                let _ = write!(meta, "{} B", entry.size);
                components::list_row(
                    canvas,
                    rr,
                    entry.name_str(),
                    meta.as_str(),
                    theme::AMBER,
                    components::is_pressed(press, rr, 2),
                );
            }
            if drawn == 0 {
                draw_smoked_surface(canvas, vx, vy, vw, vh, 14, false);
                canvas.text_center(vx + vw / 2, vy + vh / 2 - 4, "No files in /home", 1, theme::text_dim());
            }
        }
        "sd_files" => {
            let sd = crate::drivers::sdcard::info();
            if !sd.mounted {
                draw_smoked_surface(canvas, vx, vy, vw, vh, 14, false);
                canvas.text_center(vx + vw / 2, vy + vh / 2 - 4, "No SD Card - tap Refresh SD", 1, theme::text_dim());
                return;
            }
            let (files, count) = crate::drivers::sdcard::list();
            if count == 0 {
                draw_smoked_surface(canvas, vx, vy, vw, vh, 14, false);
                canvas.text_center(vx + vw / 2, vy + vh / 2 - 4, "SD Card (/sd) is empty", 1, theme::text_dim());
                return;
            }
            for (i, entry) in files[..count].iter().flatten().enumerate() {
                let ry = vy + (i as i32) * metrics.row_step - scroll;
                if ry + row_h <= vy || ry >= vy + vh {
                    continue;
                }
                let rr = (vx, ry, item_w, row_h);
                let mut meta = FmtBuf::<16>::new();
                if entry.is_dir {
                    let _ = meta.write_str("<DIR>");
                } else if entry.size >= 1024 {
                    let _ = write!(meta, "{} KiB", entry.size / 1024);
                } else {
                    let _ = write!(meta, "{} B", entry.size);
                }
                components::list_row(
                    canvas,
                    rr,
                    entry.name_str(),
                    meta.as_str(),
                    if entry.is_dir { theme::BLUE } else { theme::GREEN },
                    components::is_pressed(press, rr, 2),
                );
            }
        }
        "tasks" => {
            let tasks = crate::kernel::executor::EXECUTOR.task_info();
            if tasks.is_empty() {
                draw_smoked_surface(canvas, vx, vy, vw, vh, 14, false);
                canvas.text_center(vx + vw / 2, vy + vh / 2 - 4, "No scheduled tasks", 1, theme::text_dim());
                return;
            }
            for (i, t) in tasks.iter().enumerate() {
                let ry = vy + (i as i32) * metrics.row_step - scroll;
                if ry + row_h <= vy || ry >= vy + vh {
                    continue;
                }
                let rr = (vx, ry, item_w, row_h);
                let mut left = FmtBuf::<32>::new();
                let _ = write!(left, "#{} {}", t.id, t.name);
                let mut meta = FmtBuf::<24>::new();
                let _ = write!(meta, "{} ({})", t.state, t.polls);
                let col = match t.state {
                    "ready" => theme::GREEN,
                    "waiting" => theme::BLUE,
                    _ => theme::text_dim(),
                };
                components::list_row(
                    canvas,
                    rr,
                    left.as_str(),
                    meta.as_str(),
                    col,
                    components::is_pressed(press, rr, 2),
                );
            }
        }
        "services" => {
            let svcs = crate::kernel::service::list();
            let mut drawn = 0usize;
            for entry in svcs.iter().flatten() {
                let ry = vy + (drawn as i32) * metrics.row_step - scroll;
                drawn += 1;
                if ry + row_h <= vy || ry >= vy + vh {
                    continue;
                }
                let rr = (vx, ry, item_w, row_h);
                let mut left = FmtBuf::<32>::new();
                let _ = write!(left, "{} [{}]", entry.name, entry.kind);
                let col = match entry.state {
                    crate::kernel::service::ServiceState::Running => theme::GREEN,
                    crate::kernel::service::ServiceState::Starting => theme::AMBER,
                    crate::kernel::service::ServiceState::Failed => theme::RED,
                    crate::kernel::service::ServiceState::Stopped => theme::text_dim(),
                };
                components::list_row(
                    canvas,
                    rr,
                    left.as_str(),
                    entry.state.as_str(),
                    col,
                    components::is_pressed(press, rr, 2),
                );
            }
            if drawn == 0 {
                draw_smoked_surface(canvas, vx, vy, vw, vh, 14, false);
                canvas.text_center(vx + vw / 2, vy + vh / 2 - 4, "No services registered", 1, theme::text_dim());
            }
        }
        "dmesg" => {
            let logs = crate::kernel::dmesg::recent_lines(32);
            let mut drawn = 0usize;
            for line in &logs {
                let ry = vy + (drawn as i32) * metrics.row_step - scroll;
                drawn += 1;
                if ry + row_h <= vy || ry >= vy + vh {
                    continue;
                }
                let rr = (vx, ry, item_w, row_h);
                let col = if line.contains("err") || line.contains("ERR") || line.contains("fail") {
                    theme::RED
                } else if line.contains("warn") || line.contains("WARN") {
                    theme::AMBER
                } else {
                    theme::accent()
                };
                components::list_row(
                    canvas,
                    rr,
                    line.as_str(),
                    "log",
                    col,
                    components::is_pressed(press, rr, 2),
                );
            }
            if drawn == 0 {
                draw_smoked_surface(canvas, vx, vy, vw, vh, 14, false);
                canvas.text_center(vx + vw / 2, vy + vh / 2 - 4, "Kernel log is empty", 1, theme::text_dim());
            }
        }
        "notifs" => {
            let (items, count) = crate::services::notify::snapshot();
            if count == 0 {
                draw_smoked_surface(canvas, vx, vy, vw, vh, 14, false);
                canvas.text_center(vx + vw / 2, vy + vh / 2 - 4, "No notifications", 1, theme::text_dim());
                return;
            }
            for (i, it) in items[..count].iter().enumerate() {
                let ry = vy + (i as i32) * metrics.row_step - scroll;
                if ry + row_h <= vy || ry >= vy + vh {
                    continue;
                }
                let rr = (vx, ry, item_w, row_h);
                let mut left = FmtBuf::<72>::new();
                let _ = write!(left, "{}: {}", it.title_str(), it.body_str());
                let col = if it.read { theme::text_dim() } else { theme::accent() };
                components::list_row(
                    canvas,
                    rr,
                    left.as_str(),
                    it.time_str(),
                    col,
                    components::is_pressed(press, rr, 2),
                );
            }
        }
        "gpio_pins" => {
            use crate::drivers::gpio_ports::{self, PinMode};
            let pins = gpio_ports::list();
            if pins.is_empty() {
                draw_smoked_surface(canvas, vx, vy, vw, vh, 14, false);
                canvas.text_center(vx + vw / 2, vy + vh / 2 - 4, "No expansion pins on board", 1, theme::text_dim());
                return;
            }
            for (i, p) in pins.iter().enumerate() {
                let ry = vy + (i as i32) * metrics.row_step - scroll;
                if ry + row_h <= vy || ry >= vy + vh {
                    continue;
                }
                let rr = (vx, ry, item_w, row_h);
                let mut left = FmtBuf::<48>::new();
                let _ = write!(left, "{} · {} ({})", p.port, p.label, p.kind);
                let mut right_buf = FmtBuf::<20>::new();
                let col = match gpio_ports::state(p.gpio) {
                    Some(st) if st.mode == PinMode::Analog => {
                        let _ = write!(right_buf, "{}mV", st.adc_mv);
                        theme::PURPLE
                    }
                    Some(st) if st.mode == PinMode::Pwm => {
                        let _ = write!(right_buf, "PWM {}%", st.pwm_duty);
                        theme::accent()
                    }
                    Some(st) if st.mode == PinMode::Output && st.high => {
                        let _ = right_buf.write_str("OUT HIGH");
                        theme::GREEN
                    }
                    Some(st) if st.mode == PinMode::Output => {
                        let _ = right_buf.write_str("OUT LOW");
                        theme::AMBER
                    }
                    Some(st) if st.mode == PinMode::Input && st.high => {
                        let _ = right_buf.write_str("IN HIGH");
                        theme::BLUE
                    }
                    Some(st) if st.mode == PinMode::Input => {
                        let _ = right_buf.write_str("IN LOW");
                        theme::text_dim()
                    }
                    _ => {
                        let _ = right_buf.write_str("IDLE");
                        theme::text_dim()
                    }
                };
                components::list_row(
                    canvas,
                    rr,
                    left.as_str(),
                    right_buf.as_str(),
                    col,
                    components::is_pressed(press, rr, 2),
                );
            }
        }
        "i2c_devs" => {
            let (addrs, count, scanned) = crate::services::i2c::cached();
            if !scanned {
                draw_smoked_surface(canvas, vx, vy, vw, vh, 14, false);
                canvas.text_center(vx + vw / 2, vy + vh / 2 - 4, "Tap Scan I2C to probe bus", 1, theme::text_dim());
                return;
            }
            if count == 0 {
                draw_smoked_surface(canvas, vx, vy, vw, vh, 14, false);
                canvas.text_center(vx + vw / 2, vy + vh / 2 - 4, "No I2C devices found", 1, theme::text_dim());
                return;
            }
            for i in 0..count {
                let ry = vy + (i as i32) * metrics.row_step - scroll;
                if ry + row_h <= vy || ry >= vy + vh {
                    continue;
                }
                let rr = (vx, ry, item_w, row_h);
                let addr = addrs[i];
                let mut left = FmtBuf::<48>::new();
                let _ = write!(left, "0x{:02X} · {}", addr, crate::services::i2c::identify(addr));
                components::list_row(
                    canvas,
                    rr,
                    left.as_str(),
                    "I2C0",
                    theme::accent(),
                    components::is_pressed(press, rr, 2),
                );
            }
        }
        _ => {}
    }
    });

    let total_h = (total_count as i32) * metrics.row_step - gap;
    draw_scrollbar(canvas, vx + vw - 4, vy, vh, total_h, scroll, metrics.max_scroll);
}

fn touch_dynamic_list(x: i32, y: i32, rect: (i32, i32, i32, i32), source: &str, target_key: &str) {
    let (vx, _, vw, vh) = rect;
    let (row_h, gap) = list_row_metrics(vh);
    let total_count = list_item_count(source);
    let metrics = components::scroll_list_metrics(vh, total_count, row_h, gap);
    let scroll = LIST_SCROLL.load(Ordering::Relaxed).clamp(0, metrics.max_scroll);
    let item_w = if metrics.max_scroll > 0 { vw - 8 } else { vw };
    let Some(idx) = components::scroll_list_hit(x, y, rect, total_count, row_h, gap, scroll) else {
        return;
    };
    match source {
        "wifi_aps" => {
            #[cfg(feature = "chip-esp32p4")]
            let (aps, count) = crate::drivers::wifi::aps();
            #[cfg(all(not(feature = "chip-esp32p4"), feature = "drv-wifi-s3"))]
            let (aps, count) = crate::drivers::wifi_s3::aps();
            #[cfg(any(feature = "chip-esp32p4", feature = "drv-wifi-s3"))]
            if idx < count && !target_key.is_empty() {
                app_vm::set_str(target_key, aps[idx].ssid_str());
                show_toast("AP selected - tap Password");
                mark_dirty();
            }
        }
        "ble_devices" => {
            #[cfg(feature = "chip-esp32p4")]
            let (devs, count) = crate::drivers::ble::devices();
            #[cfg(all(not(feature = "chip-esp32p4"), feature = "drv-ble-s3"))]
            let (devs, count) = crate::drivers::ble_s3::devices();
            #[cfg(any(feature = "chip-esp32p4", feature = "drv-ble-s3"))]
            if idx < count {
                let d = &devs[idx];
                // 32-byte max BLE name + 20-byte " (AA:BB:CC:DD:EE:FF)" needs >= 52 bytes so MAC isn't truncated.
                let mut sel = FmtBuf::<64>::new();
                let nlen = (d.name_len as usize).min(d.name.len());
                let nm = core::str::from_utf8(&d.name[..nlen]).unwrap_or("").trim();
                let a = d.addr;
                if !nm.is_empty() {
                    let _ = write!(
                        sel,
                        "{} ({:02X}:{:02X}:{:02X}:{:02X}:{:02X}:{:02X})",
                        nm, a[0], a[1], a[2], a[3], a[4], a[5]
                    );
                } else {
                    let _ = write!(
                        sel,
                        "{:02X}:{:02X}:{:02X}:{:02X}:{:02X}:{:02X}",
                        a[0], a[1], a[2], a[3], a[4], a[5]
                    );
                }
                if !target_key.is_empty() {
                    app_vm::set_str(target_key, sel.as_str());
                }
                show_toast("BLE device selected");
                mark_dirty();
            }
        }
        "pkg_remote" => {
            let (remote, _, _) = pkg::remote_catalog();
            if let Some(item) = remote.get(idx) {
                let id = item.id_str();
                if x >= vx + item_w - 84 {
                    if pkg::is_installed(id) {
                        if let Some(msg) = services::sys::open_rn_app(id) {
                            show_toast(msg);
                        }
                    } else {
                        match pkg::spawn_install_remote(id) {
                            Ok(()) => show_toast("Downloading app..."),
                            Err(e) => show_toast(e),
                        }
                    }
                    mark_dirty();
                } else if !target_key.is_empty() {
                    app_vm::set_str(target_key, id);
                    show_toast("Selected app");
                    mark_dirty();
                }
            }
        }
        "pkg_installed" => {
            let list = pkg::list();
            if let Some(entry) = list.get(idx) {
                if !target_key.is_empty() {
                    app_vm::set_str(target_key, entry.id_str());
                    show_toast("Selected app");
                    mark_dirty();
                } else if let Some(msg) = services::sys::open_rn_app(entry.id_str()) {
                    show_toast(msg);
                }
            }
        }
        "fs_files" => {
            let files = crate::kernel::storage::list();
            if let Some(entry) = files.iter().flatten().nth(idx) {
                if !target_key.is_empty() {
                    app_vm::set_str(target_key, entry.name_str());
                    show_toast("Selected internal file");
                    mark_dirty();
                }
            }
        }
        "sd_files" => {
            let (files, count) = crate::drivers::sdcard::list();
            if idx < count {
                if let Some(entry) = files[idx] {
                    if !target_key.is_empty() {
                        app_vm::set_str(target_key, entry.name_str());
                        show_toast("Selected SD file");
                        mark_dirty();
                    }
                }
            }
        }
        "tasks" => {
            let tasks = crate::kernel::executor::EXECUTOR.task_info();
            if let Some(t) = tasks.get(idx) {
                if !target_key.is_empty() {
                    let mut sel = FmtBuf::<48>::new();
                    let _ = write!(sel, "#{} {}", t.id, t.name);
                    app_vm::set_str(target_key, sel.as_str());
                }
                show_toast(t.name);
                mark_dirty();
            }
        }
        "services" => {
            let svcs = crate::kernel::service::list();
            if let Some(entry) = svcs.iter().flatten().nth(idx) {
                if !target_key.is_empty() {
                    app_vm::set_str(target_key, entry.name);
                }
                show_toast(entry.detail);
                mark_dirty();
            }
        }
        "dmesg" => {
            let logs = crate::kernel::dmesg::recent_lines(32);
            if let Some(line) = logs.get(idx) {
                if !target_key.is_empty() {
                    app_vm::set_str(target_key, line.as_str());
                }
                show_toast(truncate(line.as_str(), 32));
                mark_dirty();
            }
        }
        "notifs" => {
            let _ = crate::services::notify::mark_read_at(idx);
            let (items, count) = crate::services::notify::snapshot();
            if idx < count {
                let it = &items[idx];
                let mut msg = FmtBuf::<72>::new();
                let _ = write!(msg, "{}. {}", it.title_str(), it.body_str());
                if !target_key.is_empty() {
                    app_vm::set_str(target_key, msg.as_str());
                }
                show_toast(truncate(msg.as_str(), 32));
                mark_dirty();
            }
        }
        "gpio_pins" => {
            let pins = crate::drivers::gpio_ports::list();
            if let Some(p) = pins.get(idx) {
                if !target_key.is_empty() {
                    app_vm::set_str(target_key, p.label);
                }
                show_toast(p.label);
                mark_dirty();
            }
        }
        "i2c_devs" => {
            let (addrs, count, _) = crate::services::i2c::cached();
            if idx < count {
                let addr = addrs[idx];
                let mut label = FmtBuf::<48>::new();
                let _ = write!(label, "0x{:02X} {}", addr, crate::services::i2c::identify(addr));
                if !target_key.is_empty() {
                    app_vm::set_str(target_key, label.as_str());
                }
                show_toast(truncate(label.as_str(), 32));
                mark_dirty();
            }
        }
        _ => {}
    }
}
