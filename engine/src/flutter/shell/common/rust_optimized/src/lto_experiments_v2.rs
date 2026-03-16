// LTO Experiments V2: Practical configurations
// Goal: Test configurations where C++ CAN call the function

use libc::c_void;

// ==============================================================================
// Test 1: Current approach (baseline)
// ==============================================================================
#[no_mangle]
pub extern "C" fn experiment_baseline(x: i64) -> i64 {
    x * 2 + 42
}

// ==============================================================================
// Test 2: Add #[inline(always)] hint
// Question: Does inline hint help linker inline across FFI?
// ==============================================================================
#[inline(always)]
#[no_mangle]
pub extern "C" fn experiment_inline_always(x: i64) -> i64 {
    x * 2 + 42
}

// ==============================================================================
// Test 3: Internal function + thin wrapper
// Question: Can linker inline internal function into wrapper, then inline
//           wrapper into C++ call site?
// ==============================================================================
#[inline(always)]
fn internal_computation(x: i64) -> i64 {
    x * 2 + 42
}

#[no_mangle]
pub extern "C" fn experiment_internal_wrapper(x: i64) -> i64 {
    internal_computation(x)  // This should inline
}

// ==============================================================================
// Test 4: Internal function + thin inline wrapper
// Same as test 3 but wrapper also has #[inline(always)]
// ==============================================================================
#[inline(always)]
#[no_mangle]
pub extern "C" fn experiment_inline_wrapper(x: i64) -> i64 {
    internal_computation(x)  // Wrapper is inline, internal should inline
}

// ==============================================================================
// Test 5: Use Rust ABI instead of extern "C"
// Question: Does Rust ABI allow better optimization?
// Note: Still needs #[no_mangle] so C++ can find it
// ==============================================================================
#[inline(always)]
#[no_mangle]
pub fn experiment_rust_abi(x: i64) -> i64 {
    x * 2 + 42
}

// ==============================================================================
// Test 6: Multiple layers of inlining
// ==============================================================================
#[inline(always)]
fn layer3_compute(x: i64) -> i64 {
    x * 2 + 42
}

#[inline(always)]
fn layer2_wrapper(x: i64) -> i64 {
    layer3_compute(x)
}

#[inline(always)]
fn layer1_wrapper(x: i64) -> i64 {
    layer2_wrapper(x)
}

#[no_mangle]
pub extern "C" fn experiment_multi_layer(x: i64) -> i64 {
    layer1_wrapper(x)
}

// ==============================================================================
// Test 7: Use #[link_section] to hint hot path
// ==============================================================================
#[inline(always)]
#[no_mangle]
#[link_section = ".text.hot"]
pub extern "C" fn experiment_hot_section(x: i64) -> i64 {
    x * 2 + 42
}

// ==============================================================================
// Test 8: Simplest possible function (constant return)
// Question: Can linker constant-propagate across FFI?
// ==============================================================================
#[inline(always)]
#[no_mangle]
pub extern "C" fn experiment_constant() -> i64 {
    42
}

// ==============================================================================
// Test 9: Function that takes pointer (like real HashMap)
// ==============================================================================
#[inline(always)]
#[no_mangle]
pub extern "C" fn experiment_pointer(ptr: *const i64) -> i64 {
    unsafe {
        if ptr.is_null() {
            0
        } else {
            *ptr * 2 + 42
        }
    }
}

// ==============================================================================
// Test 10: Wrapper around standard library function
// Question: Can linker see through Rust stdlib?
// ==============================================================================
#[inline(always)]
#[no_mangle]
pub extern "C" fn experiment_stdlib(x: i64) -> i64 {
    x.wrapping_mul(2).wrapping_add(42)
}

// ==============================================================================
// Test 11: Generic function instantiated
// ==============================================================================
#[inline(always)]
fn generic_compute<T: std::ops::Mul<Output=T> + std::ops::Add<Output=T> + From<i32> + Copy>(x: T) -> T {
    x * T::from(2) + T::from(42)
}

#[inline(always)]
#[no_mangle]
pub extern "C" fn experiment_generic(x: i64) -> i64 {
    generic_compute(x)
}

// ==============================================================================
// Test 12: Use repr(transparent) wrapper
// Question: Can linker see through transparent wrapper?
// ==============================================================================
#[repr(transparent)]
#[derive(Copy, Clone)]
pub struct TransparentI64(i64);

#[inline(always)]
fn compute_transparent(x: TransparentI64) -> TransparentI64 {
    TransparentI64(x.0 * 2 + 42)
}

#[inline(always)]
#[no_mangle]
pub extern "C" fn experiment_transparent(x: i64) -> i64 {
    compute_transparent(TransparentI64(x)).0
}
