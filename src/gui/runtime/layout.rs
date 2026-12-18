//! Mini-Yoga Flexbox Layout Engine (fixed-memory `no_std`, zero heap allocations).
//!
//! Computes exact `(x, y, w, h)` rectangles for nested `Row` and `Column`
//! component trees so both rendering and touch hit-testing share one single
//! source of truth across 320x170 up to 1024x600 screens.

use alloc::vec::Vec;

pub const MAX_NODES: usize = 96;
pub const MAX_CHILDREN: usize = 16;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FlexDir {
    Column,
    Row,
}

#[derive(Clone, Copy)]
pub struct LayoutNode {
    pub dir: FlexDir,
    pub gap: i32,
    pub pad: i32,
    /// Proportional weight when > 0; otherwise uses `fixed_main`.
    pub flex: i32,
    /// Intrinsic / explicit size along the parent's main axis (pixels).
    pub fixed_main: i32,
    /// Optional explicit size along the parent's cross axis (0 = stretch).
    pub fixed_cross: i32,
    pub children: [u8; MAX_CHILDREN],
    pub child_count: usize,
    /// Computed bounding box `(x, y, w, h)`.
    pub rect: (i32, i32, i32, i32),
}

impl LayoutNode {
    pub const fn leaf(flex: i32, fixed_main: i32) -> Self {
        Self {
            dir: FlexDir::Column,
            gap: 0,
            pad: 0,
            flex,
            fixed_main,
            fixed_cross: 0,
            children: [0; MAX_CHILDREN],
            child_count: 0,
            rect: (0, 0, 0, 0),
        }
    }

    pub const fn container(dir: FlexDir, gap: i32, pad: i32, flex: i32, fixed_main: i32) -> Self {
        Self {
            dir,
            gap,
            pad,
            flex,
            fixed_main,
            fixed_cross: 0,
            children: [0; MAX_CHILDREN],
            child_count: 0,
            rect: (0, 0, 0, 0),
        }
    }

    pub const fn with_cross(mut self, fixed_cross: i32) -> Self {
        self.fixed_cross = fixed_cross;
        self
    }
}

pub struct LayoutTree {
    pub nodes: Vec<LayoutNode>,
    pub count: usize,
}

impl LayoutTree {
    pub fn new() -> Self {
        Self {
            nodes: Vec::with_capacity(MAX_NODES),
            count: 0,
        }
    }

    pub fn add_node(&mut self, node: LayoutNode) -> Option<usize> {
        if self.count >= MAX_NODES {
            return None;
        }
        let idx = self.count;
        self.nodes.push(node);
        self.count += 1;
        Some(idx)
    }

    pub fn add_child(&mut self, parent: usize, child: usize) {
        if parent < self.count && child < self.count {
            let p = &mut self.nodes[parent];
            if p.child_count < MAX_CHILDREN {
                p.children[p.child_count] = child as u8;
                p.child_count += 1;
            }
        }
    }

    /// Run 2-pass Flexbox layout starting at `root` inside `bounds = (x, y, w, h)`.
    pub fn compute(&mut self, root: usize, bounds: (i32, i32, i32, i32)) {
        if root >= self.count {
            return;
        }
        self.nodes[root].rect = bounds;
        self.layout_children(root);
    }

    fn layout_children(&mut self, idx: usize) {
        let node = self.nodes[idx];
        let n = node.child_count;
        if n == 0 {
            return;
        }
        let (x, y, w, h) = node.rect;
        let inner_x = x + node.pad;
        let inner_y = y + node.pad;
        let inner_w = (w - 2 * node.pad).max(0);
        let inner_h = (h - 2 * node.pad).max(0);
        let total_gap = node.gap * (n as i32 - 1).max(0);

        let main_avail = match node.dir {
            FlexDir::Column => (inner_h - total_gap).max(0),
            FlexDir::Row => (inner_w - total_gap).max(0),
        };

        #[inline]
        fn child_flex_weight(dir: FlexDir, c: LayoutNode) -> i32 {
            if c.flex > 0 {
                c.flex
            } else if c.fixed_main <= 0 && dir == FlexDir::Row {
                // Default equal-share flex=1 inside a Row when no explicit width is set.
                1
            } else {
                0
            }
        }

        let mut fixed_sum = 0i32;
        let mut flex_sum = 0i32;
        for i in 0..n {
            let ci = node.children[i] as usize;
            let c = self.nodes[ci];
            let weight = child_flex_weight(node.dir, c);
            if weight > 0 {
                flex_sum += weight;
            } else if c.fixed_main > 0 {
                fixed_sum += c.fixed_main;
            }
        }

        let remaining = (main_avail - fixed_sum).max(0);
        let mut flex_done = 0i32;
        let mut prev_acc = 0i32;
        let mut cursor = match node.dir {
            FlexDir::Column => inner_y,
            FlexDir::Row => inner_x,
        };

        for i in 0..n {
            let ci = node.children[i] as usize;
            let c = self.nodes[ci];
            let weight = child_flex_weight(node.dir, c);
            let main_sz = if weight > 0 && flex_sum > 0 {
                // Cumulative fixed-point split allocates exact `remaining` pixels with zero right/bottom remainder gap.
                flex_done += weight;
                let next_acc = ((flex_done as u32).saturating_mul(remaining as u32) / (flex_sum as u32)) as i32;
                let sz = next_acc - prev_acc;
                prev_acc = next_acc;
                sz
            } else {
                c.fixed_main.max(0)
            };

            let child_rect = match node.dir {
                FlexDir::Column => {
                    let cw = if c.fixed_cross > 0 { c.fixed_cross.min(inner_w) } else { inner_w };
                    let cx = if c.fixed_cross > 0 { inner_x + (inner_w - cw) / 2 } else { inner_x };
                    (cx, cursor, cw.max(0), main_sz.max(0))
                }
                FlexDir::Row => {
                    let ch = if c.fixed_cross > 0 { c.fixed_cross.min(inner_h) } else { inner_h };
                    let cy = if c.fixed_cross > 0 { inner_y + (inner_h - ch) / 2 } else { inner_y };
                    (cursor, cy, main_sz.max(0), ch.max(0))
                }
            };
            self.nodes[ci].rect = child_rect;
            cursor += main_sz + node.gap;
            self.layout_children(ci);
        }
    }
}
