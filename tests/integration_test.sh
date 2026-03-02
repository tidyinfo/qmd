#!/bin/sh
# Integration test for qmd CLI.
# Usage: ./tests/integration_test.sh [path/to/qmd]

set -eu

QMD="${1:-./target/release/qmd}"
TEST_DIR="$(mktemp -d)"
INDEX="qmd_itest_$$"

cleanup() {
    rm -rf "$TEST_DIR"
    # Remove the test index db from cache
    rm -f "${HOME}/.cache/qmd/${INDEX}.sqlite"
    rm -f "${HOME}/.config/qmd/${INDEX}.yml"
}
trap cleanup EXIT

# ── Helper ────────────────────────────────────────────────────────────────────

ok()   { printf '\033[32mPASS\033[0m  %s\n' "$1"; }
fail() { printf '\033[31mFAIL\033[0m  %s\n' "$1"; exit 1; }

# ── Fixtures ──────────────────────────────────────────────────────────────────

mkdir -p "$TEST_DIR/notes" "$TEST_DIR/docs"

cat > "$TEST_DIR/docs/rust.md" << 'EOF'
# Rust Programming

Rust is a systems programming language focused on safety, speed, and concurrency.

## Ownership

The ownership system guarantees memory safety without garbage collection.
Each value has a single owner; ownership can be transferred or borrowed.

## Cargo

Cargo is the Rust package manager and build tool.
Use `cargo build` to compile and `cargo test` to run tests.
EOF

cat > "$TEST_DIR/docs/python.md" << 'EOF'
# Python Programming

Python is a high-level language known for readability and a large ecosystem.

## Variables

Python uses dynamic typing; variables do not need explicit type declarations.

## pip

pip is the package installer for Python.
EOF

cat > "$TEST_DIR/notes/meeting.md" << 'EOF'
# Architecture Meeting

We decided to rewrite the search backend in Rust for better performance.
The new system uses BM25 for keyword search and vector embeddings for semantic search.
EOF

# ── Tests ─────────────────────────────────────────────────────────────────────

echo "=== qmd integration test ==="
echo "Binary : $QMD"
echo "Index  : $INDEX"
echo ""

# 1. add collection (top-level shorthand)
$QMD --index "$INDEX" add "$TEST_DIR" --name testcol --mask "**/*.md" > /dev/null 2>&1 \
    && ok "add collection" || fail "add collection"

# 2. collections list (alias)
$QMD --index "$INDEX" collections 2>&1 | grep -q "testcol" \
    && ok "collections list" || fail "collections list"

# 3. collection list (sub-command group)
$QMD --index "$INDEX" collection list 2>&1 | grep -q "testcol" \
    && ok "collection list (subcommand)" || fail "collection list (subcommand)"

# 4. status
$QMD --index "$INDEX" status 2>&1 | grep -q "Documents" \
    && ok "status" || fail "status"

# 5. BM25 search — exact keyword
$QMD --index "$INDEX" search "ownership" 2>&1 | grep -qi "rust" \
    && ok "search: ownership -> rust.md" || fail "search: ownership"

# 6. BM25 search — another keyword
$QMD --index "$INDEX" search "cargo build" 2>&1 | grep -qi "rust" \
    && ok "search: cargo build -> rust.md" || fail "search: cargo build"

# 7. get by title fragment
$QMD --index "$INDEX" get "rust" 2>&1 | grep -qi "ownership" \
    && ok "get: rust -> body contains 'ownership'" || fail "get: rust"

# 8. get by path fragment
$QMD --index "$INDEX" get "meeting" 2>&1 | grep -qi "BM25" \
    && ok "get: meeting -> body contains 'BM25'" || fail "get: meeting"

# 9. get with --lines
$QMD --index "$INDEX" get "rust" --from 1 --lines 3 2>&1 | grep -qi "Rust" \
    && ok "get --from --lines" || fail "get --from --lines"

# 10. ls
$QMD --index "$INDEX" ls testcol 2>&1 | grep -q "PATH" \
    && ok "ls collection" || fail "ls collection"

$QMD --index "$INDEX" ls testcol 2>&1 | grep -q "rust.md" \
    && ok "ls lists rust.md" || fail "ls lists rust.md"

# 11. multi-get (glob)
$QMD --index "$INDEX" multi-get "**/*.md" 2>&1 | grep -qi "Rust" \
    && ok "multi-get glob" || fail "multi-get glob"

# 12. index (re-index)
$QMD --index "$INDEX" index 2>&1 | grep -q "Total:" \
    && ok "index (re-index)" || fail "index (re-index)"

# 13. update (re-index all)
$QMD --index "$INDEX" update 2>&1 | grep -q "Total:" \
    && ok "update (re-index all)" || fail "update (re-index all)"

# 14. collection rename
$QMD --index "$INDEX" collection rename testcol testcol2 > /dev/null 2>&1 \
    && ok "collection rename" || fail "collection rename"

$QMD --index "$INDEX" collections 2>&1 | grep -q "testcol2" \
    && ok "renamed collection visible" || fail "renamed collection visible"

# 15. context add / list / remove (on renamed collection)
$QMD --index "$INDEX" context add testcol2 docs "Technical documentation" > /dev/null 2>&1 \
    && ok "context add" || fail "context add"

$QMD --index "$INDEX" context list testcol2 2>&1 | grep -q "Technical documentation" \
    && ok "context list" || fail "context list"

$QMD --index "$INDEX" context remove testcol2 docs > /dev/null 2>&1 \
    && ok "context remove" || fail "context remove"

# 16. cleanup
$QMD --index "$INDEX" cleanup 2>&1 | grep -qi "Cleanup:" \
    && ok "cleanup" || fail "cleanup"

# 17. remove collection
$QMD --index "$INDEX" remove testcol2 --yes > /dev/null 2>&1 \
    && ok "remove collection" || fail "remove collection"

$QMD --index "$INDEX" collections 2>&1 | grep -vq "testcol2" \
    && ok "collection gone after remove" || fail "collection gone after remove"

echo ""
echo "=== All tests passed ==="

