// Copyright 2013 The Flutter Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

#include "flutter/shell/common/rust_optimized/rust_optimized.h"

#include "flutter/fml/time/time_delta.h"
#include "flutter/fml/trace_event.h"
#include "flutter/runtime/runtime_controller.h"
#include "flutter/shell/common/animator.h"
#include "third_party/dart/runtime/include/dart_api.h"
#include "third_party/dart/runtime/include/dart_tools_api.h"

extern "C" {
struct RustAnimatorState {
  int frame_scheduled;
  int64_t dart_frame_deadline_micros;
};

struct RustRuntimeControllerState_C {
  void* root_isolate_ptr;
  int performance_mode;
};

struct IdleCallbackContext {
  const RustAnimatorState* animator_state;
  int (*notify_idle_callback)(int64_t deadline_micros);
  int64_t (*get_time_micros)();
};

extern int flutter_rust_optimized_idle_callback(
    const IdleCallbackContext* context);
extern int flutter_rust_optimized_notify_idle_unified(
    int64_t deadline_micros,
    const struct RustRuntimeControllerState_C* runtime_state,
    int64_t (*get_time_micros)(),
    void (*dart_notify_idle)(int64_t),
    void* (*get_root_isolate)(),
    void (*idle_notification_callback)(int64_t));
extern RustAnimatorState* flutter_rust_optimized_create_animator_state(
    int frame_scheduled,
    int64_t dart_frame_deadline_micros);
extern void flutter_rust_optimized_destroy_animator_state(
    RustAnimatorState* state);
extern void flutter_rust_optimized_update_frame_scheduled(
    RustAnimatorState* state,
    int frame_scheduled);
extern void flutter_rust_optimized_update_deadline(RustAnimatorState* state,
                                                    int64_t deadline_micros);

// Frame timing calculation functions
struct RustFrameTimingResult {
  int vsync_transitions_missed;
  double frame_lag_millis;
  int64_t adjusted_target_time_micros;
  int frame_was_late;
};

extern RustFrameTimingResult flutter_rust_calculate_frame_timing(
    int64_t raster_finish_time_micros,
    int64_t frame_target_time_micros,
    int64_t latest_frame_target_time_micros,
    double frame_budget_millis);
extern int flutter_rust_should_resubmit_frame(int has_resubmitted_item);
extern int flutter_rust_to_draw_status(int do_draw_status);
extern int64_t flutter_rust_get_presentation_time(
    int64_t vsync_target_time_micros,
    int64_t now_micros);
extern int flutter_rust_rasterizer_draw(const void* context);

// DrawToSurfaces batched multi-view processing functions
struct RustDrawTaskInfo {
  int64_t view_id;
  float device_pixel_ratio;
  int32_t frame_width;
  int32_t frame_height;
  int should_discard;
};

struct RustDrawViewResult {
  int64_t view_id;
  int status;  // DrawSurfaceStatus enum
  int needs_resubmit;
};

struct RustDrawBatchResult {
  int success_count;
  int resubmit_count;
  int failed_count;
  int discarded_count;
  int has_resubmit;
};

struct RustDrawToSurfacesContext {
  size_t view_count;
  RustDrawTaskInfo* tasks;
  const void* const* layer_tree_ptrs;
  int64_t vsync_target_time_micros;
  int64_t now_micros;
};

struct RustDrawToSurfacesPrepResult {
  int filtered_count;
  int64_t presentation_time;
  int has_work;
};

extern int flutter_rust_filter_draw_tasks(
    RustDrawTaskInfo* tasks,
    const void* const* layer_tree_ptrs,
    size_t task_count,
    int (*should_discard)(int64_t view_id, const void* layer_tree_ptr));

extern RustDrawBatchResult flutter_rust_aggregate_draw_results(
    const RustDrawViewResult* results,
    size_t result_count);

extern int64_t flutter_rust_calculate_presentation_time(
    int64_t vsync_target_time_micros,
    int64_t now_micros);

extern int flutter_rust_compute_resubmit_mask(
    const int* statuses,
    size_t count,
    int* out_resubmit_mask);

extern RustDrawToSurfacesPrepResult flutter_rust_prepare_draw_to_surfaces(
    const RustDrawToSurfacesContext* context,
    int (*should_discard)(int64_t view_id, const void* layer_tree_ptr));

extern RustDrawBatchResult flutter_rust_finalize_draw_to_surfaces(
    const RustDrawViewResult* results,
    size_t result_count);
}

namespace flutter {

struct RustRuntimeControllerState {
  void* root_isolate_ptr;
  int performance_mode;
};

namespace {
int64_t GetTimeMicros() {
  return Dart_TimelineGetMicros();
}

int NotifyIdleWrapper(int64_t deadline_micros) {
  Dart_NotifyIdle(deadline_micros);
  return 1;
}

void* GetRootIsolateWrapper() {
  return nullptr;
}
}  // namespace


RustOptimizedIdleCallback::RustOptimizedIdleCallback()
    : rust_state_(nullptr), animator_(nullptr) {}

RustOptimizedIdleCallback::~RustOptimizedIdleCallback() {
  if (rust_state_) {
    flutter_rust_optimized_destroy_animator_state(
        reinterpret_cast<::RustAnimatorState*>(rust_state_));
  }
}

void RustOptimizedIdleCallback::Initialize(Animator* animator) {
  animator_ = animator;
  if (!rust_state_) {
    rust_state_ = flutter_rust_optimized_create_animator_state(0, 0);
  }
}

bool RustOptimizedIdleCallback::Execute() {
  if (!rust_state_ || !animator_) {
    return false;
  }

  IdleCallbackContext context;
  context.animator_state =
      reinterpret_cast<const ::RustAnimatorState*>(rust_state_);
  context.get_time_micros = GetTimeMicros;
  context.notify_idle_callback = NotifyIdleWrapper;

  int result = flutter_rust_optimized_idle_callback(&context);
  
  if (result != 0) {
    TRACE_EVENT0("flutter", "BeginFrame idle callback");
  }
  
  return result != 0;
}

void RustOptimizedIdleCallback::UpdateFrameScheduled(bool frame_scheduled) {
  if (rust_state_) {
    ::RustAnimatorState* c_state = reinterpret_cast<::RustAnimatorState*>(rust_state_);
    flutter_rust_optimized_update_frame_scheduled(c_state, frame_scheduled ? 1 : 0);
  }
}

void RustOptimizedIdleCallback::UpdateDeadline(fml::TimeDelta deadline) {
  if (rust_state_) {
    int64_t deadline_micros = deadline.ToMicroseconds();
    ::RustAnimatorState* c_state = reinterpret_cast<::RustAnimatorState*>(rust_state_);
    flutter_rust_optimized_update_deadline(c_state, deadline_micros);
  }
}

RustOptimizedNotifyIdle::RustOptimizedNotifyIdle()
    : rust_state_(nullptr), runtime_controller_(nullptr) {}

RustOptimizedNotifyIdle::~RustOptimizedNotifyIdle() {
  if (rust_state_) {
    delete reinterpret_cast<RustRuntimeControllerState*>(rust_state_);
  }
}

void RustOptimizedNotifyIdle::Initialize(RuntimeController* runtime_controller) {
  runtime_controller_ = runtime_controller;
  if (!rust_state_) {
    rust_state_ = reinterpret_cast<void*>(new RustRuntimeControllerState());
  }
}

bool RustOptimizedNotifyIdle::NotifyIdle(fml::TimeDelta deadline) {
  if (!rust_state_ || !runtime_controller_) {
    return false;
  }

  int64_t deadline_micros = deadline.ToMicroseconds();
  RustRuntimeControllerState* state =
      reinterpret_cast<RustRuntimeControllerState*>(rust_state_);

  state->performance_mode = 0;
  state->root_isolate_ptr = runtime_controller_->IsRootIsolateRunning()
                                ? reinterpret_cast<void*>(1)
                                : nullptr;

  int result = flutter_rust_optimized_notify_idle_unified(
      deadline_micros, 
      reinterpret_cast<const struct RustRuntimeControllerState_C*>(state),
      GetTimeMicros,
      Dart_NotifyIdle,
      GetRootIsolateWrapper,
      nullptr);

  if (result != 0) {
    return runtime_controller_->NotifyIdle(deadline);
  }

  return false;
}



// ============================================================================
// Rasterizer Frame Timing Functions (Rust-optimized)
// ============================================================================

FrameTimingResult RustOptimizedFrameTiming::CalculateFrameTiming(
    int64_t raster_finish_time_micros,
    int64_t frame_target_time_micros,
    int64_t latest_frame_target_time_micros,
    double frame_budget_millis) {
  ::RustFrameTimingResult rust_result = ::flutter_rust_calculate_frame_timing(
      raster_finish_time_micros,
      frame_target_time_micros,
      latest_frame_target_time_micros,
      frame_budget_millis);

  FrameTimingResult result;
  result.vsync_transitions_missed = rust_result.vsync_transitions_missed;
  result.frame_lag_millis = rust_result.frame_lag_millis;
  result.adjusted_target_time_micros = rust_result.adjusted_target_time_micros;
  result.frame_was_late = rust_result.frame_was_late;
  return result;
}

bool RustOptimizedFrameTiming::ShouldResubmitFrame(bool has_resubmitted_item) {
  return ::flutter_rust_should_resubmit_frame(has_resubmitted_item ? 1 : 0) != 0;
}

int RustOptimizedFrameTiming::ToDrawStatus(int do_draw_status) {
  return ::flutter_rust_to_draw_status(do_draw_status);
}

int64_t RustOptimizedFrameTiming::GetPresentationTime(
    int64_t vsync_target_time_micros,
    int64_t now_micros) {
  return ::flutter_rust_get_presentation_time(vsync_target_time_micros, now_micros);
}

// ============================================================================
// Legacy wrapper for Rasterizer::Draw orchestration
// ============================================================================

RustOptimizedRasterizer_Draw::RustOptimizedRasterizer_Draw()
    : rust_state_(nullptr) {}

RustOptimizedRasterizer_Draw::~RustOptimizedRasterizer_Draw() {}

bool RustOptimizedRasterizer_Draw::Execute(void* context) {
  int result = ::flutter_rust_rasterizer_draw(context);
  return result != 0;
}

// ============================================================================
// DrawToSurfaces Batched Multi-View Processing (Rust-optimized)
// ============================================================================

int RustOptimizedDrawToSurfaces::FilterDrawTasks(
    DrawTaskInfo* tasks,
    const void* const* layer_tree_ptrs,
    size_t task_count,
    ShouldDiscardCallback should_discard) {
  // The struct layouts are compatible, so we can reinterpret_cast
  return ::flutter_rust_filter_draw_tasks(
      reinterpret_cast<::RustDrawTaskInfo*>(tasks),
      layer_tree_ptrs,
      task_count,
      should_discard);
}

DrawBatchResult RustOptimizedDrawToSurfaces::AggregateDrawResults(
    const DrawViewResult* results,
    size_t result_count) {
  ::RustDrawBatchResult rust_result = ::flutter_rust_aggregate_draw_results(
      reinterpret_cast<const ::RustDrawViewResult*>(results),
      result_count);

  DrawBatchResult result;
  result.success_count = rust_result.success_count;
  result.resubmit_count = rust_result.resubmit_count;
  result.failed_count = rust_result.failed_count;
  result.discarded_count = rust_result.discarded_count;
  result.has_resubmit = rust_result.has_resubmit;
  return result;
}

int64_t RustOptimizedDrawToSurfaces::CalculatePresentationTime(
    int64_t vsync_target_time_micros,
    int64_t now_micros) {
  return ::flutter_rust_calculate_presentation_time(
      vsync_target_time_micros, now_micros);
}

int RustOptimizedDrawToSurfaces::ComputeResubmitMask(
    const RustDrawSurfaceStatus* statuses,
    size_t count,
    int* out_resubmit_mask) {
  return ::flutter_rust_compute_resubmit_mask(
      reinterpret_cast<const int*>(statuses),
      count,
      out_resubmit_mask);
}

DrawToSurfacesPrepResult RustOptimizedDrawToSurfaces::PrepareDrawToSurfaces(
    const DrawToSurfacesContext* context,
    ShouldDiscardCallback should_discard) {
  ::RustDrawToSurfacesContext rust_context;
  rust_context.view_count = context->view_count;
  rust_context.tasks = reinterpret_cast<::RustDrawTaskInfo*>(context->tasks);
  rust_context.layer_tree_ptrs = context->layer_tree_ptrs;
  rust_context.vsync_target_time_micros = context->vsync_target_time_micros;
  rust_context.now_micros = context->now_micros;

  ::RustDrawToSurfacesPrepResult rust_result =
      ::flutter_rust_prepare_draw_to_surfaces(&rust_context, should_discard);

  DrawToSurfacesPrepResult result;
  result.filtered_count = rust_result.filtered_count;
  result.presentation_time = rust_result.presentation_time;
  result.has_work = rust_result.has_work;
  return result;
}

DrawBatchResult RustOptimizedDrawToSurfaces::FinalizeDrawToSurfaces(
    const DrawViewResult* results,
    size_t result_count) {
  ::RustDrawBatchResult rust_result = ::flutter_rust_finalize_draw_to_surfaces(
      reinterpret_cast<const ::RustDrawViewResult*>(results),
      result_count);

  DrawBatchResult result;
  result.success_count = rust_result.success_count;
  result.resubmit_count = rust_result.resubmit_count;
  result.failed_count = rust_result.failed_count;
  result.discarded_count = rust_result.discarded_count;
  result.has_resubmit = rust_result.has_resubmit;
  return result;
}

}  // namespace flutter
