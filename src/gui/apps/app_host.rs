//! Thin shell host screen delegating to the React-Native-inspired UI Runtime
//! ([`super::super::runtime::fabric`]).

use super::super::canvas::Canvas;
use super::super::runtime::fabric;
use super::super::screens::Frame;

pub fn draw(canvas: &mut Canvas, frame: &Frame) {
    fabric::draw(canvas, frame);
}

pub fn on_touch(x: i32, y: i32, width: i32, height: i32) {
    fabric::on_touch(x, y, width, height);
}
