//! QMD CLI — powered by the qmd library.
//!
//! All commands delegate to [`qmd::Store`], [`qmd::ingest`], and the
//! search/embed pipeline.  No raw SQL or duplicate logic lives here.

mod mcp;

use std::io::{self, BufRead, Write};
use std::path::PathBuf;

use anyhow::{Context as _, Result, bail};
use clap::{Parser, Subcommand};
use colored::Colorize as _;
use serde_json::json;

use qmd::collections::is_valid_name;
use qmd::formatter::{Format, FormatOptions, format_document, format_results};
use qmd::{Store, search};

// ──────────────────────────────────────────────────────────────────────────────
// CLI definition
// ──────────────────────────────────────────────────────────────────────────────

#[derive(Parser)]
#[command(
    name = "qmd",
    about = "Local knowledge-base search engine",
    version,
    propagate_version = true
)]
struct Cli {
    /// Index name (maps to ~/.local/share/qmd/<index>.db).
    #[arg(long, default_value = "index", global = true)]
    index: String,

    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
#[non_exhaustive]
enum Commands {
    /// Add a directory to the index and run initial ingestion.
    Add {
        /// Path to directory or file.
        path: PathBuf,
        /// Collection name (defaults to directory name).
        #[arg(long, short)]
        name: Option<String>,
        /// Glob pattern for files to include.
        #[arg(long, default_value = "**/*.md")]
        mask: String,
    },

    /// List all indexed collections.
    Collections,

    /// Remove a collection from the index.
    Remove {
        /// Collection name.
        name: String,
        /// Skip confirmation prompt.
        #[arg(long, short)]
        yes: bool,
    },

    /// Incrementally re-index one or all collections.
    Index {
        /// Collection to re-index (omit for all).
        name: Option<String>,
    },

    /// Manage per-directory context annotations.
    Context {
        #[command(subcommand)]
        cmd: ContextCommands,
    },

    /// Full-text BM25 search.
    Search {
        /// Search query.
        query: String,
        /// Limit to a specific collection.
        #[arg(long)]
        collection: Option<String>,
        /// Maximum results.
        #[arg(long, short, default_value = "10")]
        limit: usize,
        /// Output format: cli|json|md|csv|files.
        #[arg(long, default_value = "cli")]
        format: String,
        /// Use LLM query expansion + vector search (hybrid deep search).
        #[arg(long)]
        deep: bool,
    },

    /// Semantic vector search.
    Vsearch {
        /// Search query.
        query: String,
        /// Limit to a specific collection.
        #[arg(long)]
        collection: Option<String>,
        /// Maximum results.
        #[arg(long, short, default_value = "10")]
        limit: usize,
        /// Output format: cli|json|md|csv|files.
        #[arg(long, default_value = "cli")]
        format: String,
    },

    /// Generate embeddings for un-embedded documents.
    Embed {
        /// Re-embed all (even already embedded) documents.
        #[arg(long)]
        force: bool,
    },

    /// Retrieve a document by docid, path, or title.
    Get {
        /// Document identifier (docid prefix, path fragment, or title).
        docid: String,
        /// Print full body (default: first 500 chars).
        #[arg(long)]
        full: bool,
        /// Output format: cli|json|md.
        #[arg(long, default_value = "cli")]
        format: String,
    },

    /// Show index status and health.
    Status,

    /// Start the MCP (Model Context Protocol) server.
    Serve,

    /// Manage local AI model files.
    Models {
        #[command(subcommand)]
        action: ModelAction,
    },
}

#[derive(Subcommand)]
enum ContextCommands {
    /// Add a context description for a directory prefix.
    Add {
        /// Collection name.
        collection: String,
        /// Directory path prefix (relative to collection root).
        path: String,
        /// Description text.
        description: String,
    },
    /// Remove a context entry.
    Remove {
        /// Collection name.
        collection: String,
        /// Directory path prefix to remove.
        path: String,
    },
    /// List all context entries for a collection.
    List {
        /// Collection name.
        collection: String,
    },
}

#[derive(Subcommand)]
enum ModelAction {
    /// Check and download all preset models (embedding, reranker, LLM).
    Setup,
    /// List known models and their download status.
    List,
    /// Remove all downloaded model files from the cache.
    Clean,
    /// Download a single model by name.
    Pull {
        /// Model filename (e.g. `all-MiniLM-L6-v2.Q8_0.gguf`).
        name: String,
    },
}

// ──────────────────────────────────────────────────────────────────────────────
// main
// ──────────────────────────────────────────────────────────────────────────────

fn main() {
    if let Err(e) = run() {
        eprintln!("{} {e:#}", "error:".red().bold());
        std::process::exit(1);
    }
}

fn run() -> Result<()> {
    let cli = Cli::parse();

    // `models` does not need a Store — handle it before Store init.
    if let Commands::Models { action } = cli.command {
        return tokio::runtime::Runtime::new()?.block_on(cmd_models(action));
    }

    let store = Store::with_index(&cli.index)
        .with_context(|| format!("failed to open index '{}'", cli.index))?;

    match cli.command {
        Commands::Add { path, name, mask } => cmd_add(&store, path, name, mask),
        Commands::Collections => cmd_collections(&store),
        Commands::Remove { name, yes } => cmd_remove(&store, name, yes),
        Commands::Index { name } => cmd_index(&store, name),
        Commands::Context { cmd } => cmd_context(&store, cmd),
        Commands::Search {
            query,
            collection,
            limit,
            format,
            deep,
        } => cmd_search(&store, query, collection, limit, format, deep),
        Commands::Vsearch {
            query,
            collection,
            limit,
            format,
        } => cmd_vsearch(&store, query, collection, limit, format),
        Commands::Embed { force } => cmd_embed(&store, force),
        Commands::Get {
            docid,
            full,
            format,
        } => cmd_get(&store, docid, full, format),
        Commands::Status => cmd_status(&store),
        Commands::Serve => cmd_serve(&store),
        // Already handled above — unreachable.
        Commands::Models { .. } => unreachable!(),
    }
}

// ──────────────────────────────────────────────────────────────────────────────
// Command implementations
// ──────────────────────────────────────────────────────────────────────────────

/// `qmd add <path> [--name <name>] [--mask <glob>]`
fn cmd_add(store: &Store, path: PathBuf, name: Option<String>, mask: String) -> Result<()> {
    let abs = path
        .canonicalize()
        .with_context(|| format!("path not found: {}", path.display()))?;

    let collection = name.unwrap_or_else(|| {
        abs.file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("default")
            .to_string()
    });

    if !is_valid_name(&collection) {
        bail!("invalid collection name '{collection}' (use letters, digits, - or _)");
    }

    // Register in YAML config.
    store
        .config()
        .add(&collection, &abs.to_string_lossy(), &mask)?;

    eprintln!(
        "{} '{}' → {}  ({})",
        "Adding".green().bold(),
        collection,
        abs.display(),
        mask
    );

    // Run initial ingestion.
    let (added, updated, removed) = qmd::ingest::ingest_collection(store, &collection, &abs, &mask)
        .with_context(|| format!("ingestion failed for '{collection}'"))?;

    println!(
        "{} {} added  {} updated  {} removed",
        "Done.".green().bold(),
        added,
        updated,
        removed
    );
    Ok(())
}

/// `qmd collections`
fn cmd_collections(store: &Store) -> Result<()> {
    let cols = store.list_collections()?;
    if cols.is_empty() {
        println!("No collections. Use `qmd add <path>` to add one.");
        return Ok(());
    }
    println!(
        "{:<20} {:<8} {}",
        "NAME".bold(),
        "DOCS".bold(),
        "LAST MODIFIED".bold()
    );
    for c in &cols {
        println!(
            "{:<20} {:<8} {}",
            c.name,
            c.active_count,
            c.last_modified.as_deref().unwrap_or("never")
        );
    }
    Ok(())
}

/// `qmd remove <name> [--yes]`
fn cmd_remove(store: &Store, name: String, yes: bool) -> Result<()> {
    if !yes {
        eprint!("Remove collection '{name}'? This cannot be undone. [y/N] ");
        let mut line = String::new();
        io::stdin().read_line(&mut line)?;
        if !matches!(line.trim().to_lowercase().as_str(), "y" | "yes") {
            println!("Aborted.");
            return Ok(());
        }
    }

    let (docs, content) = store.remove_collection_documents(&name)?;
    store.config().remove(&name)?;
    println!("Removed collection '{name}': {docs} documents, {content} content entries.");
    Ok(())
}

/// `qmd index [name]`
fn cmd_index(store: &Store, name: Option<String>) -> Result<()> {
    let collections = match name {
        Some(ref n) => {
            let cfg = store
                .config()
                .get(n)?
                .with_context(|| format!("collection '{n}' not found"))?;
            vec![(n.clone(), cfg)]
        }
        None => store.config().list()?.into_iter().collect::<Vec<_>>(),
    };

    if collections.is_empty() {
        println!("No collections to index.");
        return Ok(());
    }

    let mut total_added = 0;
    let mut total_updated = 0;
    let mut total_removed = 0;

    for (coll_name, cfg) in collections {
        let root = std::path::Path::new(&cfg.path);
        eprint!("Indexing '{coll_name}'… ");
        match qmd::ingest::ingest_collection(store, &coll_name, root, &cfg.pattern) {
            Ok((a, u, r)) => {
                println!("+{a} ~{u} -{r}");
                total_added += a;
                total_updated += u;
                total_removed += r;
            }
            Err(e) => eprintln!("{} {e}", "error:".red()),
        }
    }

    // Cleanup orphans.
    let _ = store.cleanup_orphaned_content();
    let _ = store.cleanup_orphaned_vectors();

    println!(
        "{} +{total_added} ~{total_updated} -{total_removed}",
        "Total:".bold()
    );
    Ok(())
}

/// `qmd context add|remove|list`
fn cmd_context(store: &Store, cmd: ContextCommands) -> Result<()> {
    let cfg = store.config();
    match cmd {
        ContextCommands::Add {
            collection,
            path,
            description,
        } => {
            let ok = cfg.add_context(&collection, &path, &description)?;
            if ok {
                println!("Context added for '{collection}/{path}'.");
            } else {
                bail!("collection '{collection}' not found");
            }
        }
        ContextCommands::Remove { collection, path } => {
            let ok = cfg.remove_context(&collection, &path)?;
            if ok {
                println!("Context removed.");
            } else {
                println!("No context entry found.");
            }
        }
        ContextCommands::List { collection } => {
            let coll = cfg
                .get(&collection)?
                .with_context(|| format!("collection '{collection}' not found"))?;
            match coll.context {
                Some(ref map) if !map.is_empty() => {
                    for (prefix, text) in map {
                        println!("{prefix}: {text}");
                    }
                }
                _ => println!("No context entries for '{collection}'."),
            }
        }
    }
    Ok(())
}

/// `qmd search <query> [--deep]`
fn cmd_search(
    store: &Store,
    query: String,
    collection: Option<String>,
    limit: usize,
    format: String,
    deep: bool,
) -> Result<()> {
    if let Some(reason) = search::validate_lex_query(&query) {
        bail!("{reason}");
    }

    let results = if deep {
        // ── Deep / hybrid search path ────────────────────────────────────────
        // Load embedding engine (required for vector sub-queries).
        let mut embed = qmd::embed::EmbeddingEngine::load_default()
            .with_context(|| "embedding model not found — run `qmd models setup` to download it")?;

        // Build a QueryExpander from LlmConfig (local or remote).
        let llm_cfg = qmd::config::LlmConfig::load();

        // Box<dyn QueryExpander> so we can use either backend.
        let expander: Option<Box<dyn qmd::QueryExpander>> = if llm_cfg.is_remote() {
            // Remote mode: use RemoteDriver.
            let base_url = llm_cfg.base_url.as_deref().with_context(
                || "QMD_LLM_URL or llm.toml base_url is required for remote LLM mode",
            )?;
            let driver = qmd::RemoteDriver::new(
                base_url.to_string(),
                llm_cfg.api_key.clone(),
                llm_cfg.model.clone(),
            )
            .with_context(|| "failed to create remote LLM driver")?;
            eprintln!("Deep search via remote LLM at {base_url}…");
            Some(Box::new(driver))
        } else if qmd::generate::GenerationEngine::is_available() {
            // Local mode: load GGUF generation model.
            eprintln!("Deep search via local LLM…");
            match qmd::generate::GenerationEngine::load_default() {
                Ok(engine) => Some(Box::new(engine)),
                Err(e) => {
                    eprintln!(
                        "warning: could not load local LLM ({e}), falling back to simple search"
                    );
                    None
                }
            }
        } else {
            eprintln!(
                "note: local LLM model not found (run `qmd models setup` to enable deep search); \
                 falling back to simple hybrid search"
            );
            None
        };

        store.structured_search(
            &query,
            limit,
            collection.as_deref(),
            &mut embed,
            expander.as_deref(),
            None, // reranker not wired in plain CLI for now
        )?
    } else {
        // ── Standard BM25 path ───────────────────────────────────────────────
        store.search_fts(&query, limit, collection.as_deref())?
    };

    if results.is_empty() {
        println!("No results.");
        return Ok(());
    }

    let fmt = Format::parse(&format).unwrap_or(Format::Cli);
    let mut opts = FormatOptions::default();
    opts.query = query.clone();
    print!("{}", format_results(&results, fmt, &opts));
    Ok(())
}

/// `qmd vsearch <query>`
fn cmd_vsearch(
    store: &Store,
    query: String,
    collection: Option<String>,
    limit: usize,
    format: String,
) -> Result<()> {
    if let Some(reason) = search::validate_vec_query(&query) {
        bail!("{reason}");
    }

    let mut engine = qmd::embed::EmbeddingEngine::load_default()
        .with_context(|| "embedding model not found — run `qmd models setup` to download it")?;

    let emb = engine.embed_query(&query)?;
    let results = store.search_vec(&emb, limit, collection.as_deref())?;

    if results.is_empty() {
        println!("No results.");
        return Ok(());
    }

    let fmt = Format::parse(&format).unwrap_or(Format::Cli);
    let mut opts = FormatOptions::default();
    opts.query = query.clone();
    print!("{}", format_results(&results, fmt, &opts));
    Ok(())
}

/// `qmd embed [--force]`
fn cmd_embed(store: &Store, force: bool) -> Result<()> {
    if force {
        let cleared = store.clear_embeddings()?;
        eprintln!("Cleared {cleared} embeddings.");
    }

    let docs = store.unembedded_docs()?;
    if docs.is_empty() {
        println!("All documents already have embeddings.");
        return Ok(());
    }

    eprintln!("Loading embedding model…");
    let mut engine = qmd::embed::EmbeddingEngine::load_default().with_context(|| {
        "embedding model not found.\n\
         Run `qmd models setup` to download the required models, then retry."
    })?;

    let model_name = qmd::model::EMBED.filename;
    let now = humantime::format_rfc3339_seconds(std::time::SystemTime::now()).to_string();

    let total = docs.len();
    for (i, doc) in docs.iter().enumerate() {
        eprint!("\r  [{}/{}] {}", i + 1, total, &doc.path);
        let _ = io::stderr().flush();

        match engine.embed_document(&doc.body, None) {
            Ok(emb) => {
                let dims = emb.len();
                store.ensure_vector_table(dims)?;
                store.insert_embedding(&doc.hash, 0, 0, &emb, model_name, &now)?;
            }
            Err(e) => eprintln!("\n  warning: embed failed for {}: {e}", doc.path),
        }
    }
    eprintln!("\nDone. Embedded {total} documents.");
    Ok(())
}

/// `qmd get <docid>`
fn cmd_get(store: &Store, docid: String, full: bool, format: String) -> Result<()> {
    // Try docid (hash prefix) first.
    let located = store.find_document_by_docid(&docid)?;

    let (collection, path) = if let Some(pair) = located {
        pair
    } else {
        // Fall back to fuzzy path/title match.
        let hits = store.find_similar_files(&docid, 1)?;
        hits.into_iter()
            .next()
            .map(|h| {
                // h.display is "qmd://collection/path"
                let virtual_path = h.display.trim_start_matches("qmd://");
                let parts: Vec<&str> = virtual_path.splitn(2, '/').collect();
                if parts.len() == 2 {
                    (parts[0].to_string(), parts[1].to_string())
                } else {
                    ("".to_string(), h.path)
                }
            })
            .with_context(|| format!("no document matching '{docid}'"))?
    };

    let doc = store
        .get_document(&collection, &path)?
        .with_context(|| format!("document not found: {collection}/{path}"))?;

    let fmt = Format::parse(&format).unwrap_or(Format::Cli);
    let mut opts = FormatOptions::default();
    opts.full = full;
    print!("{}", format_document(&doc, fmt, &opts));
    Ok(())
}

/// `qmd status`
fn cmd_status(store: &Store) -> Result<()> {
    let stats = store.stats()?;
    let health = if stats.is_healthy() {
        "healthy".green().to_string()
    } else {
        "needs attention".yellow().to_string()
    };

    println!("{} {health}", "Status:".bold());
    println!("  Documents  : {}", stats.total_docs);
    println!(
        "  Unembedded : {}",
        if stats.needs_embedding > 0 {
            stats.needs_embedding.to_string().yellow().to_string()
        } else {
            "0".to_string()
        }
    );
    println!(
        "  Vectors DB : {}",
        if stats.has_vectors { "yes" } else { "no" }
    );
    if let Some(days) = stats.days_stale {
        println!("  Stale days : {days}");
    }

    if !stats.collections.is_empty() {
        println!(
            "\n  {:<20} {:<6} {}",
            "Collection".bold(),
            "Docs".bold(),
            "Pattern".bold()
        );
        for c in &stats.collections {
            println!("  {:<20} {:<6} {}", c.name, c.active_count, c.glob_pattern);
        }
    }
    Ok(())
}

// ──────────────────────────────────────────────────────────────────────────────
// MCP server (stdio JSON-RPC 2.0)
// ──────────────────────────────────────────────────────────────────────────────

/// `qmd serve` — MCP stdio server.
///
/// All non-protocol output MUST go to stderr so as not to corrupt the
/// JSON-RPC stream.
fn cmd_serve(store: &Store) -> Result<()> {
    use mcp::{McpRequest, McpResponse, server_info, tools_list};

    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut out = stdout.lock();

    // Send server capabilities on startup.
    writeln!(out, "{}", serde_json::to_string(&server_info())?)?;
    out.flush()?;

    for line in stdin.lock().lines() {
        let line = match line {
            Ok(l) => l,
            Err(_) => break,
        };
        if line.trim().is_empty() {
            continue;
        }

        let req: McpRequest = match serde_json::from_str(&line) {
            Ok(r) => r,
            Err(e) => {
                let resp = McpResponse::error(None, -32700, format!("Parse error: {e}"));
                writeln!(out, "{}", serde_json::to_string(&resp)?)?;
                out.flush()?;
                continue;
            }
        };

        let resp = handle_mcp_request(store, req);
        writeln!(out, "{}", serde_json::to_string(&resp)?)?;
        out.flush()?;
    }
    Ok(())
}

fn handle_mcp_request(store: &Store, req: mcp::McpRequest) -> mcp::McpResponse {
    use mcp::{McpResponse, tools_list};

    match req.method.as_str() {
        "tools/list" => tools_list(),

        "tools/call" => {
            let Some(ref params) = req.params else {
                return McpResponse::error(req.id, -32600, "Missing params".to_string());
            };
            let tool_name = params.get("name").and_then(|v| v.as_str()).unwrap_or("");
            let args = params.get("arguments");

            match tool_name {
                "qmd_search" => {
                    let query = args
                        .and_then(|a| a.get("query"))
                        .and_then(|q| q.as_str())
                        .unwrap_or("");
                    let limit = args
                        .and_then(|a| a.get("limit"))
                        .and_then(|l| l.as_u64())
                        .unwrap_or(10) as usize;
                    let collection = args
                        .and_then(|a| a.get("collection"))
                        .and_then(|c| c.as_str());

                    match store.search_fts(query, limit, collection) {
                        Ok(results) => {
                            let items: Vec<_> = results
                                .iter()
                                .map(|r| {
                                    json!({
                                        "docid": r.doc.docid(),
                                        "file": r.doc.display_path(),
                                        "title": r.doc.title,
                                        "score": r.doc.body_len,
                                        "context": r.doc.context,
                                    })
                                })
                                .collect();
                            McpResponse::success(
                                req.id,
                                json!({
                                    "content": [{
                                        "type": "text",
                                        "text": serde_json::to_string_pretty(&items)
                                            .unwrap_or_default()
                                    }]
                                }),
                            )
                        }
                        Err(e) => McpResponse::error(req.id, -32603, e.to_string()),
                    }
                }

                "qmd_get_file" => {
                    let docid = args
                        .and_then(|a| a.get("docid"))
                        .and_then(|d| d.as_str())
                        .unwrap_or("");

                    let located = store.find_document_by_docid(docid).ok().flatten();
                    let result = located
                        .and_then(|(coll, path)| store.get_document(&coll, &path).ok().flatten());

                    match result {
                        Some(doc) => McpResponse::success(
                            req.id,
                            json!({
                                "content": [{
                                    "type": "text",
                                    "text": doc.body.as_deref().unwrap_or("")
                                }],
                                "file": doc.display_path(),
                                "title": doc.title,
                            }),
                        ),
                        None => McpResponse::error(
                            req.id,
                            -32602,
                            format!("Document not found: {docid}"),
                        ),
                    }
                }

                "qmd_collections" => match store.list_collections() {
                    Ok(cols) => {
                        let items: Vec<_> = cols
                            .iter()
                            .map(|c| {
                                json!({
                                    "name": c.name,
                                    "path": c.pwd,
                                    "docs": c.active_count,
                                    "last_modified": c.last_modified,
                                })
                            })
                            .collect();
                        McpResponse::success(req.id, json!({ "collections": items }))
                    }
                    Err(e) => McpResponse::error(req.id, -32603, e.to_string()),
                },

                _ => McpResponse::error(req.id, -32601, format!("Unknown tool: {tool_name}")),
            }
        }

        _ => McpResponse::error(req.id, -32601, format!("Unknown method: {}", req.method)),
    }
}

// ──────────────────────────────────────────────────────────────────────────────
// `qmd models` — model management
// ──────────────────────────────────────────────────────────────────────────────

async fn cmd_models(action: ModelAction) -> Result<()> {
    use qmd::ModelManager;

    let manager = ModelManager::new()?;

    match action {
        ModelAction::Setup => {
            println!("Checking models in {}…", manager.models_dir().display());
            let models = manager.list_models();
            let mut any_downloaded = false;

            for (name, repo, exists) in &models {
                if *exists {
                    println!("  ok   {name}");
                } else {
                    println!("  dl   {name}  ({repo})");
                    manager.download_model(name).await?;
                    any_downloaded = true;
                    println!("  done {name}");
                }
            }

            if any_downloaded {
                println!("All models ready.");
            } else {
                println!("All models already present.");
            }
        }

        ModelAction::List => {
            let models = manager.list_models();
            println!("{:<45} {:<8} REPO", "FILE", "STATUS");
            println!("{}", "-".repeat(80));
            for (name, repo, exists) in models {
                let status = if exists { "ok" } else { "missing" };
                println!("{name:<45} {status:<8} {repo}");
            }
        }

        ModelAction::Clean => {
            let count = manager.clean()?;
            if count == 0 {
                println!("No models to remove.");
            } else {
                println!("Removed {count} model file(s).");
            }
        }

        ModelAction::Pull { name } => {
            println!("Downloading {name}…");
            let path = manager.download_model(&name).await?;
            println!("Saved to {}", path.display());
        }
    }

    Ok(())
}
