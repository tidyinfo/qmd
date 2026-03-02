#!/bin/bash
# Full integration test for qmd-standalone

set -e

QMD_BIN="${1:-./target/release/qmd}"
DB_PATH="/tmp/qmd_integration_test.sqlite"
TEST_DIR="/tmp/qmd_test_docs"

echo "=========================================="
echo "QMD Full Integration Test"
echo "=========================================="

# Cleanup
rm -f "$DB_PATH"
rm -rf "$TEST_DIR"
mkdir -p "$TEST_DIR"

# Create test documents
cat > "$TEST_DIR/rust.md" << 'EOF'
# Rust Programming

Rust is a systems programming language that focuses on safety and performance.

## Ownership

Rust's ownership system ensures memory safety without garbage collection.

## Borrowing

Borrowing allows references to data without taking ownership.
EOF

cat > "$TEST_DIR/python.md" << 'EOF'
# Python Programming

Python is a high-level programming language known for its simplicity.

## Variables

Python uses dynamic typing for variables.

## Functions

Define functions using the def keyword.
EOF

cat > "$TEST_DIR/js.md" << 'EOF'
# JavaScript

JavaScript is a web programming language that runs in browsers.

## Variables

Use let, const, or var to declare variables.

## Async

JavaScript supports async/await for asynchronous operations.
EOF

echo ""
echo "【1】 Testing collection add..."
echo "------------------------------------------"
$QMD_BIN --db "$DB_PATH" collection add "$TEST_DIR" --name test
echo ""

echo "【2】 Testing status..."
echo "------------------------------------------"
$QMD_BIN --db "$DB_PATH" status
echo ""

echo "【3】 Testing BM25 search..."
echo "------------------------------------------"
$QMD_BIN --db "$DB_PATH" search "ownership"
echo ""

echo "【4】 Testing embed..."
echo "------------------------------------------"
$QMD_BIN --db "$DB_PATH" embed 2>&1 | tail -5
echo ""

echo "【5】 Testing vector search..."
echo "------------------------------------------"
$QMD_BIN --db "$DB_PATH" vsearch "memory safety"
echo ""

echo "【6】 Testing get..."
echo "------------------------------------------"
$QMD_BIN --db "$DB_PATH" get "rust"
echo ""

echo "=========================================="
echo "✅ Integration Test PASSED!"
echo "=========================================="

# Cleanup
rm -f "$DB_PATH"
rm -rf "$TEST_DIR"
