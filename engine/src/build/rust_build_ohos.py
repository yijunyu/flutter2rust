#!/usr/bin/env python3
# Copyright 2024 The Flutter Authors. All rights reserved.
# Use of this source code is governed by a BSD-style license that can be
# found in the LICENSE file.

"""Build a Rust library for Flutter engine integration - OHOS cross-compilation.

This script builds a Rust crate using cargo for aarch64-unknown-linux-ohos
target and copies the output static library to the specified location.

Cross-language LTO is enabled using:
- LLVM 18.1.8 for both C++ and Rust
- Rust 1.79.0 (uses LLVM 18.1.7, compatible with 18.1.8)
- -Clinker-plugin-lto flag for Rust
- -flto=thin -fno-split-lto-unit for C++
"""

import os
import subprocess
import sys
import shutil


def main():
    if len(sys.argv) < 3:
        print("Usage: rust_build_ohos.py <rust_crate_dir> <output_lib>")
        return 1

    rust_crate_dir = sys.argv[1]
    output_lib = sys.argv[2]

    # Ensure the rust crate directory exists
    if not os.path.isdir(rust_crate_dir):
        print(f"Error: Rust crate directory not found: {rust_crate_dir}")
        return 1

    # Check if Cargo.toml exists
    cargo_toml = os.path.join(rust_crate_dir, "Cargo.toml")
    if not os.path.isfile(cargo_toml):
        print(f"Error: Cargo.toml not found in {rust_crate_dir}")
        return 1

    # Check for pre-built library (from cargo build --release --target ...)
    prebuilt = os.path.join(rust_crate_dir, "target", "aarch64-unknown-linux-ohos",
                            "release", "libflutter_rust_optimized.a")
    if os.path.isfile(prebuilt):
        print(f"Using pre-built Rust library: {prebuilt}")
        output_dir = os.path.dirname(output_lib)
        if output_dir and not os.path.exists(output_dir):
            os.makedirs(output_dir)
        shutil.copy2(prebuilt, output_lib)
        print(f"Copied to {output_lib}")
        return 0

    # Build the Rust library in release mode
    print(f"Building Rust library for OHOS (aarch64) in {rust_crate_dir}...")
    env = os.environ.copy()

    # Cross-language LTO configuration:
    # - LLVM 18.1.8 clang for C++ (via Flutter buildtools symlink)
    # - Rust 1.79.0 with LLVM 18.1.7 (compatible)
    # - Both use thin LTO with matching settings

    # Use LLVM 18.1.8's own OHOS headers/libs for compatibility
    llvm_18 = "/home/y00577373/llvm-18.1.8/clang_linux-x86_64-llvm-18.1.8-20250822"

    # OHOS SDK sysroot (for C library and system headers)
    ohos_sdk = "/home/y00577373/ohos-sdk/ohos-sdk/linux/native/native"
    ohos_sysroot = os.path.join(ohos_sdk, "sysroot")

    # Use LLVM 18.1.8's libc++ headers and libs for OHOS (compatible with the compiler)
    ohos_libcxx_include = os.path.join(llvm_18, "include", "libcxx-ohos", "include", "c++", "v1")
    ohos_libcxx_lib = os.path.join(llvm_18, "lib", "aarch64-linux-ohos")

    # Custom target JSON for cross-language LTO
    # Uses llvm-target = "aarch64-unknown-linux-ohos" to match C++ bitcode
    # Built-in Rust OHOS target uses "aarch64-unknown-linux-musl" which causes LTO mismatch
    custom_target_json = os.path.join(rust_crate_dir, "aarch64-unknown-linux-ohos.json")
    if not os.path.isfile(custom_target_json):
        print(f"Error: Custom target JSON not found: {custom_target_json}")
        return 1
    target = custom_target_json
    target_triple = "aarch64-unknown-linux-ohos"

    # nightly-2024-07-01 uses LLVM 18.1.7, compatible with LLVM 18.1.8
    # Required for -Z build-std with custom target
    rust_toolchain = "nightly-2024-07-01"

    # RUSTFLAGS for cross-language LTO
    # -Clinker-plugin-lto: Enable linker plugin LTO for cross-language optimization
    # -Cembed-bitcode=yes: Embed LLVM bitcode in object files
    # -Ctarget-cpu=cortex-a76: Optimize for Mate 60's Kirin 9000s
    rustflags = env.get("RUSTFLAGS", "")
    lto_flags = "-Clinker-plugin-lto -Cembed-bitcode=yes -Ctarget-cpu=cortex-a76"
    env["RUSTFLAGS"] = f"{rustflags} {lto_flags}".strip()

    print(f"Building Rust library for OHOS (aarch64) with cross-language LTO")
    print(f"  Target: {target_triple} (custom JSON)")
    print(f"  Rust toolchain: {rust_toolchain} (LLVM 18.1.7)")
    print(f"  C++ toolchain: LLVM 18.1.8")
    print(f"  OHOS sysroot: {ohos_sysroot}")
    print(f"  libc++ headers: {ohos_libcxx_include}")

    clang_bin = os.path.join(llvm_18, "bin")

    # Create wrapper scripts for cross-compilation (use absolute paths)
    wrapper_dir = os.path.abspath(os.path.join(rust_crate_dir, ".cargo-wrappers"))
    os.makedirs(wrapper_dir, exist_ok=True)

    # Disable sccache for cross-compilation
    env["RUSTC_WRAPPER"] = ""

    # Clang wrapper for OHOS (used by Rust build system for build.rs scripts)
    clang_wrapper = os.path.join(wrapper_dir, "aarch64-linux-ohos-clang")
    with open(clang_wrapper, "w") as f:
        f.write(f"""#!/bin/bash
exec {clang_bin}/clang \\
    --target=aarch64-linux-ohos \\
    --sysroot={ohos_sysroot} \\
    -D__MUSL__ \\
    "$@"
""")
    os.chmod(clang_wrapper, 0o755)

    # Clang++ wrapper for OHOS (used by Rust build system for C++ deps like cxx)
    clangxx_wrapper = os.path.join(wrapper_dir, "aarch64-linux-ohos-clang++")
    with open(clangxx_wrapper, "w") as f:
        f.write(f"""#!/bin/bash
exec {clang_bin}/clang++ \\
    --target=aarch64-linux-ohos \\
    --sysroot={ohos_sysroot} \\
    -D__MUSL__ \\
    -nostdinc++ \\
    -I{ohos_libcxx_include} \\
    -L{ohos_libcxx_lib} \\
    "$@"
""")
    os.chmod(clangxx_wrapper, 0o755)

    # AR wrapper (uses LLVM 18.1.8's llvm-ar for LTO compatibility)
    ar_path = os.path.join(clang_bin, "llvm-ar")

    # Set environment for cross-compilation
    env["CC"] = clang_wrapper
    env["CXX"] = clangxx_wrapper
    env["AR"] = ar_path
    env["TARGET_CC"] = clang_wrapper
    env["TARGET_CXX"] = clangxx_wrapper
    env["TARGET_AR"] = ar_path

    # Set linker for the target (use lld for LTO)
    # Use target_triple for env var name (not the JSON path)
    env[f"CARGO_TARGET_{target_triple.upper().replace('-', '_')}_LINKER"] = clang_wrapper

    print(f"  CC={env['CC']}")
    print(f"  CXX={env['CXX']}")
    print(f"  AR={env['AR']}")
    print(f"  RUSTFLAGS={env['RUSTFLAGS']}")

    try:
        # Use nightly-2024-07-01 with -Z build-std for custom target
        # This rebuilds std with the correct target triple for cross-language LTO
        result = subprocess.run(
            ["rustup", "run", rust_toolchain, "cargo", "build",
             "--profile", "release-ohos", "--target", target,
             "-Z", "build-std=core,alloc,std,panic_abort",
             "-Z", "build-std-features=panic_immediate_abort"],
            cwd=rust_crate_dir,
            env=env,
            capture_output=True,
            text=True
        )

        if result.returncode != 0:
            print(f"Cargo build failed: {result.stderr}")
            return result.returncode

        print(result.stdout)

    except FileNotFoundError as e:
        print(f"Error: {e}")
        print("rustup/cargo not found. Make sure Rust is installed.")
        return 1

    # Find the output library (release-ohos profile outputs to release-ohos directory)
    # For custom target JSON, cargo uses the target triple as the directory name
    lib_name = "libflutter_rust_optimized.a"
    cargo_output = os.path.join(rust_crate_dir, "target", target_triple, "release-ohos", lib_name)

    if not os.path.isfile(cargo_output):
        print(f"Error: Built library not found at {cargo_output}")
        # List what's in target directory for debugging
        target_dir = os.path.join(rust_crate_dir, "target")
        if os.path.isdir(target_dir):
            print(f"Contents of {target_dir}:")
            for f in os.listdir(target_dir):
                print(f"  {f}")
        return 1

    # Ensure the output directory exists
    output_dir = os.path.dirname(output_lib)
    if output_dir and not os.path.exists(output_dir):
        os.makedirs(output_dir)

    # Copy the library to the output location
    print(f"Copying {cargo_output} to {output_lib}")
    shutil.copy2(cargo_output, output_lib)

    print("Rust library built successfully for OHOS with cross-language LTO!")
    return 0


if __name__ == "__main__":
    sys.exit(main())
