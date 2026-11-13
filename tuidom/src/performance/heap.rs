//! Heap counting through an allocator wrapper the app installs.
//!
//! The counters are statics rather than fields of the allocator: a document cannot reach the
//! app's `#[global_allocator]` static, and a process has only one global allocator.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

/// A global allocator that counts allocations on their way to another allocator.
///
/// Installing it fills in [`PerformanceSnapshot::heap`](super::PerformanceSnapshot::heap) and
/// each frame's [`allocations`](super::FrameMetrics::allocations); without it they are `None`.
/// Each allocation costs a few relaxed atomic additions and a thread-local one.
///
/// ```ignore
/// use tuidom::performance::CountingAllocator;
///
/// #[global_allocator]
/// static ALLOC: CountingAllocator = CountingAllocator::system();
/// ```
#[derive(Debug, Default)]
pub struct CountingAllocator<A = System> {
    inner: A,
}

impl CountingAllocator {
    /// Count allocations made through the system allocator.
    pub const fn system() -> Self {
        CountingAllocator { inner: System }
    }
}

impl<A> CountingAllocator<A> {
    /// Count allocations made through `inner`.
    pub const fn new(inner: A) -> Self {
        CountingAllocator { inner }
    }
}

// SAFETY: every call is passed to the inner allocator unchanged; the counting around it
// touches only atomics and a const-initialized thread-local, and allocates nothing.
unsafe impl<A: GlobalAlloc> GlobalAlloc for CountingAllocator<A> {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        // SAFETY: the caller upholds `alloc`'s contract, which is the inner allocator's.
        let ptr = unsafe { self.inner.alloc(layout) };
        if !ptr.is_null() {
            HEAP.allocated(layout.size());
        }
        ptr
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        // SAFETY: as for `alloc`.
        let ptr = unsafe { self.inner.alloc_zeroed(layout) };
        if !ptr.is_null() {
            HEAP.allocated(layout.size());
        }
        ptr
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: the caller upholds `dealloc`'s contract, which is the inner allocator's.
        unsafe { self.inner.dealloc(ptr, layout) };
        HEAP.freed(layout.size());
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        // SAFETY: the caller upholds `realloc`'s contract, which is the inner allocator's.
        let new = unsafe { self.inner.realloc(ptr, layout, new_size) };
        if !new.is_null() {
            HEAP.freed(layout.size());
            HEAP.allocated(new_size);
        }
        new
    }
}

/// What the process holds on the heap, as counted by [`CountingAllocator`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HeapMetrics {
    /// Bytes allocated and not yet freed.
    pub live_bytes: usize,
    /// The most `live_bytes` has been.
    pub peak_bytes: usize,
    /// Allocations made since the process started, a reallocation counting as one.
    pub allocations: u64,
}

/// Process-wide heap totals.
#[derive(Debug)]
pub(crate) struct HeapCounters {
    installed: AtomicBool,
    live: AtomicUsize,
    peak: AtomicUsize,
    allocations: AtomicU64,
}

static HEAP: HeapCounters = HeapCounters::new();

thread_local! {
    // Const-initialized and without a destructor, so touching it from the allocator never
    // allocates.
    static THREAD_ALLOCATIONS: Cell<Allocations> = const { Cell::new(Allocations::ZERO) };
}

impl HeapCounters {
    pub(crate) const fn new() -> Self {
        HeapCounters {
            installed: AtomicBool::new(false),
            live: AtomicUsize::new(0),
            peak: AtomicUsize::new(0),
            allocations: AtomicU64::new(0),
        }
    }

    pub(crate) fn allocated(&self, size: usize) {
        if !self.installed.load(Ordering::Relaxed) {
            self.installed.store(true, Ordering::Relaxed);
        }
        let live = self
            .live
            .fetch_add(size, Ordering::Relaxed)
            .wrapping_add(size);
        self.peak.fetch_max(live, Ordering::Relaxed);
        self.allocations.fetch_add(1, Ordering::Relaxed);
        let _ = THREAD_ALLOCATIONS.try_with(|tally| {
            let mut counted = tally.get();
            counted.count = counted.count.wrapping_add(1);
            counted.bytes = counted.bytes.wrapping_add(size as u64);
            tally.set(counted);
        });
    }

    pub(crate) fn freed(&self, size: usize) {
        self.live.fetch_sub(size, Ordering::Relaxed);
    }

    /// The totals, or `None` if nothing has been allocated through the counting allocator.
    pub(crate) fn metrics(&self) -> Option<HeapMetrics> {
        self.installed.load(Ordering::Relaxed).then(|| HeapMetrics {
            live_bytes: self.live.load(Ordering::Relaxed),
            peak_bytes: self.peak.load(Ordering::Relaxed),
            allocations: self.allocations.load(Ordering::Relaxed),
        })
    }

    fn is_installed(&self) -> bool {
        self.installed.load(Ordering::Relaxed)
    }
}

/// The process's heap totals, or `None` when [`CountingAllocator`] is not installed.
pub(crate) fn heap_metrics() -> Option<HeapMetrics> {
    HEAP.metrics()
}

/// Allocations counted on one thread.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Allocations {
    pub count: u64,
    pub bytes: u64,
}

impl Allocations {
    const ZERO: Allocations = Allocations { count: 0, bytes: 0 };
}

/// Run `work`, adding what it allocated on this thread to `tally`. `tally` stays `None` when
/// [`CountingAllocator`] is not installed.
pub(crate) fn count_allocations<T>(tally: &mut Option<Allocations>, work: impl FnOnce() -> T) -> T {
    if !HEAP.is_installed() {
        return work();
    }
    let before = THREAD_ALLOCATIONS.with(Cell::get);
    let result = work();
    let after = THREAD_ALLOCATIONS.with(Cell::get);
    let total = tally.get_or_insert_default();
    total.count += after.count.wrapping_sub(before.count);
    total.bytes += after.bytes.wrapping_sub(before.bytes);
    result
}

#[cfg(test)]
mod tests {
    use std::hint::black_box;

    use super::*;
    use crate::Document;
    use crate::headless::HeadlessRuntime;

    #[test]
    fn counters_report_nothing_until_an_allocation_goes_through_them() {
        let counters = HeapCounters::new();
        assert_eq!(counters.metrics(), None);

        counters.allocated(40);
        counters.allocated(24);
        counters.freed(40);
        assert_eq!(
            counters.metrics(),
            Some(HeapMetrics {
                live_bytes: 24,
                peak_bytes: 64,
                allocations: 2,
            })
        );
    }

    #[test]
    fn live_bytes_follow_a_large_buffer_and_peak_bytes_keep_the_high_mark() {
        const SIZE: usize = 64 << 20;
        let before = heap_metrics().unwrap();
        let buffer = black_box(vec![1u8; SIZE]);
        let held = heap_metrics().unwrap();
        // Other tests allocate and free alongside this one, hence the margins.
        assert!(held.live_bytes >= before.live_bytes + SIZE / 2);
        assert!(held.peak_bytes >= held.live_bytes);
        assert!(held.allocations > before.allocations);

        drop(buffer);
        let after = heap_metrics().unwrap();
        assert!(after.live_bytes + SIZE / 2 <= held.live_bytes);
        assert!(after.peak_bytes >= before.live_bytes + SIZE / 2);
    }

    #[test]
    fn a_frame_that_changes_nothing_allocates_less_than_the_first() {
        let doc = Document::new().unwrap();
        for i in 0..20 {
            let text = doc.create_text(format!("line {i}")).unwrap();
            doc.append_child(doc.root(), text).unwrap();
        }
        let mut runtime = HeadlessRuntime::new(doc, 20, 20);
        runtime.render().unwrap();
        let first = runtime.document().performance_snapshot().latest.unwrap();
        runtime.render().unwrap();
        let second = runtime.document().performance_snapshot().latest.unwrap();

        assert!(second.allocations.unwrap() < first.allocations.unwrap());
        assert!(second.allocated_bytes.unwrap() < first.allocated_bytes.unwrap());
        let averages = runtime.document().performance_snapshot().averages;
        assert!(averages.allocations.is_some());
    }
}
