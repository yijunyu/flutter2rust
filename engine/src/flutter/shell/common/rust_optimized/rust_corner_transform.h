// Phase 3C: Corner Extraction Optimization - C++ FFI Header
// SIMD batch transformation of 4 cull rect corners through inverse matrix
//
// This header provides access to Rust-optimized corner transformation
// functions for use in DisplayListMatrixClipState::getLocalCullCorners().
//
// Expected improvement: +5-10% additional improvement
// Target: getLocalCullCorners() in dl_matrix_clip_tracker.cc

#ifndef FLUTTER_SHELL_COMMON_RUST_OPTIMIZED_RUST_CORNER_TRANSFORM_H_
#define FLUTTER_SHELL_COMMON_RUST_OPTIMIZED_RUST_CORNER_TRANSFORM_H_

#include <cstdint>

#ifdef __cplusplus
extern "C" {
#endif

// Match Rust RustMatrix (impeller::Matrix compatible)
struct RustMatrix {
  float m[16];  // Column-major 4x4 matrix
};

// Match Rust RustPoint (impeller::Point compatible)
struct RustPoint {
  float x;
  float y;
};

// Match Rust RustRect (impeller::Rect compatible)
struct RustRect {
  float left;
  float top;
  float right;
  float bottom;
};

/// Transform 4 corners of a rectangle through a matrix (SIMD-optimized)
///
/// This replaces the scalar loop in getLocalCullCorners():
///   corners[0] = inverse * cull_rect_.GetLeftTop();
///   corners[1] = inverse * cull_rect_.GetRightTop();
///   corners[2] = inverse * cull_rect_.GetRightBottom();
///   corners[3] = inverse * cull_rect_.GetLeftBottom();
///
/// With a single SIMD batch operation (2-3x faster).
///
/// @param matrix The transform matrix (typically the inverse)
/// @param cull_rect The rectangle whose corners to extract and transform
/// @param out_corners Output array of 4 transformed points (must be allocated)
void flutter_rust_transform_rect_corners(
    const struct RustMatrix* matrix,
    const struct RustRect* cull_rect,
    struct RustPoint* out_corners);

/// Transform an array of corners through a matrix (SIMD-optimized)
///
/// Alternative API that takes pre-extracted corners.
/// Optimized for count=4 (uses SIMD), falls back to scalar for other counts.
///
/// @param matrix The transform matrix
/// @param corners Input array of corner points
/// @param count Number of corners (optimized for 4)
/// @param out_corners Output array of transformed points
void flutter_rust_transform_corners_batch(
    const struct RustMatrix* matrix,
    const struct RustPoint* corners,
    size_t count,
    struct RustPoint* out_corners);

#ifdef __cplusplus
}  // extern "C"
#endif

#endif  // FLUTTER_SHELL_COMMON_RUST_OPTIMIZED_RUST_CORNER_TRANSFORM_H_
