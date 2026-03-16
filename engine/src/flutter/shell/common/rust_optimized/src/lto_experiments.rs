// LTO Experiments: Testing different FFI configurations
// Goal: Find which configuration allows linker to eliminate FFI overhead

use libc::c_void;

// Test 1: Baseline (current approach) - extern "C" + #[no_mangle]
#[no_mangle]
pub extern "C" fn test1_baseline(x: i64) -> i64 {
    x * 2 + 42
}

// Test 2: Remove #[no_mangle] (keep extern "C")
// Symbol will be mangled but still use C ABI
pub extern "C" fn test2_no_mangle_removed(x: i64) -> i64 {
    x * 2 + 42
}

// Test 3: Remove extern "C" (keep #[no_mangle])
// Uses Rust ABI but exported symbol name
#[no_mangle]
pub fn test3_no_extern_c(x: i64) -> i64 {
    x * 2 + 42
}

// Test 4: Remove both (Rust calling convention + mangled name)
pub fn test4_both_removed(x: i64) -> i64 {
    x * 2 + 42
}

// Test 5: Add #[inline(always)] with extern "C"
#[inline(always)]
#[no_mangle]
pub extern "C" fn test5_inline_always(x: i64) -> i64 {
    x * 2 + 42
}

// Test 6: #[inline(always)] without #[no_mangle]
#[inline(always)]
pub extern "C" fn test6_inline_no_mangle(x: i64) -> i64 {
    x * 2 + 42
}

// Test 7: #[inline(always)] without extern "C"
#[inline(always)]
#[no_mangle]
pub fn test7_inline_no_extern(x: i64) -> i64 {
    x * 2 + 42
}

// Test 8: #[inline(always)] with neither
#[inline(always)]
pub fn test8_inline_only(x: i64) -> i64 {
    x * 2 + 42
}

// Test 9: Internal function (not pub, for comparison)
#[inline(always)]
fn test9_internal(x: i64) -> i64 {
    x * 2 + 42
}

// Wrapper to expose test9 with C ABI so we can call it
#[no_mangle]
pub extern "C" fn test9_internal_wrapper(x: i64) -> i64 {
    test9_internal(x)  // Should inline here
}

// Test 10: Use #[link_section] to hint at inlining
#[inline(always)]
#[no_mangle]
#[link_section = ".text.hot"]
pub extern "C" fn test10_link_section(x: i64) -> i64 {
    x * 2 + 42
}

// Test 11: Try with generic (to force monomorphization)
#[inline(always)]
pub fn test11_generic<T: Copy>(x: T) -> T {
    x
}

// Concrete instantiation for i64
#[no_mangle]
pub extern "C" fn test11_generic_i64(x: i64) -> i64 {
    test11_generic(x) * 2 + 42
}

// Test 12: Attribute to request visibility hidden
#[no_mangle]
#[export_name = "test12_hidden"]
pub extern "C" fn test12_visibility_hidden(x: i64) -> i64 {
    x * 2 + 42
}
