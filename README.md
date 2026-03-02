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
| `embeddinggemma-300M-Q8_0.gguf` | Embeddings | `ggml-org/embeddinggemma-300M-GGUF` |
| `qwen3-reranker-0.6b-q8_0.gguf` | Reranking | `ggml-org/Qwen3-Reranker-0.6B-Q8_0-GGUF` |
| `qmd-query-expansion-1.7B-q4_k_m.gguf` | Query expansion | `tobil/qmd-query-expansion-1.7B-gguf` |

You can also pull a single model by filename:

```bash
qmd models pull embeddinggemma-300M-Q8_0.gguf
qmd models list    # show status of all known models
qmd models clean   # remove all downloaded models
```

## CLI Reference

All commands accept `--index <name>` (default: `"index"`) to select which database to use.
The database is stored at `~/.cache/qmd/<name>.sqlite` and config at `~/.config/qmd/<name>.yml`.

### Collection Management

```bash
# Add a directory (runs initial ingestion immediately)
qmd add                                  # default: current directory
qmd add ./docs
qmd add ./docs --name my-docs --mask "**/*.md"

# `collection` sub-command group
qmd collection add ./docs --name my-docs
qmd collection list
qmd collection remove my-docs            # aliases: collection rm
qmd collection rename my-docs docs       # aliases: collection mv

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
qmd search "query expansion" -c my-docs -n 5       # -c for collection, -n for result count
qmd search "memory" --min-score 0.3                # filter below threshold

# Filter by multiple collections
qmd search "api" -c notes -c docs

# BM25 + vector hybrid search with LLM query expansion
qmd search "how does borrowing work" --deep

# Vector semantic search (requires embeddings, default min-score: 0.3)
qmd vsearch "memory safety concepts"
qmd vsearch "indexing pipeline" -c my-docs -n 5

# Full hybrid search: BM25 + vector + LLM expansion + reranking
qmd query "how does Rust handle memory safety?"
qmd query "API design patterns" -c my-docs --json

# Output format flags (mutually exclusive, default: cli)
qmd search "ownership" --json
qmd search "ownership" --md
qmd search "ownership" --csv
qmd search "ownership" --xml
qmd search "ownership" --files   # paths only (docid,score,filepath,context)

# Common flags for all search commands
qmd search "rust" --all          # no result limit (equivalent to very large -n)
qmd search "rust" --full         # include full document body in results
qmd search "rust" --line-numbers # add line numbers to content
```

### Documents

```bash
# Retrieve a document by docid, path fragment, or title
qmd get rust-ownership
qmd get "my-docs/README.md"
qmd get rust --full              # print full body (default: first 500 chars)
qmd get rust --json
qmd get rust --line-numbers      # add line numbers

# Jump to a specific line with the :N suffix, or use flags
qmd get "guide.md:42"
qmd get guide --from 10 -l 20   # lines 10–29 (-l = max lines)

# Retrieve multiple documents by glob or comma-separated list
qmd multi-get "notes/**"
qmd multi-get "*.md" --max-bytes 10000   # default max-bytes: 10240
qmd multi-get "doc1,doc2,doc3" -l 50

# List files in a collection or subfolder
qmd ls                           # list all collections (no arg)
qmd ls my-docs
qmd ls my-docs/src/api           # narrow to a subfolder
qmd ls qmd://my-docs/src/api     # qmd:// URI syntax also accepted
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
# Add a context description for a path (path optional — defaults to cwd)
qmd context add "Public HTTP API endpoints"                     # uses cwd
qmd context add src/api "Public HTTP API endpoints"             # explicit path

# List ALL context entries (across all collections)
qmd context list

# Remove a context entry (aliases: context rm)
qmd context remove src/api
qmd context rm src/api

# Check for directories that are missing context entries
qmd context check
```

### Status

```bash
qmd status
```

Shows total document count, unembedded count, collections, and overall health.

### MCP Server

```bash
# Start MCP server (stdio transport — default)
qmd mcp
qmd serve            # alias

# Start MCP server with HTTP transport
qmd mcp --http --port 8181
qmd mcp --http --daemon   # background daemon

# Stop the background daemon
qmd mcp stop

# Download AI models (alias for `models setup`)
qmd pull
qmd pull --refresh   # force re-download even if cached
```

Starts a JSON-RPC 2.0 MCP server on **stdin/stdout** for integration with AI agents (Claude Desktop, Cursor, etc.). All non-protocol output goes to stderr.

Exposed tools:

| Tool | Arguments | Description |
|------|-----------|-------------|
| `qmd_search` | `query`, `limit?`, `collection?` | BM25 full-text search |
| `qmd_get` | `docid` | Retrieve document body by docid |
| `qmd_collections` | — | List all collections |
| `qmd_status` | — | Index health and statistics |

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
