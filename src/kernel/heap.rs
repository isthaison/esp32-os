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
pub const HEAP_SIZE: usize = 96 * 1024;

pub struct KernelHeap {
    heap: Mutex<RefCell<Heap>>,
}

unsafe impl GlobalAlloc for KernelHeap {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        critical_section::with(|cs| {
            self.heap
                .borrow(cs)
                .borrow_mut()
                .allocate_first_fit(layout)
                .map(|block| block.as_ptr())
                .unwrap_or(null_mut())
        })
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: `ptr` was returned by `alloc` with the same `layout`.
        critical_section::with(|cs| unsafe {
            let ptr = core::ptr::NonNull::new_unchecked(ptr);
            self.heap.borrow(cs).borrow_mut().deallocate(ptr, layout);
        })
    }
}

#[global_allocator]
pub static ALLOCATOR: KernelHeap = KernelHeap {
    heap: Mutex::new(RefCell::new(Heap::empty())),
};

/// Backing storage for the heap (not part of the heap's own bookkeeping).
static mut HEAP_MEM: [u8; HEAP_SIZE] = [0; HEAP_SIZE];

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
}

pub fn stats() -> Stats {
    critical_section::with(|cs| {
        let heap = ALLOCATOR.heap.borrow(cs).borrow();
        Stats {
            total: heap.size(),
            used: heap.used(),
            free: heap.free(),
        }
    })
}
