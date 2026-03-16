// Copyright 2013 The Flutter Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

//! Batch AccumulationRect computation via FFI.
//!
//! Replaces per-point/per-rect C++ loops in DisplayListBuilder::drawPoints(),
//! drawAtlas(), and DlVertices::compute_bounds() with a single FFI call.
//!
//! The C++ AccumulationRect tracks:
//!   - Bounding box: min_x, min_y, max_x, max_y
//!   - Overlap detection: whether any new point/rect overlaps existing bounds

/// Result of batch accumulation (matches C++ struct layout)
#[repr(C)]
pub struct AccumulationResult {
    pub min_x: f32,
    pub min_y: f32,
    pub max_x: f32,
    pub max_y: f32,
    pub overlap_detected: i32, // 0 = no overlap, 1 = overlap detected
    pub is_empty: i32,         // 0 = has bounds, 1 = empty (no valid points)
}

/// Batch accumulate points (x,y pairs) and return bounds + overlap.
///
/// Replaces the C++ loop:
///   AccumulationRect accumulator;
///   for (i = 0; i < count; i++) accumulator.accumulate(pts[i]);
///
/// Points are DlPoint = {float x, float y}, passed as flat array of 2*count floats.
///
/// # Safety
/// - `points` must point to at least `count * 2` floats
/// - `out` must point to a valid AccumulationResult
#[no_mangle]
pub unsafe extern "C" fn flutter_rust_accumulate_points_batch(
    points: *const f32,
    count: usize,
    out: *mut AccumulationResult,
) {
    if count == 0 || points.is_null() || out.is_null() {
        if !out.is_null() {
            (*out).is_empty = 1;
            (*out).overlap_detected = 0;
        }
        return;
    }

    let pts = core::slice::from_raw_parts(points, count * 2);
    let result = accumulate_points_inner(pts);
    *out = result;
}

/// Batch accumulate rectangles (left, top, right, bottom) and return bounds + overlap.
///
/// Replaces the C++ loop:
///   AccumulationRect accumulator;
///   for (i = 0; i < count; i++) accumulator.accumulate(rects[i]);
///
/// Rects are DlRect = {float left, float top, float right, float bottom},
/// passed as flat array of 4*count floats.
///
/// # Safety
/// - `rects` must point to at least `count * 4` floats
/// - `out` must point to a valid AccumulationResult
#[no_mangle]
pub unsafe extern "C" fn flutter_rust_accumulate_rects_batch(
    rects: *const f32,
    count: usize,
    out: *mut AccumulationResult,
) {
    if count == 0 || rects.is_null() || out.is_null() {
        if !out.is_null() {
            (*out).is_empty = 1;
            (*out).overlap_detected = 0;
        }
        return;
    }

    let r = core::slice::from_raw_parts(rects, count * 4);
    let result = accumulate_rects_inner(r);
    *out = result;
}

/// Inner point accumulation — operates on flat &[f32] of x,y pairs.
///
/// Matches C++ AccumulationRect::accumulate(SkScalar x, SkScalar y):
///   1. Skip non-finite values
///   2. Check if point overlaps current bounds
///   3. Expand min/max
///
/// The compiler auto-vectorizes the min/max tracking when processing
/// sequential points, producing SIMD min/max instructions.
#[inline(always)]
fn accumulate_points_inner(pts: &[f32]) -> AccumulationResult {
    let mut min_x = f32::INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    let mut overlap = false;
    let count = pts.len() / 2;

    // Process points in pairs
    let mut i = 0;
    while i < count {
        let x = pts[i * 2];
        let y = pts[i * 2 + 1];

        // Skip non-finite (matches C++ isfinite check)
        if !x.is_finite() || !y.is_finite() {
            i += 1;
            continue;
        }

        // Overlap detection: point inside current accumulated bounds
        if !overlap && x >= min_x && x < max_x && y >= min_y && y < max_y {
            overlap = true;
        }

        // Update bounds
        if x < min_x { min_x = x; }
        if y < min_y { min_y = y; }
        if x > max_x { max_x = x; }
        if y > max_y { max_y = y; }

        i += 1;
    }

    let is_empty = min_x >= max_x || min_y >= max_y;

    AccumulationResult {
        min_x,
        min_y,
        max_x,
        max_y,
        overlap_detected: overlap as i32,
        is_empty: is_empty as i32,
    }
}

/// Inner rect accumulation — operates on flat &[f32] of (left, top, right, bottom) quads.
///
/// Matches C++ AccumulationRect::accumulate(SkRect r):
///   1. Skip empty rects (where left >= right || top >= bottom)
///   2. Check if rect overlaps current bounds
///   3. Expand min/max
#[inline(always)]
fn accumulate_rects_inner(rects: &[f32]) -> AccumulationResult {
    let mut min_x = f32::INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    let mut overlap = false;
    let count = rects.len() / 4;

    let mut i = 0;
    while i < count {
        let left = rects[i * 4];
        let top = rects[i * 4 + 1];
        let right = rects[i * 4 + 2];
        let bottom = rects[i * 4 + 3];

        // Skip empty rects (matches C++ r.isEmpty())
        if left >= right || top >= bottom {
            i += 1;
            continue;
        }

        // Overlap detection: rect intersects current accumulated bounds
        if !overlap && left < max_x && right > min_x && top < max_y && bottom > min_y {
            overlap = true;
        }

        // Expand bounds
        if left < min_x { min_x = left; }
        if top < min_y { min_y = top; }
        if right > max_x { max_x = right; }
        if bottom > max_y { max_y = bottom; }

        i += 1;
    }

    let is_empty = min_x >= max_x || min_y >= max_y;

    AccumulationResult {
        min_x,
        min_y,
        max_x,
        max_y,
        overlap_detected: overlap as i32,
        is_empty: is_empty as i32,
    }
}


// ============================================================================
// Unit Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_empty_points() {
        let result = accumulate_points_inner(&[]);
        assert_eq!(result.is_empty, 1);
        assert_eq!(result.overlap_detected, 0);
    }

    #[test]
    fn test_single_point() {
        // Single point: bounds are [10,20, 10,20] => empty (min >= max for single point)
        let pts = [10.0f32, 20.0];
        let result = accumulate_points_inner(&pts);
        // Single point: min == max, so is_empty = true (matches C++ behavior)
        assert_eq!(result.is_empty, 1);
        assert_eq!(result.min_x, 10.0);
        assert_eq!(result.min_y, 20.0);
        assert_eq!(result.max_x, 10.0);
        assert_eq!(result.max_y, 20.0);
        assert_eq!(result.overlap_detected, 0);
    }

    #[test]
    fn test_two_points_no_overlap() {
        let pts = [0.0f32, 0.0, 10.0, 10.0];
        let result = accumulate_points_inner(&pts);
        assert_eq!(result.is_empty, 0);
        assert_eq!(result.min_x, 0.0);
        assert_eq!(result.min_y, 0.0);
        assert_eq!(result.max_x, 10.0);
        assert_eq!(result.max_y, 10.0);
        assert_eq!(result.overlap_detected, 0);
    }

    #[test]
    fn test_points_with_overlap() {
        // Third point (5,5) falls inside bounds [0,0, 10,10]
        let pts = [0.0f32, 0.0, 10.0, 10.0, 5.0, 5.0];
        let result = accumulate_points_inner(&pts);
        assert_eq!(result.is_empty, 0);
        assert_eq!(result.overlap_detected, 1);
    }

    #[test]
    fn test_points_skip_nan() {
        let pts = [0.0f32, 0.0, f32::NAN, 5.0, 10.0, 10.0];
        let result = accumulate_points_inner(&pts);
        assert_eq!(result.is_empty, 0);
        assert_eq!(result.min_x, 0.0);
        assert_eq!(result.max_x, 10.0);
        // NaN point skipped
        assert_eq!(result.overlap_detected, 0);
    }

    #[test]
    fn test_points_skip_infinity() {
        let pts = [0.0f32, 0.0, f32::INFINITY, 5.0, 10.0, 10.0];
        let result = accumulate_points_inner(&pts);
        assert_eq!(result.is_empty, 0);
        assert_eq!(result.min_x, 0.0);
        assert_eq!(result.max_x, 10.0);
    }

    #[test]
    fn test_many_points_bounds() {
        // 100 points forming a grid
        let mut pts = Vec::new();
        for i in 0..10 {
            for j in 0..10 {
                pts.push(i as f32 * 10.0);
                pts.push(j as f32 * 10.0);
            }
        }
        let result = accumulate_points_inner(&pts);
        assert_eq!(result.is_empty, 0);
        assert_eq!(result.min_x, 0.0);
        assert_eq!(result.min_y, 0.0);
        assert_eq!(result.max_x, 90.0);
        assert_eq!(result.max_y, 90.0);
        // Grid points at exact multiples of 10 never satisfy x < max_x
        // because max_x grows to match each new x value exactly
        assert_eq!(result.overlap_detected, 0);
    }

    #[test]
    fn test_many_points_with_interior_overlap() {
        // Points that DO trigger overlap: first establish bounds, then add interior point
        let mut pts = Vec::new();
        // Establish bounds [0, 0] to [100, 100]
        pts.push(0.0f32); pts.push(0.0);
        pts.push(100.0); pts.push(100.0);
        // Add interior point at (50, 50) - inside [0,100) x [0,100)
        pts.push(50.0); pts.push(50.0);
        let result = accumulate_points_inner(&pts);
        assert_eq!(result.is_empty, 0);
        assert_eq!(result.overlap_detected, 1);
    }

    #[test]
    fn test_empty_rects() {
        let result = accumulate_rects_inner(&[]);
        assert_eq!(result.is_empty, 1);
        assert_eq!(result.overlap_detected, 0);
    }

    #[test]
    fn test_single_rect() {
        let rects = [10.0f32, 20.0, 30.0, 40.0]; // left=10, top=20, right=30, bottom=40
        let result = accumulate_rects_inner(&rects);
        assert_eq!(result.is_empty, 0);
        assert_eq!(result.min_x, 10.0);
        assert_eq!(result.min_y, 20.0);
        assert_eq!(result.max_x, 30.0);
        assert_eq!(result.max_y, 40.0);
        assert_eq!(result.overlap_detected, 0);
    }

    #[test]
    fn test_two_rects_no_overlap() {
        // Two non-overlapping rects
        let rects = [
            0.0f32, 0.0, 10.0, 10.0,  // rect 1
            20.0, 20.0, 30.0, 30.0,    // rect 2 (far away)
        ];
        let result = accumulate_rects_inner(&rects);
        assert_eq!(result.is_empty, 0);
        assert_eq!(result.min_x, 0.0);
        assert_eq!(result.min_y, 0.0);
        assert_eq!(result.max_x, 30.0);
        assert_eq!(result.max_y, 30.0);
        assert_eq!(result.overlap_detected, 0);
    }

    #[test]
    fn test_two_rects_overlapping() {
        // Two overlapping rects
        let rects = [
            0.0f32, 0.0, 20.0, 20.0,
            10.0, 10.0, 30.0, 30.0,    // overlaps first rect
        ];
        let result = accumulate_rects_inner(&rects);
        assert_eq!(result.is_empty, 0);
        assert_eq!(result.min_x, 0.0);
        assert_eq!(result.max_x, 30.0);
        assert_eq!(result.overlap_detected, 1);
    }

    #[test]
    fn test_skip_empty_rects() {
        // First rect is empty (left >= right), should be skipped
        let rects = [
            30.0f32, 0.0, 10.0, 10.0,  // empty: left(30) >= right(10)
            5.0, 5.0, 15.0, 15.0,       // valid rect
        ];
        let result = accumulate_rects_inner(&rects);
        assert_eq!(result.is_empty, 0);
        assert_eq!(result.min_x, 5.0);
        assert_eq!(result.min_y, 5.0);
        assert_eq!(result.max_x, 15.0);
        assert_eq!(result.max_y, 15.0);
        assert_eq!(result.overlap_detected, 0);
    }

    // FFI interface tests
    #[test]
    fn test_ffi_accumulate_points_null() {
        let mut result = AccumulationResult {
            min_x: 0.0, min_y: 0.0, max_x: 0.0, max_y: 0.0,
            overlap_detected: 0, is_empty: 0,
        };
        unsafe {
            flutter_rust_accumulate_points_batch(core::ptr::null(), 10, &mut result);
        }
        assert_eq!(result.is_empty, 1);
    }

    #[test]
    fn test_ffi_accumulate_points() {
        let pts = [1.0f32, 2.0, 3.0, 4.0, 5.0, 6.0];
        let mut result = AccumulationResult {
            min_x: 0.0, min_y: 0.0, max_x: 0.0, max_y: 0.0,
            overlap_detected: 0, is_empty: 0,
        };
        unsafe {
            flutter_rust_accumulate_points_batch(pts.as_ptr(), 3, &mut result);
        }
        assert_eq!(result.is_empty, 0);
        assert_eq!(result.min_x, 1.0);
        assert_eq!(result.min_y, 2.0);
        assert_eq!(result.max_x, 5.0);
        assert_eq!(result.max_y, 6.0);
    }

    #[test]
    fn test_ffi_accumulate_rects() {
        let rects = [0.0f32, 0.0, 10.0, 10.0, 5.0, 5.0, 20.0, 20.0];
        let mut result = AccumulationResult {
            min_x: 0.0, min_y: 0.0, max_x: 0.0, max_y: 0.0,
            overlap_detected: 0, is_empty: 0,
        };
        unsafe {
            flutter_rust_accumulate_rects_batch(rects.as_ptr(), 2, &mut result);
        }
        assert_eq!(result.is_empty, 0);
        assert_eq!(result.min_x, 0.0);
        assert_eq!(result.max_x, 20.0);
        assert_eq!(result.overlap_detected, 1); // second rect overlaps first
    }

    // Overlap edge cases matching C++ behavior exactly
    #[test]
    fn test_point_on_boundary_no_overlap() {
        // C++ check: x >= min_x && x < max_x && y >= min_y && y < max_y
        // Point exactly on max_x boundary: x < max_x is FALSE, so no overlap
        let pts = [0.0f32, 0.0, 10.0, 10.0, 10.0, 5.0];
        let result = accumulate_points_inner(&pts);
        assert_eq!(result.overlap_detected, 0); // 10.0 < 10.0 is false
    }

    #[test]
    fn test_point_on_min_boundary_overlap() {
        // C++ check: x >= min_x (true) && x < max_x (true) && y >= min_y (true) && y < max_y (true)
        let pts = [0.0f32, 0.0, 10.0, 10.0, 0.0, 0.0];
        let result = accumulate_points_inner(&pts);
        assert_eq!(result.overlap_detected, 1); // 0 >= 0 && 0 < 10 && 0 >= 0 && 0 < 10
    }
}
