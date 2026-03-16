// Copyright 2013 The Flutter Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

//! DlRTree combined search + consolidation — single FFI call.
//!
//! Replaces the two-step C++ search + Rust DlRegion consolidation with a single
//! Rust FFI call that does:
//!   1. Iterative tree traversal (no recursion)
//!   2. RoundOut (float bounds → integer bounds)
//!   3. Sweep-line consolidation (reuses dl_region::Region)
//!
//! Called from `DlRTree::searchAndConsolidateRects()` on the raster thread.

use crate::dl_region::{IRect, Region};
use smallvec::SmallVec;

/// RTree node matching the C++ `DlRTree::Node` layout (24 bytes).
///
/// Layout:
///   DlRect bounds (4 × f32 = 16 bytes)
///   union { struct { u32 index, u32 count } child; i32 id } (8 bytes)
///
/// Leaf nodes: indices `[0, leaf_count)`, use `id` field.
/// Internal nodes: indices `[leaf_count, node_count)`, use `child.index/count`.
#[repr(C)]
#[derive(Copy, Clone, Debug)]
struct RTreeNode {
    left: f32,
    top: f32,
    right: f32,
    bottom: f32,
    // Union: for internal nodes these are child_index and child_count.
    // For leaf nodes, child_index is the id (i32 reinterpret).
    child_index: u32,
    child_count: u32,
}

const _: () = assert!(std::mem::size_of::<RTreeNode>() == 24);

/// Maximum tree depth for stack-allocated traversal.
/// With MAX_CHILDREN=11, depth 16 handles trees up to 11^16 nodes.
const MAX_TREE_DEPTH: usize = 16;

/// Test if a node's bounds intersect the query rect.
/// Matches C++ `IntersectsWithRect` semantics: empty rects don't intersect.
#[inline(always)]
fn intersects(node: &RTreeNode, ql: f32, qt: f32, qr: f32, qb: f32) -> bool {
    // Non-empty check (both rects must be non-empty)
    node.left < node.right
        && node.top < node.bottom
        // Intersection test: 4 comparisons (auto-vectorizable)
        && node.left < qr
        && node.top < qb
        && node.right > ql
        && node.bottom > qt
}

/// RoundOut: convert float rect to integer rect by flooring left/top and
/// ceiling right/bottom. Matches `DlIRect::RoundOut` semantics.
#[inline(always)]
fn round_out(left: f32, top: f32, right: f32, bottom: f32) -> IRect {
    IRect {
        left: left.floor() as i32,
        top: top.floor() as i32,
        right: right.ceil() as i32,
        bottom: bottom.ceil() as i32,
    }
}

/// Combined RTree search + DlRegion consolidation in a single FFI call.
///
/// Performs iterative tree traversal, collects matching leaf bounds as IRect,
/// then runs sweep-line consolidation to produce non-overlapping output.
///
/// # Parameters
/// - `nodes`: Raw Node array (24 bytes per node, matching C++ DlRTree::Node)
/// - `node_count`: Total number of nodes in the array
/// - `leaf_count`: Number of leaf nodes (indices 0..leaf_count are leaves)
/// - `query_left/top/right/bottom`: Query rectangle bounds
/// - `deband`: 0=false, 1=true (merge vertically contiguous rects)
/// - `out_rects`: Output buffer for DlRect (4 × f32 each: left, top, right, bottom)
/// - `out_capacity`: Max number of rects the output buffer can hold
/// - `out_count`: Receives actual number of rects written
///
/// # Returns
/// - 0: Success
/// - 1: Output buffer too small (out_count set to required size)
/// - 2: Invalid input (null pointers or bad sizes)
#[no_mangle]
pub unsafe extern "C" fn flutter_rust_rtree_search_and_consolidate(
    nodes: *const u8,
    node_count: usize,
    leaf_count: i32,
    query_left: f32,
    query_top: f32,
    query_right: f32,
    query_bottom: f32,
    deband: i32,
    out_rects: *mut f32,
    out_capacity: usize,
    out_count: *mut usize,
) -> i32 {
    // Validate output pointer
    if out_count.is_null() {
        return 2;
    }

    // Handle empty tree
    if nodes.is_null() || node_count == 0 || leaf_count <= 0 {
        *out_count = 0;
        return 0;
    }

    // Empty query produces no results
    if query_left >= query_right || query_top >= query_bottom {
        *out_count = 0;
        return 0;
    }

    let leaf_count = leaf_count as usize;
    if leaf_count > node_count {
        *out_count = 0;
        return 2;
    }

    // Reinterpret raw bytes as Node array
    let node_array =
        std::slice::from_raw_parts(nodes as *const RTreeNode, node_count);

    // Root is the last node in the array
    let root = &node_array[node_count - 1];

    // Quick check: does root intersect query at all?
    if !intersects(root, query_left, query_top, query_right, query_bottom) {
        *out_count = 0;
        return 0;
    }

    // Special case: single node tree (root is the only leaf)
    if node_count == 1 {
        let irect = round_out(root.left, root.top, root.right, root.bottom);
        if irect.is_empty() {
            *out_count = 0;
            return 0;
        }
        // Single rect, just do the consolidation inline
        let region = Region::from_rects(&[irect]);
        let result = region.get_rects(deband != 0);
        return write_float_output(&result, out_rects, out_capacity, out_count);
    }

    // Stack-allocated traversal stack (no heap allocation).
    // MAX_TREE_DEPTH=16 handles trees up to 11^16 nodes.
    let mut stack: [(usize, usize); MAX_TREE_DEPTH] = [(0, 0); MAX_TREE_DEPTH];
    let mut stack_top: usize = 1;
    let start = root.child_index as usize;
    let end = start + root.child_count as usize;
    stack[0] = (start, end);

    // SmallVec: stack-allocated for ≤64 matched rects, heap fallback beyond.
    let mut matched: SmallVec<[IRect; 64]> = SmallVec::new();

    while stack_top > 0 {
        stack_top -= 1;
        let (s, e) = stack[stack_top];
        for i in s..e {
            if i >= node_count {
                break;
            }
            let node = &node_array[i];
            if !intersects(node, query_left, query_top, query_right, query_bottom) {
                continue;
            }
            if i < leaf_count {
                // Leaf node: collect its bounds
                let irect = round_out(node.left, node.top, node.right, node.bottom);
                if !irect.is_empty() {
                    matched.push(irect);
                }
            } else if stack_top < MAX_TREE_DEPTH {
                // Internal node: push children range onto stack
                let child_start = node.child_index as usize;
                let child_end = child_start + node.child_count as usize;
                stack[stack_top] = (child_start, child_end);
                stack_top += 1;
            }
        }
    }

    if matched.is_empty() {
        *out_count = 0;
        return 0;
    }

    // Run sweep-line consolidation (reuses dl_region.rs)
    let region = Region::from_rects(&matched);
    let result = region.get_rects(deband != 0);

    write_float_output(&result, out_rects, out_capacity, out_count)
}

/// Plain RTree search — returns matching leaf indices (no consolidation).
///
/// Replaces the recursive C++ `DlRTree::search()` with iterative Rust traversal.
/// Used by `DisplayList::GetCulledIndices()` on the raster thread for
/// display list op culling during rendering.
///
/// # Parameters
/// - `nodes`: Raw Node array (24 bytes per node, matching C++ DlRTree::Node)
/// - `node_count`: Total number of nodes in the array
/// - `leaf_count`: Number of leaf nodes (indices 0..leaf_count are leaves)
/// - `query_left/top/right/bottom`: Query rectangle bounds
/// - `out_indices`: Output buffer for matching leaf indices (i32)
/// - `out_capacity`: Max number of indices the output buffer can hold
/// - `out_count`: Receives actual number of indices written
///
/// # Returns
/// - 0: Success
/// - 1: Output buffer too small (out_count set to required count)
/// - 2: Invalid input
#[no_mangle]
pub unsafe extern "C" fn flutter_rust_rtree_search(
    nodes: *const u8,
    node_count: usize,
    leaf_count: i32,
    query_left: f32,
    query_top: f32,
    query_right: f32,
    query_bottom: f32,
    out_indices: *mut i32,
    out_capacity: usize,
    out_count: *mut usize,
) -> i32 {
    if out_count.is_null() {
        return 2;
    }

    if nodes.is_null() || node_count == 0 || leaf_count <= 0 {
        *out_count = 0;
        return 0;
    }

    if query_left >= query_right || query_top >= query_bottom {
        *out_count = 0;
        return 0;
    }

    let leaf_count_u = leaf_count as usize;
    if leaf_count_u > node_count {
        *out_count = 0;
        return 2;
    }

    let node_array =
        std::slice::from_raw_parts(nodes as *const RTreeNode, node_count);

    let root = &node_array[node_count - 1];

    if !intersects(root, query_left, query_top, query_right, query_bottom) {
        *out_count = 0;
        return 0;
    }

    // Single-node tree: root is the only leaf
    if node_count == 1 {
        if out_capacity < 1 {
            *out_count = 1;
            return 1;
        }
        if !out_indices.is_null() {
            *out_indices = 0;
        }
        *out_count = 1;
        return 0;
    }

    // Stack-allocated traversal stack (no heap allocation).
    let mut stack: [(usize, usize); MAX_TREE_DEPTH] = [(0, 0); MAX_TREE_DEPTH];
    let mut stack_top: usize = 1;
    let start = root.child_index as usize;
    let end = start + root.child_count as usize;
    stack[0] = (start, end);

    // Write matched indices directly to output buffer (zero intermediate allocation).
    let mut write_count: usize = 0;

    while stack_top > 0 {
        stack_top -= 1;
        let (s, e) = stack[stack_top];
        for i in s..e {
            if i >= node_count {
                break;
            }
            let node = &node_array[i];
            if !intersects(node, query_left, query_top, query_right, query_bottom) {
                continue;
            }
            if i < leaf_count_u {
                // Write directly to caller's buffer if space available
                if write_count < out_capacity && !out_indices.is_null() {
                    *out_indices.add(write_count) = i as i32;
                }
                write_count += 1;
            } else if stack_top < MAX_TREE_DEPTH {
                let child_start = node.child_index as usize;
                let child_end = child_start + node.child_count as usize;
                stack[stack_top] = (child_start, child_end);
                stack_top += 1;
            }
        }
    }

    *out_count = write_count;
    if write_count > out_capacity {
        return 1; // Buffer too small
    }

    0
}

/// Write IRect results as f32 DlRect to output buffer.
/// Returns 0 on success, 1 if buffer too small.
unsafe fn write_float_output(
    result: &[IRect],
    out_rects: *mut f32,
    out_capacity: usize,
    out_count: *mut usize,
) -> i32 {
    if result.len() > out_capacity {
        *out_count = result.len();
        return 1; // Buffer too small
    }

    *out_count = result.len();
    if !out_rects.is_null() && !result.is_empty() {
        let out_slice =
            std::slice::from_raw_parts_mut(out_rects, result.len() * 4);
        for (i, r) in result.iter().enumerate() {
            out_slice[i * 4] = r.left as f32;
            out_slice[i * 4 + 1] = r.top as f32;
            out_slice[i * 4 + 2] = r.right as f32;
            out_slice[i * 4 + 3] = r.bottom as f32;
        }
    }

    0 // Success
}

// ============================================================================
// Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// Helper: build a minimal RTree from leaf DlRects.
    /// Matches the C++ DlRTree constructor algorithm exactly.
    fn build_tree(rects: &[(f32, f32, f32, f32)]) -> Vec<RTreeNode> {
        const MAX_CHILDREN: usize = 11;

        // Filter empty rects
        let valid: Vec<(f32, f32, f32, f32)> = rects
            .iter()
            .copied()
            .filter(|&(l, t, r, b)| l < r && t < b)
            .collect();

        let leaf_count = valid.len();
        if leaf_count == 0 {
            return Vec::new();
        }

        // Count total nodes
        let mut total = leaf_count;
        let mut gen_count = leaf_count;
        while gen_count > 1 {
            let family_count = (gen_count + MAX_CHILDREN - 1) / MAX_CHILDREN;
            total += family_count;
            gen_count = family_count;
        }

        let mut nodes = vec![
            RTreeNode {
                left: 0.0,
                top: 0.0,
                right: 0.0,
                bottom: 0.0,
                child_index: 0,
                child_count: 0,
            };
            total
        ];

        // Place leaves
        for (i, &(l, t, r, b)) in valid.iter().enumerate() {
            nodes[i].left = l;
            nodes[i].top = t;
            nodes[i].right = r;
            nodes[i].bottom = b;
            // Leaf id = i (stored in child_index field)
            nodes[i].child_index = i as u32;
            nodes[i].child_count = 0;
        }

        // Build internal nodes (same Bresenham algorithm as C++)
        let mut gen_start: usize = 0;
        gen_count = leaf_count;
        while gen_count > 1 {
            let gen_end = gen_start + gen_count;
            let family_count = (gen_count + MAX_CHILDREN - 1) / MAX_CHILDREN;

            let mut d: i64 = 0;
            let mut sibling_index = gen_start;
            let mut parent_index = gen_end;
            let mut parent_opt: Option<usize> = None;

            while sibling_index < gen_end {
                d += family_count as i64;
                if d > 0 {
                    d -= gen_count as i64;
                    // New parent
                    nodes[parent_index].left = 0.0;
                    nodes[parent_index].top = 0.0;
                    nodes[parent_index].right = 0.0;
                    nodes[parent_index].bottom = 0.0;
                    nodes[parent_index].child_index = sibling_index as u32;
                    nodes[parent_index].child_count = 0;
                    parent_opt = Some(parent_index);
                    parent_index += 1;
                }

                let pi = parent_opt.unwrap();
                // Union bounds
                let s = &nodes[sibling_index];
                let (sl, st, sr, sb) = (s.left, s.top, s.right, s.bottom);
                let p = &mut nodes[pi];
                if p.left >= p.right || p.top >= p.bottom {
                    // Parent is empty, copy child bounds
                    p.left = sl;
                    p.top = st;
                    p.right = sr;
                    p.bottom = sb;
                } else {
                    p.left = p.left.min(sl);
                    p.top = p.top.min(st);
                    p.right = p.right.max(sr);
                    p.bottom = p.bottom.max(sb);
                }
                p.child_count += 1;
                sibling_index += 1;
            }

            gen_start = gen_end;
            gen_count = family_count;
        }

        nodes
    }

    /// Helper: call the FFI function and return results.
    fn search_and_consolidate(
        nodes: &[RTreeNode],
        leaf_count: i32,
        query: (f32, f32, f32, f32),
        deband: bool,
    ) -> (Vec<(f32, f32, f32, f32)>, i32) {
        let capacity = nodes.len().max(16);
        let mut out_buf = vec![0.0f32; capacity * 4];
        let mut out_count: usize = 0;

        let rc = unsafe {
            flutter_rust_rtree_search_and_consolidate(
                nodes.as_ptr() as *const u8,
                nodes.len(),
                leaf_count,
                query.0,
                query.1,
                query.2,
                query.3,
                if deband { 1 } else { 0 },
                out_buf.as_mut_ptr(),
                capacity,
                &mut out_count,
            )
        };

        let mut results = Vec::new();
        for i in 0..out_count {
            results.push((
                out_buf[i * 4],
                out_buf[i * 4 + 1],
                out_buf[i * 4 + 2],
                out_buf[i * 4 + 3],
            ));
        }
        (results, rc)
    }

    // ---- Basic tests ----

    #[test]
    fn test_empty_tree() {
        let mut out_count: usize = 99;
        let rc = unsafe {
            flutter_rust_rtree_search_and_consolidate(
                std::ptr::null(),
                0,
                0,
                0.0,
                0.0,
                100.0,
                100.0,
                0,
                std::ptr::null_mut(),
                0,
                &mut out_count,
            )
        };
        assert_eq!(rc, 0);
        assert_eq!(out_count, 0);
    }

    #[test]
    fn test_empty_query() {
        let nodes = build_tree(&[(0.0, 0.0, 10.0, 10.0)]);
        let (results, rc) = search_and_consolidate(
            &nodes,
            1,
            (5.0, 5.0, 5.0, 5.0), // empty query
            false,
        );
        assert_eq!(rc, 0);
        assert!(results.is_empty());
    }

    #[test]
    fn test_single_leaf() {
        let nodes = build_tree(&[(10.0, 20.0, 30.0, 40.0)]);
        assert_eq!(nodes.len(), 1);
        let (results, rc) = search_and_consolidate(
            &nodes,
            1,
            (0.0, 0.0, 100.0, 100.0), // full-screen query
            false,
        );
        assert_eq!(rc, 0);
        assert_eq!(results.len(), 1);
        assert_eq!(results[0], (10.0, 20.0, 30.0, 40.0));
    }

    #[test]
    fn test_single_leaf_no_intersection() {
        let nodes = build_tree(&[(10.0, 20.0, 30.0, 40.0)]);
        let (results, rc) = search_and_consolidate(
            &nodes,
            1,
            (50.0, 50.0, 100.0, 100.0), // non-intersecting
            false,
        );
        assert_eq!(rc, 0);
        assert!(results.is_empty());
    }

    #[test]
    fn test_five_leaves_partial_hit() {
        let rects = [
            (0.0, 0.0, 10.0, 10.0),
            (20.0, 0.0, 30.0, 10.0),
            (40.0, 0.0, 50.0, 10.0),
            (60.0, 0.0, 70.0, 10.0),
            (80.0, 0.0, 90.0, 10.0),
        ];
        let nodes = build_tree(&rects);
        let leaf_count = 5;

        // Query hits first 3 rects only
        let (results, rc) = search_and_consolidate(
            &nodes,
            leaf_count,
            (0.0, 0.0, 55.0, 15.0),
            false,
        );
        assert_eq!(rc, 0);
        // Should get 3 non-overlapping rects (they don't overlap each other)
        assert_eq!(results.len(), 3);
    }

    #[test]
    fn test_five_leaves_all_hit() {
        let rects = [
            (0.0, 0.0, 10.0, 10.0),
            (20.0, 0.0, 30.0, 10.0),
            (40.0, 0.0, 50.0, 10.0),
            (60.0, 0.0, 70.0, 10.0),
            (80.0, 0.0, 90.0, 10.0),
        ];
        let nodes = build_tree(&rects);
        let (results, rc) = search_and_consolidate(
            &nodes,
            5,
            (0.0, 0.0, 100.0, 100.0),
            false,
        );
        assert_eq!(rc, 0);
        assert_eq!(results.len(), 5);
    }

    #[test]
    fn test_overlapping_leaves_consolidated() {
        // Overlapping rects should be consolidated into fewer output rects
        let rects = [
            (0.0, 0.0, 20.0, 20.0),
            (10.0, 0.0, 30.0, 20.0),
            (20.0, 0.0, 40.0, 20.0),
            (30.0, 0.0, 50.0, 20.0),
        ];
        let nodes = build_tree(&rects);
        let (results, rc) = search_and_consolidate(
            &nodes,
            4,
            (0.0, 0.0, 100.0, 100.0),
            false,
        );
        assert_eq!(rc, 0);
        // All overlap horizontally → should consolidate to 1 rect
        assert_eq!(results.len(), 1);
        assert_eq!(results[0], (0.0, 0.0, 50.0, 20.0));
    }

    #[test]
    fn test_multi_level_tree() {
        // 20 leaves → 2 levels of internal nodes
        let mut rects = Vec::new();
        for i in 0..20 {
            let x = (i * 15) as f32;
            rects.push((x, 0.0, x + 10.0, 10.0));
        }
        let nodes = build_tree(&rects);
        assert!(nodes.len() > 20); // Should have internal nodes

        // Query that hits all
        let (results, rc) = search_and_consolidate(
            &nodes,
            20,
            (0.0, 0.0, 400.0, 20.0),
            false,
        );
        assert_eq!(rc, 0);
        // Non-overlapping 10-wide rects spaced by 5 → each separate
        // But touching rects (15-10=5 gap, so NOT touching) → 20 separate rects
        assert_eq!(results.len(), 20);
    }

    #[test]
    fn test_deband() {
        // Vertical stack of same-width rects
        let rects = [
            (0.0, 0.0, 10.0, 10.0),
            (0.0, 10.0, 10.0, 20.0),
            (0.0, 20.0, 10.0, 30.0),
        ];
        let nodes = build_tree(&rects);
        // With deband, contiguous same-width rects merge vertically
        let (results_deband, rc) = search_and_consolidate(
            &nodes,
            3,
            (0.0, 0.0, 100.0, 100.0),
            true,
        );
        assert_eq!(rc, 0);
        // Sweep-line merges contiguous lines → 1 rect
        assert_eq!(results_deband.len(), 1);
        assert_eq!(results_deband[0], (0.0, 0.0, 10.0, 30.0));
    }

    #[test]
    fn test_buffer_too_small() {
        let rects = [
            (0.0, 0.0, 10.0, 10.0),
            (20.0, 0.0, 30.0, 10.0),
        ];
        let nodes = build_tree(&rects);
        let mut out_buf = [0.0f32; 4]; // Room for only 1 rect
        let mut out_count: usize = 0;

        let rc = unsafe {
            flutter_rust_rtree_search_and_consolidate(
                nodes.as_ptr() as *const u8,
                nodes.len(),
                2,
                0.0,
                0.0,
                100.0,
                100.0,
                0,
                out_buf.as_mut_ptr(),
                1, // capacity = 1, need 2
                &mut out_count,
            )
        };
        assert_eq!(rc, 1); // Buffer too small
        assert_eq!(out_count, 2); // Required size
    }

    #[test]
    fn test_null_out_count() {
        let rc = unsafe {
            flutter_rust_rtree_search_and_consolidate(
                std::ptr::null(),
                0,
                0,
                0.0,
                0.0,
                10.0,
                10.0,
                0,
                std::ptr::null_mut(),
                0,
                std::ptr::null_mut(), // null out_count
            )
        };
        assert_eq!(rc, 2); // Invalid input
    }

    // ---- Plain search tests ----

    /// Helper: call the plain search FFI function and return leaf indices.
    fn search_leaves(
        nodes: &[RTreeNode],
        leaf_count: i32,
        query: (f32, f32, f32, f32),
    ) -> (Vec<i32>, i32) {
        let capacity = nodes.len().max(16);
        let mut out_buf = vec![0i32; capacity];
        let mut out_count: usize = 0;

        let rc = unsafe {
            flutter_rust_rtree_search(
                nodes.as_ptr() as *const u8,
                nodes.len(),
                leaf_count,
                query.0,
                query.1,
                query.2,
                query.3,
                out_buf.as_mut_ptr(),
                capacity,
                &mut out_count,
            )
        };

        out_buf.truncate(out_count);
        (out_buf, rc)
    }

    #[test]
    fn test_search_empty_tree() {
        let mut out_count: usize = 99;
        let rc = unsafe {
            flutter_rust_rtree_search(
                std::ptr::null(),
                0,
                0,
                0.0, 0.0, 100.0, 100.0,
                std::ptr::null_mut(),
                0,
                &mut out_count,
            )
        };
        assert_eq!(rc, 0);
        assert_eq!(out_count, 0);
    }

    #[test]
    fn test_search_empty_query() {
        let nodes = build_tree(&[(0.0, 0.0, 10.0, 10.0)]);
        let (results, rc) = search_leaves(&nodes, 1, (5.0, 5.0, 5.0, 5.0));
        assert_eq!(rc, 0);
        assert!(results.is_empty());
    }

    #[test]
    fn test_search_single_leaf_hit() {
        let nodes = build_tree(&[(10.0, 20.0, 30.0, 40.0)]);
        let (results, rc) = search_leaves(&nodes, 1, (0.0, 0.0, 100.0, 100.0));
        assert_eq!(rc, 0);
        assert_eq!(results, vec![0]);
    }

    #[test]
    fn test_search_single_leaf_miss() {
        let nodes = build_tree(&[(10.0, 20.0, 30.0, 40.0)]);
        let (results, rc) = search_leaves(&nodes, 1, (50.0, 50.0, 100.0, 100.0));
        assert_eq!(rc, 0);
        assert!(results.is_empty());
    }

    #[test]
    fn test_search_five_leaves_partial() {
        let rects = [
            (0.0, 0.0, 10.0, 10.0),
            (20.0, 0.0, 30.0, 10.0),
            (40.0, 0.0, 50.0, 10.0),
            (60.0, 0.0, 70.0, 10.0),
            (80.0, 0.0, 90.0, 10.0),
        ];
        let nodes = build_tree(&rects);
        // Query hits first 3 rects
        let (results, rc) = search_leaves(&nodes, 5, (0.0, 0.0, 55.0, 15.0));
        assert_eq!(rc, 0);
        assert_eq!(results.len(), 3);
        assert!(results.contains(&0));
        assert!(results.contains(&1));
        assert!(results.contains(&2));
    }

    #[test]
    fn test_search_five_leaves_all() {
        let rects = [
            (0.0, 0.0, 10.0, 10.0),
            (20.0, 0.0, 30.0, 10.0),
            (40.0, 0.0, 50.0, 10.0),
            (60.0, 0.0, 70.0, 10.0),
            (80.0, 0.0, 90.0, 10.0),
        ];
        let nodes = build_tree(&rects);
        let (results, rc) = search_leaves(&nodes, 5, (0.0, 0.0, 100.0, 100.0));
        assert_eq!(rc, 0);
        assert_eq!(results.len(), 5);
    }

    #[test]
    fn test_search_multi_level() {
        let mut rects = Vec::new();
        for i in 0..20 {
            let x = (i * 15) as f32;
            rects.push((x, 0.0, x + 10.0, 10.0));
        }
        let nodes = build_tree(&rects);
        // Query hits about half the rects (x < 150)
        let (results, rc) = search_leaves(&nodes, 20, (0.0, 0.0, 150.0, 20.0));
        assert_eq!(rc, 0);
        assert_eq!(results.len(), 10); // rects 0..10 (x=0..145 all within 0..150)
    }

    #[test]
    fn test_search_buffer_too_small() {
        let rects = [
            (0.0, 0.0, 10.0, 10.0),
            (20.0, 0.0, 30.0, 10.0),
            (40.0, 0.0, 50.0, 10.0),
        ];
        let nodes = build_tree(&rects);
        let mut out_buf = [0i32; 1]; // Room for only 1 index
        let mut out_count: usize = 0;

        let rc = unsafe {
            flutter_rust_rtree_search(
                nodes.as_ptr() as *const u8,
                nodes.len(),
                3,
                0.0, 0.0, 100.0, 100.0,
                out_buf.as_mut_ptr(),
                1,
                &mut out_count,
            )
        };
        assert_eq!(rc, 1); // Buffer too small
        assert_eq!(out_count, 3); // Required count
    }

    #[test]
    fn test_fractional_bounds_round_out() {
        // Test that fractional float bounds get properly rounded out to ints
        // and then back to floats
        let rects = [(0.3, 0.7, 10.2, 10.9)];
        let nodes = build_tree(&rects);
        let (results, rc) = search_and_consolidate(
            &nodes,
            1,
            (0.0, 0.0, 100.0, 100.0),
            false,
        );
        assert_eq!(rc, 0);
        assert_eq!(results.len(), 1);
        // floor(0.3)=0, floor(0.7)=0, ceil(10.2)=11, ceil(10.9)=11
        assert_eq!(results[0], (0.0, 0.0, 11.0, 11.0));
    }
}
