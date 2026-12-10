//! Kernel heap.
//!
//! A fixed-size static arena in internal SRAM managed by
//! `linked_list_allocator`, guarded by a critical section so it is safe to
//! allocate from tasks *and* from interrupt handlers (we avoid allocating in
//! ISRs in practice, but the allocator stays sound).

use core::alloc::{GlobalAlloc, Layout};
use core::cell::RefCell;
use core::ptr::null_mut;

use critical_section::Mutex;
use linked_list_allocator::Heap;

/// Size of the kernel heap. The ESP32-S3 has 512 KiB of internal SRAM and the
/// ESP32-P4 has 768 KiB; keep enough headroom for stacks and DMA buffers.
#[cfg(feature = "drv-wifi-s3")]
pub const HEAP_SIZE: usize = 160 * 1024;
#[cfg(not(feature = "drv-wifi-s3"))]
pub const HEAP_SIZE: usize = 96 * 1024;

struct HeapMetrics {
    allocs: u64,
    frees: u64,
    peak_used: usize,
    oom_count: u64,
    psram: Option<PsramStats>,
}

impl HeapMetrics {
    const fn new() -> Self {
        Self {
            allocs: 0,
            frees: 0,
            peak_used: 0,
            oom_count: 0,
            psram: None,
        }
    }
}

pub struct KernelHeap {
    heap: Mutex<RefCell<Heap>>,
    psram_heap: Mutex<RefCell<Heap>>,
    psram_range: Mutex<RefCell<(usize, usize, usize)>>,
    metrics: Mutex<RefCell<HeapMetrics>>,
}

unsafe impl GlobalAlloc for KernelHeap {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        critical_section::with(|cs| {
            let prefer_psram = layout.size() > 4096;
            let mut ptr = null_mut();
            if prefer_psram {
                ptr = self
                    .psram_heap
                    .borrow(cs)
                    .borrow_mut()
                    .allocate_first_fit(layout)
                    .map(|block| block.as_ptr())
                    .unwrap_or(null_mut());
            }
            if ptr.is_null() {
                ptr = self
                    .heap
                    .borrow(cs)
                    .borrow_mut()
                    .allocate_first_fit(layout)
                    .map(|block| block.as_ptr())
                    .unwrap_or(null_mut());
            }
            if ptr.is_null() && !prefer_psram {
                ptr = self
                    .psram_heap
                    .borrow(cs)
                    .borrow_mut()
                    .allocate_first_fit(layout)
                    .map(|block| block.as_ptr())
                    .unwrap_or(null_mut());
            }
            let mut m = self.metrics.borrow(cs).borrow_mut();
            if ptr.is_null() {
                m.oom_count = m.oom_count.saturating_add(1);
            } else {
                m.allocs = m.allocs.saturating_add(1);
                let used = self.heap.borrow(cs).borrow().used();
                if used > m.peak_used {
                    m.peak_used = used;
                }
            }
            ptr
        })
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: `ptr` was returned by `alloc` with the same `layout`.
        critical_section::with(|cs| unsafe {
            let addr = ptr as usize;
            let (p_start, p_end, _) = *self.psram_range.borrow(cs).borrow();
            let nn = core::ptr::NonNull::new_unchecked(ptr);
            if p_end > p_start && addr >= p_start && addr < p_end {
                self.psram_heap.borrow(cs).borrow_mut().deallocate(nn, layout);
            } else {
                self.heap.borrow(cs).borrow_mut().deallocate(nn, layout);
            }
            let mut m = self.metrics.borrow(cs).borrow_mut();
            m.frees = m.frees.saturating_add(1);
        })
    }
}

#[global_allocator]
pub static ALLOCATOR: KernelHeap = KernelHeap {
    heap: Mutex::new(RefCell::new(Heap::empty())),
    psram_heap: Mutex::new(RefCell::new(Heap::empty())),
    psram_range: Mutex::new(RefCell::new((0, 0, 0))),
    metrics: Mutex::new(RefCell::new(HeapMetrics::new())),
};

/// Backing storage for the heap (not part of the heap's own bookkeeping).
static mut HEAP_MEM: [u8; HEAP_SIZE] = [0; HEAP_SIZE];

#[cfg(feature = "drv-wifi-s3")]
mod c_alloc {
    use core::alloc::{GlobalAlloc, Layout};
    use core::ptr::null_mut;

    use super::ALLOCATOR;

    const HDR: usize = 16;

    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn malloc(size: usize) -> *mut u8 {
        if size == 0 {
            return null_mut();
        }
        let Ok(layout) = Layout::from_size_align(size + HDR, HDR) else {
            return null_mut();
        };
        let raw = unsafe { ALLOCATOR.alloc(layout) };
        if raw.is_null() {
            return null_mut();
        }
        unsafe {
            *(raw as *mut usize) = size;
            raw.add(HDR)
        }
    }

    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn free(ptr: *mut u8) {
        if ptr.is_null() {
            return;
        }
        unsafe {
            let raw = ptr.sub(HDR);
            let size = *(raw as *const usize);
            if let Ok(layout) = Layout::from_size_align(size + HDR, HDR) {
                ALLOCATOR.dealloc(raw, layout);
            }
        }
    }

    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn calloc(num: usize, size: usize) -> *mut u8 {
        let Some(total) = num.checked_mul(size) else {
            return null_mut();
        };
        let ptr = unsafe { malloc(total) };
        if !ptr.is_null() {
            unsafe { core::ptr::write_bytes(ptr, 0, total) };
        }
        ptr
    }

    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn realloc(ptr: *mut u8, new_size: usize) -> *mut u8 {
        if ptr.is_null() {
            return unsafe { malloc(new_size) };
        }
        if new_size == 0 {
            unsafe { free(ptr) };
            return null_mut();
        }
        let old_size = unsafe { *(ptr.sub(HDR) as *const usize) };
        let next = unsafe { malloc(new_size) };
        if !next.is_null() {
            unsafe {
                core::ptr::copy_nonoverlapping(ptr, next, old_size.min(new_size));
                free(ptr);
            }
        }
        next
    }

    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn malloc_internal(size: usize) -> *mut u8 {
        unsafe { malloc(size) }
    }

    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn free_internal(ptr: *mut u8) {
        unsafe { free(ptr) }
    }

    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn calloc_internal(num: usize, size: usize) -> *mut u8 {
        unsafe { calloc(num, size) }
    }

    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn realloc_internal(ptr: *mut u8, new_size: usize) -> *mut u8 {
        unsafe { realloc(ptr, new_size) }
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn get_free_internal_heap_size() -> usize {
        super::stats().free
    }
}

/// Initialise the heap. Must be called exactly once, before any allocation.
pub fn init() {
    #[cfg(feature = "chip-esp32p4")]
    crate::p4_v01::log_early(b"p4-v01: heap entering critical section\r\n");
    critical_section::with(|cs| {
        #[cfg(feature = "chip-esp32p4")]
        crate::p4_v01::log_early(b"p4-v01: heap critical section entered\r\n");
        // SAFETY: called once at boot; `HEAP_MEM` is never used elsewhere.
        let start = &raw mut HEAP_MEM as *mut u8;
        unsafe {
            ALLOCATOR
                .heap
                .borrow(cs)
                .borrow_mut()
                .init(start, HEAP_SIZE);
        }
        #[cfg(feature = "chip-esp32p4")]
        crate::p4_v01::log_early(b"p4-v01: heap arena initialized\r\n");
    });
    #[cfg(feature = "chip-esp32p4")]
    crate::p4_v01::log_early(b"p4-v01: heap critical section exited\r\n");
}

#[derive(Clone, Copy, Debug)]
pub struct Stats {
    pub total: usize,
    pub used: usize,
    pub free: usize,
    pub peak_used: usize,
    pub allocs: u64,
    pub frees: u64,
    pub oom_count: u64,
}

#[derive(Clone, Copy, Debug)]
pub struct PsramStats {
    pub base: usize,
    pub total: usize,
    pub used: usize,
    pub free: usize,
}

pub fn register_psram(base: usize, total: usize, used: usize) {
    critical_section::with(|cs| {
        let heap_start = (base + used + 15) & !15;
        let heap_end = base + total;
        let heap_size = heap_end.saturating_sub(heap_start);
        if heap_size >= 64 * 1024 {
            unsafe {
                ALLOCATOR
                    .psram_heap
                    .borrow(cs)
                    .borrow_mut()
                    .init(heap_start as *mut u8, heap_size);
            }
            *ALLOCATOR.psram_range.borrow(cs).borrow_mut() = (heap_start, heap_end, used);
        }
        ALLOCATOR.metrics.borrow(cs).borrow_mut().psram = Some(PsramStats {
            base,
            total,
            used,
            free: total.saturating_sub(used),
        });
    });
}

pub fn psram_stats() -> Option<PsramStats> {
    critical_section::with(|cs| {
        let base_stats = ALLOCATOR.metrics.borrow(cs).borrow().psram?;
        let (_, _, fb_used) = *ALLOCATOR.psram_range.borrow(cs).borrow();
        let pheap = ALLOCATOR.psram_heap.borrow(cs).borrow();
        let used = fb_used + pheap.used();
        Some(PsramStats {
            base: base_stats.base,
            total: base_stats.total,
            used,
            free: base_stats.total.saturating_sub(used),
        })
    })
}

pub fn stats() -> Stats {
    critical_section::with(|cs| {
        let heap = ALLOCATOR.heap.borrow(cs).borrow();
        let m = ALLOCATOR.metrics.borrow(cs).borrow();
        Stats {
            total: heap.size(),
            used: heap.used(),
            free: heap.free(),
            peak_used: m.peak_used,
            allocs: m.allocs,
            frees: m.frees,
            oom_count: m.oom_count,
        }
    })
}
