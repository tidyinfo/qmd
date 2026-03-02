#!/bin/bash
# Build script for qmd-standalone

set -e

echo "=========================================="
echo "Building qmd-standalone"
echo "=========================================="

# Set environment
export AWS_LC_SYS_NO_PREFIX=1
export CFLAGS="-fno-builtin-memcmp"

# Clean if requested
if [ "$1" = "clean" ]; then
    echo "Cleaning..."
    cargo clean
fi

# Build
echo ""
echo "Building release..."
cargo build --release

# Check binary
BIN="./target/release/qmd"
if [ -f "$BIN" ]; then
    SIZE=$(du -h "$BIN" | cut -f1)
    echo ""
    echo "✅ Build successful!"
    echo "   Binary: $BIN"
    echo "   Size: $SIZE"
    
    # Check linking
    echo ""
    echo "Binary info:"
    file "$BIN"
    ldd "$BIN" 2>/dev/null | head -5 || true
else
    echo "❌ Build failed!"
    exit 1
fi
