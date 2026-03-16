use criterion::{black_box, criterion_group, criterion_main, Criterion};

// Import the actual functions from the library
#[path = "../src/lib.rs"]
mod lib;
use lib::*;

extern "C" fn get_time_before() -> i64 {
    500000i64
}

extern "C" fn get_time_after() -> i64 {
    2000000i64
}

extern "C" fn dummy_notify(_deadline: i64) -> i32 {
    1
}

fn benchmark_is_past_deadline(c: &mut Criterion) {
    c.bench_function("is_past_deadline_before", |b| {
        b.iter(|| {
            lib::flutter_rust_optimized_is_past_deadline(
                black_box(1000000i64),
                black_box(get_time_before),
            )
        });
    });

    c.bench_function("is_past_deadline_after", |b| {
        b.iter(|| {
            lib::flutter_rust_optimized_is_past_deadline(
                black_box(1000000i64),
                black_box(get_time_after),
            )
        });
    });
}

fn benchmark_idle_callback(c: &mut Criterion) {
    // Create a test context
    let animator_state = lib::flutter_rust_optimized_create_animator_state(0, 1000000i64);
    let context = IdleCallbackContext {
        animator_state,
        notify_idle_callback: dummy_notify,
        get_time_micros: get_time_before,
    };
    let context_ptr = &context as *const IdleCallbackContext;

    c.bench_function("idle_callback", |b| {
        b.iter(|| unsafe { lib::flutter_rust_optimized_idle_callback(black_box(context_ptr)) });
    });

    // Cleanup
    unsafe {
        lib::flutter_rust_optimized_destroy_animator_state(animator_state);
    }
}




// Benchmark for Rasterizer::Draw
fn bench_rasterizer_draw(c: &mut Criterion) {
    c.bench_function("rasterizer_draw", |b| {
        b.iter(|| {
            unsafe {
                lib::flutter_rust_rasterizer_draw(black_box(std::ptr::null()))
            }
        })
    });
}

// Benchmark for frame timing calculations (the core computational kernel)
fn bench_frame_timing(c: &mut Criterion) {
    c.bench_function("frame_timing_on_time", |b| {
        b.iter(|| {
            lib::flutter_rust_calculate_frame_timing(
                black_box(1_000_000),    // raster_finish (before target)
                black_box(2_000_000),    // frame_target
                black_box(2_000_000),    // latest_target
                black_box(16.67),        // frame_budget
            )
        })
    });

    c.bench_function("frame_timing_late", |b| {
        b.iter(|| {
            lib::flutter_rust_calculate_frame_timing(
                black_box(2_000_000),    // raster_finish (after target)
                black_box(1_000_000),    // frame_target
                black_box(1_500_000),    // latest_target
                black_box(16.67),        // frame_budget
            )
        })
    });
}

fn bench_status_conversion(c: &mut Criterion) {
    c.bench_function("to_draw_status", |b| {
        b.iter(|| {
            lib::flutter_rust_to_draw_status(black_box(3))
        })
    });

    c.bench_function("should_resubmit_frame", |b| {
        b.iter(|| {
            lib::flutter_rust_should_resubmit_frame(black_box(1))
        })
    });

    c.bench_function("get_presentation_time", |b| {
        b.iter(|| {
            lib::flutter_rust_get_presentation_time(
                black_box(2_000_000),
                black_box(1_000_000),
            )
        })
    });
}

// Benchmark for Base64 encode/decode
fn bench_base64(c: &mut Criterion) {
    // Small input (typical for small tokens/keys)
    let small_input = b"Hello, World!";
    let small_encoded = b"SGVsbG8sIFdvcmxkIQ==";

    // Medium input (typical for API payloads)
    let medium_input = b"The quick brown fox jumps over the lazy dog. Pack my box with five dozen liquor jugs.";

    // Large input (typical for image data, certificates)
    let large_input: Vec<u8> = (0..1024).map(|i| (i % 256) as u8).collect();

    let mut small_output = [0u8; 32];
    let mut medium_output = [0u8; 256];
    let mut large_output = [0u8; 2048];
    let mut decode_output = [0u8; 2048];

    c.bench_function("base64_encode_small_13b", |b| {
        b.iter(|| unsafe {
            lib::flutter_rust_base64_encode(
                black_box(small_input.as_ptr()),
                black_box(small_input.len()),
                black_box(small_output.as_mut_ptr()),
            )
        })
    });

    c.bench_function("base64_decode_small_20b", |b| {
        b.iter(|| unsafe {
            lib::flutter_rust_base64_decode(
                black_box(small_encoded.as_ptr()),
                black_box(small_encoded.len()),
                black_box(decode_output.as_mut_ptr()),
            )
        })
    });

    c.bench_function("base64_encode_medium_86b", |b| {
        b.iter(|| unsafe {
            lib::flutter_rust_base64_encode(
                black_box(medium_input.as_ptr()),
                black_box(medium_input.len()),
                black_box(medium_output.as_mut_ptr()),
            )
        })
    });

    c.bench_function("base64_encode_large_1kb", |b| {
        b.iter(|| unsafe {
            lib::flutter_rust_base64_encode(
                black_box(large_input.as_ptr()),
                black_box(large_input.len()),
                black_box(large_output.as_mut_ptr()),
            )
        })
    });

    // Pre-encode for decode benchmark
    unsafe {
        lib::flutter_rust_base64_encode(
            large_input.as_ptr(),
            large_input.len(),
            large_output.as_mut_ptr(),
        );
    }

    c.bench_function("base64_decode_large_1kb", |b| {
        b.iter(|| unsafe {
            lib::flutter_rust_base64_decode(
                black_box(large_output.as_ptr()),
                black_box(1368), // encoded size of 1024 bytes
                black_box(decode_output.as_mut_ptr()),
            )
        })
    });
}

// Benchmark for DrawToSurfaces batched operations
fn bench_draw_to_surfaces(c: &mut Criterion) {
    // Test with varying numbers of views
    for view_count in [2, 4, 8, 16].iter() {
        let count = *view_count;

        // Create test data
        let mut tasks: Vec<lib::DrawTaskInfo> = (0..count).map(|i| {
            lib::DrawTaskInfo {
                view_id: i as i64,
                device_pixel_ratio: 1.5 + (i as f32 * 0.1),
                frame_width: 800,
                frame_height: 600,
                should_discard: 0,
            }
        }).collect();

        let ptrs: Vec<*const std::ffi::c_void> = (0..count)
            .map(|i| (0x1000 + i * 0x100) as *const std::ffi::c_void)
            .collect();

        // Benchmark filter_draw_tasks
        c.bench_function(&format!("filter_draw_tasks_{}_views", count), |b| {
            // Reset should_discard before each iteration
            for task in tasks.iter_mut() {
                task.should_discard = 0;
            }
            b.iter(|| unsafe {
                lib::flutter_rust_filter_draw_tasks(
                    black_box(tasks.as_mut_ptr()),
                    black_box(ptrs.as_ptr()),
                    black_box(count),
                    black_box(mock_should_discard_none),
                )
            })
        });

        // Create results for aggregation benchmark
        let results: Vec<lib::DrawViewResult> = (0..count).map(|i| {
            lib::DrawViewResult {
                view_id: i as i64,
                status: if i % 4 == 0 {
                    lib::DrawSurfaceStatus::Success
                } else if i % 4 == 1 {
                    lib::DrawSurfaceStatus::Retry
                } else {
                    lib::DrawSurfaceStatus::Success
                },
                needs_resubmit: if i % 4 == 1 { 1 } else { 0 },
            }
        }).collect();

        // Benchmark aggregate_draw_results
        c.bench_function(&format!("aggregate_draw_results_{}_views", count), |b| {
            b.iter(|| unsafe {
                lib::flutter_rust_aggregate_draw_results(
                    black_box(results.as_ptr()),
                    black_box(count),
                )
            })
        });

        // Create statuses for resubmit mask benchmark
        let statuses: Vec<lib::DrawSurfaceStatus> = (0..count).map(|i| {
            if i % 3 == 0 { lib::DrawSurfaceStatus::Retry } else { lib::DrawSurfaceStatus::Success }
        }).collect();
        let mut mask = vec![0i32; count];

        // Benchmark compute_resubmit_mask
        c.bench_function(&format!("compute_resubmit_mask_{}_views", count), |b| {
            b.iter(|| unsafe {
                lib::flutter_rust_compute_resubmit_mask(
                    black_box(statuses.as_ptr()),
                    black_box(count),
                    black_box(mask.as_mut_ptr()),
                )
            })
        });
    }

    // Benchmark presentation time calculation
    c.bench_function("calculate_presentation_time", |b| {
        b.iter(|| {
            lib::flutter_rust_calculate_presentation_time(
                black_box(2_000_000),
                black_box(1_000_000),
            )
        })
    });
}

extern "C" fn mock_should_discard_none(_view_id: i64, _ptr: *const std::ffi::c_void) -> i32 {
    0
}

criterion_group!(
    benches,
    benchmark_is_past_deadline,
    benchmark_idle_callback,
    bench_rasterizer_draw,
    bench_frame_timing,
    bench_status_conversion,
    bench_base64,
    bench_draw_to_surfaces
);
criterion_main!(benches);
