//! Bounded single-producer / single-consumer ring buffer (lock-free, wait-free).
//!
//! The game thread pushes control messages, the audio callback pops them; a
//! second ring carries replaced objects (sound banks, music players) back so
//! they are freed on the game thread, never inside the callback. `push` and
//! `pop` never allocate, block or lock. `Producer`/`Consumer` are not `Clone`
//! and take `&mut self`, so the single-producer/single-consumer contract is
//! enforced by the type system.

use std::cell::UnsafeCell;
use std::mem::MaybeUninit;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

struct Ring<T> {
    slots: Box<[UnsafeCell<MaybeUninit<T>>]>,
    mask: usize,
    /// Next slot to read (only written by the consumer).
    head: AtomicUsize,
    /// Next slot to write (only written by the producer).
    tail: AtomicUsize,
}

// SAFETY: a slot is accessed by exactly one side at a time; ownership of a slot is
// handed over with Release/Acquire on `tail` (producer → consumer) and `head`
// (consumer → producer).
unsafe impl<T: Send> Send for Ring<T> {}
unsafe impl<T: Send> Sync for Ring<T> {}

impl<T> Drop for Ring<T> {
    fn drop(&mut self) {
        let head = *self.head.get_mut();
        let tail = *self.tail.get_mut();
        for i in head..tail {
            // SAFETY: slots in head..tail were written and never read.
            unsafe { (*self.slots[i & self.mask].get()).assume_init_drop() };
        }
    }
}

pub struct Producer<T>(Arc<Ring<T>>);
pub struct Consumer<T>(Arc<Ring<T>>);

/// A ring holding at least `capacity` items (rounded up to a power of two).
pub fn ring<T>(capacity: usize) -> (Producer<T>, Consumer<T>) {
    let cap = capacity.max(2).next_power_of_two();
    let slots = (0..cap).map(|_| UnsafeCell::new(MaybeUninit::uninit())).collect::<Vec<_>>().into_boxed_slice();
    let r = Arc::new(Ring { slots, mask: cap - 1, head: AtomicUsize::new(0), tail: AtomicUsize::new(0) });
    (Producer(r.clone()), Consumer(r))
}

impl<T> Producer<T> {
    /// Append an item; gives it back when the ring is full.
    pub fn push(&mut self, v: T) -> Result<(), T> {
        let r = &*self.0;
        let tail = r.tail.load(Ordering::Relaxed);
        let head = r.head.load(Ordering::Acquire);
        if tail.wrapping_sub(head) > r.mask {
            return Err(v);
        }
        // SAFETY: the slot is free (the consumer is done with it) and only we write it.
        unsafe { (*r.slots[tail & r.mask].get()).write(v) };
        r.tail.store(tail.wrapping_add(1), Ordering::Release);
        Ok(())
    }
}

impl<T> Consumer<T> {
    pub fn pop(&mut self) -> Option<T> {
        let r = &*self.0;
        let head = r.head.load(Ordering::Relaxed);
        let tail = r.tail.load(Ordering::Acquire);
        if head == tail {
            return None;
        }
        // SAFETY: the producer published this slot with Release on `tail`.
        let v = unsafe { (*r.slots[head & r.mask].get()).assume_init_read() };
        r.head.store(head.wrapping_add(1), Ordering::Release);
        Some(v)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fifo_and_capacity() {
        let (mut p, mut c) = ring::<u32>(4);
        for i in 0..4 {
            assert!(p.push(i).is_ok());
        }
        assert_eq!(p.push(9), Err(9));
        assert_eq!(c.pop(), Some(0));
        assert!(p.push(4).is_ok());
        let got: Vec<u32> = std::iter::from_fn(|| c.pop()).collect();
        assert_eq!(got, vec![1, 2, 3, 4]);
        assert_eq!(c.pop(), None);
    }

    #[test]
    fn drops_unread_items() {
        let marker = Arc::new(());
        {
            let (mut p, _c) = ring::<Arc<()>>(8);
            p.push(marker.clone()).unwrap();
            p.push(marker.clone()).unwrap();
            assert_eq!(Arc::strong_count(&marker), 3);
        }
        assert_eq!(Arc::strong_count(&marker), 1);
    }

    #[test]
    fn threads() {
        let (mut p, mut c) = ring::<u64>(64);
        let t = std::thread::spawn(move || {
            let mut sum = 0u64;
            let mut n = 0;
            while n < 10_000 {
                if let Some(v) = c.pop() {
                    sum += v;
                    n += 1;
                }
            }
            sum
        });
        let mut i = 0u64;
        while i < 10_000 {
            if p.push(i).is_ok() {
                i += 1;
            }
        }
        assert_eq!(t.join().unwrap(), (0..10_000u64).sum());
    }
}
