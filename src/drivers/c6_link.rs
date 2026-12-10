//! ESP32-C6 SDIO Slave transport & ESP-Hosted-MCU packet framing.
//!
//! Speaks Espressif's `essl_sdio` register protocol over Function 1 of the
//! ESP32-C6 SDIO slave, and wraps/unwraps 12-byte ESP-Hosted-MCU payload headers
//! for Wi-Fi RPC (`ESP_SERIAL_IF`) and Bluetooth H4 HCI (`ESP_HCI_IF`).

use alloc::vec::Vec;
use core::sync::atomic::{AtomicU16, AtomicU32, Ordering};

use esp_hal::delay::Delay;

use crate::board::C6Profile;
use crate::drivers::sdio_host::{self, SDIO_BLOCK_SIZE, SdioCardInfo};
use crate::kernel::sync::Mutex;

// ESP32-C6 SDIO Slave (SLC0HOST) registers in Function 1 address space.
const SLCHOST_TOKEN_RDATA: u32 = 0x0044;
const SLCHOST_INT_RAW: u32 = 0x0050;
const SLCHOST_PKT_LEN: u32 = 0x0060;
const SLCHOST_INT_CLR: u32 = 0x00D4;
const ESP_SLAVE_CMD53_END_ADDR: u32 = 0x1F800;

const TX_BUFFER_SIZE: usize = 1536; // ESP-Hosted default SDIO slave buffer size

pub const IF_STA: u8 = 0;
pub const IF_AP: u8 = 1;
pub const IF_SERIAL: u8 = 2;
pub const IF_HCI: u8 = 3;
pub const IF_PRIV: u8 = 4;

pub const PAYLOAD_HEADER_LEN: usize = 12;

#[derive(Clone, Copy)]
pub struct C6Status {
    pub card: SdioCardInfo,
    pub tx_packets: u32,
    pub rx_packets: u32,
    pub tx_avail_bufs: u16,
    pub rx_avail_bytes: u32,
}

struct LinkState {
    tx_sent_bufs: u32,
    rx_got_bytes: u32,
    tx_packets: u32,
    rx_packets: u32,
    ready: bool,
}

static LINK: Mutex<LinkState> = Mutex::new(LinkState {
    tx_sent_bufs: 0,
    rx_got_bytes: 0,
    tx_packets: 0,
    rx_packets: 0,
    ready: false,
});

static SEQ_NUM: AtomicU16 = AtomicU16::new(1);
static LAST_INIT_EVT: AtomicU32 = AtomicU32::new(0);

fn read_u32_reg(addr: u32) -> Result<u32, &'static str> {
    let mut b = [0u8; 4];
    sdio_host::cmd53_read(1, addr, true, &mut b)?;
    Ok(u32::from_le_bytes(b))
}

fn write_u32_reg(addr: u32, val: u32) -> Result<(), &'static str> {
    let b = val.to_le_bytes();
    sdio_host::cmd53_write(1, addr, true, &b)
}

fn read_tx_token() -> Result<u32, &'static str> {
    let reg = read_u32_reg(SLCHOST_TOKEN_RDATA)?;
    Ok((reg >> 16) & 0x0FFF)
}

fn read_rx_byte_cnt() -> Result<u32, &'static str> {
    let reg = read_u32_reg(SLCHOST_PKT_LEN)?;
    Ok(reg & 0x000F_FFFF)
}

fn sync_counters() -> Result<(), &'static str> {
    // On fresh C6 boot, read initial RX byte counter & TX buffer counter.
    let rx_cnt = read_rx_byte_cnt()?;
    LINK.with(|s| {
        s.tx_sent_bufs = 0;
        s.rx_got_bytes = rx_cnt;
        s.tx_packets = 0;
        s.rx_packets = 0;
        s.ready = true;
    });
    // Clear any stale host interrupts on slave.
    let _ = write_u32_reg(SLCHOST_INT_CLR, 0xFFFF_FFFF);
    Ok(())
}

/// Initialise the SDIO host + ESP32-C6 link.
pub fn init(profile: C6Profile) -> Result<SdioCardInfo, &'static str> {
    let card = sdio_host::init(profile)?;
    sync_counters()?;
    // Drain any initial ESP-Hosted boot event if present.
    let _ = poll_rx_once();
    Ok(card)
}

/// Hard-reset the ESP32-C6 and re-establish the SDIO link.
pub fn reset() -> Result<SdioCardInfo, &'static str> {
    let card = sdio_host::reset_and_reinit()?;
    sync_counters()?;
    let _ = poll_rx_once();
    Ok(card)
}

pub fn is_ready() -> bool {
    LINK.with(|s| s.ready) && sdio_host::info().is_some()
}

pub fn status() -> Option<C6Status> {
    let card = sdio_host::info()?;
    let token = read_tx_token().unwrap_or(0);
    let rx_cnt = read_rx_byte_cnt().unwrap_or(0);
    let (tx_p, rx_p, tx_avail, rx_avail) = LINK.with(|s| {
        let tx_avail = token.wrapping_sub(s.tx_sent_bufs) & 0x0FFF;
        let rx_avail = rx_cnt.wrapping_sub(s.rx_got_bytes) & 0x000F_FFFF;
        (s.tx_packets, s.rx_packets, tx_avail as u16, rx_avail)
    });
    Some(C6Status {
        card,
        tx_packets: tx_p,
        rx_packets: rx_p,
        tx_avail_bufs: tx_avail,
        rx_avail_bytes: rx_avail,
    })
}

pub fn last_init_event() -> u32 {
    LAST_INIT_EVT.load(Ordering::Relaxed)
}

fn compute_checksum(header: &[u8; PAYLOAD_HEADER_LEN], payload: &[u8]) -> u16 {
    let mut sum: u32 = 0;
    for &b in header.iter() {
        sum += b as u32;
    }
    for &b in payload.iter() {
        sum += b as u32;
    }
    (sum & 0xFFFF) as u16
}

/// Send an ESP-Hosted-MCU packet over SDIO Function 1.
pub fn send_frame(if_type: u8, pkt_type: u8, payload: &[u8]) -> Result<(), &'static str> {
    if !is_ready() {
        return Err("C6 SDIO link not ready");
    }
    let total_len = PAYLOAD_HEADER_LEN + payload.len();
    if total_len > 1536 {
        return Err("C6 TX frame too large");
    }
    let needed_bufs = total_len.div_ceil(TX_BUFFER_SIZE) as u32;

    // Wait for slave TX buffer credits.
    let mut has_credit = false;
    for _ in 0..50 {
        let token = read_tx_token()?;
        let avail = LINK.with(|s| token.wrapping_sub(s.tx_sent_bufs) & 0x0FFF);
        if avail >= needed_bufs {
            has_credit = true;
            break;
        }
        Delay::new().delay_millis(2);
    }
    if !has_credit {
        return Err("C6 SDIO TX buffer credit timeout");
    }

    let seq = SEQ_NUM.fetch_add(1, Ordering::Relaxed);
    let mut hdr = [0u8; PAYLOAD_HEADER_LEN];
    hdr[0] = if_type & 0x0F;
    hdr[1] = 0; // flags
    hdr[2..4].copy_from_slice(&(payload.len() as u16).to_le_bytes());
    hdr[4..6].copy_from_slice(&(PAYLOAD_HEADER_LEN as u16).to_le_bytes());
    hdr[6..8].copy_from_slice(&0u16.to_le_bytes());
    hdr[8..10].copy_from_slice(&seq.to_le_bytes());
    hdr[10] = 0;
    hdr[11] = pkt_type;
    let csum = compute_checksum(&hdr, payload);
    hdr[6..8].copy_from_slice(&csum.to_le_bytes());

    // SDIO CMD53 transfer length: 4-byte aligned if <= 512, or 512-byte block aligned if > 512.
    let wire_len = if total_len <= SDIO_BLOCK_SIZE {
        (total_len + 3) & !3
    } else {
        (total_len + SDIO_BLOCK_SIZE - 1) & !(SDIO_BLOCK_SIZE - 1)
    };
    let mut buf = alloc::vec![0u8; wire_len];
    buf[..PAYLOAD_HEADER_LEN].copy_from_slice(&hdr);
    buf[PAYLOAD_HEADER_LEN..total_len].copy_from_slice(payload);

    let addr = ESP_SLAVE_CMD53_END_ADDR - (total_len as u32);
    sdio_host::cmd53_write(1, addr, true, &buf)?;

    LINK.with(|s| {
        s.tx_sent_bufs = (s.tx_sent_bufs + needed_bufs) & 0x0FFF;
        s.tx_packets = s.tx_packets.wrapping_add(1);
    });
    Ok(())
}

/// Decoded ESP-Hosted-MCU frame received from ESP32-C6.
pub struct RxFrame {
    pub if_type: u8,
    pub pkt_type: u8,
    pub payload: Vec<u8>,
}

/// Poll once for an incoming packet from ESP32-C6 over SDIO Function 1.
pub fn poll_rx_once() -> Result<Option<RxFrame>, &'static str> {
    if !is_ready() {
        return Err("C6 SDIO link not ready");
    }
    let rx_cnt = read_rx_byte_cnt()?;
    let avail = LINK.with(|s| rx_cnt.wrapping_sub(s.rx_got_bytes) & 0x000F_FFFF) as usize;
    if avail == 0 {
        return Ok(None);
    }

    let req_len = avail.min(2048);
    let wire_len = if req_len <= SDIO_BLOCK_SIZE {
        (req_len + 3) & !3
    } else {
        (req_len + SDIO_BLOCK_SIZE - 1) & !(SDIO_BLOCK_SIZE - 1)
    };
    let mut raw = alloc::vec![0u8; wire_len];
    let addr = ESP_SLAVE_CMD53_END_ADDR - (req_len as u32);
    sdio_host::cmd53_read(1, addr, true, &mut raw)?;

    let _ = write_u32_reg(SLCHOST_INT_CLR, 1 << 23);
    LINK.with(|s| {
        s.rx_got_bytes = (s.rx_got_bytes + req_len as u32) & 0x000F_FFFF;
        s.rx_packets = s.rx_packets.wrapping_add(1);
    });

    if req_len < PAYLOAD_HEADER_LEN {
        return Ok(None);
    }
    let if_type = raw[0] & 0x0F;
    let payload_len = u16::from_le_bytes([raw[2], raw[3]]) as usize;
    let offset = u16::from_le_bytes([raw[4], raw[5]]) as usize;
    let pkt_type = raw[11];

    if if_type == IF_PRIV {
        LAST_INIT_EVT.store(pkt_type as u32, Ordering::Relaxed);
    }

    if offset >= PAYLOAD_HEADER_LEN && offset + payload_len <= raw.len() {
        let payload = raw[offset..offset + payload_len].to_vec();
        Ok(Some(RxFrame {
            if_type,
            pkt_type,
            payload,
        }))
    } else {
        Ok(None)
    }
}

/// Wait up to `timeout_ms` for a frame matching `expected_if_type`.
pub fn wait_frame(expected_if_type: u8, timeout_ms: u32) -> Result<RxFrame, &'static str> {
    let delay = Delay::new();
    let iters = (timeout_ms / 5).max(1);
    for _ in 0..iters {
        if let Some(frame) = poll_rx_once()? {
            if frame.if_type == expected_if_type {
                return Ok(frame);
            }
        }
        delay.delay_millis(5);
    }
    Err("C6 response timeout")
}
