# Makefile for standalone Rust Layer Integration Test
# This builds the test without GN/Ninja dependencies

CXX := g++
CXXFLAGS := -std=c++17 -O3 -I.
LDFLAGS := -L./target/release
LIBS := -lflutter_rust_optimized -ldl -lpthread -lstdc++

all: rust_layer_integration_test

rust_layer_integration_test: rust_layer_integration_test.cc rust_flutter_layers.h
	$(CXX) $(CXXFLAGS) -o $@ rust_layer_integration_test.cc ./target/release/libflutter_rust_optimized.a -ldl -lpthread

clean:
	rm -f rust_layer_integration_test

run: rust_layer_integration_test
	./rust_layer_integration_test

.PHONY: all clean run
