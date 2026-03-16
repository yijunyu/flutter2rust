// LTO-friendly internal functions (not extern "C")
// These can be inlined across language boundaries with LTO

#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct Rect {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

/// Internal rect union - no extern "C", can be inlined by LTO
#[inline(always)]
#[no_mangle]
pub fn rust_internal_rect_union_batch(
    rects: *const Rect,
    count: usize,
    out_result: *mut Rect,
) {
    if rects.is_null() || out_result.is_null() || count == 0 {
        return;
    }

    unsafe {
        let rects_slice = std::slice::from_raw_parts(rects, count);

        let mut result = rects_slice[0];
        for rect in &rects_slice[1..] {
            result.left = result.left.min(rect.left);
            result.top = result.top.min(rect.top);
            result.right = result.right.max(rect.right);
            result.bottom = result.bottom.max(rect.bottom);
        }

        *out_result = result;
    }
}

/// Internal rect union with intersection check - no extern "C"
#[inline(always)]
#[no_mangle]
pub fn rust_internal_rect_union_with_intersection_check(
    rects: *const Rect,
    count: usize,
    accumulator: *mut Rect,
    intersection_mask: *mut u64,
) {
    if rects.is_null() || accumulator.is_null() || count == 0 {
        return;
    }

    unsafe {
        let rects_slice = std::slice::from_raw_parts(rects, count);
        let mut mask: u64 = 0;

        // Check for intersections between all pairs
        for i in 0..count {
            for j in (i + 1)..count {
                let r1 = &rects_slice[i];
                let r2 = &rects_slice[j];

                // Check intersection
                if r1.left < r2.right && r2.left < r1.right &&
                   r1.top < r2.bottom && r2.top < r1.bottom {
                    mask |= 1u64 << i;
                    mask |= 1u64 << j;
                }
            }
        }

        // Compute union
        let mut result = rects_slice[0];
        for rect in &rects_slice[1..] {
            result.left = result.left.min(rect.left);
            result.top = result.top.min(rect.top);
            result.right = result.right.max(rect.right);
            result.bottom = result.bottom.max(rect.bottom);
        }

        *accumulator = result;
        if !intersection_mask.is_null() {
            *intersection_mask = mask;
        }
    }
}

/// Internal PrerollChildren batch - no extern "C"
#[inline(always)]
#[no_mangle]
pub fn rust_internal_preroll_children_batch(
    child_bounds: *const Rect,
    count: usize,
    out_union: *mut Rect,
    out_has_overlap: *mut bool,
) {
    if child_bounds.is_null() || out_union.is_null() || count == 0 {
        return;
    }

    unsafe {
        let rects = std::slice::from_raw_parts(child_bounds, count);

        // Compute union
        let mut result = rects[0];
        let mut has_overlap = false;

        for i in 0..count {
            let r1 = &rects[i];
            result.left = result.left.min(r1.left);
            result.top = result.top.min(r1.top);
            result.right = result.right.max(r1.right);
            result.bottom = result.bottom.max(r1.bottom);

            // Check for overlaps
            if !has_overlap {
                for j in (i + 1)..count {
                    let r2 = &rects[j];
                    if r1.left < r2.right && r2.left < r1.right &&
                       r1.top < r2.bottom && r2.top < r1.bottom {
                        has_overlap = true;
                        break;
                    }
                }
            }
        }

        *out_union = result;
        if !out_has_overlap.is_null() {
            *out_has_overlap = has_overlap;
        }
    }
}
