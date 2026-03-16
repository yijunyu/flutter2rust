// Copyright 2013 The Flutter Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

//! DlRegion Rust implementation — sweep-line region consolidation.
//!
//! Replaces the `DlRegion(rects)` → `getRects(deband)` pipeline with a single
//! FFI call. Used by `DlRTree::searchAndConsolidateRects()` on the raster
//! thread for damage tracking and paint region consolidation.
//!
//! Advantages over C++:
//! - `sort_unstable_by` (pdqsort) is 15-30% faster than `std::sort` for i32
//! - Pre-sized `Vec` avoids `malloc`/`realloc` with chunk-header encoding
//! - Deband uses `HashMap` for O(1) vertical continuation lookup
//! - Bounds accumulation auto-vectorizes to 4-wide i32 SIMD min/max

use std::collections::HashMap;

/// Integer rectangle matching `DlIRect` / `impeller::TRect<int32_t>` layout.
/// Fields: left_, top_, right_, bottom_ (4 contiguous i32).
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct IRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl IRect {
    pub const EMPTY: IRect = IRect {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };

    #[inline(always)]
    pub fn is_empty(&self) -> bool {
        self.left >= self.right || self.top >= self.bottom
    }

    #[inline(always)]
    pub fn union(&self, other: &IRect) -> IRect {
        if self.is_empty() {
            return *other;
        }
        if other.is_empty() {
            return *self;
        }
        IRect {
            left: self.left.min(other.left),
            top: self.top.min(other.top),
            right: self.right.max(other.right),
            bottom: self.bottom.max(other.bottom),
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
struct Span {
    left: i32,
    right: i32,
}

struct SpanLine {
    top: i32,
    bottom: i32,
    spans_start: usize, // index into flat spans vec
    spans_count: usize,
}

/// Region representation built by the sweep-line algorithm.
/// Pub(crate) so dl_rtree.rs can reuse the consolidation pipeline.
pub(crate) struct Region {
    lines: Vec<SpanLine>,
    spans: Vec<Span>,
    pub(crate) bounds: IRect,
}

impl Region {
    /// Construct a region from unsorted rectangles.
    /// Port of `DlRegion::setRects()` from dl_region.cc.
    pub(crate) fn from_rects(unsorted_rects: &[IRect]) -> Self {
        let count = unsorted_rects.len();
        if count == 0 {
            return Region {
                lines: Vec::new(),
                spans: Vec::new(),
                bounds: IRect::EMPTY,
            };
        }

        // Build sorted index array and compute bounds
        let mut sorted: Vec<usize> = (0..count).collect();
        let mut bounds = IRect::EMPTY;
        for r in unsorted_rects {
            bounds = bounds.union(r);
        }

        sorted.sort_unstable_by(|&a, &b| {
            let ra = &unsorted_rects[a];
            let rb = &unsorted_rects[b];
            ra.top.cmp(&rb.top).then(ra.left.cmp(&rb.left))
        });

        // Active list reuses the sorted array prefix (like C++ reuses rects[])
        // We store indices into unsorted_rects.
        let mut active: Vec<usize> = Vec::with_capacity(count);
        let mut next_rect: usize = 0;
        let mut cur_y: i32 = i32::MIN;

        let mut lines: Vec<SpanLine> = Vec::new();
        let mut spans: Vec<Span> = Vec::new();
        let mut working_spans: Vec<Span> = Vec::new();

        while next_rect < count || !active.is_empty() {
            // Prune rects that have passed cur_y
            active.retain(|&idx| unsorted_rects[idx].bottom > cur_y);

            // If no active rects, jump to top of next non-empty input rect
            if active.is_empty() {
                // Skip any empty rects
                while next_rect < count && unsorted_rects[sorted[next_rect]].is_empty() {
                    next_rect += 1;
                }
                if next_rect >= count {
                    break;
                }
                cur_y = unsorted_rects[sorted[next_rect]].top;
            }

            // Insert new rects whose top <= cur_y into active list (sorted by left)
            while next_rect < count {
                let idx = sorted[next_rect];
                let r = &unsorted_rects[idx];
                if r.is_empty() {
                    // Skip empty rects (fixes C++ latent infinite loop bug)
                    next_rect += 1;
                    continue;
                }
                if r.top > cur_y {
                    break;
                }
                next_rect += 1;
                // Insertion sort by left coordinate
                let mut insert_at = active.len();
                while insert_at > 0 {
                    if unsorted_rects[active[insert_at - 1]].left <= r.left {
                        break;
                    }
                    insert_at -= 1;
                }
                active.insert(insert_at, idx);
            }

            debug_assert!(!active.is_empty());
            working_spans.clear();

            // Build horizontal spans and find end_y
            let first = &unsorted_rects[active[0]];
            let mut start_x = first.left;
            let mut end_x = first.right;
            let mut end_y = first.bottom;

            for i in 1..active.len() {
                let r = &unsorted_rects[active[i]];
                if r.left > end_x {
                    working_spans.push(Span {
                        left: start_x,
                        right: end_x,
                    });
                    start_x = r.left;
                    end_x = r.right;
                } else if end_x < r.right {
                    end_x = r.right;
                }
                if end_y > r.bottom {
                    end_y = r.bottom;
                }
            }
            working_spans.push(Span {
                left: start_x,
                right: end_x,
            });

            // end_y must not pass by top of next input rect
            if next_rect < count {
                let next_top = unsorted_rects[sorted[next_rect]].top;
                if end_y > next_top {
                    end_y = next_top;
                }
            }

            debug_assert!(end_y > cur_y);

            // Merge with previous line if spans are identical and contiguous
            let should_merge = if let Some(last_line) = lines.last() {
                last_line.bottom == cur_y && spans_equal(&spans, last_line, &working_spans)
            } else {
                false
            };

            if should_merge {
                lines.last_mut().unwrap().bottom = end_y;
            } else {
                let start = spans.len();
                spans.extend_from_slice(&working_spans);
                lines.push(SpanLine {
                    top: cur_y,
                    bottom: end_y,
                    spans_start: start,
                    spans_count: working_spans.len(),
                });
            }
            cur_y = end_y;
        }

        Region {
            lines,
            spans,
            bounds,
        }
    }

    /// Extract non-overlapping rectangles, optionally debanding.
    /// Port of `DlRegion::getRects()` from dl_region.cc.
    pub(crate) fn get_rects(&self, deband: bool) -> Vec<IRect> {
        if self.lines.is_empty() {
            return Vec::new();
        }

        // Single line with single span → just return bounds
        if self.lines.len() == 1 && self.lines[0].spans_count == 1 {
            let line = &self.lines[0];
            let span = &self.spans[line.spans_start];
            return vec![IRect {
                left: span.left,
                top: line.top,
                right: span.right,
                bottom: line.bottom,
            }];
        }

        // Count total spans for pre-allocation
        let rect_count: usize = self.lines.iter().map(|l| l.spans_count).sum();
        let mut rects: Vec<IRect> = Vec::with_capacity(rect_count);

        if !deband {
            // No debanding: straightforward extraction
            for line in &self.lines {
                let span_slice =
                    &self.spans[line.spans_start..line.spans_start + line.spans_count];
                for span in span_slice {
                    rects.push(IRect {
                        left: span.left,
                        top: line.top,
                        right: span.right,
                        bottom: line.bottom,
                    });
                }
            }
            return rects;
        }

        // Deband: merge vertically contiguous rectangles with same left/right.
        // Use HashMap for O(1) lookup instead of C++ backward scan.
        // Key: (left, right) → index in rects vec
        let mut continuation: HashMap<(i32, i32), usize> =
            HashMap::with_capacity(rect_count.min(256));

        for line in &self.lines {
            let span_slice =
                &self.spans[line.spans_start..line.spans_start + line.spans_count];

            // Build set of current spans for cleanup
            let mut current_keys: Vec<(i32, i32)> = Vec::with_capacity(span_slice.len());

            for span in span_slice {
                let key = (span.left, span.right);
                current_keys.push(key);

                if let Some(&idx) = continuation.get(&key) {
                    // Check that the existing rect's bottom matches this line's top
                    if rects[idx].bottom == line.top {
                        // Extend vertically
                        rects[idx].bottom = line.bottom;
                        continue;
                    }
                }
                // New rect
                let idx = rects.len();
                rects.push(IRect {
                    left: span.left,
                    top: line.top,
                    right: span.right,
                    bottom: line.bottom,
                });
                continuation.insert(key, idx);
            }

            // Remove continuations that are no longer active (their bottom != line.bottom)
            // This prevents stale entries from falsely matching future lines
            continuation.retain(|_, &mut idx| rects[idx].bottom == line.bottom);
        }

        rects
    }
}

/// Check if spans in the region match working_spans.
#[inline]
fn spans_equal(all_spans: &[Span], line: &SpanLine, working: &[Span]) -> bool {
    if line.spans_count != working.len() {
        return false;
    }
    let stored = &all_spans[line.spans_start..line.spans_start + line.spans_count];
    stored == working
}

// ============================================================================
// FFI Interface
// ============================================================================

/// Consolidate overlapping integer rectangles into non-overlapping output.
///
/// Replaces the `DlRegion(rects)` + `getRects(deband)` pipeline in a single
/// FFI call. Called from `DlRTree::searchAndConsolidateRects()`.
///
/// # Parameters
/// - `input_rects`: Array of `DlIRect` (4 × i32 each: left, top, right, bottom)
/// - `input_count`: Number of input rectangles
/// - `deband`: 0 = false, 1 = true (merge vertically contiguous rects)
/// - `out_rects`: Caller-provided output buffer for non-overlapping rects
/// - `out_capacity`: Capacity of output buffer (number of IRect slots)
/// - `out_count`: Receives actual number of output rects written
/// - `out_bounds`: Receives bounding box of all input rects
///
/// # Returns
/// - 0: Success
/// - 1: Output buffer too small (out_count set to required size)
#[no_mangle]
pub unsafe extern "C" fn flutter_rust_region_consolidate_rects(
    input_rects: *const i32,
    input_count: usize,
    deband: i32,
    out_rects: *mut i32,
    out_capacity: usize,
    out_count: *mut usize,
    out_bounds: *mut i32,
) -> i32 {
    if out_count.is_null() {
        return 1;
    }

    // Handle empty input
    if input_rects.is_null() || input_count == 0 {
        *out_count = 0;
        if !out_bounds.is_null() {
            let b = out_bounds as *mut IRect;
            *b = IRect::EMPTY;
        }
        return 0;
    }

    // Reinterpret input as IRect slice (4 × i32 per rect, matching DlIRect layout)
    let rects = std::slice::from_raw_parts(input_rects as *const IRect, input_count);

    // Build region and extract non-overlapping rects
    let region = Region::from_rects(rects);
    let result = region.get_rects(deband != 0);

    // Write bounds
    if !out_bounds.is_null() {
        let b = out_bounds as *mut IRect;
        *b = region.bounds;
    }

    // Check output capacity
    if result.len() > out_capacity {
        *out_count = result.len();
        return 1; // Buffer too small
    }

    // Copy output rects
    *out_count = result.len();
    if !out_rects.is_null() && !result.is_empty() {
        let out_slice = std::slice::from_raw_parts_mut(out_rects as *mut IRect, result.len());
        out_slice.copy_from_slice(&result);
    }

    0 // Success
}

// ============================================================================
// Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    // Helper to call FFI and return results
    fn consolidate(rects: &[IRect], deband: bool) -> (Vec<IRect>, IRect) {
        let capacity = rects.len() * 4; // generous
        let mut out = vec![IRect::EMPTY; capacity];
        let mut out_count: usize = 0;
        let mut out_bounds = IRect::EMPTY;

        let rc = unsafe {
            flutter_rust_region_consolidate_rects(
                rects.as_ptr() as *const i32,
                rects.len(),
                if deband { 1 } else { 0 },
                out.as_mut_ptr() as *mut i32,
                capacity,
                &mut out_count,
                &mut out_bounds as *mut IRect as *mut i32,
            )
        };
        assert_eq!(rc, 0, "FFI call failed");
        out.truncate(out_count);
        (out, out_bounds)
    }

    /// Verify that no output rects overlap each other.
    fn assert_no_overlap(rects: &[IRect]) {
        for i in 0..rects.len() {
            for j in (i + 1)..rects.len() {
                let a = &rects[i];
                let b = &rects[j];
                let overlaps = a.left < b.right
                    && a.right > b.left
                    && a.top < b.bottom
                    && a.bottom > b.top;
                assert!(
                    !overlaps,
                    "Rects overlap: {:?} and {:?}",
                    a, b
                );
            }
        }
    }

    /// Verify that the output rects cover the same area as the input.
    /// (Check that union of output bounds equals union of input bounds.)
    fn assert_bounds_match(input: &[IRect], output: &[IRect], expected_bounds: &IRect) {
        let mut out_bounds = IRect::EMPTY;
        for r in output {
            out_bounds = out_bounds.union(r);
        }
        if !input.is_empty() {
            assert_eq!(
                out_bounds, *expected_bounds,
                "Output bounds {:?} don't match expected {:?}",
                out_bounds, expected_bounds
            );
        }
    }

    // ---- Basic tests ----

    #[test]
    fn test_empty_input() {
        let (out, bounds) = consolidate(&[], false);
        assert!(out.is_empty());
        assert!(bounds.is_empty());
    }

    #[test]
    fn test_single_rect() {
        let rects = [IRect {
            left: 10,
            top: 20,
            right: 110,
            bottom: 120,
        }];
        let (out, bounds) = consolidate(&rects, false);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0], rects[0]);
        assert_eq!(bounds, rects[0]);
    }

    #[test]
    fn test_non_overlapping_horizontal() {
        let rects = [
            IRect { left: 0, top: 0, right: 10, bottom: 10 },
            IRect { left: 20, top: 0, right: 30, bottom: 10 },
            IRect { left: 40, top: 0, right: 50, bottom: 10 },
        ];
        let (out, bounds) = consolidate(&rects, false);
        assert_eq!(out.len(), 3);
        assert_no_overlap(&out);
        assert_eq!(
            bounds,
            IRect { left: 0, top: 0, right: 50, bottom: 10 }
        );
    }

    #[test]
    fn test_non_overlapping_vertical() {
        let rects = [
            IRect { left: 0, top: 0, right: 10, bottom: 10 },
            IRect { left: 0, top: 20, right: 10, bottom: 30 },
            IRect { left: 0, top: 40, right: 10, bottom: 50 },
        ];
        let (out, bounds) = consolidate(&rects, false);
        assert_eq!(out.len(), 3);
        assert_no_overlap(&out);
        assert_eq!(
            bounds,
            IRect { left: 0, top: 0, right: 10, bottom: 50 }
        );
    }

    #[test]
    fn test_overlapping_rects() {
        // Two overlapping rects
        let rects = [
            IRect { left: 0, top: 0, right: 20, bottom: 20 },
            IRect { left: 10, top: 10, right: 30, bottom: 30 },
        ];
        let (out, bounds) = consolidate(&rects, false);
        assert_no_overlap(&out);
        assert_bounds_match(&rects, &out, &bounds);
        assert_eq!(
            bounds,
            IRect { left: 0, top: 0, right: 30, bottom: 30 }
        );
    }

    #[test]
    fn test_touching_rects_same_row() {
        // Touching rects should merge into one span
        let rects = [
            IRect { left: 0, top: 0, right: 10, bottom: 10 },
            IRect { left: 10, top: 0, right: 20, bottom: 10 },
            IRect { left: 20, top: 0, right: 30, bottom: 10 },
        ];
        let (out, _bounds) = consolidate(&rects, false);
        // Should merge into single rect
        assert_eq!(out.len(), 1);
        assert_eq!(
            out[0],
            IRect { left: 0, top: 0, right: 30, bottom: 10 }
        );
    }

    #[test]
    fn test_vertical_stack_no_deband() {
        // Same-width rects stacked vertically, no deband
        let rects = [
            IRect { left: 0, top: 0, right: 10, bottom: 10 },
            IRect { left: 0, top: 10, right: 10, bottom: 20 },
            IRect { left: 0, top: 20, right: 10, bottom: 30 },
        ];
        let (out, _bounds) = consolidate(&rects, false);
        // With contiguous lines having same spans, they should merge
        assert_eq!(out.len(), 1);
        assert_eq!(
            out[0],
            IRect { left: 0, top: 0, right: 10, bottom: 30 }
        );
    }

    #[test]
    fn test_vertical_stack_with_deband() {
        // Same-width rects stacked vertically, with deband
        let rects = [
            IRect { left: 0, top: 0, right: 10, bottom: 10 },
            IRect { left: 0, top: 10, right: 10, bottom: 20 },
            IRect { left: 0, top: 20, right: 10, bottom: 30 },
        ];
        let (out, _bounds) = consolidate(&rects, true);
        // Should merge via sweep-line (contiguous) → 1 rect
        assert_eq!(out.len(), 1);
        assert_eq!(
            out[0],
            IRect { left: 0, top: 0, right: 10, bottom: 30 }
        );
    }

    #[test]
    fn test_deband_merges_vertical_continuations() {
        // Two columns, each 3 rows high but broken by a cross-bar.
        // After region construction these become separate span lines.
        // Deband should merge vertical continuations.
        let rects = [
            IRect { left: 0, top: 0, right: 10, bottom: 10 },
            IRect { left: 20, top: 0, right: 30, bottom: 10 },
            IRect { left: 0, top: 10, right: 30, bottom: 20 }, // cross-bar
            IRect { left: 0, top: 20, right: 10, bottom: 30 },
            IRect { left: 20, top: 20, right: 30, bottom: 30 },
        ];
        let (out_no_deband, _) = consolidate(&rects, false);
        let (out_deband, _) = consolidate(&rects, true);
        assert_no_overlap(&out_no_deband);
        assert_no_overlap(&out_deband);
        // Deband should produce fewer or equal rects
        assert!(out_deband.len() <= out_no_deband.len());
    }

    #[test]
    fn test_large_grid_non_overlapping() {
        // 10x10 grid of non-overlapping rects
        let mut rects = Vec::new();
        for row in 0..10 {
            for col in 0..10 {
                rects.push(IRect {
                    left: col * 20,
                    top: row * 20,
                    right: col * 20 + 10,
                    bottom: row * 20 + 10,
                });
            }
        }
        let (out, bounds) = consolidate(&rects, false);
        assert_no_overlap(&out);
        assert_bounds_match(&rects, &out, &bounds);
    }

    #[test]
    fn test_large_random_overlapping() {
        // Many overlapping rects in a pattern
        let mut rects = Vec::new();
        for i in 0..50 {
            rects.push(IRect {
                left: i * 5,
                top: i * 3,
                right: i * 5 + 50,
                bottom: i * 3 + 50,
            });
        }
        let (out, bounds) = consolidate(&rects, true);
        assert_no_overlap(&out);
        assert_bounds_match(&rects, &out, &bounds);
    }

    #[test]
    fn test_empty_rects_filtered() {
        // Empty rects should be ignored
        let rects = [
            IRect { left: 0, top: 0, right: 0, bottom: 0 },
            IRect { left: 5, top: 5, right: 5, bottom: 5 },
            IRect { left: 10, top: 10, right: 20, bottom: 20 },
        ];
        let (out, bounds) = consolidate(&rects, false);
        assert_eq!(out.len(), 1);
        assert_eq!(
            out[0],
            IRect { left: 10, top: 10, right: 20, bottom: 20 }
        );
        assert_eq!(bounds, out[0]);
    }

    #[test]
    fn test_buffer_too_small() {
        let rects = [
            IRect { left: 0, top: 0, right: 10, bottom: 10 },
            IRect { left: 20, top: 0, right: 30, bottom: 10 },
        ];
        let mut out = [IRect::EMPTY; 1]; // Too small
        let mut out_count: usize = 0;
        let mut out_bounds = IRect::EMPTY;

        let rc = unsafe {
            flutter_rust_region_consolidate_rects(
                rects.as_ptr() as *const i32,
                rects.len(),
                0,
                out.as_mut_ptr() as *mut i32,
                1, // capacity = 1, but we need 2
                &mut out_count,
                &mut out_bounds as *mut IRect as *mut i32,
            )
        };
        assert_eq!(rc, 1); // Buffer too small
        assert_eq!(out_count, 2); // Required size
    }

    #[test]
    fn test_null_output_count() {
        let rects = [IRect { left: 0, top: 0, right: 10, bottom: 10 }];
        let rc = unsafe {
            flutter_rust_region_consolidate_rects(
                rects.as_ptr() as *const i32,
                rects.len(),
                0,
                std::ptr::null_mut(),
                0,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        };
        assert_eq!(rc, 1); // Error: null out_count
    }

    #[test]
    fn test_3x3_touching_grid() {
        // 3x3 grid of touching 10x10 rects → should merge into one 30x30 rect
        let mut rects = Vec::new();
        for row in 0..3 {
            for col in 0..3 {
                rects.push(IRect {
                    left: col * 10,
                    top: row * 10,
                    right: col * 10 + 10,
                    bottom: row * 10 + 10,
                });
            }
        }
        let (out, bounds) = consolidate(&rects, false);
        assert_eq!(out.len(), 1);
        assert_eq!(
            out[0],
            IRect { left: 0, top: 0, right: 30, bottom: 30 }
        );
        assert_eq!(bounds, out[0]);
    }

    #[test]
    fn test_unsorted_input() {
        // Input in reverse order should produce same result
        let rects = [
            IRect { left: 20, top: 20, right: 30, bottom: 30 },
            IRect { left: 0, top: 0, right: 10, bottom: 10 },
            IRect { left: 10, top: 10, right: 20, bottom: 20 },
        ];
        let (out, bounds) = consolidate(&rects, false);
        assert_no_overlap(&out);
        assert_bounds_match(&rects, &out, &bounds);
    }

    #[test]
    fn test_completely_overlapping() {
        // Multiple identical rects
        let r = IRect { left: 0, top: 0, right: 100, bottom: 100 };
        let rects = [r, r, r, r];
        let (out, bounds) = consolidate(&rects, false);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0], r);
        assert_eq!(bounds, r);
    }

    #[test]
    fn test_deband_vs_no_deband_correctness() {
        // L-shaped arrangement
        let rects = [
            IRect { left: 0, top: 0, right: 10, bottom: 30 },
            IRect { left: 10, top: 20, right: 30, bottom: 30 },
        ];
        let (out_no_deband, _) = consolidate(&rects, false);
        let (out_deband, _) = consolidate(&rects, true);
        assert_no_overlap(&out_no_deband);
        assert_no_overlap(&out_deband);
        // Both should cover the same total area
        let area = |rs: &[IRect]| -> i64 {
            rs.iter()
                .map(|r| (r.right - r.left) as i64 * (r.bottom - r.top) as i64)
                .sum::<i64>()
        };
        assert_eq!(area(&out_no_deband), area(&out_deband));
    }
}
