# QMD — Developer & Agent Guide

This document describes the project architecture, build instructions, and known
issues for contributors and AI coding agents working on this repository.

---

## Project Overview

`qmd` is a local knowledge-base search engine written in Rust. It provides:

- **BM25 full-text search** via SQLite FTS5
- **Vector semantic search** via sqlite-vec (statically linked)
- **Hybrid search** with RRF (Reciprocal Rank Fusion) score merging
- **LLM query expansion** (local GGUF model or remote OpenAI-compatible API)
- **MCP server** for AI agent integration (JSON-RPC 2.0)

Single binary (~10 MB), no runtime `.so` dependencies beyond glibc 2.17+.

---

## Repository Structure

```
qmd-standalone/
├── Cargo.toml              # Workspace root
├── qmd/                    # Core library
│   └── src/
│       ├── lib.rs          # Public API
│       ├── store.rs        # DB layer — FTS5, vec0, structured_search
│       ├── search.rs       # Query validation, RRF, snippet extraction
│       ├── embed.rs        # Embedding engine (llama.cpp GGUF)
│       ├── generate.rs     # Generation engine for query expansion
│       ├── rerank.rs       # Cross-encoder reranker
│       ├── collections.rs  # Collection management
│       ├── chunker.rs      # Smart chunking (900-token target, 15% overlap)
│       ├── ingest.rs       # File ingestion pipeline
│       └── ...
├── qmd-cli/                # CLI binary + MCP server
│   └── src/
│       ├── main.rs         # Commands: search, vsearch, query, embed, mcp, …
│       └── mcp.rs          # MCP JSON-RPC server implementation
├── tests/
│   └── integration_test.sh # Shell-based integration tests
└── scripts/
    └── build.sh            # Build helper
```

---

## Build

### Requirements

| Component | Version | Notes |
|-----------|---------|-------|
| Rust      | 1.83+   | `rustup update stable` |
| glibc     | 2.17+   | Runtime only (CentOS 7+, Ubuntu 13.04+) |

### Standard Build

```bash
export AWS_LC_SYS_NO_PREFIX=1
export CFLAGS="-fno-builtin-memcmp"
cargo build --release
# binary: target/release/qmd
```

`AWS_LC_SYS_NO_PREFIX=1` prevents aws-lc-sys from trying to use a system
prefix; `CFLAGS=-fno-builtin-memcmp` works around a GCC optimisation that
conflicts with sqlite-vec's C code.

### Cross-compile for GLIBC 2.17 (optional)

```bash
# Requires cargo-zigbuild and Zig 0.13.0
cargo zigbuild --release --target x86_64-unknown-linux-gnu.2.17
```

---

## Quick Start

```bash
# Add a collection of markdown files
qmd collection add ~/notes --name notes --mask "**/*.md"

# Generate embeddings (run once, then incrementally)
qmd embed

# BM25 keyword search
qmd search "Rust async"

# Vector semantic search
qmd vsearch "concurrency patterns"

# Hybrid search with LLM query expansion
qmd query "how does the scheduler work"

# Start MCP server (for AI agent integration)
qmd mcp
```

---

## Architecture Notes

### sqlite-vec Static Linking

`vec0` is registered as a SQLite auto-extension before any `Connection::open`
call. See `qmd/src/store.rs` — `Store::new` / `Store::open`.

```rust
unsafe {
    let vec_init: RawAutoExtension =
        std::mem::transmute(sqlite_vec::sqlite3_vec_init as *const ());
    register_auto_extension(vec_init)?;
}
```

### Search Pipeline (`structured_search`)

1. Initial FTS5 probe (`search_fts`)
2. Query expansion via LLM (optional; falls back to `expand_simple` if no model)
3. Sub-queries: `lex` (FTS), `vec` (KNN), `hyde` (hypothetical document)
4. RRF score fusion across all result lists
5. Optional cross-encoder reranking

### Query Validation & Fallback

`validate_lex_query` / `validate_vec_query` in `qmd/src/search.rs` guard
against empty, punctuation-only, or too-short ASCII queries.

`vsearch` fallback chain:
- Short/invalid query → `cmd_search` (keyword/hybrid)
- When falling back, `min_score` is **not** forwarded (different score scale)

`search` fallback chain:
- FTS returns nothing → `structured_search` (semantic fallback)
- Punctuation-only query → skip FTS, go directly to `structured_search`

### MCP Server

Implements `tools/list` and `tools/call` over stdin/stdout JSON-RPC 2.0.
Tools exposed: `qmd_search`, `qmd_vsearch`, `qmd_get`, `qmd_collections`.

---

## Testing

```bash
# Run shell integration tests
bash tests/integration_test.sh

# Quick smoke test after build
qmd search "test" --json -n 1
qmd vsearch "test" --json -n 1
```

---

## Known Issues / Gotchas

| Issue | Cause | Fix |
|-------|-------|-----|
| `vsearch "a"` returns `[]` | min_score=0.3 forwarded to keyword path | Fixed in 63e439a |
| Large files fail to embed | llama.cpp context overflow (21 GB alloc) | Files >45k tokens skipped with warning |
| `BackendAlreadyInitialized` in logs | llama.cpp backend init called twice | Cosmetic warning only; search still works |
| `qmd embed` skips some files | Decode error on binary/minified files | Expected; those files only get FTS index |

---

## Changelog (recent)

| Commit | Change |
|--------|--------|
| `63e439a` | fix: vsearch fallback must not forward min_score=0.3 to keyword search |
| `71bd65f` | fix: vsearch falls back to cmd_search for invalid/short queries |
| `a3fca60` | fix: search falls back to semantic search on FTS miss or invalid query |
| `172a3c1` | fix: search/vsearch short query returns results instead of hard error |
| `6e2851e` | fix: allow single CJK char queries; relax ASCII min-length for FTS |
| `9039782` | fix: JSON mode returns `[]` on empty results; multi-collection search |
| `14a5e7f` | feat: align CLI interface with upstream qmd 1.0.7 |
