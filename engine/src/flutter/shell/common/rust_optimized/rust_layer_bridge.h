// Copyright 2013 The Flutter Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

#ifndef FLUTTER_SHELL_COMMON_RUST_OPTIMIZED_LAYER_BRIDGE_H_
#define FLUTTER_SHELL_COMMON_RUST_OPTIMIZED_LAYER_BRIDGE_H_

#include "flutter/shell/common/rust_optimized/rust_flutter_layers.h"
#include "flutter/display_list/geometry/dl_rect.h"
#include "flutter/flow/layers/layer.h"

namespace flutter {
namespace rust_bridge {

// Convert DlRect to FlutterRustRect
inline FlutterRustRect ToRustRect(const DlRect& rect) {
  return FlutterRustRect{
      static_cast<float>(rect.GetLeft()),
      static_cast<float>(rect.GetTop()),
      static_cast<float>(rect.GetRight()),
      static_cast<float>(rect.GetBottom())};
}

// Convert FlutterRustRect to DlRect
inline DlRect FromRustRect(const FlutterRustRect& rect) {
  return DlRect::MakeLTRB(
      static_cast<SkScalar>(rect.left),
      static_cast<SkScalar>(rect.top),
      static_cast<SkScalar>(rect.right),
      static_cast<SkScalar>(rect.bottom));
}

// Convert PrerollContext to FlutterRustPrerollContext
inline FlutterRustPrerollContext ToRustPrerollContext(
    const PrerollContext* context) {
  FlutterRustPrerollContext rust_context;
  rust_context.cull_rect = ToRustRect(context->cull_rect);
  rust_context.has_platform_view = context->has_platform_view;
  rust_context.has_texture_layer = context->has_texture_layer;
  rust_context.raster_cache_item_count = 0;  // Not used in Rust yet
  return rust_context;
}

// Update PrerollContext from FlutterRustPrerollContext
inline void FromRustPrerollContext(
    const FlutterRustPrerollContext& rust_context,
    PrerollContext* context) {
  context->has_platform_view = rust_context.has_platform_view;
  context->has_texture_layer = rust_context.has_texture_layer;
}

}  // namespace rust_bridge
}  // namespace flutter

#endif  // FLUTTER_SHELL_COMMON_RUST_OPTIMIZED_LAYER_BRIDGE_H_
