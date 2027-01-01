//! Memory that's wiped.

use std::alloc::{GlobalAlloc, Layout, System};

/// Memory for the whole program that's wiped as it's given back.
pub struct Wiping<A = System>(pub A);

unsafe impl<A: GlobalAlloc> GlobalAlloc for Wiping<A> {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        unsafe { self.0.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        unsafe { self.0.alloc_zeroed(layout) }
    }

    // Growing isn't one of its own here, so it goes through both of the others and what was too small is wiped as well.
    unsafe fn dealloc(&self, at: *mut u8, layout: Layout) {
        unsafe {
            at.write_bytes(0, layout.size());
            // Someone may still look, as far as the compiler knows, so it can't leave that out.
            std::hint::black_box(at);
            self.0.dealloc(at, layout);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

    /// Counts what's given back to it, and what of that wasn't wiped.
    #[derive(Default)]
    struct Below(AtomicUsize, AtomicUsize);

    unsafe impl GlobalAlloc for Below {
        unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
            unsafe { System.alloc_zeroed(layout) }
        }
        unsafe fn dealloc(&self, at: *mut u8, layout: Layout) {
            self.0.fetch_add(1, Relaxed);
            if unsafe { std::slice::from_raw_parts(at, layout.size()) }.iter().any(|byte| *byte != 0) {
                self.1.fetch_add(1, Relaxed);
            }
            unsafe { System.dealloc(at, layout) }
        }
    }

    #[test]
    fn what_is_given_back_is_wiped() {
        let memory = Wiping(Below::default());
        let small = Layout::from_size_align(24, 8).unwrap();
        unsafe {
            let first = memory.alloc(small);
            first.copy_from(b"some made-up words, 24 c".as_ptr(), 24);
            // Too small, so it moves: what was there comes along, and nothing of it stays behind.
            let second = memory.realloc(first, small, 5000);
            assert_eq!(std::slice::from_raw_parts(second, 24), b"some made-up words, 24 c");
            second.add(24).write_bytes(7, 4976);
            memory.dealloc(second, Layout::from_size_align(5000, 8).unwrap());
        }
        assert_eq!((memory.0.0.load(Relaxed), memory.0.1.load(Relaxed)), (2, 0));
    }
}
