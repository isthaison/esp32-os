//! Minimal `no_std` PNG-to-RGB565 decoder for 256x256 Google Maps tiles.

use alloc::vec;
use alloc::vec::Vec;

use crate::gui::theme;

pub struct DecodedPng {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u16>,
}

pub fn decode_png_rgb565(data: &[u8]) -> Option<DecodedPng> {
    const SIG: [u8; 8] = [137, 80, 78, 71, 13, 10, 26, 10];
    if data.len() < 33 || data[..8] != SIG {
        return None;
    }

    let mut pos = 8usize;
    let mut width = 0usize;
    let mut height = 0usize;
    let mut bit_depth = 0u8;
    let mut color_type = 0u8;
    let mut palette: Vec<[u8; 3]> = Vec::new();
    let mut idat: Vec<u8> = Vec::new();

    while pos + 12 <= data.len() {
        let len = u32::from_be_bytes([data[pos], data[pos + 1], data[pos + 2], data[pos + 3]]) as usize;
        let kind = &data[pos + 4..pos + 8];
        let payload_start = pos + 8;
        let payload_end = payload_start.checked_add(len)?;
        if payload_end + 4 > data.len() {
            break;
        }
        let payload = &data[payload_start..payload_end];

        match kind {
            b"IHDR" if payload.len() >= 13 => {
                width = u32::from_be_bytes([payload[0], payload[1], payload[2], payload[3]]) as usize;
                height = u32::from_be_bytes([payload[4], payload[5], payload[6], payload[7]]) as usize;
                bit_depth = payload[8];
                color_type = payload[9];
                if payload[12] != 0
                    || !matches!(bit_depth, 1 | 2 | 4 | 8)
                    || width == 0
                    || height == 0
                    || width > 512
                    || height > 512
                {
                    return None;
                }
            }
            b"PLTE" => {
                for chunk in payload.chunks_exact(3) {
                    palette.push([chunk[0], chunk[1], chunk[2]]);
                }
            }
            b"IDAT" => {
                idat.extend_from_slice(payload);
            }
            b"IEND" => break,
            _ => {}
        }
        pos = payload_end + 4;
    }

    if width == 0 || height == 0 || idat.is_empty() {
        return None;
    }

    let channels: usize = match color_type {
        0 => 1,
        2 => 3,
        3 => 1,
        4 => 2,
        6 => 4,
        _ => return None,
    };
    let bits_per_pixel = channels * bit_depth as usize;
    let bpp_filter = ((bits_per_pixel + 7) / 8).max(1);
    let stride = (width * bits_per_pixel + 7) / 8;

    let raw = miniz_oxide::inflate::decompress_to_vec_zlib(&idat).ok()?;
    if raw.len() < height * (stride + 1) {
        return None;
    }

    let mut prev = vec![0u8; stride];
    let mut cur = vec![0u8; stride];
    let mut pixels = Vec::with_capacity(width * height);

    for y in 0..height {
        let row_start = y * (stride + 1);
        let filter = raw[row_start];
        let src = &raw[row_start + 1..row_start + 1 + stride];

        for i in 0..stride {
            let x = src[i];
            let a = if i >= bpp_filter { cur[i - bpp_filter] } else { 0 };
            let b = prev[i];
            let c = if i >= bpp_filter { prev[i - bpp_filter] } else { 0 };
            cur[i] = match filter {
                0 => x,
                1 => x.wrapping_add(a),
                2 => x.wrapping_add(b),
                3 => x.wrapping_add(((a as u16 + b as u16) / 2) as u8),
                4 => x.wrapping_add(paeth(a, b, c)),
                _ => return None,
            };
        }

        for x in 0..width {
            let (r, g, b) = if bit_depth < 8 {
                let bit_off = x * bit_depth as usize;
                let byte = cur[bit_off / 8];
                let shift = 8 - bit_depth as usize - (bit_off % 8);
                let mask = (1u8 << bit_depth) - 1;
                let val = (byte >> shift) & mask;
                if color_type == 3 {
                    let rgb = palette.get(val as usize).copied().unwrap_or([200, 200, 200]);
                    (rgb[0], rgb[1], rgb[2])
                } else {
                    let gray = (val as u16 * 255 / mask as u16) as u8;
                    (gray, gray, gray)
                }
            } else {
                let p = x * channels;
                match color_type {
                    0 => (cur[p], cur[p], cur[p]),
                    2 => (cur[p], cur[p + 1], cur[p + 2]),
                    3 => {
                        let rgb = palette.get(cur[p] as usize).copied().unwrap_or([200, 200, 200]);
                        (rgb[0], rgb[1], rgb[2])
                    }
                    4 => (cur[p], cur[p], cur[p]),
                    6 => (cur[p], cur[p + 1], cur[p + 2]),
                    _ => (0, 0, 0),
                }
            };
            pixels.push(theme::rgb(r, g, b).0);
        }

        prev.copy_from_slice(&cur);
    }

    Some(DecodedPng {
        width,
        height,
        pixels,
    })
}

#[inline(always)]
fn paeth(a: u8, b: u8, c: u8) -> u8 {
    let a = a as i32;
    let b = b as i32;
    let c = c as i32;
    let p = a + b - c;
    let pa = (p - a).abs();
    let pb = (p - b).abs();
    let pc = (p - c).abs();
    if pa <= pb && pa <= pc {
        a as u8
    } else if pb <= pc {
        b as u8
    } else {
        c as u8
    }
}
