use criterion::{black_box, criterion_group, criterion_main, BenchmarkId, Criterion, Throughput};
use flutter_rust_optimized::simd_layout;
use flutter_rust_optimized::complex_layout::{fancy_image_item_layout, fancy_gallery_item_layout, scaffold_overhead_layout, Size};

// ============================================================================
// Scalar Implementations for Comparison
// ============================================================================

/// Scalar version of batch layout (no SIMD)
fn batch_layout_scalar(
    types: &[u8],
    widths: &[f64],
    heights: &[f64],
    out_widths: &mut [f64],
    out_heights: &mut [f64],
) {
    for i in 0..types.len() {
        let size = match types[i] {
            0 => fancy_image_item_layout(widths[i], heights[i]),
            1 => fancy_gallery_item_layout(widths[i], heights[i]),
            2 => scaffold_overhead_layout(widths[i], heights[i]),
            _ => Size { width: widths[i], height: heights[i] },
        };
        out_widths[i] = size.width;
        out_heights[i] = size.height;
    }
}

/// Scalar version of horizontal sum
fn horizontal_sum_scalar(values: &[f64]) -> f64 {
    values.iter().sum()
}

/// Scalar version of image scaling
fn image_scaling_scalar(
    image_widths: &[f64],
    image_heights: &[f64],
    target_width: f64,
    target_height: f64,
) -> Vec<f64> {
    let mut scales = Vec::with_capacity(image_widths.len());
    for i in 0..image_widths.len() {
        let scale_x = target_width / image_widths[i];
        let scale_y = target_height / image_heights[i];
        let scale = scale_x.max(scale_y); // BoxFit.cover
        scales.push(scale);
    }
    scales
}

/// Scalar version of text spans (height calculation)
fn text_spans_scalar(
    text_lengths: &[usize],
    font_sizes: &[f64],
    max_width: f64,
) -> Vec<f64> {
    let count = text_lengths.len();
    let mut heights = vec![0.0; count];

    for i in 0..count {
        let char_width = font_sizes[i] * 0.6;
        let total_width = text_lengths[i] as f64 * char_width;
        let lines = (total_width / max_width).ceil().max(1.0);
        let line_height = font_sizes[i] * 1.2;
        heights[i] = lines * line_height;
    }

    heights
}

// ============================================================================
// Benchmark: Batch Layout (SIMD vs Scalar)
// ============================================================================

fn bench_batch_layout(c: &mut Criterion) {
    let mut group = c.benchmark_group("batch_layout");

    for size in [10, 100, 1000, 10000].iter() {
        let count = *size;

        // Create test data
        let types: Vec<u8> = (0..count).map(|i| (i % 3) as u8).collect();
        let widths: Vec<f64> = vec![1080.0; count];
        let heights: Vec<f64> = vec![1920.0; count];
        let mut out_widths = vec![0.0; count];
        let mut out_heights = vec![0.0; count];

        group.throughput(Throughput::Elements(count as u64));

        // Benchmark SIMD version
        group.bench_with_input(
            BenchmarkId::new("simd", count),
            &count,
            |b, _| {
                b.iter(|| {
                    simd_layout::batch_layout_simd(
                        black_box(&types),
                        black_box(&widths),
                        black_box(&heights),
                        black_box(&mut out_widths),
                        black_box(&mut out_heights),
                    );
                });
            },
        );

        // Benchmark scalar version
        group.bench_with_input(
            BenchmarkId::new("scalar", count),
            &count,
            |b, _| {
                b.iter(|| {
                    batch_layout_scalar(
                        black_box(&types),
                        black_box(&widths),
                        black_box(&heights),
                        black_box(&mut out_widths),
                        black_box(&mut out_heights),
                    );
                });
            },
        );
    }

    group.finish();
}

// ============================================================================
// Benchmark: Horizontal Sum (SIMD vs Scalar)
// ============================================================================

fn bench_horizontal_sum(c: &mut Criterion) {
    let mut group = c.benchmark_group("horizontal_sum");

    for size in [10, 100, 1000, 10000].iter() {
        let count = *size;
        let values: Vec<f64> = (0..count).map(|i| i as f64 * 0.5).collect();

        group.throughput(Throughput::Elements(count as u64));

        // Benchmark SIMD version
        group.bench_with_input(
            BenchmarkId::new("simd", count),
            &count,
            |b, _| {
                b.iter(|| {
                    let _ = simd_layout::horizontal_sum_f64(black_box(&values));
                });
            },
        );

        // Benchmark scalar version
        group.bench_with_input(
            BenchmarkId::new("scalar", count),
            &count,
            |b, _| {
                b.iter(|| {
                    let _ = horizontal_sum_scalar(black_box(&values));
                });
            },
        );
    }

    group.finish();
}

// ============================================================================
// Benchmark: Image Scaling (SIMD vs Scalar)
// ============================================================================

fn bench_image_scaling(c: &mut Criterion) {
    let mut group = c.benchmark_group("image_scaling");

    for size in [10, 100, 1000].iter() {
        let count = *size;
        let image_widths: Vec<f64> = vec![800.0; count];
        let image_heights: Vec<f64> = vec![600.0; count];
        let target_width = 1920.0;
        let target_height = 1080.0;

        group.throughput(Throughput::Elements(count as u64));

        // Benchmark SIMD version
        group.bench_with_input(
            BenchmarkId::new("simd", count),
            &count,
            |b, _| {
                b.iter(|| {
                    let _ = simd_layout::image_scaling_simd(
                        black_box(&image_widths),
                        black_box(&image_heights),
                        black_box(target_width),
                        black_box(target_height),
                    );
                });
            },
        );

        // Benchmark scalar version
        group.bench_with_input(
            BenchmarkId::new("scalar", count),
            &count,
            |b, _| {
                b.iter(|| {
                    let _ = image_scaling_scalar(
                        black_box(&image_widths),
                        black_box(&image_heights),
                        black_box(target_width),
                        black_box(target_height),
                    );
                });
            },
        );
    }

    group.finish();
}

// ============================================================================
// Benchmark: Text Spans (SIMD vs Scalar)
// ============================================================================

fn bench_text_spans(c: &mut Criterion) {
    let mut group = c.benchmark_group("text_spans");

    for size in [10, 100, 1000, 10000].iter() {
        let count = *size;
        let text_lengths: Vec<usize> = (0..count).map(|i| 20 + (i % 50)).collect();
        let font_sizes: Vec<f64> = (0..count).map(|i| 12.0 + (i % 10) as f64).collect();
        let max_width = 800.0;

        group.throughput(Throughput::Elements(count as u64));

        // Benchmark SIMD version
        group.bench_with_input(
            BenchmarkId::new("simd", count),
            &count,
            |b, _| {
                b.iter(|| {
                    let _ = simd_layout::text_spans_vectorized(
                        black_box(&text_lengths),
                        black_box(&font_sizes),
                        black_box(max_width),
                    );
                });
            },
        );

        // Benchmark scalar version
        group.bench_with_input(
            BenchmarkId::new("scalar", count),
            &count,
            |b, _| {
                b.iter(|| {
                    let _ = text_spans_scalar(
                        black_box(&text_lengths),
                        black_box(&font_sizes),
                        black_box(max_width),
                    );
                });
            },
        );
    }

    group.finish();
}

// ============================================================================
// Benchmark: SIMD Feature Detection
// ============================================================================

fn bench_feature_detection(c: &mut Criterion) {
    c.bench_function("simd_feature_detection", |b| {
        b.iter(|| {
            let _ = black_box(simd_layout::detect_simd_features());
        });
    });
}

// ============================================================================
// Real-World Scenario: Mixed Layout Operations
// ============================================================================

fn bench_realistic_scenario(c: &mut Criterion) {
    use std::time::Instant;

    let mut group = c.benchmark_group("realistic_flutter_frame");

    // Simulate a realistic Flutter frame with:
    // - 100 image widgets (image scaling)
    // - 500 text spans (text layout)
    // - 50 complex widgets (batch layout)

    let image_count = 100;
    let text_count = 500;
    let widget_count = 50;

    let image_widths: Vec<f64> = vec![800.0; image_count];
    let image_heights: Vec<f64> = vec![600.0; image_count];
    let text_lengths: Vec<usize> = vec![30; text_count];
    let font_sizes: Vec<f64> = vec![14.0; text_count];
    let max_width = 800.0;
    let types: Vec<u8> = vec![0; widget_count]; // All FancyImageItems
    let widths: Vec<f64> = vec![1080.0; widget_count];
    let heights: Vec<f64> = vec![1920.0; widget_count];
    let mut out_widths = vec![0.0; widget_count];
    let mut out_heights = vec![0.0; widget_count];

    // Collect frame build times for Flutter metrics
    let mut simd_frame_times = Vec::new();
    let mut scalar_frame_times = Vec::new();

    group.bench_function("simd", |b| {
        b.iter(|| {
            // Image scaling
            let _ = simd_layout::image_scaling_simd(
                black_box(&image_widths),
                black_box(&image_heights),
                black_box(1920.0),
                black_box(1080.0),
            );

            // Text spans
            let _ = simd_layout::text_spans_vectorized(
                black_box(&text_lengths),
                black_box(&font_sizes),
                black_box(max_width),
            );

            // Batch layout
            simd_layout::batch_layout_simd(
                black_box(&types),
                black_box(&widths),
                black_box(&heights),
                black_box(&mut out_widths),
                black_box(&mut out_heights),
            );
        });
    });

    group.bench_function("scalar", |b| {
        b.iter(|| {
            // Image scaling
            let _ = image_scaling_scalar(
                black_box(&image_widths),
                black_box(&image_heights),
                black_box(1920.0),
                black_box(1080.0),
            );

            // Text spans
            let _ = text_spans_scalar(
                black_box(&text_lengths),
                black_box(&font_sizes),
                black_box(max_width),
            );

            // Batch layout
            batch_layout_scalar(
                black_box(&types),
                black_box(&widths),
                black_box(&heights),
                black_box(&mut out_widths),
                black_box(&mut out_heights),
            );
        });
    });

    // Collect 100 frame samples for Flutter-style metrics
    for _ in 0..100 {
        let start = Instant::now();
        simd_layout::image_scaling_simd(&image_widths, &image_heights, 1920.0, 1080.0);
        simd_layout::text_spans_vectorized(&text_lengths, &font_sizes, max_width);
        simd_layout::batch_layout_simd(&types, &widths, &heights, &mut out_widths, &mut out_heights);
        simd_frame_times.push(start.elapsed().as_micros() as u64);
    }

    for _ in 0..100 {
        let start = Instant::now();
        image_scaling_scalar(&image_widths, &image_heights, 1920.0, 1080.0);
        text_spans_scalar(&text_lengths, &font_sizes, max_width);
        batch_layout_scalar(&types, &widths, &heights, &mut out_widths, &mut out_heights);
        scalar_frame_times.push(start.elapsed().as_micros() as u64);
    }

    group.finish();

    // Print Flutter-style metrics
    println!("\n");
    println!("{}", "=".repeat(80));
    println!("FLUTTER FRAME BUILD METRICS (100 frames, realistic workload)");
    println!("{}", "=".repeat(80));

    let simd_avg = simd_frame_times.iter().sum::<u64>() as f64 / simd_frame_times.len() as f64 / 1000.0;
    let scalar_avg = scalar_frame_times.iter().sum::<u64>() as f64 / scalar_frame_times.len() as f64 / 1000.0;
    let simd_worst = *simd_frame_times.iter().max().unwrap() as f64 / 1000.0;
    let scalar_worst = *scalar_frame_times.iter().max().unwrap() as f64 / 1000.0;

    println!("\n=== SIMD Implementation ===");
    println!("  average_frame_build_time_millis:     {:.6} ms", simd_avg);
    println!("  worst_frame_build_time_millis:       {:.6} ms", simd_worst);

    println!("\n=== Scalar Implementation ===");
    println!("  average_frame_build_time_millis:     {:.6} ms", scalar_avg);
    println!("  worst_frame_build_time_millis:       {:.6} ms", scalar_worst);

    println!("\n=== Speedup ===");
    println!("  Average frame build time:             {:.2}x faster", scalar_avg / simd_avg);
    println!("  Worst frame build time:               {:.2}x faster", scalar_worst / simd_worst);
}

// ============================================================================
// Benchmark Groups
// ============================================================================

criterion_group!(
    simd_benches,
    bench_batch_layout,
    bench_horizontal_sum,
    bench_image_scaling,
    bench_text_spans,
    bench_feature_detection,
    bench_realistic_scenario
);

criterion_main!(simd_benches);
