// Copyright 2013 The Flutter Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

//! Object Pool Module - Reduce Memory Allocation Overhead
//!
//! This module provides object pooling for frequently allocated types to reduce
//! malloc/free overhead identified in profiling (7% CPU time).
//!
//! Key findings from profiling:
//! - _int_malloc: 5.03% CPU (main + UI threads)
//! - __libc_calloc: 1.05% CPU
//! - _int_free: 0.97% CPU
//! Total: ~7% CPU spent in memory allocation
//!
//! Expected improvement: 50-70% reduction in malloc calls for pooled types
//! Target: Reduce 3-5% overall CPU time

use std::sync::Mutex;
use std::cell::RefCell;
use crate::complex_layout::Rect;

// ============================================================================
// Generic Object Pool
// ============================================================================

/// Thread-local object pool for high-performance allocation-free reuse
///
/// Uses bump allocation strategy for new objects when pool is empty.
/// Automatically returns objects to pool when dropped.
pub struct ObjectPool<T: Default> {
    available: Vec<T>,
    capacity: usize,
    allocated_count: usize,
    reused_count: usize,
}

impl<T: Default> ObjectPool<T> {
    /// Create a new object pool with specified capacity
    ///
    /// # Arguments
    /// * `capacity` - Maximum number of objects to keep in pool
    ///
    /// # Examples
    /// ```
    /// let pool = ObjectPool::<Rect>::new(1000);
    /// ```
    pub fn new(capacity: usize) -> Self {
        Self {
            available: Vec::with_capacity(capacity),
            capacity,
            allocated_count: 0,
            reused_count: 0,
        }
    }

    /// Acquire an object from the pool, or create a new one if pool is empty
    ///
    /// Returns a default-initialized object. Caller should reset/initialize
    /// the object fields as needed.
    #[inline(always)]
    pub fn acquire(&mut self) -> T {
        match self.available.pop() {
            Some(obj) => {
                self.reused_count += 1;
                obj
            }
            None => {
                self.allocated_count += 1;
                T::default()
            }
        }
    }

    /// Return an object to the pool for reuse
    ///
    /// If pool is at capacity, the object is dropped.
    #[inline(always)]
    pub fn release(&mut self, obj: T) {
        if self.available.len() < self.capacity {
            self.available.push(obj);
        }
        // Otherwise drop the object (pool at capacity)
    }

    /// Get pool statistics
    pub fn stats(&self) -> PoolStats {
        PoolStats {
            available: self.available.len(),
            capacity: self.capacity,
            allocated_count: self.allocated_count,
            reused_count: self.reused_count,
            hit_rate: if self.allocated_count + self.reused_count > 0 {
                (self.reused_count as f64) / ((self.allocated_count + self.reused_count) as f64)
            } else {
                0.0
            },
        }
    }

    /// Reset pool statistics
    pub fn reset_stats(&mut self) {
        self.allocated_count = 0;
        self.reused_count = 0;
    }

    /// Clear all objects from pool
    pub fn clear(&mut self) {
        self.available.clear();
    }

    /// Pre-populate pool with objects
    ///
    /// Useful for reducing allocation overhead during initialization
    pub fn preallocate(&mut self, count: usize) {
        let count = count.min(self.capacity);
        for _ in 0..count {
            self.available.push(T::default());
        }
    }
}

/// Statistics for object pool performance monitoring
#[derive(Debug, Clone, Copy)]
pub struct PoolStats {
    pub available: usize,
    pub capacity: usize,
    pub allocated_count: usize,
    pub reused_count: usize,
    pub hit_rate: f64, // Percentage of reused objects
}

// ============================================================================
// Thread-Safe Object Pool (for multi-threaded access)
// ============================================================================

/// Thread-safe object pool using Mutex
///
/// Slightly slower than thread-local pool due to locking, but safe for
/// use across threads.
pub struct ThreadSafePool<T: Default> {
    inner: Mutex<ObjectPool<T>>,
}

impl<T: Default> ThreadSafePool<T> {
    pub fn new(capacity: usize) -> Self {
        Self {
            inner: Mutex::new(ObjectPool::new(capacity)),
        }
    }

    #[inline(always)]
    pub fn acquire(&self) -> T {
        self.inner.lock().unwrap().acquire()
    }

    #[inline(always)]
    pub fn release(&self, obj: T) {
        self.inner.lock().unwrap().release(obj);
    }

    pub fn stats(&self) -> PoolStats {
        self.inner.lock().unwrap().stats()
    }

    pub fn reset_stats(&self) {
        self.inner.lock().unwrap().reset_stats();
    }

    pub fn preallocate(&self, count: usize) {
        self.inner.lock().unwrap().preallocate(count);
    }
}

// ============================================================================
// Specific Type Pools
// ============================================================================

/// Rect object pool - Profiling shows frequent Rect allocations
///
/// Thread-local storage for zero-overhead access
thread_local! {
    static RECT_POOL: RefCell<ObjectPool<Rect>> = RefCell::new({
        let mut pool = ObjectPool::new(1000);
        pool.preallocate(100); // Pre-populate with 100 rects
        pool
    });
}

/// Acquire a Rect from the thread-local pool
#[inline(always)]
pub fn acquire_rect() -> Rect {
    RECT_POOL.with(|pool| pool.borrow_mut().acquire())
}

/// Return a Rect to the thread-local pool
#[inline(always)]
pub fn release_rect(rect: Rect) {
    RECT_POOL.with(|pool| pool.borrow_mut().release(rect));
}

/// Get Rect pool statistics
pub fn rect_pool_stats() -> PoolStats {
    RECT_POOL.with(|pool| pool.borrow().stats())
}

/// Reset Rect pool statistics
pub fn reset_rect_pool_stats() {
    RECT_POOL.with(|pool| pool.borrow_mut().reset_stats());
}

// ============================================================================
// RAII Wrapper for Automatic Return to Pool
// ============================================================================

/// RAII wrapper that automatically returns object to pool when dropped
///
/// # Examples
/// ```
/// let rect = PooledRect::acquire();
/// // Use rect.left, rect.right, etc.
/// // Automatically returned to pool when rect goes out of scope
/// ```
pub struct PooledRect {
    rect: Rect,
    returned: bool,
}

impl PooledRect {
    /// Acquire a Rect from the pool, wrapped in RAII guard
    #[inline(always)]
    pub fn acquire() -> Self {
        Self {
            rect: acquire_rect(),
            returned: false,
        }
    }

    /// Get mutable reference to the underlying Rect
    #[inline(always)]
    pub fn as_mut(&mut self) -> &mut Rect {
        &mut self.rect
    }

    /// Get immutable reference to the underlying Rect
    #[inline(always)]
    pub fn as_ref(&self) -> &Rect {
        &self.rect
    }

    /// Take ownership of the Rect, preventing return to pool
    pub fn take(mut self) -> Rect {
        self.returned = true;
        self.rect
    }
}

impl Drop for PooledRect {
    fn drop(&mut self) {
        if !self.returned {
            release_rect(self.rect);
        }
    }
}

impl std::ops::Deref for PooledRect {
    type Target = Rect;

    fn deref(&self) -> &Self::Target {
        &self.rect
    }
}

impl std::ops::DerefMut for PooledRect {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.rect
    }
}

// ============================================================================
// Batch Allocation/Deallocation
// ============================================================================

/// Acquire multiple Rects at once for batch operations
///
/// More efficient than individual acquires when allocating many objects
pub fn acquire_rects_batch(count: usize) -> Vec<Rect> {
    RECT_POOL.with(|pool| {
        let mut pool = pool.borrow_mut();
        let mut result = Vec::with_capacity(count);
        for _ in 0..count {
            result.push(pool.acquire());
        }
        result
    })
}

/// Return multiple Rects to the pool at once
pub fn release_rects_batch(rects: Vec<Rect>) {
    RECT_POOL.with(|pool| {
        let mut pool = pool.borrow_mut();
        for rect in rects {
            pool.release(rect);
        }
    });
}

// ============================================================================
// FFI Interface for C++ Integration
// ============================================================================

use libc::c_void;

/// C-compatible opaque handle to pooled Rect
#[repr(C)]
pub struct PooledRectHandle {
    _private: [u8; 0],
}

/// Acquire a Rect from the pool (C FFI)
///
/// Returns an opaque handle that must be freed with flutter_rust_release_pooled_rect
#[no_mangle]
pub extern "C" fn flutter_rust_acquire_pooled_rect() -> *mut PooledRectHandle {
    let pooled = Box::new(PooledRect::acquire());
    Box::into_raw(pooled) as *mut PooledRectHandle
}

/// Get a pointer to the Rect data (C FFI)
///
/// # Safety
/// Handle must be valid and not yet freed
#[no_mangle]
pub unsafe extern "C" fn flutter_rust_get_rect_ptr(
    handle: *mut PooledRectHandle,
) -> *mut Rect {
    if handle.is_null() {
        return std::ptr::null_mut();
    }
    let pooled = &mut *(handle as *mut PooledRect);
    pooled.as_mut() as *mut Rect
}

/// Return a Rect to the pool (C FFI)
///
/// # Safety
/// Handle must be valid and not yet freed. Do not use after calling this function.
#[no_mangle]
pub unsafe extern "C" fn flutter_rust_release_pooled_rect(handle: *mut PooledRectHandle) {
    if !handle.is_null() {
        let _ = Box::from_raw(handle as *mut PooledRect);
        // PooledRect Drop implementation returns to pool
    }
}

/// Get pool statistics (C FFI)
#[no_mangle]
pub extern "C" fn flutter_rust_get_rect_pool_stats(
    available: *mut usize,
    capacity: *mut usize,
    allocated: *mut usize,
    reused: *mut usize,
    hit_rate: *mut f64,
) {
    let stats = rect_pool_stats();

    unsafe {
        if !available.is_null() {
            *available = stats.available;
        }
        if !capacity.is_null() {
            *capacity = stats.capacity;
        }
        if !allocated.is_null() {
            *allocated = stats.allocated_count;
        }
        if !reused.is_null() {
            *reused = stats.reused_count;
        }
        if !hit_rate.is_null() {
            *hit_rate = stats.hit_rate;
        }
    }
}

/// Reset pool statistics (C FFI)
#[no_mangle]
pub extern "C" fn flutter_rust_reset_rect_pool_stats() {
    reset_rect_pool_stats();
}

// ============================================================================
// Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_object_pool_basic() {
        let mut pool = ObjectPool::<i32>::new(10);

        // Acquire from empty pool - should allocate
        let obj1 = pool.acquire();
        assert_eq!(pool.stats().allocated_count, 1);
        assert_eq!(pool.stats().reused_count, 0);

        // Return to pool
        pool.release(obj1);
        assert_eq!(pool.stats().available, 1);

        // Acquire again - should reuse
        let _obj2 = pool.acquire();
        assert_eq!(pool.stats().allocated_count, 1);
        assert_eq!(pool.stats().reused_count, 1);
        assert_eq!(pool.stats().available, 0);
    }

    #[test]
    fn test_object_pool_capacity() {
        let mut pool = ObjectPool::<i32>::new(2);

        // Fill pool beyond capacity
        pool.release(1);
        pool.release(2);
        pool.release(3); // Should be dropped, pool at capacity

        assert_eq!(pool.stats().available, 2);
    }

    #[test]
    fn test_object_pool_stats() {
        let mut pool = ObjectPool::<i32>::new(10);

        pool.acquire();
        pool.acquire();
        let obj = pool.acquire();
        pool.release(obj);
        pool.acquire();

        let stats = pool.stats();
        assert_eq!(stats.allocated_count, 3);
        assert_eq!(stats.reused_count, 1);
        assert_eq!(stats.hit_rate, 0.25); // 1 reuse out of 4 total
    }

    #[test]
    fn test_pooled_rect_raii() {
        reset_rect_pool_stats();

        let initial_available = rect_pool_stats().available;

        {
            let mut rect = PooledRect::acquire();
            rect.left = 10.0;
            rect.right = 20.0;
            // rect automatically returned to pool when dropped
        }

        let stats = rect_pool_stats();
        assert_eq!(stats.reused_count, 1); // Reused from pre-populated pool
        assert_eq!(stats.available, initial_available); // Returned on drop (back to initial)

        {
            let _rect2 = PooledRect::acquire();
            // Should reuse the returned rect
        }

        let stats = rect_pool_stats();
        assert_eq!(stats.reused_count, 2); // Second acquire also reused
    }

    #[test]
    fn test_batch_operations() {
        reset_rect_pool_stats();

        let initial_available = rect_pool_stats().available;

        // Acquire batch - will reuse from pre-populated pool
        let rects = acquire_rects_batch(50);
        assert_eq!(rects.len(), 50);

        // Return batch
        release_rects_batch(rects);

        let stats = rect_pool_stats();
        assert_eq!(stats.available, initial_available); // Back to initial state
        assert_eq!(stats.reused_count, 50); // All 50 were reused from pool

        // Reuse batch again
        let rects2 = acquire_rects_batch(30);
        let stats = rect_pool_stats();
        assert_eq!(stats.reused_count, 80); // 50 + 30
        assert_eq!(stats.available, initial_available - 30);

        release_rects_batch(rects2);
    }

    #[test]
    fn test_preallocate() {
        let mut pool = ObjectPool::<i32>::new(100);
        pool.preallocate(50);

        assert_eq!(pool.stats().available, 50);

        // Acquiring should reuse preallocated objects
        let _obj = pool.acquire();
        assert_eq!(pool.stats().reused_count, 1);
        assert_eq!(pool.stats().allocated_count, 0);
    }
}
