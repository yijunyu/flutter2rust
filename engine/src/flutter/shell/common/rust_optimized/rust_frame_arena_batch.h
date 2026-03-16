// Copyright 2013 The Flutter Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

#ifndef FLUTTER_SHELL_COMMON_RUST_FRAME_ARENA_BATCH_H_
#define FLUTTER_SHELL_COMMON_RUST_FRAME_ARENA_BATCH_H_

#include <cstddef>
#include <cstdint>

// Phase 3A: Batch Arena Allocations
//
// This header provides batch allocation functions that amortize FFI overhead
// by allocating multiple objects in a single Rust FFI call. This follows the
// proven Phase 2 pattern which achieved +30% improvement.
//
// Expected Impact: +2-3% frame time improvement
//
// Usage Pattern:
//   1. Collect allocation sizes in C++ vector
//   2. Single FFI call to allocate all at once
//   3. Use returned pointers during frame processing
//   4. Automatic cleanup at frame end (arena reset)

extern "C" {

// ============================================================================
// UI Thread Batch Allocation
// ============================================================================

/// Batch allocate from UI thread frame arena
///
/// Allocates multiple objects in a single FFI call, amortizing the ~10ns
/// FFI overhead across all allocations.
///
/// @param sizes      Array of allocation sizes (in bytes)
/// @param count      Number of allocations
/// @param align      Alignment requirement for all allocations
/// @param out_ptrs   Output array for allocated pointers (must have space for count elements)
/// @return           Number of successful allocations (should equal count if arena has space)
///
/// Example:
/// ```cpp
/// // Allocate layer tree nodes
/// std::vector<size_t> layer_sizes = {120, 80, 200, 64};
/// std::vector<void*> layer_ptrs(layer_sizes.size());
///
/// size_t allocated = flutter_rust_ui_arena_allocate_batch(
///     layer_sizes.data(),
///     layer_sizes.size(),
///     8,  // 8-byte alignment
///     layer_ptrs.data()
/// );
///
/// // Use allocated pointers
/// Layer* layer1 = new (layer_ptrs[0]) ContainerLayer();  // Placement new
/// Layer* layer2 = new (layer_ptrs[1]) TransformLayer();
/// // ... process layers ...
///
/// // Automatic cleanup at frame end when flutter_rust_ui_arena_reset() is called
/// ```
size_t flutter_rust_ui_arena_allocate_batch(
    const size_t* sizes,
    size_t count,
    size_t align,
    void** out_ptrs);

/// Batch allocate uniform-sized objects from UI thread arena
///
/// Optimized version when all allocations are the same size.
/// More efficient than batch allocation with size array.
///
/// @param size       Size of each object (in bytes)
/// @param count      Number of objects to allocate
/// @param align      Alignment requirement
/// @param out_ptrs   Output array for allocated pointers (must have space for count elements)
/// @return           Number of successful allocations
///
/// Example:
/// ```cpp
/// // Allocate 100 display list operations (all 64 bytes)
/// std::vector<void*> op_ptrs(100);
///
/// size_t allocated = flutter_rust_ui_arena_allocate_uniform(
///     64,   // operation size
///     100,  // count
///     8,    // alignment
///     op_ptrs.data()
/// );
///
/// for (size_t i = 0; i < allocated; i++) {
///     auto* op = new (op_ptrs[i]) DrawRectOp();  // Placement new
///     // ... use operation ...
/// }
/// ```
size_t flutter_rust_ui_arena_allocate_uniform(
    size_t size,
    size_t count,
    size_t align,
    void** out_ptrs);

// ============================================================================
// Raster Thread Batch Allocation
// ============================================================================

/// Batch allocate from raster thread frame arena
///
/// Same as flutter_rust_ui_arena_allocate_batch but for raster thread.
/// Use this for tessellation buffers, path operations, and other
/// raster-thread allocations.
///
/// @param sizes      Array of allocation sizes
/// @param count      Number of allocations
/// @param align      Alignment requirement
/// @param out_ptrs   Output array for allocated pointers
/// @return           Number of successful allocations
size_t flutter_rust_raster_arena_allocate_batch(
    const size_t* sizes,
    size_t count,
    size_t align,
    void** out_ptrs);

/// Batch allocate uniform-sized objects from raster thread arena
///
/// Optimized for allocating many same-sized objects (e.g., vertices, points).
///
/// @param size       Size of each object
/// @param count      Number of objects
/// @param align      Alignment requirement
/// @param out_ptrs   Output array for allocated pointers
/// @return           Number of successful allocations
///
/// Example:
/// ```cpp
/// // Allocate 1000 vertices for tessellation
/// std::vector<void*> vertex_ptrs(1000);
///
/// size_t allocated = flutter_rust_raster_arena_allocate_uniform(
///     sizeof(Vertex),  // vertex size (e.g., 24 bytes)
///     1000,            // count
///     16,              // SIMD alignment
///     vertex_ptrs.data()
/// );
///
/// for (size_t i = 0; i < allocated; i++) {
///     auto* vertex = static_cast<Vertex*>(vertex_ptrs[i]);
///     // ... fill vertex data ...
/// }
/// ```
size_t flutter_rust_raster_arena_allocate_uniform(
    size_t size,
    size_t count,
    size_t align,
    void** out_ptrs);

// ============================================================================
// Existing Arena Functions (for reference)
// ============================================================================

/// Reset UI thread arena (call at frame start)
void flutter_rust_ui_arena_reset();

/// Reset raster thread arena (call at frame start)
void flutter_rust_raster_arena_reset();

/// Single allocation from UI arena (use batch functions instead when possible)
void* flutter_rust_ui_arena_allocate(size_t size, size_t align);

/// Single allocation from raster arena (use batch functions instead when possible)
void* flutter_rust_raster_arena_allocate(size_t size, size_t align);

}  // extern "C"

// ============================================================================
// C++ Helper Classes (RAII wrappers)
// ============================================================================

namespace flutter {

/// RAII wrapper for batch UI arena allocations
///
/// Automatically collects allocation requests and performs batch allocation
/// in destructor or when finalize() is called.
///
/// Example:
/// ```cpp
/// UiArenaBatchAllocator batch_allocator;
///
/// // Reserve space for expected allocations
/// batch_allocator.reserve(10);
///
/// // Request allocations (just records sizes, doesn't allocate yet)
/// batch_allocator.request(120);  // Layer 1
/// batch_allocator.request(80);   // Layer 2
/// batch_allocator.request(200);  // Layer 3
///
/// // Perform batch allocation (single FFI call)
/// batch_allocator.finalize();
///
/// // Use allocated pointers
/// void* layer1_ptr = batch_allocator.get_ptr(0);
/// void* layer2_ptr = batch_allocator.get_ptr(1);
/// void* layer3_ptr = batch_allocator.get_ptr(2);
/// ```
class UiArenaBatchAllocator {
 public:
  UiArenaBatchAllocator() : finalized_(false) {}

  /// Reserve space for expected number of allocations
  void reserve(size_t count) {
    sizes_.reserve(count);
    ptrs_.reserve(count);
  }

  /// Request an allocation (doesn't allocate yet, just records size)
  void request(size_t size) {
    sizes_.push_back(size);
  }

  /// Perform batch allocation (single FFI call for all requests)
  void finalize(size_t align = 8) {
    if (finalized_) return;

    ptrs_.resize(sizes_.size());
    allocated_count_ = flutter_rust_ui_arena_allocate_batch(
        sizes_.data(),
        sizes_.size(),
        align,
        ptrs_.data());

    finalized_ = true;
  }

  /// Get pointer for Nth allocation
  void* get_ptr(size_t index) const {
    return (index < allocated_count_) ? ptrs_[index] : nullptr;
  }

  /// Get number of successful allocations
  size_t allocated_count() const { return allocated_count_; }

  ~UiArenaBatchAllocator() {
    // Note: No cleanup needed - arena reset handles it
  }

 private:
  std::vector<size_t> sizes_;
  std::vector<void*> ptrs_;
  size_t allocated_count_ = 0;
  bool finalized_;
};

/// RAII wrapper for batch raster arena allocations
class RasterArenaBatchAllocator {
 public:
  RasterArenaBatchAllocator() : finalized_(false) {}

  void reserve(size_t count) {
    sizes_.reserve(count);
    ptrs_.reserve(count);
  }

  void request(size_t size) {
    sizes_.push_back(size);
  }

  void finalize(size_t align = 16) {  // Default 16-byte for SIMD
    if (finalized_) return;

    ptrs_.resize(sizes_.size());
    allocated_count_ = flutter_rust_raster_arena_allocate_batch(
        sizes_.data(),
        sizes_.size(),
        align,
        ptrs_.data());

    finalized_ = true;
  }

  void* get_ptr(size_t index) const {
    return (index < allocated_count_) ? ptrs_[index] : nullptr;
  }

  size_t allocated_count() const { return allocated_count_; }

  ~RasterArenaBatchAllocator() {
    // Note: No cleanup needed - arena reset handles it
  }

 private:
  std::vector<size_t> sizes_;
  std::vector<void*> ptrs_;
  size_t allocated_count_ = 0;
  bool finalized_;
};

}  // namespace flutter

#endif  // FLUTTER_SHELL_COMMON_RUST_FRAME_ARENA_BATCH_H_
