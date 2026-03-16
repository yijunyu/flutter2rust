// Copyright 2013 The Flutter Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

#ifndef FLUTTER_SHELL_COMMON_RUST_OPTIMIZED_RUST_OPTIMIZED_H_
#define FLUTTER_SHELL_COMMON_RUST_OPTIMIZED_RUST_OPTIMIZED_H_

#include "flutter/fml/time/time_delta.h"

namespace flutter {

class Animator;
class RuntimeController;

class RustOptimizedIdleCallback {
 public:
  RustOptimizedIdleCallback();
  ~RustOptimizedIdleCallback();

  void Initialize(Animator* animator);
  bool Execute();
  void UpdateFrameScheduled(bool frame_scheduled);
  void UpdateDeadline(fml::TimeDelta deadline);

 private:
  void* rust_state_;
  Animator* animator_;
};

class RustOptimizedNotifyIdle {
 public:
  RustOptimizedNotifyIdle();
  ~RustOptimizedNotifyIdle();

  void Initialize(RuntimeController* runtime_controller);
  bool NotifyIdle(fml::TimeDelta deadline);

 private:
  void* rust_state_;
  RuntimeController* runtime_controller_;
};




// ============================================================================
// Rasterizer Frame Timing Functions
// These provide Rust-optimized frame timing calculations
// ============================================================================

// Result structure for frame timing analysis (must match Rust FFI)
struct FrameTimingResult {
  int vsync_transitions_missed;
  double frame_lag_millis;
  int64_t adjusted_target_time_micros;
  int frame_was_late;
};

// Wrapper class for frame timing calculations
class RustOptimizedFrameTiming {
 public:
  // Calculate frame timing metrics for SceneDisplayLag tracking
  static FrameTimingResult CalculateFrameTiming(
      int64_t raster_finish_time_micros,
      int64_t frame_target_time_micros,
      int64_t latest_frame_target_time_micros,
      double frame_budget_millis);

  // Check if frame should be resubmitted
  static bool ShouldResubmitFrame(bool has_resubmitted_item);

  // Convert DoDrawStatus to DrawStatus
  static int ToDrawStatus(int do_draw_status);

  // Get valid presentation time or -1 if invalid
  static int64_t GetPresentationTime(int64_t vsync_target_time_micros,
                                      int64_t now_micros);
};

// Legacy wrapper for Rasterizer::Draw orchestration (kept for compatibility)
class RustOptimizedRasterizer_Draw {
 public:
  RustOptimizedRasterizer_Draw();
  ~RustOptimizedRasterizer_Draw();

  bool Execute(void* context);

 private:
  void* rust_state_;
};

// ============================================================================
// DrawToSurfaces Batched Multi-View Processing
// These provide Rust-optimized batched operations for multi-view rendering
// ============================================================================

// DrawSurfaceStatus matching Rust enum
enum class RustDrawSurfaceStatus : int {
  kSuccess = 0,
  kDiscarded = 1,
  kRetry = 2,
  kFailed = 3,
};

// Task metadata for batched processing (must match Rust FFI)
struct DrawTaskInfo {
  int64_t view_id;
  float device_pixel_ratio;
  int32_t frame_width;
  int32_t frame_height;
  int should_discard;  // Set by filter operation: 0 = keep, 1 = discard
};

// Result of processing a single view (must match Rust FFI)
struct DrawViewResult {
  int64_t view_id;
  RustDrawSurfaceStatus status;
  int needs_resubmit;  // 1 if this view should be resubmitted, 0 otherwise
};

// Batched result from processing all views (must match Rust FFI)
struct DrawBatchResult {
  int success_count;
  int resubmit_count;
  int failed_count;
  int discarded_count;
  int has_resubmit;  // 1 if any view needs resubmit
};

// Complete batched DrawToSurfaces processing context (must match Rust FFI)
struct DrawToSurfacesContext {
  size_t view_count;
  DrawTaskInfo* tasks;
  const void* const* layer_tree_ptrs;
  int64_t vsync_target_time_micros;
  int64_t now_micros;
};

// Result of batched DrawToSurfaces preparation (must match Rust FFI)
struct DrawToSurfacesPrepResult {
  int filtered_count;
  int64_t presentation_time;
  int has_work;  // 1 if there are tasks to process, 0 if all discarded
};

// Callback type for checking if a view should be discarded
using ShouldDiscardCallback = int (*)(int64_t view_id, const void* layer_tree_ptr);

// Wrapper class for DrawToSurfaces batched operations
class RustOptimizedDrawToSurfaces {
 public:
  // Filter tasks in a single batched FFI call
  // Returns number of tasks that passed the filter (not discarded)
  static int FilterDrawTasks(DrawTaskInfo* tasks,
                             const void* const* layer_tree_ptrs,
                             size_t task_count,
                             ShouldDiscardCallback should_discard);

  // Process results from multiple view draws in a single batched FFI call
  static DrawBatchResult AggregateDrawResults(const DrawViewResult* results,
                                              size_t result_count);

  // Calculate presentation time for a batch of views
  // Returns the valid presentation time or -1 if invalid
  static int64_t CalculatePresentationTime(int64_t vsync_target_time_micros,
                                           int64_t now_micros);

  // Determine which views need resubmission based on their draw status
  // Returns 1 if any view needs resubmission, 0 otherwise
  static int ComputeResubmitMask(const RustDrawSurfaceStatus* statuses,
                                  size_t count,
                                  int* out_resubmit_mask);

  // Prepare for batched DrawToSurfaces - filter tasks and calculate timing
  static DrawToSurfacesPrepResult PrepareDrawToSurfaces(
      const DrawToSurfacesContext* context,
      ShouldDiscardCallback should_discard);

  // Finalize batched DrawToSurfaces - aggregate results and determine resubmission
  static DrawBatchResult FinalizeDrawToSurfaces(const DrawViewResult* results,
                                                 size_t result_count);
};

// ============================================================================
// Phase 1 Hotspot Optimizations (Shell/Common Pipeline)
// ============================================================================
// These functions optimize the core rasterizer/animator pipeline functions
// that run every frame, providing universal performance improvements.

// ----------------------------------------------------------------------------
// Animator::EndFrame Optimization
// ----------------------------------------------------------------------------

/// Layer tree task collection result
struct LayerTreeTaskCollection {
  void** tasks;  // Array of LayerTreeTask pointers
  size_t count;
};

/// Collects layer tree tasks from a map into a vector
/// Returns number of tasks collected (non-null tasks)
extern "C" size_t flutter_rust_collect_layer_tree_tasks(
    const int64_t* view_ids,
    const void* const* task_ptrs,
    size_t count,
    void** out_tasks);

// ----------------------------------------------------------------------------
// Shell::OnFrameRasterized Optimization
// ----------------------------------------------------------------------------

/// Frame timing phases (8 total)
struct FrameTimingPhases {
  int64_t build_start_micros;
  int64_t build_finish_micros;
  int64_t raster_start_micros;
  int64_t raster_finish_micros;
  int64_t raster_finish_wall_time_micros;
  int64_t vsync_start_micros;
  int64_t vsync_target_micros;
  int64_t frame_number;
};

/// Cache metrics (4 total)
struct CacheMetrics {
  int64_t layer_cache_count;
  int64_t layer_cache_bytes;
  int64_t picture_cache_count;
  int64_t picture_cache_bytes;
};

/// Extracts frame timing phases and cache metrics
/// Returns number of values extracted (8 or 12)
extern "C" size_t flutter_rust_extract_frame_timings(
    const FrameTimingPhases* phases,
    const CacheMetrics* metrics,
    int64_t* out_array);

// ----------------------------------------------------------------------------
// Rasterizer::DoDraw Frame Lag Optimization
// ----------------------------------------------------------------------------

/// Frame lag calculation result
struct FrameLagResult {
  int vsync_transitions_missed;
  int64_t adjusted_target_time_micros;
  double frame_lag_millis;
};

/// Calculates frame lag when raster finishes after target
extern "C" FrameLagResult flutter_rust_calculate_frame_lag(
    int64_t raster_finish_time_micros,
    int64_t frame_target_time_micros,
    double frame_budget_millis);

// ----------------------------------------------------------------------------
// Rasterizer::EnsureViewRecord Optimization
// ----------------------------------------------------------------------------

/// Opaque handle to view record cache (implemented as HashMap in Rust)
struct ViewRecordCache;

/// Creates a new view record cache
extern "C" ViewRecordCache* flutter_rust_view_cache_create();

/// Destroys a view record cache
extern "C" void flutter_rust_view_cache_destroy(ViewRecordCache* cache);

/// Ensures a view record exists, returns existing or inserts default
extern "C" void* flutter_rust_view_cache_ensure_record(
    ViewRecordCache* cache,
    int64_t view_id,
    void* default_record);

/// Gets a view record, returns nullptr if not found
extern "C" void* flutter_rust_view_cache_get_record(
    const ViewRecordCache* cache,
    int64_t view_id);

/// Removes a view record, returns 1 if removed, 0 if not found
extern "C" int flutter_rust_view_cache_remove_record(
    ViewRecordCache* cache,
    int64_t view_id);

/// Returns number of view records in cache
extern "C" size_t flutter_rust_view_cache_size(const ViewRecordCache* cache);

// Wrapper class for Phase 1 optimizations
class RustOptimizedPhase1 {
 public:
  // Collect layer tree tasks (Animator::EndFrame)
  static size_t CollectLayerTreeTasks(const int64_t* view_ids,
                                     const void* const* task_ptrs,
                                     size_t count,
                                     void** out_tasks) {
    return flutter_rust_collect_layer_tree_tasks(view_ids, task_ptrs, count, out_tasks);
  }

  // Extract frame timings (Shell::OnFrameRasterized)
  static size_t ExtractFrameTimings(const FrameTimingPhases* phases,
                                   const CacheMetrics* metrics,
                                   int64_t* out_array) {
    return flutter_rust_extract_frame_timings(phases, metrics, out_array);
  }

  // Calculate frame lag (Rasterizer::DoDraw)
  static FrameLagResult CalculateFrameLag(int64_t raster_finish_time_micros,
                                          int64_t frame_target_time_micros,
                                          double frame_budget_millis) {
    return flutter_rust_calculate_frame_lag(raster_finish_time_micros,
                                            frame_target_time_micros,
                                            frame_budget_millis);
  }
};

// ----------------------------------------------------------------------------
// DlRegion Consolidation (Raster Thread)
// ----------------------------------------------------------------------------

/// Consolidate overlapping integer rectangles into non-overlapping output.
/// Replaces DlRegion(rects) + getRects(deband) in a single FFI call.
///
/// Parameters:
///   input_rects: Array of DlIRect (4 x int32_t each: left, top, right, bottom)
///   input_count: Number of input rectangles
///   deband: 0=false, 1=true (merge vertically contiguous rects)
///   out_rects: Caller-provided output buffer
///   out_capacity: Number of IRect slots in output buffer
///   out_count: Receives actual number of output rects
///   out_bounds: Receives bounding box of all input rects
///
/// Returns: 0=success, 1=buffer too small (out_count set to required size)
extern "C" int32_t flutter_rust_region_consolidate_rects(
    const int32_t* input_rects,
    size_t input_count,
    int32_t deband,
    int32_t* out_rects,
    size_t out_capacity,
    size_t* out_count,
    int32_t* out_bounds);

// ----------------------------------------------------------------------------
// DlRTree Combined Search + Consolidation (Raster Thread)
// ----------------------------------------------------------------------------

/// Combined RTree search + DlRegion consolidation in a single FFI call.
/// Performs iterative tree traversal, RoundOut, and sweep-line consolidation.
///
/// Parameters:
///   nodes: Raw Node array (24 bytes per node, matching DlRTree::Node layout)
///   node_count: Total number of nodes in the array
///   leaf_count: Number of leaf nodes (indices 0..leaf_count are leaves)
///   query_left/top/right/bottom: Query rectangle bounds (float)
///   deband: 0=false, 1=true (merge vertically contiguous rects)
///   out_rects: Output buffer for DlRect (4 x float each: left, top, right, bottom)
///   out_capacity: Max number of rects the output buffer can hold
///   out_count: Receives actual number of rects written
///
/// Returns: 0=success, 1=buffer too small, 2=invalid input
extern "C" int32_t flutter_rust_rtree_search_and_consolidate(
    const uint8_t* nodes,
    size_t node_count,
    int32_t leaf_count,
    float query_left,
    float query_top,
    float query_right,
    float query_bottom,
    int32_t deband,
    float* out_rects,
    size_t out_capacity,
    size_t* out_count);

// ----------------------------------------------------------------------------
// DlRTree Plain Search (Raster Thread - Display List Culling)
// ----------------------------------------------------------------------------

/// Plain RTree search — returns matching leaf indices (no consolidation).
/// Replaces the recursive C++ DlRTree::search() with iterative Rust traversal.
/// Used by DisplayList::GetCulledIndices() for op-level culling during rendering.
///
/// Parameters:
///   nodes: Raw Node array (24 bytes per node, matching DlRTree::Node layout)
///   node_count: Total number of nodes in the array
///   leaf_count: Number of leaf nodes (indices 0..leaf_count are leaves)
///   query_left/top/right/bottom: Query rectangle bounds (float)
///   out_indices: Output buffer for matching leaf indices (int32_t)
///   out_capacity: Max number of indices the output buffer can hold
///   out_count: Receives actual number of indices written
///
/// Returns: 0=success, 1=buffer too small, 2=invalid input
extern "C" int32_t flutter_rust_rtree_search(
    const uint8_t* nodes,
    size_t node_count,
    int32_t leaf_count,
    float query_left,
    float query_top,
    float query_right,
    float query_bottom,
    int32_t* out_indices,
    size_t out_capacity,
    size_t* out_count);

// ----------------------------------------------------------------------------
// AccumulationRect Batch Computation (Display List)
// ----------------------------------------------------------------------------

/// Result of batch point/rect accumulation (matches Rust struct layout)
struct AccumulationResult {
  float min_x;
  float min_y;
  float max_x;
  float max_y;
  int32_t overlap_detected;  // 0 = no overlap, 1 = overlap
  int32_t is_empty;          // 0 = has bounds, 1 = empty
};

/// Batch accumulate points (x,y pairs) into bounds + overlap detection.
/// Replaces the C++ loop: for (i = 0..count) accumulator.accumulate(pts[i])
///
/// Parameters:
///   points: Flat array of float x,y pairs (2 * count floats total)
///   count: Number of points (NOT number of floats)
///   out: Result with bounds and overlap flag
extern "C" void flutter_rust_accumulate_points_batch(
    const float* points,
    size_t count,
    AccumulationResult* out);

/// Batch accumulate rectangles (left,top,right,bottom) into bounds + overlap.
/// Replaces the C++ loop: for (i = 0..count) accumulator.accumulate(rects[i])
///
/// Parameters:
///   rects: Flat array of float (left,top,right,bottom) quads (4 * count floats)
///   count: Number of rectangles (NOT number of floats)
///   out: Result with bounds and overlap flag
extern "C" void flutter_rust_accumulate_rects_batch(
    const float* rects,
    size_t count,
    AccumulationResult* out);

}  // namespace flutter

#endif  // FLUTTER_SHELL_COMMON_RUST_OPTIMIZED_RUST_OPTIMIZED_H_
