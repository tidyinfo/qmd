# qmd

[![License][license-badge]][license-url]
[![Rust][rust-badge]][rust-url]

[license-badge]: https://img.shields.io/badge/license-MIT%2FApache--2.0-blue.svg
[license-url]: LICENSE-MIT
[rust-badge]: https://img.shields.io/badge/rust-edition%202024-orange.svg
[rust-url]: https://doc.rust-lang.org/edition-guide/

**Local knowledge-base search engine for markdown files — BM25 full-text search, vector semantic search, hybrid search with LLM query expansion, and an MCP server for AI agent integration.**

Single binary (~10 MB), no runtime dependencies except glibc 2.17+.

## Crates

| Crate | Description |
|-------|-------------|
| **[`qmd`](qmd/)** | Core library — indexing, BM25, vector search, hybrid search, embeddings |
| **[`qmd-cli`](qmd-cli/)** | CLI tool and MCP server |

## Quick Start

### Build from Source

```bash
git clone <repo>
cd qmd-standalone

export AWS_LC_SYS_NO_PREFIX=1
export CFLAGS="-fno-builtin-memcmp"
cargo build --release

# Binary at: ./target/release/qmd
```

Or use the provided script:

```bash
./scripts/build.sh
```

### Download Models

Before using vector search or deep search, download the required GGUF models:

```bash
qmd models setup
```

This downloads all preset models to `~/.cache/qmd/models/`:

| File | Purpose | Source |
|------|---------|--------|
| `all-MiniLM-L6-v2.Q8_0.gguf` | Embeddings | `leliuga/all-MiniLM-L6-v2-GGUF` |
| `bge-reranker-v2-m3-Q4_K_M.gguf` | Reranking | `gpustack/bge-reranker-v2-m3-GGUF` |
| `Llama-3.2-1B-Instruct-Q8_0.gguf` | Query expansion | `bartowski/Llama-3.2-1B-Instruct-GGUF` |

You can also pull a single model by filename:

```bash
qmd models pull all-MiniLM-L6-v2.Q8_0.gguf
qmd models list    # show status of all known models
qmd models clean   # remove all downloaded models
```

## CLI Reference

All commands accept `--index <name>` (default: `"index"`) to select which database to use.
The database is stored at `~/.cache/qmd/<name>.sqlite` and config at `~/.config/qmd/<name>.yml`.

### Collection Management

```bash
# Add a directory (runs initial ingestion immediately)
qmd add ./docs
qmd add ./docs --name my-docs --mask "**/*.md"

# `collection` sub-command group (same as the top-level shorthands)
qmd collection add ./docs --name my-docs
qmd collection list
qmd collection remove my-docs --yes
qmd collection rename my-docs docs          # rename in config + DB

# List all collections (alias for `collection list`)
qmd collections

# Re-index one or all collections (incremental, hash-based)
qmd index
qmd index my-docs

# Re-index all collections, optionally pulling from git first
qmd update
qmd update --pull      # git pull each collection before indexing

# Remove a collection
qmd remove my-docs
qmd remove my-docs --yes   # skip confirmation

# Remove orphaned content/vectors, delete inactive docs, vacuum DB
qmd cleanup
```

### Search

```bash
# BM25 full-text search
qmd search "rust ownership"
qmd search "query expansion" --collection my-docs --limit 5
qmd search "memory" --min-score 0.3      # filter below threshold

# BM25 + vector hybrid search with LLM query expansion
qmd search "how does borrowing work" --deep

# Vector semantic search (requires embeddings)
qmd vsearch "memory safety concepts"
qmd vsearch "indexing pipeline" --collection my-docs --limit 5

# Full hybrid search: BM25 + vector + LLM expansion + reranking
qmd query "how does Rust handle memory safety?"
qmd query "API design patterns" --collection my-docs --format json

# Output formats: cli (default), json, md, csv, files
qmd search "ownership" --format json
qmd vsearch "safety" --format md
```

### Documents

```bash
# Retrieve a document by docid, path fragment, or title
qmd get rust-ownership
qmd get "my-docs/README.md"
qmd get rust --full              # print full body (default: first 500 chars)
qmd get rust --format json

# Jump to a specific line with the :N suffix
qmd get "guide.md:42"
qmd get guide --from 10 --lines 20   # lines 10-29

# Retrieve multiple documents by glob or comma-separated list
qmd multi-get "notes/**"
qmd multi-get "*.md" --max-bytes 10000
qmd multi-get "doc1,doc2,doc3" --lines 50

# List files in a collection
qmd ls my-docs
qmd ls my-docs src/api       # narrow to a subfolder
```

### Embeddings

```bash
# Generate embeddings for un-embedded documents
qmd embed

# Re-embed everything (clear and regenerate)
qmd embed --force
```

### Context Annotations

Per-directory semantic context that is automatically injected into search results.

```bash
# Add a context description for a path prefix
qmd context add my-docs "src/api" "Public HTTP API endpoints and request/response types"

# List all context entries for a collection
qmd context list my-docs

# Remove a context entry
qmd context remove my-docs "src/api"
```

### Status

```bash
qmd status
```

Shows total document count, unembedded count, collections, and overall health.

### MCP Server

```bash
qmd serve
```

Starts a JSON-RPC 2.0 MCP server on **stdin/stdout** for integration with AI agents (Claude Desktop, Cursor, etc.). All non-protocol output goes to stderr.

Exposed tools:

| Tool | Arguments | Description |
|------|-----------|-------------|
| `qmd_search` | `query`, `limit?`, `collection?` | BM25 full-text search |
| `qmd_get_file` | `docid` | Retrieve document body by docid |
| `qmd_collections` | — | List all collections |

#### Claude Desktop Configuration

```json
{
  "mcpServers": {
    "qmd": {
      "command": "/path/to/qmd",
      "args": ["serve"],
      "env": {}
    }
  }
}
```

### Using a Named Index

```bash
# Work/personal knowledge bases in separate databases
qmd --index work add ~/work/docs
qmd --index work search "sprint planning"

qmd --index personal add ~/notes
qmd --index personal vsearch "recipe ideas"
```

## LLM Configuration

### Remote LLM (LM Studio / Ollama / OpenAI-compatible)

Set environment variables or create `~/.config/qmd/llm.toml`:

```bash
export QMD_LLM_MODE=remote
export QMD_LLM_URL=http://localhost:1234/v1
export QMD_LLM_KEY=your-api-key    # optional
export QMD_LLM_MODEL=your-model-name
```

Or via config file:

```toml
# ~/.config/qmd/llm.toml
mode = "remote"
base_url = "http://192.168.1.111:1234/v1"
api_key = ""
model = "lmstudio-community/Meta-Llama-3.1-8B-Instruct-GGUF"
```

| Env var | Config key | Default | Description |
|---------|-----------|---------|-------------|
| `QMD_LLM_MODE` | `mode` | `"local"` | `"local"` or `"remote"` |
| `QMD_LLM_URL` | `base_url` | — | Remote API base URL |
| `QMD_LLM_KEY` | `api_key` | — | API key (omit if not needed) |
| `QMD_LLM_MODEL` | `model` | `"local-model"` | Model name in requests |
| `QMD_EMBED_MODE` | `embed_mode` | same as `mode` | Embedding inference mode |
| `QMD_EMBED_URL` | `embed_url` | same as `base_url` | Embedding API base URL |

### Deep Search with Remote LLM

```bash
QMD_LLM_MODE=remote QMD_LLM_URL=http://localhost:1234/v1 \
  qmd search "how to optimize query performance" --deep
```

## Typical Workflow

```bash
# 1. Add your documents
qmd add ~/notes --mask "**/*.md"
qmd add ~/work/docs --name work

# 2. Download models (one-time)
qmd models setup

# 3. Generate embeddings
qmd embed

# 4. Search
qmd search "meeting notes"
qmd vsearch "project deadlines"
qmd query "what are the performance bottlenecks?"   # full hybrid search
qmd search "performance bottleneck" --deep          # hybrid via search flag

# 5. After adding new files, re-index
qmd update         # re-index all
qmd update --pull  # git pull + re-index
qmd embed

# 6. Housekeeping
qmd cleanup        # remove orphaned data, vacuum DB
qmd status         # check health
```

## Storage Layout

```
~/.cache/qmd/
├── index.sqlite           # default index database
├── work.sqlite            # --index work database
└── models/
    ├── all-MiniLM-L6-v2.Q8_0.gguf
    ├── bge-reranker-v2-m3-Q4_K_M.gguf
    └── Llama-3.2-1B-Instruct-Q8_0.gguf

~/.config/qmd/
├── index.yml              # collections config for default index
├── work.yml               # collections config for work index
└── llm.toml               # optional LLM configuration
```

## Architecture Notes

- **BM25**: SQLite FTS5 full-text index.
- **Vector search**: `sqlite-vec` (vec0) statically linked — no external `.so` dependencies.
- **Embeddings**: `llama.cpp` via `llama-cpp-2` crate, 384-dim GGUF models.
- **Hybrid search**: RRF (Reciprocal Rank Fusion) with K=60 merges BM25 and vector result lists.
- **Ingestion**: `ignore` crate for `.gitignore`-aware traversal, content-hash-based incremental updates.
- **TLS**: `rustls` only — no OpenSSL dependency.

## Building for Compatibility

To produce a binary compatible with older Linux systems (GLIBC 2.17+, CentOS 7+):

```bash
# Requires cargo-zigbuild and Zig 0.13.0
cargo zigbuild --release --target x86_64-unknown-linux-gnu.2.17
```

See `scripts/build.sh` for the full build configuration.

## License

Licensed under either of:

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE) or <https://www.apache.org/licenses/LICENSE-2.0>)
- MIT License ([LICENSE-MIT](LICENSE-MIT) or <https://opensource.org/licenses/MIT>)

at your option.
