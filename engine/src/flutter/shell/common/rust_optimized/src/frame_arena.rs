// Copyright 2013 The Flutter Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

//! Frame Arena Allocator - Ultra-Fast Per-Frame Memory Management
//!
//! This module provides arena (bump) allocators for per-frame allocations,
//! eliminating malloc/free overhead identified in profiling (7% CPU time).
//!
//! Key findings from profiling:
//! - _int_malloc: 5.03% CPU (main + UI threads)
//! - __libc_calloc: 1.05% CPU
//! - _int_free: 0.97% CPU
//! Total: ~7% CPU spent in memory allocation
//!
//! Arena allocator strategy:
//! - O(1) bump allocation (just increment offset pointer)
//! - O(1) frame reset (just reset offset to 0)
//! - No per-allocation overhead (no malloc metadata)
//! - Cache-friendly (linear allocation pattern)
//!
//! Expected improvement: 3-5% overall CPU reduction

use std::cell::RefCell;
use std::alloc::{alloc, dealloc, Layout};
use std::ptr::NonNull;
use libc::c_void;

// ============================================================================
// Frame Arena Allocator
// ============================================================================

/// Ultra-fast bump allocator for per-frame allocations
///
/// Memory layout:
/// ```
/// [allocated data...........][free space............]
///  ^                         ^
///  buffer                    offset
/// ```
///
/// Allocation is just: offset += size (with alignment)
/// Reset is just: offset = 0
pub struct FrameArena {
    buffer: NonNull<u8>,
    capacity: usize,
    offset: usize,
    layout: Layout,

    // Statistics
    total_allocated: usize,
    allocation_count: usize,
    peak_usage: usize,
    reset_count: usize,
}

impl FrameArena {
    /// Create a new frame arena with specified capacity
    ///
    /// # Arguments
    /// * `capacity` - Size in bytes (recommended: 1MB for typical frame)
    ///
    /// # Examples
    /// ```
    /// let arena = FrameArena::new(1024 * 1024);  // 1MB arena
    /// ```
    pub fn new(capacity: usize) -> Self {
        assert!(capacity > 0, "Arena capacity must be > 0");

        // Allocate aligned buffer (16-byte alignment for SIMD)
        let layout = Layout::from_size_align(capacity, 16)
            .expect("Invalid layout");

        let buffer = unsafe {
            let ptr = alloc(layout);
            if ptr.is_null() {
                panic!("Failed to allocate arena buffer");
            }
            NonNull::new_unchecked(ptr)
        };

        Self {
            buffer,
            capacity,
            offset: 0,
            layout,
            total_allocated: 0,
            allocation_count: 0,
            peak_usage: 0,
            reset_count: 0,
        }
    }

    /// Allocate memory from the arena
    ///
    /// # Arguments
    /// * `size` - Number of bytes to allocate
    /// * `align` - Alignment requirement (must be power of 2)
    ///
    /// Returns pointer to allocated memory, or null if insufficient space
    ///
    /// # Performance
    /// O(1) - Just pointer arithmetic and alignment
    #[inline(always)]
    pub fn allocate(&mut self, size: usize, align: usize) -> *mut u8 {
        debug_assert!(align.is_power_of_two(), "Alignment must be power of 2");

        // Calculate aligned offset
        let current_ptr = unsafe { self.buffer.as_ptr().add(self.offset) } as usize;
        let aligned_ptr = (current_ptr + align - 1) & !(align - 1);
        let padding = aligned_ptr - current_ptr;
        let aligned_offset = self.offset + padding;

        // Check if we have space
        if aligned_offset + size > self.capacity {
            return std::ptr::null_mut();  // Out of space
        }

        // Bump allocate
        let ptr = unsafe { self.buffer.as_ptr().add(aligned_offset) };
        self.offset = aligned_offset + size;

        // Update statistics
        self.total_allocated += size;
        self.allocation_count += 1;
        if self.offset > self.peak_usage {
            self.peak_usage = self.offset;
        }

        ptr
    }

    /// Allocate typed object from the arena
    ///
    /// # Examples
    /// ```
    /// let rect: &mut Rect = arena.allocate_object();
    /// rect.left = 0.0;
    /// ```
    #[inline(always)]
    pub fn allocate_object<T>(&mut self) -> Option<&mut T> {
        let size = std::mem::size_of::<T>();
        let align = std::mem::align_of::<T>();

        let ptr = self.allocate(size, align);
        if ptr.is_null() {
            return None;
        }

        Some(unsafe { &mut *(ptr as *mut T) })
    }

    /// Allocate array of objects from the arena
    ///
    /// # Examples
    /// ```
    /// let rects: &mut [Rect] = arena.allocate_array(100)?;
    /// ```
    #[inline(always)]
    pub fn allocate_array<T>(&mut self, count: usize) -> Option<&mut [T]> {
        let size = std::mem::size_of::<T>() * count;
        let align = std::mem::align_of::<T>();

        let ptr = self.allocate(size, align);
        if ptr.is_null() {
            return None;
        }

        Some(unsafe { std::slice::from_raw_parts_mut(ptr as *mut T, count) })
    }

    /// Reset arena for next frame
    ///
    /// O(1) operation - just resets offset pointer
    /// All previous allocations are invalidated
    #[inline(always)]
    pub fn reset(&mut self) {
        self.offset = 0;
        self.reset_count += 1;
    }

    /// Get current usage in bytes
    #[inline(always)]
    pub fn used(&self) -> usize {
        self.offset
    }

    /// Get remaining capacity in bytes
    #[inline(always)]
    pub fn available(&self) -> usize {
        self.capacity - self.offset
    }

    /// Get arena statistics
    pub fn stats(&self) -> ArenaStats {
        ArenaStats {
            capacity: self.capacity,
            current_usage: self.offset,
            peak_usage: self.peak_usage,
            total_allocated: self.total_allocated,
            allocation_count: self.allocation_count,
            reset_count: self.reset_count,
            fragmentation: 0.0,  // Bump allocator has zero fragmentation
        }
    }

    /// Reset statistics
    pub fn reset_stats(&mut self) {
        self.total_allocated = 0;
        self.allocation_count = 0;
        self.peak_usage = 0;
        self.reset_count = 0;
    }
}

impl Drop for FrameArena {
    fn drop(&mut self) {
        unsafe {
            dealloc(self.buffer.as_ptr(), self.layout);
        }
    }
}

/// Arena statistics for performance monitoring
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct ArenaStats {
    pub capacity: usize,
    pub current_usage: usize,
    pub peak_usage: usize,
    pub total_allocated: usize,
    pub allocation_count: usize,
    pub reset_count: usize,
    pub fragmentation: f64,  // Always 0.0 for bump allocator
}

// ============================================================================
// Thread-Local Frame Arenas
// ============================================================================

/// Thread-local frame arena for UI thread
///
/// Typical Flutter frame uses ~500KB for temporary allocations
/// We allocate 2MB to handle complex frames with margin
thread_local! {
    static UI_FRAME_ARENA: RefCell<FrameArena> = RefCell::new(
        FrameArena::new(2 * 1024 * 1024)  // 2MB
    );
}

/// Thread-local frame arena for raster thread
///
/// Rasterization typically uses more memory than UI thread
/// due to tessellation and path operations
thread_local! {
    static RASTER_FRAME_ARENA: RefCell<FrameArena> = RefCell::new(
        FrameArena::new(4 * 1024 * 1024)  // 4MB
    );
}

// ============================================================================
// High-Level Arena API
// ============================================================================

/// Allocate from UI thread frame arena
#[inline(always)]
pub fn ui_arena_allocate(size: usize, align: usize) -> *mut u8 {
    UI_FRAME_ARENA.with(|arena| {
        arena.borrow_mut().allocate(size, align)
    })
}

/// Allocate from raster thread frame arena
#[inline(always)]
pub fn raster_arena_allocate(size: usize, align: usize) -> *mut u8 {
    RASTER_FRAME_ARENA.with(|arena| {
        arena.borrow_mut().allocate(size, align)
    })
}

/// Reset UI thread frame arena (call at frame start)
#[inline(always)]
pub fn ui_arena_reset() {
    UI_FRAME_ARENA.with(|arena| {
        arena.borrow_mut().reset();
    });
}

/// Reset raster thread frame arena (call at frame start)
#[inline(always)]
pub fn raster_arena_reset() {
    RASTER_FRAME_ARENA.with(|arena| {
        arena.borrow_mut().reset();
    });
}

/// Get UI arena statistics
pub fn ui_arena_stats() -> ArenaStats {
    UI_FRAME_ARENA.with(|arena| {
        arena.borrow().stats()
    })
}

/// Get raster arena statistics
pub fn raster_arena_stats() -> ArenaStats {
    RASTER_FRAME_ARENA.with(|arena| {
        arena.borrow().stats()
    })
}

/// Reset UI arena statistics
pub fn ui_arena_reset_stats() {
    UI_FRAME_ARENA.with(|arena| {
        arena.borrow_mut().reset_stats();
    });
}

/// Reset raster arena statistics
pub fn raster_arena_reset_stats() {
    RASTER_FRAME_ARENA.with(|arena| {
        arena.borrow_mut().reset_stats();
    });
}

// ============================================================================
// Scoped Arena (RAII)
// ============================================================================

/// RAII wrapper that automatically resets arena when dropped
///
/// # Examples
/// ```
/// {
///     let _scope = ScopedArena::new(arena);
///     // Use arena...
/// }  // Automatically reset when scope ends
/// ```
pub struct ScopedArena<'a> {
    arena: &'a mut FrameArena,
    initial_offset: usize,
}

impl<'a> ScopedArena<'a> {
    pub fn new(arena: &'a mut FrameArena) -> Self {
        let initial_offset = arena.offset;
        Self {
            arena,
            initial_offset,
        }
    }

    /// Allocate from the scoped arena
    #[inline(always)]
    pub fn allocate(&mut self, size: usize, align: usize) -> *mut u8 {
        self.arena.allocate(size, align)
    }

    /// Allocate typed object
    #[inline(always)]
    pub fn allocate_object<T>(&mut self) -> Option<&mut T> {
        self.arena.allocate_object()
    }
}

impl<'a> Drop for ScopedArena<'a> {
    fn drop(&mut self) {
        // Reset to initial offset (allows nested scopes)
        self.arena.offset = self.initial_offset;
    }
}

// ============================================================================
// FFI Interface for C++ Integration
// ============================================================================

use crate::complex_layout::Rect;

/// Create a new frame arena (C FFI)
///
/// # Safety
/// Returns an opaque handle that must be freed with flutter_rust_destroy_frame_arena
#[no_mangle]
pub extern "C" fn flutter_rust_create_frame_arena(capacity: usize) -> *mut c_void {
    let arena = Box::new(FrameArena::new(capacity));
    Box::into_raw(arena) as *mut c_void
}

/// Destroy a frame arena (C FFI)
///
/// # Safety
/// Handle must be valid and not yet freed
#[no_mangle]
pub unsafe extern "C" fn flutter_rust_destroy_frame_arena(handle: *mut c_void) {
    if !handle.is_null() {
        let _ = Box::from_raw(handle as *mut FrameArena);
    }
}

/// Allocate from frame arena (C FFI)
///
/// # Safety
/// Handle must be valid
#[no_mangle]
pub unsafe extern "C" fn flutter_rust_frame_arena_allocate(
    handle: *mut c_void,
    size: usize,
    align: usize,
) -> *mut u8 {
    if handle.is_null() {
        return std::ptr::null_mut();
    }

    let arena = &mut *(handle as *mut FrameArena);
    arena.allocate(size, align)
}

/// Allocate Rect from frame arena (C FFI)
///
/// # Safety
/// Handle must be valid
#[no_mangle]
pub unsafe extern "C" fn flutter_rust_frame_arena_allocate_rect(
    handle: *mut c_void,
) -> *mut Rect {
    if handle.is_null() {
        return std::ptr::null_mut();
    }

    let arena = &mut *(handle as *mut FrameArena);
    match arena.allocate_object::<Rect>() {
        Some(rect) => rect as *mut Rect,
        None => std::ptr::null_mut(),
    }
}

/// Allocate array of Rects from frame arena (C FFI)
///
/// # Safety
/// Handle must be valid
#[no_mangle]
pub unsafe extern "C" fn flutter_rust_frame_arena_allocate_rects(
    handle: *mut c_void,
    count: usize,
) -> *mut Rect {
    if handle.is_null() {
        return std::ptr::null_mut();
    }

    let arena = &mut *(handle as *mut FrameArena);
    match arena.allocate_array::<Rect>(count) {
        Some(rects) => rects.as_mut_ptr(),
        None => std::ptr::null_mut(),
    }
}

/// Reset frame arena (C FFI)
///
/// # Safety
/// Handle must be valid
#[no_mangle]
pub unsafe extern "C" fn flutter_rust_frame_arena_reset(handle: *mut c_void) {
    if !handle.is_null() {
        let arena = &mut *(handle as *mut FrameArena);
        arena.reset();
    }
}

/// Get frame arena statistics (C FFI)
#[no_mangle]
pub unsafe extern "C" fn flutter_rust_frame_arena_get_stats(
    handle: *mut c_void,
    stats: *mut ArenaStats,
) -> bool {
    if handle.is_null() || stats.is_null() {
        return false;
    }

    let arena = &*(handle as *mut FrameArena);
    *stats = arena.stats();
    true
}

/// UI thread frame arena functions
#[no_mangle]
pub extern "C" fn flutter_rust_ui_arena_reset() {
    ui_arena_reset();
}

#[no_mangle]
pub extern "C" fn flutter_rust_ui_arena_allocate(size: usize, align: usize) -> *mut u8 {
    ui_arena_allocate(size, align)
}

#[no_mangle]
pub extern "C" fn flutter_rust_ui_arena_get_stats(stats: *mut ArenaStats) -> bool {
    if stats.is_null() {
        return false;
    }
    unsafe {
        *stats = ui_arena_stats();
    }
    true
}

/// Raster thread frame arena functions
#[no_mangle]
pub extern "C" fn flutter_rust_raster_arena_reset() {
    raster_arena_reset();
}

#[no_mangle]
pub extern "C" fn flutter_rust_raster_arena_allocate(size: usize, align: usize) -> *mut u8 {
    raster_arena_allocate(size, align)
}

#[no_mangle]
pub extern "C" fn flutter_rust_raster_arena_get_stats(stats: *mut ArenaStats) -> bool {
    if stats.is_null() {
        return false;
    }
    unsafe {
        *stats = raster_arena_stats();
    }
    true
}

// ============================================================================
// Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_basic_allocation() {
        let mut arena = FrameArena::new(1024);

        // Allocate 100 bytes
        let ptr = arena.allocate(100, 8);
        assert!(!ptr.is_null());
        assert_eq!(arena.used(), 100);
        assert_eq!(arena.available(), 924);
    }

    #[test]
    fn test_aligned_allocation() {
        let mut arena = FrameArena::new(1024);

        // Allocate with 16-byte alignment
        let ptr1 = arena.allocate(1, 16);
        assert_eq!(ptr1 as usize % 16, 0);

        // Next allocation should also be aligned
        let ptr2 = arena.allocate(1, 16);
        assert_eq!(ptr2 as usize % 16, 0);
    }

    #[test]
    fn test_reset() {
        let mut arena = FrameArena::new(1024);

        // Allocate some memory
        arena.allocate(500, 8);
        assert_eq!(arena.used(), 500);

        // Reset should clear everything
        arena.reset();
        assert_eq!(arena.used(), 0);
        assert_eq!(arena.available(), 1024);
    }

    #[test]
    fn test_out_of_space() {
        let mut arena = FrameArena::new(100);

        // Allocate more than capacity
        let ptr = arena.allocate(200, 8);
        assert!(ptr.is_null());
    }

    #[test]
    fn test_allocate_object() {
        let mut arena = FrameArena::new(1024);

        let rect = arena.allocate_object::<Rect>().unwrap();
        rect.left = 10.0;
        rect.right = 20.0;

        assert_eq!(rect.left, 10.0);
        assert_eq!(rect.right, 20.0);
    }

    #[test]
    fn test_allocate_array() {
        let mut arena = FrameArena::new(1024);

        let rects = arena.allocate_array::<Rect>(10).unwrap();
        assert_eq!(rects.len(), 10);

        rects[0].left = 1.0;
        rects[9].right = 99.0;

        assert_eq!(rects[0].left, 1.0);
        assert_eq!(rects[9].right, 99.0);
    }

    #[test]
    fn test_statistics() {
        let mut arena = FrameArena::new(1024);

        arena.allocate(100, 8);
        arena.allocate(200, 8);

        let stats = arena.stats();
        assert_eq!(stats.allocation_count, 2);
        assert!(stats.current_usage >= 300);  // May have alignment padding
        assert!(stats.current_usage <= 308);  // Max 8 bytes padding
        let peak1 = stats.current_usage;

        arena.reset();
        arena.allocate(50, 8);

        let stats = arena.stats();
        assert_eq!(stats.allocation_count, 3);
        assert_eq!(stats.current_usage, 50);
        assert_eq!(stats.peak_usage, peak1);  // Peak doesn't decrease
    }

    #[test]
    fn test_scoped_arena() {
        let mut arena = FrameArena::new(1024);

        arena.allocate(100, 8);
        assert_eq!(arena.used(), 100);

        {
            let mut scoped = ScopedArena::new(&mut arena);
            scoped.allocate(200, 8);
            // Can't check arena.used() here because arena is borrowed by scoped
        }  // Should reset to 100

        assert_eq!(arena.used(), 100);
    }

    #[test]
    fn test_thread_local_arenas() {
        ui_arena_reset_stats();
        raster_arena_reset_stats();

        // Allocate from UI arena
        let ptr = ui_arena_allocate(100, 8);
        assert!(!ptr.is_null());

        let stats = ui_arena_stats();
        assert_eq!(stats.allocation_count, 1);
        assert_eq!(stats.current_usage, 100);

        // Reset for next frame
        ui_arena_reset();

        let stats = ui_arena_stats();
        assert_eq!(stats.current_usage, 0);
    }
}
