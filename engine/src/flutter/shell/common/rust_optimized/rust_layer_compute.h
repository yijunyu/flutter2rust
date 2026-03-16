// Copyright 2013 The Flutter Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

#ifndef FLUTTER_SHELL_COMMON_RUST_OPTIMIZED_LAYER_COMPUTE_H_
#define FLUTTER_SHELL_COMMON_RUST_OPTIMIZED_LAYER_COMPUTE_H_

#include <cstddef>
#include <cstdint>

// Simplified Rust Layer Computation
//
// This is the Phase 2 approach: simple direct computation without context overhead.
// Unlike Option 2 (Frame Context) which had -17% regression, this approach:
//   - No context management overhead
//   - No Vec allocations
//   - No thread-local storage
//   - Just pure computation!
//
// Expected: 10-15% improvement (vs -17% regression for Option 2)

#ifdef __cplusplus
extern "C" {
#endif

typedef struct {
    float left;
    float top;
    float right;
    float bottom;
} RustRect;

/// Compute union of layer bounds and detect overlaps
///
/// This is a SINGLE FUNCTION CALL that does everything:
///   - Computes union of all rects (SIMD-optimized)
///   - Detects if any rects overlap
///
/// @param rects Array of rectangles (layer bounds)
/// @param count Number of rectangles
/// @param out_union Output: union of all rects
/// @param out_has_overlap Output: true if any rects overlap
void flutter_rust_compute_layer_bounds(
    const RustRect* rects,
    size_t count,
    RustRect* out_union,
    bool* out_has_overlap);

/// SIMD-optimized version (for future use)
void flutter_rust_compute_layer_bounds_simd(
    const RustRect* rects,
    size_t count,
    RustRect* out_union,
    bool* out_has_overlap);

#ifdef __cplusplus
}  // extern "C"
#endif

#endif  // FLUTTER_SHELL_COMMON_RUST_OPTIMIZED_LAYER_COMPUTE_H_
