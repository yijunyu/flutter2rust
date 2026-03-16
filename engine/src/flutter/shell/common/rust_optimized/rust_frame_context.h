// Copyright 2024 The Flutter Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

#ifndef FLUTTER_SHELL_COMMON_RUST_OPTIMIZED_RUST_FRAME_CONTEXT_H_
#define FLUTTER_SHELL_COMMON_RUST_OPTIMIZED_RUST_FRAME_CONTEXT_H_

#include <cstddef>
#include <cstdint>

namespace flutter {
namespace rust_context {

// Opaque handle to Rust FrameContext
struct FrameContext;

struct RustRect {
  float left;
  float top;
  float right;
  float bottom;
};

// FFI functions for persistent frame context
// These reduce FFI overhead by batching operations

extern "C" {

// Create new context (1 FFI call per frame)
FrameContext* flutter_rust_frame_context_new();

// Reset context for reuse (1 FFI call per frame)
void flutter_rust_frame_context_reset(FrameContext* ctx);

// Add operations (writes to buffer, minimal overhead)
void flutter_rust_context_add_layer(FrameContext* ctx,
                                   float left,
                                   float top,
                                   float right,
                                   float bottom);

void flutter_rust_context_add_rect(FrameContext* ctx,
                                  float left,
                                  float top,
                                  float right,
                                  float bottom);

// Process all accumulated operations (1 FFI call per frame)
void flutter_rust_context_process(FrameContext* ctx);

// Get results (no FFI overhead - just reads from buffer)
void flutter_rust_context_get_union(const FrameContext* ctx, RustRect* out_rect);
bool flutter_rust_context_has_overlap(const FrameContext* ctx);
uint64_t flutter_rust_context_get_intersection_mask(const FrameContext* ctx);

// Get statistics
size_t flutter_rust_context_get_ffi_calls_saved(const FrameContext* ctx);

// Destroy context (1 FFI call at shutdown)
void flutter_rust_frame_context_destroy(FrameContext* ctx);

}  // extern "C"

// RAII wrapper for automatic cleanup
class ScopedFrameContext {
 public:
  ScopedFrameContext() : ctx_(flutter_rust_frame_context_new()) {}

  ~ScopedFrameContext() {
    if (ctx_) {
      flutter_rust_frame_context_destroy(ctx_);
    }
  }

  // Non-copyable
  ScopedFrameContext(const ScopedFrameContext&) = delete;
  ScopedFrameContext& operator=(const ScopedFrameContext&) = delete;

  // Movable
  ScopedFrameContext(ScopedFrameContext&& other) noexcept : ctx_(other.ctx_) {
    other.ctx_ = nullptr;
  }

  ScopedFrameContext& operator=(ScopedFrameContext&& other) noexcept {
    if (this != &other) {
      if (ctx_) {
        flutter_rust_frame_context_destroy(ctx_);
      }
      ctx_ = other.ctx_;
      other.ctx_ = nullptr;
    }
    return *this;
  }

  void Reset() {
    if (ctx_) {
      flutter_rust_frame_context_reset(ctx_);
    }
  }

  void AddLayer(float left, float top, float right, float bottom) {
    if (ctx_) {
      flutter_rust_context_add_layer(ctx_, left, top, right, bottom);
    }
  }

  void AddRect(float left, float top, float right, float bottom) {
    if (ctx_) {
      flutter_rust_context_add_rect(ctx_, left, top, right, bottom);
    }
  }

  void Process() {
    if (ctx_) {
      flutter_rust_context_process(ctx_);
    }
  }

  RustRect GetUnion() const {
    RustRect result = {0.0f, 0.0f, 0.0f, 0.0f};
    if (ctx_) {
      flutter_rust_context_get_union(ctx_, &result);
    }
    return result;
  }

  bool HasOverlap() const {
    return ctx_ ? flutter_rust_context_has_overlap(ctx_) : false;
  }

  uint64_t GetIntersectionMask() const {
    return ctx_ ? flutter_rust_context_get_intersection_mask(ctx_) : 0;
  }

  size_t GetFFICallsSaved() const {
    return ctx_ ? flutter_rust_context_get_ffi_calls_saved(ctx_) : 0;
  }

  FrameContext* Get() const { return ctx_; }

 private:
  FrameContext* ctx_;
};

}  // namespace rust_context
}  // namespace flutter

#endif  // FLUTTER_SHELL_COMMON_RUST_OPTIMIZED_RUST_FRAME_CONTEXT_H_
