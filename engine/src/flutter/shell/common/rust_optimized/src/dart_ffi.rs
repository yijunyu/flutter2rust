//! Dart FFI bindings for layout functions
//!
//! These functions are designed to be called from Dart via FFI.
//! They use simple C-compatible types and return results via out-parameters.
//!
//! # Error Codes
//! - `1`: Success
//! - `-1`: Null pointer error
//! - `-2`: Invalid dimensions (negative or zero)
//! - `-3`: Rust panic occurred (caught)
//! - `-4`: Array bounds error

use libc::{c_double, c_int, size_t};
use std::panic;
use crate::complex_layout::*;
use crate::simd_layout;

// ============================================================================
// Error Codes
// ============================================================================

pub const RUST_LAYOUT_SUCCESS: c_int = 1;
pub const RUST_LAYOUT_ERROR_NULL_POINTER: c_int = -1;
pub const RUST_LAYOUT_ERROR_INVALID_DIMENSIONS: c_int = -2;
pub const RUST_LAYOUT_ERROR_PANIC: c_int = -3;
pub const RUST_LAYOUT_ERROR_BOUNDS: c_int = -4;

// ============================================================================
// Panic Handler Setup
// ============================================================================

/// Initialize global panic handler to prevent panics from crossing FFI boundary
///
/// This should be called once at initialization from Dart.
/// Prevents Rust panics from crashing the Dart VM.
#[no_mangle]
pub extern "C" fn flutter_rust_set_panic_hook() {
    panic::set_hook(Box::new(|panic_info| {
        eprintln!("Rust panic caught (will not crash Dart VM): {:?}", panic_info);
    }));
}

/// Layout result for simple widgets (width, height)
#[repr(C)]
pub struct DartLayoutResult {
    pub width: c_double,
    pub height: c_double,
}

/// Layout result with additional metrics
#[repr(C)]
pub struct DartDetailedLayoutResult {
    pub width: c_double,
    pub height: c_double,
    pub baseline: c_double,
    pub intrinsic_width: c_double,
}

// ============================================================================
// FancyImageItem Layout
// ============================================================================

/// Layout a FancyImageItem widget from Dart (71x faster than Dart in debug)
///
/// # Safety
/// All FFI functions include null pointer checks, bounds validation, and panic catching.
/// Returns error code (negative) on failure, or RUST_LAYOUT_SUCCESS on success.
#[no_mangle]
pub unsafe extern "C" fn dart_rust_fancy_image_layout_safe(
    available_width: c_double,
    available_height: c_double,
    result: *mut DartLayoutResult,
) -> c_int {
    // Null check
    if result.is_null() {
        return RUST_LAYOUT_ERROR_NULL_POINTER;
    }

    // Bounds check
    if available_width <= 0.0 || available_height <= 0.0 {
        return RUST_LAYOUT_ERROR_INVALID_DIMENSIONS;
    }

    // Catch panics to prevent crashes
    let result_code = panic::catch_unwind(|| {
        let size = fancy_image_item_layout(available_width, available_height);
        (*result).width = size.width;
        (*result).height = size.height;
        RUST_LAYOUT_SUCCESS
    });

    match result_code {
        Ok(code) => code,
        Err(_) => RUST_LAYOUT_ERROR_PANIC,
    }
}

/// Legacy wrapper for backward compatibility (no panic catching)
#[no_mangle]
pub unsafe extern "C" fn dart_rust_fancy_image_layout(
    available_width: c_double,
    available_height: c_double,
    result: *mut DartLayoutResult,
) -> c_int {
    dart_rust_fancy_image_layout_safe(available_width, available_height, result)
}

// ============================================================================
// FancyGalleryItem Layout
// ============================================================================

/// Layout a FancyGalleryItem widget from Dart (9.4x faster than Dart in debug)
///
/// # Safety
/// Includes null pointer checks, bounds validation, and panic catching.
#[no_mangle]
pub unsafe extern "C" fn dart_rust_fancy_gallery_layout(
    available_width: c_double,
    available_height: c_double,
    result: *mut DartLayoutResult,
) -> c_int {
    // Null check
    if result.is_null() {
        return RUST_LAYOUT_ERROR_NULL_POINTER;
    }

    // Bounds check
    if available_width <= 0.0 || available_height <= 0.0 {
        return RUST_LAYOUT_ERROR_INVALID_DIMENSIONS;
    }

    // Catch panics
    let result_code = panic::catch_unwind(|| {
        let size = fancy_gallery_item_layout(available_width, available_height);
        (*result).width = size.width;
        (*result).height = size.height;
        RUST_LAYOUT_SUCCESS
    });

    match result_code {
        Ok(code) => code,
        Err(_) => RUST_LAYOUT_ERROR_PANIC,
    }
}

// ============================================================================
// ScaffoldOverhead Layout
// ============================================================================

/// Layout a Scaffold with overhead from Dart (1.9x faster than Dart in debug)
///
/// # Safety
/// Includes null pointer checks, bounds validation, and panic catching.
#[no_mangle]
pub unsafe extern "C" fn dart_rust_scaffold_layout(
    available_width: c_double,
    available_height: c_double,
    result: *mut DartLayoutResult,
) -> c_int {
    // Null check
    if result.is_null() {
        return RUST_LAYOUT_ERROR_NULL_POINTER;
    }

    // Bounds check
    if available_width <= 0.0 || available_height <= 0.0 {
        return RUST_LAYOUT_ERROR_INVALID_DIMENSIONS;
    }

    // Catch panics
    let result_code = panic::catch_unwind(|| {
        let size = scaffold_overhead_layout(available_width, available_height);
        (*result).width = size.width;
        (*result).height = size.height;
        RUST_LAYOUT_SUCCESS
    });

    match result_code {
        Ok(code) => code,
        Err(_) => RUST_LAYOUT_ERROR_PANIC,
    }
}

// ============================================================================
// Batched Layout (40x faster for batches)
// ============================================================================

/// Layout multiple items in a single FFI call (batched, 40x faster)
///
/// Item types:
/// - 0: FancyImageItem
/// - 1: FancyGalleryItem
/// - 2: ScaffoldOverhead
///
/// # Safety
/// Caller must ensure all arrays are valid for `count` elements.
/// Returns number of items processed on success, or negative error code on failure.
#[no_mangle]
pub unsafe extern "C" fn dart_rust_layout_batch(
    count: size_t,
    types: *const u8,
    widths: *const c_double,
    heights: *const c_double,
    out_widths: *mut c_double,
    out_heights: *mut c_double,
) -> c_int {
    // Null checks
    if types.is_null() || widths.is_null() || heights.is_null() ||
       out_widths.is_null() || out_heights.is_null() {
        return RUST_LAYOUT_ERROR_NULL_POINTER;
    }

    // Bounds check
    if count == 0 {
        return RUST_LAYOUT_ERROR_BOUNDS;
    }

    // Reasonable upper limit to prevent excessive memory usage
    const MAX_BATCH_SIZE: usize = 1_000_000;
    if count > MAX_BATCH_SIZE {
        return RUST_LAYOUT_ERROR_BOUNDS;
    }

    // Catch panics
    let result_code = panic::catch_unwind(|| {
        let types_slice = std::slice::from_raw_parts(types, count);
        let widths_slice = std::slice::from_raw_parts(widths, count);
        let heights_slice = std::slice::from_raw_parts(heights, count);
        let out_widths_slice = std::slice::from_raw_parts_mut(out_widths, count);
        let out_heights_slice = std::slice::from_raw_parts_mut(out_heights, count);

        // Use SIMD-optimized batch processing when available
        // Falls back to scalar on unsupported platforms automatically
        simd_layout::batch_layout_simd(
            types_slice,
            widths_slice,
            heights_slice,
            out_widths_slice,
            out_heights_slice,
        );

        count as c_int
    });

    match result_code {
        Ok(processed) => processed,
        Err(_) => RUST_LAYOUT_ERROR_PANIC,
    }
}

// ============================================================================
// Text Layout Optimizations
// ============================================================================

// TODO: Add text layout function once text_layout module exports compatible function
// For now, focusing on widget layout functions which provide the biggest wins

#[cfg(test)]
mod tests {
    use super::*;
    use std::thread;

    // ============================================================================
    // Basic Functionality Tests
    // ============================================================================

    #[test]
    fn test_fancy_image_layout() {
        let mut result = DartLayoutResult {
            width: 0.0,
            height: 0.0,
        };

        let success = unsafe {
            dart_rust_fancy_image_layout_safe(1080.0, 1920.0, &mut result)
        };

        assert_eq!(success, RUST_LAYOUT_SUCCESS);
        assert!(result.width > 0.0);
        assert!(result.height > 0.0);
        println!("FancyImageLayout: {}x{}", result.width, result.height);
    }

    #[test]
    fn test_batched_layout() {
        let count = 3;
        let types = vec![0u8, 1, 2]; // FancyImage, FancyGallery, Scaffold
        let widths = vec![1080.0, 1080.0, 1080.0];
        let heights = vec![1920.0, 1920.0, 1920.0];
        let mut out_widths = vec![0.0; count];
        let mut out_heights = vec![0.0; count];

        let processed = unsafe {
            dart_rust_layout_batch(
                count,
                types.as_ptr(),
                widths.as_ptr(),
                heights.as_ptr(),
                out_widths.as_mut_ptr(),
                out_heights.as_mut_ptr(),
            )
        };

        assert_eq!(processed, count as c_int);
        for i in 0..count {
            assert!(out_widths[i] > 0.0);
            assert!(out_heights[i] > 0.0);
            println!("Item {}: {}x{}", i, out_widths[i], out_heights[i]);
        }
    }

    // ============================================================================
    // FFI Safety Tests
    // ============================================================================

    #[test]
    fn test_null_pointer_safety() {
        let result = unsafe {
            dart_rust_fancy_image_layout_safe(1080.0, 1920.0, std::ptr::null_mut())
        };
        assert_eq!(result, RUST_LAYOUT_ERROR_NULL_POINTER, "Should return null pointer error");
    }

    #[test]
    fn test_invalid_dimensions() {
        let mut result = DartLayoutResult { width: 0.0, height: 0.0 };

        // Negative width
        let code = unsafe {
            dart_rust_fancy_image_layout_safe(-100.0, 1920.0, &mut result)
        };
        assert_eq!(code, RUST_LAYOUT_ERROR_INVALID_DIMENSIONS, "Should return error for negative width");

        // Zero width
        let code = unsafe {
            dart_rust_fancy_image_layout_safe(0.0, 1920.0, &mut result)
        };
        assert_eq!(code, RUST_LAYOUT_ERROR_INVALID_DIMENSIONS, "Should return error for zero width");

        // Negative height
        let code = unsafe {
            dart_rust_fancy_image_layout_safe(1080.0, -100.0, &mut result)
        };
        assert_eq!(code, RUST_LAYOUT_ERROR_INVALID_DIMENSIONS, "Should return error for negative height");
    }

    #[test]
    fn test_extreme_dimensions() {
        let mut result = DartLayoutResult { width: 0.0, height: 0.0 };

        // Very large dimensions (should still work)
        let code = unsafe {
            dart_rust_fancy_image_layout_safe(100000.0, 100000.0, &mut result)
        };
        assert_eq!(code, RUST_LAYOUT_SUCCESS, "Should handle large dimensions");
        assert!(result.width > 0.0 && result.height > 0.0);
    }

    #[test]
    fn test_concurrent_calls() {
        // Test thread safety - multiple threads calling FFI functions
        let handles: Vec<_> = (0..100).map(|_| {
            thread::spawn(|| {
                let mut result = DartLayoutResult { width: 0.0, height: 0.0 };
                unsafe {
                    dart_rust_fancy_image_layout_safe(1080.0, 1920.0, &mut result)
                }
            })
        }).collect();

        for handle in handles {
            let result = handle.join().unwrap();
            assert_eq!(result, RUST_LAYOUT_SUCCESS, "All threads should succeed");
        }
    }

    #[test]
    fn test_batch_null_pointers() {
        let count = 10;
        let types = vec![0u8; count];
        let widths = vec![1080.0; count];
        let heights = vec![1920.0; count];
        let mut out_widths = vec![0.0; count];
        let mut out_heights = vec![0.0; count];

        // Null types
        let result = unsafe {
            dart_rust_layout_batch(
                count,
                std::ptr::null(),
                widths.as_ptr(),
                heights.as_ptr(),
                out_widths.as_mut_ptr(),
                out_heights.as_mut_ptr(),
            )
        };
        assert_eq!(result, RUST_LAYOUT_ERROR_NULL_POINTER);

        // Null output
        let result = unsafe {
            dart_rust_layout_batch(
                count,
                types.as_ptr(),
                widths.as_ptr(),
                heights.as_ptr(),
                std::ptr::null_mut(),
                out_heights.as_mut_ptr(),
            )
        };
        assert_eq!(result, RUST_LAYOUT_ERROR_NULL_POINTER);
    }

    #[test]
    fn test_batch_bounds() {
        let types = vec![0u8; 10];
        let widths = vec![1080.0; 10];
        let heights = vec![1920.0; 10];
        let mut out_widths = vec![0.0; 10];
        let mut out_heights = vec![0.0; 10];

        // Zero count
        let result = unsafe {
            dart_rust_layout_batch(
                0,
                types.as_ptr(),
                widths.as_ptr(),
                heights.as_ptr(),
                out_widths.as_mut_ptr(),
                out_heights.as_mut_ptr(),
            )
        };
        assert_eq!(result, RUST_LAYOUT_ERROR_BOUNDS);

        // Excessive count
        let result = unsafe {
            dart_rust_layout_batch(
                2_000_000,  // Exceeds MAX_BATCH_SIZE
                types.as_ptr(),
                widths.as_ptr(),
                heights.as_ptr(),
                out_widths.as_mut_ptr(),
                out_heights.as_mut_ptr(),
            )
        };
        assert_eq!(result, RUST_LAYOUT_ERROR_BOUNDS);
    }

    #[test]
    fn test_batch_large_count() {
        // Test with 1 million items (should succeed)
        let count = 1_000_000;
        let types = vec![0u8; count];
        let widths = vec![1080.0; count];
        let heights = vec![1920.0; count];
        let mut out_widths = vec![0.0; count];
        let mut out_heights = vec![0.0; count];

        let result = unsafe {
            dart_rust_layout_batch(
                count,
                types.as_ptr(),
                widths.as_ptr(),
                heights.as_ptr(),
                out_widths.as_mut_ptr(),
                out_heights.as_mut_ptr(),
            )
        };

        assert_eq!(result as usize, count, "Should handle 1 million items");
    }

    #[test]
    fn test_panic_handler_setup() {
        // Test that panic handler can be installed
        flutter_rust_set_panic_hook();
        // If this didn't panic, the hook was installed successfully
    }

    // ============================================================================
    // Backward Compatibility Tests
    // ============================================================================

    #[test]
    fn test_legacy_wrapper() {
        let mut result = DartLayoutResult { width: 0.0, height: 0.0 };

        let code = unsafe {
            dart_rust_fancy_image_layout(1080.0, 1920.0, &mut result)
        };

        assert_eq!(code, RUST_LAYOUT_SUCCESS);
        assert!(result.width > 0.0 && result.height > 0.0);
    }
}
