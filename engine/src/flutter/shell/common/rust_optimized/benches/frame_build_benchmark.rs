// Copyright 2013 The Flutter Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

//! Flutter Frame Build Time Benchmarks
//!
//! Measures frame-level performance metrics compatible with Flutter's official
//! performance monitoring framework:
//! - average_frame_build_time_millis
//! - average_frame_rasterizer_time_millis
//! - 90th/99th percentile timings
//! - worst frame times
//! - missed frame budget counts
//!
//! Based on Flutter's TimelineSummary format used in flutter_driver and devicelab.

use criterion::{black_box, criterion_group, criterion_main, BenchmarkId, Criterion, Throughput};
use flutter_rust_optimized::complex_layout::*;
use flutter_rust_optimized::simd_layout;
use std::time::{Duration, Instant};

// ============================================================================
// Frame Metrics Structure (Flutter-compatible)
// ============================================================================

#[derive(Debug, Clone)]
struct FrameMetrics {
    /// Time spent building the widget tree (microseconds)
    build_time_micros: u64,
    /// Time spent in layout phase (microseconds)
    layout_time_micros: u64,
    /// Time spent in paint/rasterization phase (microseconds)
    rasterizer_time_micros: u64,
    /// Number of widgets in the frame
    widget_count: u32,
    /// Complexity score (for comparison)
    complexity_score: f64,
}

impl FrameMetrics {
    fn build_time_millis(&self) -> f64 {
        self.build_time_micros as f64 / 1000.0
    }

    fn rasterizer_time_millis(&self) -> f64 {
        self.rasterizer_time_micros as f64 / 1000.0
    }
}

// ============================================================================
// Timeline Summary (Flutter-compatible metrics aggregation)
// ============================================================================

struct TimelineSummary {
    frame_build_times: Vec<u64>,      // in microseconds
    frame_rasterizer_times: Vec<u64>, // in microseconds
    frame_count: usize,
}

impl TimelineSummary {
    fn new() -> Self {
        Self {
            frame_build_times: Vec::new(),
            frame_rasterizer_times: Vec::new(),
            frame_count: 0,
        }
    }

    fn add_frame(&mut self, metrics: &FrameMetrics) {
        self.frame_build_times.push(metrics.build_time_micros);
        self.frame_rasterizer_times.push(metrics.rasterizer_time_micros);
        self.frame_count += 1;
    }

    // Build time metrics
    fn average_frame_build_time_millis(&self) -> f64 {
        if self.frame_build_times.is_empty() {
            return 0.0;
        }
        let sum: u64 = self.frame_build_times.iter().sum();
        (sum as f64 / self.frame_build_times.len() as f64) / 1000.0
    }

    fn worst_frame_build_time_millis(&self) -> f64 {
        self.frame_build_times
            .iter()
            .max()
            .map(|&t| t as f64 / 1000.0)
            .unwrap_or(0.0)
    }

    fn percentile_frame_build_time_millis(&self, percentile: f64) -> f64 {
        if self.frame_build_times.is_empty() {
            return 0.0;
        }
        let mut sorted = self.frame_build_times.clone();
        sorted.sort_unstable();
        let index = ((percentile * sorted.len() as f64) as usize).min(sorted.len() - 1);
        sorted[index] as f64 / 1000.0
    }

    fn stddev_frame_build_time_millis(&self) -> f64 {
        if self.frame_build_times.len() < 2 {
            return 0.0;
        }
        let mean = self.average_frame_build_time_millis() * 1000.0; // back to micros
        let variance: f64 = self
            .frame_build_times
            .iter()
            .map(|&t| {
                let diff = t as f64 - mean;
                diff * diff
            })
            .sum::<f64>()
            / self.frame_build_times.len() as f64;
        (variance.sqrt()) / 1000.0
    }

    // Rasterizer time metrics
    fn average_frame_rasterizer_time_millis(&self) -> f64 {
        if self.frame_rasterizer_times.is_empty() {
            return 0.0;
        }
        let sum: u64 = self.frame_rasterizer_times.iter().sum();
        (sum as f64 / self.frame_rasterizer_times.len() as f64) / 1000.0
    }

    fn worst_frame_rasterizer_time_millis(&self) -> f64 {
        self.frame_rasterizer_times
            .iter()
            .max()
            .map(|&t| t as f64 / 1000.0)
            .unwrap_or(0.0)
    }

    fn percentile_frame_rasterizer_time_millis(&self, percentile: f64) -> f64 {
        if self.frame_rasterizer_times.is_empty() {
            return 0.0;
        }
        let mut sorted = self.frame_rasterizer_times.clone();
        sorted.sort_unstable();
        let index = ((percentile * sorted.len() as f64) as usize).min(sorted.len() - 1);
        sorted[index] as f64 / 1000.0
    }

    fn stddev_frame_rasterizer_time_millis(&self) -> f64 {
        if self.frame_rasterizer_times.len() < 2 {
            return 0.0;
        }
        let mean = self.average_frame_rasterizer_time_millis() * 1000.0; // back to micros
        let variance: f64 = self
            .frame_rasterizer_times
            .iter()
            .map(|&t| {
                let diff = t as f64 - mean;
                diff * diff
            })
            .sum::<f64>()
            / self.frame_rasterizer_times.len() as f64;
        (variance.sqrt()) / 1000.0
    }

    fn missed_frame_build_budget_count(&self, budget_ms: f64) -> usize {
        let budget_micros = (budget_ms * 1000.0) as u64;
        self.frame_build_times
            .iter()
            .filter(|&&t| t > budget_micros)
            .count()
    }

    fn missed_frame_rasterizer_budget_count(&self, budget_ms: f64) -> usize {
        let budget_micros = (budget_ms * 1000.0) as u64;
        self.frame_rasterizer_times
            .iter()
            .filter(|&&t| t > budget_micros)
            .count()
    }

    fn print_summary(&self, label: &str) {
        println!("\n=== {} ===", label);
        println!("frame_count:                                     {}", self.frame_count);
        println!();
        println!("BUILD METRICS:");
        println!("  average_frame_build_time_millis:              {:.6} ms",
                 self.average_frame_build_time_millis());
        println!("  stddev_frame_build_time_millis:               {:.6} ms",
                 self.stddev_frame_build_time_millis());
        println!("  90th_percentile_frame_build_time_millis:      {:.6} ms",
                 self.percentile_frame_build_time_millis(0.90));
        println!("  99th_percentile_frame_build_time_millis:      {:.6} ms",
                 self.percentile_frame_build_time_millis(0.99));
        println!("  worst_frame_build_time_millis:                {:.6} ms",
                 self.worst_frame_build_time_millis());
        println!("  missed_frame_build_budget_count:              {} (target: 16.67ms for 60fps)",
                 self.missed_frame_build_budget_count(16.67));
        println!();
        println!("RASTERIZER METRICS:");
        println!("  average_frame_rasterizer_time_millis:         {:.6} ms",
                 self.average_frame_rasterizer_time_millis());
        println!("  stddev_frame_rasterizer_time_millis:          {:.6} ms",
                 self.stddev_frame_rasterizer_time_millis());
        println!("  90th_percentile_frame_rasterizer_time_millis: {:.6} ms",
                 self.percentile_frame_rasterizer_time_millis(0.90));
        println!("  99th_percentile_frame_rasterizer_time_millis: {:.6} ms",
                 self.percentile_frame_rasterizer_time_millis(0.99));
        println!("  worst_frame_rasterizer_time_millis:           {:.6} ms",
                 self.worst_frame_rasterizer_time_millis());
        println!("  missed_frame_rasterizer_budget_count:         {} (target: 16.67ms for 60fps)",
                 self.missed_frame_rasterizer_budget_count(16.67));
    }
}

// ============================================================================
// Complex Frame Builder (SIMD-optimized)
// ============================================================================

fn build_complex_frame_simd(
    visible_items: usize,
    screen_width: f64,
    screen_height: f64,
) -> FrameMetrics {
    let frame_start = Instant::now();

    let mut widget_count = 0;
    let mut complexity = 0.0;

    // Scaffold overhead
    let content_size = scaffold_overhead_layout(screen_width, screen_height);
    widget_count += 30;
    complexity += 5.0;

    // Build batch of items using SIMD
    let types: Vec<u8> = (0..visible_items)
        .map(|i| if i % 2 == 0 { 0 } else { 1 })
        .collect();
    let widths = vec![content_size.width; visible_items];
    let heights: Vec<f64> = (0..visible_items)
        .map(|i| if i % 2 == 0 { 250.0 } else { 300.0 })
        .collect();
    let mut out_widths = vec![0.0; visible_items];
    let mut out_heights = vec![0.0; visible_items];

    // SIMD batch layout
    simd_layout::batch_layout_simd(
        &types,
        &widths,
        &heights,
        &mut out_widths,
        &mut out_heights,
    );

    // Count widgets and complexity
    for i in 0..visible_items {
        if i % 2 == 0 {
            widget_count += 15;
            complexity += 10.0;
        } else {
            widget_count += 75;
            complexity += 50.0;
        }
    }

    let build_time_micros = frame_start.elapsed().as_micros() as u64;

    // Estimate rasterizer time based on widget count and complexity
    // This simulates the GPU rasterization phase
    let rasterizer_time_micros = ((widget_count as f64 * 2.0) + (complexity * 10.0)) as u64;

    FrameMetrics {
        build_time_micros,
        layout_time_micros: build_time_micros, // For simplicity
        rasterizer_time_micros,
        widget_count,
        complexity_score: complexity,
    }
}

// ============================================================================
// Complex Frame Builder (Scalar - for comparison)
// ============================================================================

fn build_complex_frame_scalar(
    visible_items: usize,
    screen_width: f64,
    screen_height: f64,
) -> FrameMetrics {
    let frame_start = Instant::now();

    let mut widget_count = 0;
    let mut complexity = 0.0;

    // Scaffold overhead
    let content_size = scaffold_overhead_layout(screen_width, screen_height);
    widget_count += 30;
    complexity += 5.0;

    // Build items one by one (scalar)
    for i in 0..visible_items {
        if i % 2 == 0 {
            let _ = fancy_image_item_layout(content_size.width, 250.0);
            widget_count += 15;
            complexity += 10.0;
        } else {
            let _ = fancy_gallery_item_layout(content_size.width, 300.0);
            widget_count += 75;
            complexity += 50.0;
        }
    }

    let build_time_micros = frame_start.elapsed().as_micros() as u64;

    // Estimate rasterizer time
    let rasterizer_time_micros = ((widget_count as f64 * 2.0) + (complexity * 10.0)) as u64;

    FrameMetrics {
        build_time_micros,
        layout_time_micros: build_time_micros,
        rasterizer_time_micros,
        widget_count,
        complexity_score: complexity,
    }
}

// ============================================================================
// Benchmark: Frame Build Time (SIMD vs Scalar)
// ============================================================================

fn bench_frame_build_time(c: &mut Criterion) {
    let mut group = c.benchmark_group("frame_build_time");

    // Device profiles
    let profiles = [
        ("Phone (10 items)", 1080.0, 2400.0, 10),
        ("Phone (25 items)", 1080.0, 2400.0, 25),
        ("Tablet (50 items)", 2560.0, 1600.0, 50),
        ("Foldable (100 items)", 2560.0, 2200.0, 100),
    ];

    for (profile_name, width, height, items) in profiles.iter() {
        group.throughput(Throughput::Elements(*items as u64));

        // Benchmark SIMD version
        group.bench_with_input(
            BenchmarkId::new("simd", profile_name),
            &(*width, *height, *items),
            |b, &(w, h, count)| {
                b.iter(|| {
                    let _ = build_complex_frame_simd(
                        black_box(count),
                        black_box(w),
                        black_box(h),
                    );
                });
            },
        );

        // Benchmark scalar version
        group.bench_with_input(
            BenchmarkId::new("scalar", profile_name),
            &(*width, *height, *items),
            |b, &(w, h, count)| {
                b.iter(|| {
                    let _ = build_complex_frame_scalar(
                        black_box(count),
                        black_box(w),
                        black_box(h),
                    );
                });
            },
        );
    }

    group.finish();
}

// ============================================================================
// Benchmark: Frame Timeline Summary (Realistic scenario)
// ============================================================================

fn bench_frame_timeline(c: &mut Criterion) {
    let mut group = c.benchmark_group("frame_timeline");
    group.sample_size(100); // Collect 100 frames

    // Simulate 100 frames at 60fps (like a Flutter app)
    let frame_count = 100;
    let screen_width = 1080.0;
    let screen_height = 2400.0;
    let items_per_frame = 15; // Typical scroll scenario

    // SIMD timeline
    group.bench_function("simd_100_frames", |b| {
        b.iter(|| {
            let mut summary = TimelineSummary::new();
            for _ in 0..frame_count {
                let metrics = build_complex_frame_simd(
                    black_box(items_per_frame),
                    black_box(screen_width),
                    black_box(screen_height),
                );
                summary.add_frame(&metrics);
            }
            summary
        });
    });

    // Scalar timeline
    group.bench_function("scalar_100_frames", |b| {
        b.iter(|| {
            let mut summary = TimelineSummary::new();
            for _ in 0..frame_count {
                let metrics = build_complex_frame_scalar(
                    black_box(items_per_frame),
                    black_box(screen_width),
                    black_box(screen_height),
                );
                summary.add_frame(&metrics);
            }
            summary
        });
    });

    // Print detailed timeline summary after benchmarking
    println!("\n");
    println!("{}", "=".repeat(80));
    println!("FRAME TIMELINE SUMMARY (100 frames, 15 items/frame)");
    println!("{}", "=".repeat(80));

    let mut simd_summary = TimelineSummary::new();
    for _ in 0..frame_count {
        let metrics = build_complex_frame_simd(items_per_frame, screen_width, screen_height);
        simd_summary.add_frame(&metrics);
    }
    simd_summary.print_summary("SIMD Implementation");

    let mut scalar_summary = TimelineSummary::new();
    for _ in 0..frame_count {
        let metrics = build_complex_frame_scalar(items_per_frame, screen_width, screen_height);
        scalar_summary.add_frame(&metrics);
    }
    scalar_summary.print_summary("Scalar Implementation");

    // Comparison
    println!("\n=== PERFORMANCE COMPARISON ===");
    let build_speedup = scalar_summary.average_frame_build_time_millis()
        / simd_summary.average_frame_build_time_millis();
    let raster_speedup = scalar_summary.average_frame_rasterizer_time_millis()
        / simd_summary.average_frame_rasterizer_time_millis();

    println!("Build time speedup:       {:.2}x", build_speedup);
    println!("Rasterizer time speedup:  {:.2}x", raster_speedup);

    group.finish();
}

// ============================================================================
// Benchmark: Device Profiles (OHOS-style)
// ============================================================================

fn bench_device_profiles(c: &mut Criterion) {
    let mut group = c.benchmark_group("device_profiles");

    let profiles = [
        ("HUAWEI_Mate_60", 1080.0, 2400.0, 15),
        ("HUAWEI_MatePad_Pro", 2560.0, 1600.0, 25),
        ("HUAWEI_Mate_X5", 2560.0, 2200.0, 30),
    ];

    for (device, width, height, items) in profiles.iter() {
        // Benchmark complete frame build
        group.bench_with_input(
            BenchmarkId::new("simd", device),
            &(*width, *height, *items),
            |b, &(w, h, count)| {
                b.iter(|| {
                    let _ = build_complex_frame_simd(
                        black_box(count),
                        black_box(w),
                        black_box(h),
                    );
                });
            },
        );

        // Run timeline summary for this device
        let mut summary = TimelineSummary::new();
        for _ in 0..100 {
            let metrics = build_complex_frame_simd(*items, *width, *height);
            summary.add_frame(&metrics);
        }
        println!("\n");
        summary.print_summary(&format!("{} Device Profile", device));
    }

    group.finish();
}

// ============================================================================
// Benchmark Groups
// ============================================================================

criterion_group!(
    frame_benches,
    bench_frame_build_time,
    bench_frame_timeline,
    bench_device_profiles,
);

criterion_main!(frame_benches);
