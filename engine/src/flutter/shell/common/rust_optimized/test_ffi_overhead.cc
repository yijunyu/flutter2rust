// Benchmark to compare FFI overhead between different approaches
// Compile with: g++ -O3 -std=c++17 -I. test_ffi_overhead.cc -L./target/release -lflutter_rust_optimized -o test_ffi_overhead

#include <chrono>
#include <iostream>
#include <vector>
#include <cmath>

#include "rust_lto_wrappers.h"
#include "rust_frame_context.h"

using namespace std::chrono;

struct Rect {
    float left, top, right, bottom;
};

// C++ baseline implementation
void cpp_baseline_preroll(const std::vector<Rect>& rects, Rect* out_union, bool* out_overlap) {
    *out_union = rects[0];
    *out_overlap = false;

    for (size_t i = 1; i < rects.size(); i++) {
        out_union->left = std::min(out_union->left, rects[i].left);
        out_union->top = std::min(out_union->top, rects[i].top);
        out_union->right = std::max(out_union->right, rects[i].right);
        out_union->bottom = std::max(out_union->bottom, rects[i].bottom);
    }

    // Check overlaps
    for (size_t i = 0; i < rects.size() && !*out_overlap; i++) {
        for (size_t j = i + 1; j < rects.size(); j++) {
            if (rects[i].left < rects[j].right && rects[j].left < rects[i].right &&
                rects[i].top < rects[j].bottom && rects[j].top < rects[i].bottom) {
                *out_overlap = true;
                break;
            }
        }
    }
}

// Option 1: LTO wrappers
void option1_lto_wrappers(const std::vector<Rect>& rects, Rect* out_union, bool* out_overlap) {
    std::vector<flutter::rust_lto::RustRect> rust_rects(rects.size());
    for (size_t i = 0; i < rects.size(); i++) {
        rust_rects[i] = {rects[i].left, rects[i].top, rects[i].right, rects[i].bottom};
    }

    flutter::rust_lto::RustRect result;
    flutter::rust_lto::PrerollChildrenBatch(rust_rects.data(), rust_rects.size(), &result, out_overlap);

    *out_union = {result.left, result.top, result.right, result.bottom};
}

// Option 2: Frame context
void option2_frame_context(const std::vector<Rect>& rects, Rect* out_union, bool* out_overlap,
                          flutter::rust_context::ScopedFrameContext& ctx) {
    ctx.Reset();

    for (const auto& r : rects) {
        ctx.AddLayer(r.left, r.top, r.right, r.bottom);
    }

    ctx.Process();

    auto result = ctx.GetUnion();
    *out_overlap = ctx.HasOverlap();
    *out_union = {result.left, result.top, result.right, result.bottom};
}

// Benchmark function
template<typename Func>
double benchmark(const char* name, Func func, int iterations, int rects_per_iteration) {
    // Generate test data
    std::vector<Rect> test_rects;
    for (int i = 0; i < rects_per_iteration; i++) {
        test_rects.push_back({
            static_cast<float>(i * 10),
            static_cast<float>(i * 10),
            static_cast<float>(i * 10 + 100),
            static_cast<float>(i * 10 + 100)
        });
    }

    // Warmup
    for (int i = 0; i < 100; i++) {
        Rect result;
        bool overlap;
        func(test_rects, &result, &overlap);
    }

    // Benchmark
    auto start = high_resolution_clock::now();
    for (int i = 0; i < iterations; i++) {
        Rect result;
        bool overlap;
        func(test_rects, &result, &overlap);
    }
    auto end = high_resolution_clock::now();

    double elapsed_ms = duration_cast<microseconds>(end - start).count() / 1000.0;
    double ops_per_sec = iterations / (elapsed_ms / 1000.0);

    std::cout << name << ":\n";
    std::cout << "  Total time: " << elapsed_ms << " ms\n";
    std::cout << "  Ops/sec: " << ops_per_sec << "\n";
    std::cout << "  Avg time per op: " << (elapsed_ms / iterations) << " ms\n";
    std::cout << "\n";

    return elapsed_ms;
}

int main(int argc, char** argv) {
    std::cout << "=================================================\n";
    std::cout << "FFI Overhead Comparison Benchmark\n";
    std::cout << "=================================================\n\n";

    const int iterations = 10000;
    const int small_rects = 10;   // Small batch
    const int medium_rects = 50;  // Medium batch
    const int large_rects = 200;  // Large batch

    flutter::rust_context::ScopedFrameContext ctx;

    // Test 1: Small batches (10 rects)
    std::cout << "--- Test 1: Small Batch (10 rects, " << iterations << " iterations) ---\n\n";

    double cpp_small = benchmark("C++ Baseline", cpp_baseline_preroll, iterations, small_rects);

    double opt1_small = benchmark("Option 1 (LTO Wrappers)",
        [](const std::vector<Rect>& r, Rect* u, bool* o) { option1_lto_wrappers(r, u, o); },
        iterations, small_rects);

    double opt2_small = benchmark("Option 2 (Frame Context)",
        [&ctx](const std::vector<Rect>& r, Rect* u, bool* o) { option2_frame_context(r, u, o, ctx); },
        iterations, small_rects);

    std::cout << "Small batch improvements:\n";
    std::cout << "  Option 1 vs C++: " << ((cpp_small / opt1_small - 1) * 100) << "%\n";
    std::cout << "  Option 2 vs C++: " << ((cpp_small / opt2_small - 1) * 100) << "%\n\n";

    // Test 2: Medium batches (50 rects)
    std::cout << "--- Test 2: Medium Batch (50 rects, " << iterations << " iterations) ---\n\n";

    double cpp_medium = benchmark("C++ Baseline", cpp_baseline_preroll, iterations, medium_rects);

    double opt1_medium = benchmark("Option 1 (LTO Wrappers)",
        [](const std::vector<Rect>& r, Rect* u, bool* o) { option1_lto_wrappers(r, u, o); },
        iterations, medium_rects);

    double opt2_medium = benchmark("Option 2 (Frame Context)",
        [&ctx](const std::vector<Rect>& r, Rect* u, bool* o) { option2_frame_context(r, u, o, ctx); },
        iterations, medium_rects);

    std::cout << "Medium batch improvements:\n";
    std::cout << "  Option 1 vs C++: " << ((cpp_medium / opt1_medium - 1) * 100) << "%\n";
    std::cout << "  Option 2 vs C++: " << ((cpp_medium / opt2_medium - 1) * 100) << "%\n\n";

    // Test 3: Large batches (200 rects)
    std::cout << "--- Test 3: Large Batch (200 rects, " << iterations << " iterations) ---\n\n";

    double cpp_large = benchmark("C++ Baseline", cpp_baseline_preroll, iterations, large_rects);

    double opt1_large = benchmark("Option 1 (LTO Wrappers)",
        [](const std::vector<Rect>& r, Rect* u, bool* o) { option1_lto_wrappers(r, u, o); },
        iterations, large_rects);

    double opt2_large = benchmark("Option 2 (Frame Context)",
        [&ctx](const std::vector<Rect>& r, Rect* u, bool* o) { option2_frame_context(r, u, o, ctx); },
        iterations, large_rects);

    std::cout << "Large batch improvements:\n";
    std::cout << "  Option 1 vs C++: " << ((cpp_large / opt1_large - 1) * 100) << "%\n";
    std::cout << "  Option 2 vs C++: " << ((cpp_large / opt2_large - 1) * 100) << "%\n\n";

    // Summary
    std::cout << "=================================================\n";
    std::cout << "Summary\n";
    std::cout << "=================================================\n\n";

    std::cout << "FFI Calls Saved (Option 2): " << ctx.GetFFICallsSaved() << "\n\n";

    std::cout << "Best approach by batch size:\n";
    std::cout << "  Small (10): " << (opt1_small < opt2_small ? "Option 1 (LTO)" : "Option 2 (Context)") << "\n";
    std::cout << "  Medium (50): " << (opt1_medium < opt2_medium ? "Option 1 (LTO)" : "Option 2 (Context)") << "\n";
    std::cout << "  Large (200): " << (opt1_large < opt2_large ? "Option 1 (LTO)" : "Option 2 (Context)") << "\n";

    return 0;
}
