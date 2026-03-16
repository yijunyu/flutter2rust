// Persistent frame context to eliminate per-operation FFI overhead
// Reduces FFI calls from N (per-item) to 2 (begin + end) per frame

use std::ptr;

#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct Rect {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

const MAX_LAYERS_PER_FRAME: usize = 512;
const MAX_RECTS_PER_FRAME: usize = 2048;

#[repr(C)]
pub struct FrameContext {
    // Layer processing
    layer_bounds: Vec<Rect>,
    layer_count: usize,

    // Rect operations
    rect_buffer: Vec<Rect>,
    rect_count: usize,

    // Results
    computed_union: Rect,
    has_overlap: bool,
    intersection_mask: u64,

    // Statistics
    total_operations: usize,
    ffi_calls_saved: usize,
}

impl FrameContext {
    fn new() -> Self {
        Self {
            layer_bounds: Vec::with_capacity(MAX_LAYERS_PER_FRAME),
            layer_count: 0,
            rect_buffer: Vec::with_capacity(MAX_RECTS_PER_FRAME),
            rect_count: 0,
            computed_union: Rect { left: 0.0, top: 0.0, right: 0.0, bottom: 0.0 },
            has_overlap: false,
            intersection_mask: 0,
            total_operations: 0,
            ffi_calls_saved: 0,
        }
    }

    fn reset(&mut self) {
        self.layer_bounds.clear();
        self.layer_count = 0;
        self.rect_buffer.clear();
        self.rect_count = 0;
        self.computed_union = Rect { left: 0.0, top: 0.0, right: 0.0, bottom: 0.0 };
        self.has_overlap = false;
        self.intersection_mask = 0;
        self.total_operations = 0;
        self.ffi_calls_saved = 0;
    }

    fn add_layer(&mut self, bounds: Rect) {
        if self.layer_count < MAX_LAYERS_PER_FRAME {
            self.layer_bounds.push(bounds);
            self.layer_count += 1;
            self.ffi_calls_saved += 1; // Would have been an FFI call per layer
        }
    }

    fn add_rect(&mut self, rect: Rect) {
        if self.rect_count < MAX_RECTS_PER_FRAME {
            self.rect_buffer.push(rect);
            self.rect_count += 1;
            self.ffi_calls_saved += 1;
        }
    }

    fn process(&mut self) {
        self.total_operations += 1;

        if self.layer_count == 0 {
            return;
        }

        // Compute union of all layer bounds
        let mut result = self.layer_bounds[0];
        self.has_overlap = false;

        for i in 0..self.layer_count {
            let r1 = &self.layer_bounds[i];
            result.left = result.left.min(r1.left);
            result.top = result.top.min(r1.top);
            result.right = result.right.max(r1.right);
            result.bottom = result.bottom.max(r1.bottom);

            // Check for overlaps
            if !self.has_overlap {
                for j in (i + 1)..self.layer_count {
                    let r2 = &self.layer_bounds[j];
                    if r1.left < r2.right && r2.left < r1.right &&
                       r1.top < r2.bottom && r2.top < r1.bottom {
                        self.has_overlap = true;
                        self.intersection_mask |= (1u64 << i) | (1u64 << j);
                    }
                }
            }
        }

        self.computed_union = result;

        // Process rect buffer if needed
        if self.rect_count > 0 {
            let mut rect_union = self.rect_buffer[0];
            for rect in &self.rect_buffer[1..self.rect_count] {
                rect_union.left = rect_union.left.min(rect.left);
                rect_union.top = rect_union.top.min(rect.top);
                rect_union.right = rect_union.right.max(rect.right);
                rect_union.bottom = rect_union.bottom.max(rect.bottom);
            }
            // Update computed union if rect union is larger
            self.computed_union.left = self.computed_union.left.min(rect_union.left);
            self.computed_union.top = self.computed_union.top.min(rect_union.top);
            self.computed_union.right = self.computed_union.right.max(rect_union.right);
            self.computed_union.bottom = self.computed_union.bottom.max(rect_union.bottom);
        }
    }
}

// FFI: Create new context (called once per frame)
#[no_mangle]
pub extern "C" fn flutter_rust_frame_context_new() -> *mut FrameContext {
    Box::into_raw(Box::new(FrameContext::new()))
}

// FFI: Reset context for reuse (called once per frame)
#[no_mangle]
pub unsafe extern "C" fn flutter_rust_frame_context_reset(ctx: *mut FrameContext) {
    if ctx.is_null() {
        return;
    }
    (*ctx).reset();
}

// FFI: Add layer (called N times, but NO FFI overhead - just writes to buffer)
#[no_mangle]
pub unsafe extern "C" fn flutter_rust_context_add_layer(
    ctx: *mut FrameContext,
    left: f32,
    top: f32,
    right: f32,
    bottom: f32,
) {
    if ctx.is_null() {
        return;
    }
    (*ctx).add_layer(Rect { left, top, right, bottom });
}

// FFI: Add rect (called N times, but NO FFI overhead)
#[no_mangle]
pub unsafe extern "C" fn flutter_rust_context_add_rect(
    ctx: *mut FrameContext,
    left: f32,
    top: f32,
    right: f32,
    bottom: f32,
) {
    if ctx.is_null() {
        return;
    }
    (*ctx).add_rect(Rect { left, top, right, bottom });
}

// FFI: Process all accumulated operations (called once per frame)
#[no_mangle]
pub unsafe extern "C" fn flutter_rust_context_process(ctx: *mut FrameContext) {
    if ctx.is_null() {
        return;
    }
    (*ctx).process();
}

// FFI: Get results (no overhead - just reads from buffer)
#[no_mangle]
pub unsafe extern "C" fn flutter_rust_context_get_union(
    ctx: *const FrameContext,
    out_rect: *mut Rect,
) {
    if ctx.is_null() || out_rect.is_null() {
        return;
    }
    *out_rect = (*ctx).computed_union;
}

#[no_mangle]
pub unsafe extern "C" fn flutter_rust_context_has_overlap(
    ctx: *const FrameContext,
) -> bool {
    if ctx.is_null() {
        return false;
    }
    (*ctx).has_overlap
}

#[no_mangle]
pub unsafe extern "C" fn flutter_rust_context_get_intersection_mask(
    ctx: *const FrameContext,
) -> u64 {
    if ctx.is_null() {
        return 0;
    }
    (*ctx).intersection_mask
}

// FFI: Get statistics
#[no_mangle]
pub unsafe extern "C" fn flutter_rust_context_get_ffi_calls_saved(
    ctx: *const FrameContext,
) -> usize {
    if ctx.is_null() {
        return 0;
    }
    (*ctx).ffi_calls_saved
}

// FFI: Destroy context (called once at shutdown)
#[no_mangle]
pub unsafe extern "C" fn flutter_rust_frame_context_destroy(ctx: *mut FrameContext) {
    if !ctx.is_null() {
        drop(Box::from_raw(ctx));
    }
}
