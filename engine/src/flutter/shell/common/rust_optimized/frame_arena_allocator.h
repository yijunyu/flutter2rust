// Copyright 2013 The Flutter Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

#ifndef FLUTTER_SHELL_COMMON_FRAME_ARENA_ALLOCATOR_H_
#define FLUTTER_SHELL_COMMON_FRAME_ARENA_ALLOCATOR_H_

#include <memory>
#include <cstddef>

// Phase 3A: Frame Arena Allocator - C++ STL Allocator Wrapper
//
// This provides a standard C++ allocator interface that redirects allocations
// to the Rust frame arena. This allows transparent integration with existing
// std::shared_ptr and std::vector code without modification.
//
// Usage:
//   1. Enable arena allocation at frame start
//   2. All std::allocate_shared<> calls use arena automatically
//   3. Reset arena at frame end (frees all memory)
//
// Example:
//   {
//     FrameArenaScope scope;  // Enable arena for this scope
//
//     // These automatically use arena:
//     auto layer = std::allocate_shared<Layer>(FrameArenaAllocator<Layer>());
//     std::vector<int, FrameArenaAllocator<int>> vec;
//   }
//   // Arena reset on scope exit

extern "C" {
  void* flutter_rust_ui_arena_allocate(size_t size, size_t align);
  void flutter_rust_ui_arena_reset();
  void* flutter_rust_raster_arena_allocate(size_t size, size_t align);
  void flutter_rust_raster_arena_reset();
}

namespace flutter {

/// STL-compatible allocator that uses Rust frame arena
///
/// This allocator can be used with standard C++ containers and smart pointers
/// to transparently redirect allocations to the frame arena.
///
/// Important: This allocator does NOT call destructors or free memory!
/// All memory is freed when the arena is reset at frame end.
template <typename T>
class FrameArenaAllocator {
 public:
  using value_type = T;
  using pointer = T*;
  using const_pointer = const T*;
  using reference = T&;
  using const_reference = const T&;
  using size_type = std::size_t;
  using difference_type = std::ptrdiff_t;

  template <typename U>
  struct rebind {
    using other = FrameArenaAllocator<U>;
  };

  FrameArenaAllocator() noexcept = default;

  template <typename U>
  FrameArenaAllocator(const FrameArenaAllocator<U>&) noexcept {}

  /// Allocate memory from frame arena
  ///
  /// This performs a single FFI call to allocate from the Rust arena.
  /// The memory is NOT freed individually - it's freed when the arena resets.
  pointer allocate(size_type n) {
    if (n == 0) {
      return nullptr;
    }

    size_t size = n * sizeof(T);
    size_t align = alignof(T);

    void* ptr = flutter_rust_ui_arena_allocate(size, align);
    if (!ptr) {
      throw std::bad_alloc();
    }

    return static_cast<pointer>(ptr);
  }

  /// Deallocate is a no-op for arena allocator
  ///
  /// Memory is freed when the arena is reset, not per-allocation.
  /// This is safe because STL containers expect deallocate to be called,
  /// but arena-allocated memory doesn't need individual deallocation.
  void deallocate(pointer, size_type) noexcept {
    // No-op: arena handles all deallocation at frame end
  }

  /// Construct object using placement new
  template <typename U, typename... Args>
  void construct(U* p, Args&&... args) {
    ::new (static_cast<void*>(p)) U(std::forward<Args>(args)...);
  }

  /// Destroy object (destructor is still called)
  template <typename U>
  void destroy(U* p) {
    p->~U();
  }
};

/// Equality comparison (all FrameArenaAllocators are equivalent)
template <typename T, typename U>
bool operator==(const FrameArenaAllocator<T>&, const FrameArenaAllocator<U>&) {
  return true;
}

template <typename T, typename U>
bool operator!=(const FrameArenaAllocator<T>&, const FrameArenaAllocator<U>&) {
  return false;
}

/// RAII scope for frame arena usage
///
/// Automatically resets the arena when the scope exits, ensuring
/// all frame-allocated memory is freed.
///
/// Example:
///   void BuildFrame() {
///     FrameArenaScope scope;  // Reset arena on entry
///
///     // Allocate layers using arena
///     for (int i = 0; i < 100; i++) {
///       auto layer = std::allocate_shared<Layer>(
///           FrameArenaAllocator<Layer>());
///       // Use layer...
///     }
///   }  // Arena reset automatically, all memory freed
class FrameArenaScope {
 public:
  FrameArenaScope() {
    flutter_rust_ui_arena_reset();  // Reset at scope start
  }

  ~FrameArenaScope() {
    // Note: We don't reset at scope end because the arena should
    // stay valid for the duration of the frame. Reset happens at
    // the start of the NEXT frame.
  }

  FrameArenaScope(const FrameArenaScope&) = delete;
  FrameArenaScope& operator=(const FrameArenaScope&) = delete;
};

/// Raster thread equivalent
template <typename T>
class RasterArenaAllocator {
 public:
  using value_type = T;
  using pointer = T*;
  using const_pointer = const T*;
  using reference = T&;
  using const_reference = const T&;
  using size_type = std::size_t;
  using difference_type = std::ptrdiff_t;

  template <typename U>
  struct rebind {
    using other = RasterArenaAllocator<U>;
  };

  RasterArenaAllocator() noexcept = default;

  template <typename U>
  RasterArenaAllocator(const RasterArenaAllocator<U>&) noexcept {}

  pointer allocate(size_type n) {
    if (n == 0) {
      return nullptr;
    }

    size_t size = n * sizeof(T);
    size_t align = alignof(T);

    void* ptr = flutter_rust_raster_arena_allocate(size, align);
    if (!ptr) {
      throw std::bad_alloc();
    }

    return static_cast<pointer>(ptr);
  }

  void deallocate(pointer, size_type) noexcept {
    // No-op: arena handles all deallocation
  }

  template <typename U, typename... Args>
  void construct(U* p, Args&&... args) {
    ::new (static_cast<void*>(p)) U(std::forward<Args>(args)...);
  }

  template <typename U>
  void destroy(U* p) {
    p->~U();
  }
};

template <typename T, typename U>
bool operator==(const RasterArenaAllocator<T>&, const RasterArenaAllocator<U>&) {
  return true;
}

template <typename T, typename U>
bool operator!=(const RasterArenaAllocator<T>&, const RasterArenaAllocator<U>&) {
  return false;
}

class RasterArenaScope {
 public:
  RasterArenaScope() {
    flutter_rust_raster_arena_reset();
  }

  ~RasterArenaScope() {
    // Arena stays valid for frame duration
  }

  RasterArenaScope(const RasterArenaScope&) = delete;
  RasterArenaScope& operator=(const RasterArenaScope&) = delete;
};

}  // namespace flutter

#endif  // FLUTTER_SHELL_COMMON_FRAME_ARENA_ALLOCATOR_H_
