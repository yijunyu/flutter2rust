#!/usr/bin/env python3
# Copyright 2024 The Flutter Authors. All rights reserved.
# Use of this source code is governed by a BSD-style license that can be
# found in the LICENSE file.

"""Build a Rust library for Flutter engine integration.

This script builds a Rust crate using cargo and copies the output
static library to the specified location.
"""

import os
import subprocess
import sys
import shutil


def main():
    if len(sys.argv) < 3:
        print("Usage: rust_build.py <rust_crate_dir> <output_lib>")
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

    # Build the Rust library in release mode
    print(f"Building Rust library in {rust_crate_dir}...")
    env = os.environ.copy()

    # Enable cross-language LTO for optimal FFI performance
    # This allows LLVM to inline Rust functions into C++ code, eliminating FFI overhead
    rustflags = env.get("RUSTFLAGS", "")
    lto_flags = "-Clinker-plugin-lto -Cembed-bitcode=yes"

    env["RUSTFLAGS"] = f"{rustflags} {lto_flags}".strip()

    # Ensure Rust uses Flutter's Clang toolchain (LLVM 21) for LTO compatibility
    # This is critical - system clang (LLVM 14) doesn't support opaque pointers
    # rust_build.py is at: engine/src/build/rust_build.py
    # We need to go up 1 level to get to engine/src, then into flutter/
    src_root = os.path.abspath(os.path.join(os.path.dirname(__file__), ".."))
    clang_bin = os.path.join(src_root, "flutter", "buildtools", "linux-x64", "clang", "bin")

    if "CC" not in env:
        env["CC"] = os.path.join(clang_bin, "clang")
    if "CXX" not in env:
        env["CXX"] = os.path.join(clang_bin, "clang++")
    if "AR" not in env:
        env["AR"] = os.path.join(clang_bin, "llvm-ar")

    print(f"Building with cross-language LTO enabled")
    print(f"  CC={env['CC']}")
    print(f"  CXX={env['CXX']}")
    print(f"  AR={env['AR']}")
    print(f"  RUSTFLAGS={env['RUSTFLAGS']}")

    try:
        result = subprocess.run(
            ["cargo", "build", "--release"],
            cwd=rust_crate_dir,
            env=env,
            capture_output=True,
            text=True
        )

        if result.returncode != 0:
            print(f"Cargo build failed: {result.stderr}")
            return result.returncode

        print(result.stdout)

    except FileNotFoundError:
        print("Error: cargo not found in PATH. Please install Rust.")
        return 1

    # Find the output library
    # By default, cargo puts release builds in target/release/
    lib_name = "libflutter_rust_optimized.a"
    cargo_output = os.path.join(rust_crate_dir, "target", "release", lib_name)

    if not os.path.isfile(cargo_output):
        print(f"Error: Built library not found at {cargo_output}")
        # List what's in target/release for debugging
        target_release = os.path.join(rust_crate_dir, "target", "release")
        if os.path.isdir(target_release):
            print(f"Contents of {target_release}:")
            for f in os.listdir(target_release):
                print(f"  {f}")
        return 1

    # Ensure the output directory exists
    output_dir = os.path.dirname(output_lib)
    if output_dir and not os.path.exists(output_dir):
        os.makedirs(output_dir)

    # Copy the library to the output location
    print(f"Copying {cargo_output} to {output_lib}")
    shutil.copy2(cargo_output, output_lib)

    print("Rust library built successfully!")
    return 0


if __name__ == "__main__":
    sys.exit(main())
