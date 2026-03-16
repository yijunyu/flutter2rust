// Copyright 2024 The Flutter Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

#ifndef FLUTTER_SHELL_COMMON_RUST_OPTIMIZED_RUST_LTO_WRAPPERS_H_
#define FLUTTER_SHELL_COMMON_RUST_OPTIMIZED_RUST_LTO_WRAPPERS_H_

#include <cstddef>
#include <cstdint>

namespace flutter {
namespace rust_lto {

struct RustRect {
  float left;
  float top;
  float right;
  float bottom;
};

// Forward declarations of internal Rust functions (no extern "C")
// These are defined with #[no_mangle] but not extern "C", allowing LTO to inline them
extern void rust_internal_rect_union_batch(
    const RustRect* rects,
    size_t count,
    RustRect* out_result);

extern void rust_internal_rect_union_with_intersection_check(
    const RustRect* rects,
    size_t count,
    RustRect* accumulator,
    uint64_t* intersection_mask);

extern void rust_internal_preroll_children_batch(
    const RustRect* child_bounds,
    size_t count,
    RustRect* out_union,
    bool* out_has_overlap);

// Inline C++ wrappers - LTO can inline these, and then inline the Rust calls
// This eliminates FFI overhead with cross-language LTO

inline void RectUnionBatch(const RustRect* rects,
                           size_t count,
                           RustRect* out_result) {
  rust_internal_rect_union_batch(rects, count, out_result);
}

inline void RectUnionWithIntersectionCheck(const RustRect* rects,
                                           size_t count,
                                           RustRect* accumulator,
                                           uint64_t* intersection_mask) {
  rust_internal_rect_union_with_intersection_check(rects, count, accumulator,
                                                   intersection_mask);
}

inline void PrerollChildrenBatch(const RustRect* child_bounds,
                                 size_t count,
                                 RustRect* out_union,
                                 bool* out_has_overlap) {
  rust_internal_preroll_children_batch(child_bounds, count, out_union,
                                       out_has_overlap);
}

}  // namespace rust_lto
}  // namespace flutter

#endif  // FLUTTER_SHELL_COMMON_RUST_OPTIMIZED_RUST_LTO_WRAPPERS_H_
