//! QMD CLI - Minimal working implementation

mod mcp;

use anyhow::Result;
use clap::{Parser, Subcommand};
use rusqlite::OptionalExtension;
use serde_json::json;
use std::fs;
use std::io::{self, BufRead, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

const MODEL_NAME: &str = "all-MiniLM-L6-v2.Q8_0.gguf";
const HF_REPO: &str = "leliuga/all-MiniLM-L6-v2-GGUF";

#[derive(Parser)]
#[command(name = "qmd")]
#[command(about = "Local search engine")]
struct Cli {
    #[arg(long, default_value = "/tmp/qmd_index.sqlite")]
    db: PathBuf,
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    Collection {
        #[command(subcommand)]
        cmd: CollectionCommands,
    },
    Embed,
    Search {
        query: String,
        #[arg(long)]
        json: bool,
        #[arg(long, default_value = "10")]
        limit: usize,
    },
    Vsearch {
        query: String,
        #[arg(long)]
        json: bool,
        #[arg(long, default_value = "10")]
        limit: usize,
    },
    Get {
        docid: String,
        #[arg(long)]
        full: bool,
    },
    Status,
    Update,
    Mcp,
}

#[derive(Subcommand)]
enum CollectionCommands {
    Add {
        path: PathBuf,
        #[arg(long)]
        name: String,
        #[arg(long, default_value = "**/*.md")]
        mask: String,
    },
    List,
    Remove {
        name: String,
    },
}

fn open_db(db_path: &PathBuf) -> Result<rusqlite::Connection> {
    unsafe {
        use rusqlite::auto_extension::register_auto_extension;
        let vec_init: rusqlite::auto_extension::RawAutoExtension =
            std::mem::transmute(sqlite_vec::sqlite3_vec_init as *const ());
        register_auto_extension(vec_init)?;
    }
    let conn = rusqlite::Connection::open(db_path)?;
    verify_vector_support(&conn)?;
    conn.execute("CREATE TABLE IF NOT EXISTS collections (id INTEGER PRIMARY KEY, name TEXT UNIQUE, path TEXT, mask TEXT)", [])?;
    conn.execute("CREATE VIRTUAL TABLE IF NOT EXISTS doc_embeddings USING vec0(doc_id INTEGER PRIMARY KEY, embedding FLOAT[384])", [])?;
    conn.execute("CREATE TABLE IF NOT EXISTS documents (id INTEGER PRIMARY KEY, collection TEXT, path TEXT UNIQUE, title TEXT, content TEXT, hash TEXT, mtime REAL)", [])?;
    conn.execute("CREATE VIRTUAL TABLE IF NOT EXISTS documents_fts USING fts5(collection, path, title, content)", [])?;
    conn.execute("CREATE TRIGGER IF NOT EXISTS documents_ai AFTER INSERT ON documents BEGIN INSERT INTO documents_fts(rowid, collection, path, title, content) VALUES(new.id, new.collection, new.path, new.title, new.content); END", [])?;
    conn.execute("CREATE TRIGGER IF NOT EXISTS documents_ad AFTER DELETE ON documents BEGIN DELETE FROM documents_fts WHERE rowid = old.id; END", [])?;
    conn.execute("CREATE TRIGGER IF NOT EXISTS documents_au AFTER UPDATE ON documents BEGIN DELETE FROM documents_fts WHERE rowid = old.id; INSERT INTO documents_fts(rowid, collection, path, title, content) VALUES(new.id, new.collection, new.path, new.title, new.content); END", [])?;
    Ok(conn)
}

fn verify_vector_support(conn: &rusqlite::Connection) -> Result<()> {
    let version: String = conn.query_row("SELECT vec_version()", [], |row| row.get(0))?;
    println!("✓ sqlite-vec version: {}", version);
    Ok(())
}

fn sha256_hash(content: &str) -> String {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    hasher.update(content.as_bytes());
    format!("{:x}", hasher.finalize())
}
fn get_file_mtime(path: &Path) -> Result<f64> {
    Ok(fs::metadata(path)?
        .modified()?
        .duration_since(UNIX_EPOCH)?
        .as_secs_f64())
}

fn download_model() -> Result<PathBuf> {
    let cache_dir = dirs::cache_dir()
        .ok_or_else(|| anyhow::anyhow!("no cache"))?
        .join("qmd");
    fs::create_dir_all(&cache_dir)?;
    let model_path = cache_dir.join(MODEL_NAME);
    if model_path.exists() {
        return Ok(model_path);
    }
    println!("下载模型: {}", MODEL_NAME);
    let urls = vec![
        format!(
            "https://hf-mirror.com/{}/resolve/main/{}",
            HF_REPO, MODEL_NAME
        ),
        format!(
            "https://huggingface.co/{}/resolve/main/{}",
            HF_REPO, MODEL_NAME
        ),
    ];
    let client = reqwest::blocking::Client::builder()
        .timeout(std::time::Duration::from_secs(30))
        .build()?;
    let mut resp = None;
    for url in &urls {
        println!("尝试: {}", url);
        if let Ok(r) = client.get(url).send() {
            if r.status().is_success() {
                resp = Some(r);
                break;
            }
        }
    }
    let mut resp = resp.ok_or_else(|| anyhow::anyhow!("download failed"))?;
    let total = resp.content_length().unwrap_or(0);
    let pb = indicatif::ProgressBar::new(total);
    pb.set_style(
        indicatif::ProgressStyle::default_bar()
            .template("{bar} {bytes}/{total_bytes}")
            .unwrap()
            .progress_chars("#-"),
    );
    let mut file = fs::File::create(&model_path)?;
    let mut buf = [0u8; 8192];
    while let Ok(chunk) = resp.read(&mut buf) {
        if chunk == 0 {
            break;
        }
        file.write_all(&buf[..chunk])?;
        pb.inc(chunk as u64);
    }
    pb.finish();
    Ok(model_path)
}

fn load_model() -> Result<llama_cpp_2::llama_backend::LlamaBackend> {
    use llama_cpp_2::{
        llama_backend::LlamaBackend,
        model::{LlamaModel, params::LlamaModelParams},
    };
    let backend = LlamaBackend::init()?;
    let cache_dir = dirs::cache_dir()
        .unwrap_or_else(|| PathBuf::from("/tmp"))
        .join("qmd");
    let model_path = cache_dir.join(MODEL_NAME);
    if !model_path.exists() {
        download_model()?;
    }
    let _model = LlamaModel::load_from_file(&backend, &model_path, &LlamaModelParams::default())?;
    Ok(backend)
}

fn embed_text(backend: &llama_cpp_2::llama_backend::LlamaBackend, text: &str) -> Result<Vec<f32>> {
    use llama_cpp_2::{
        context::params::LlamaContextParams,
        llama_batch::LlamaBatch,
        model::{AddBos, LlamaModel, params::LlamaModelParams},
    };
    let model_path = dirs::cache_dir()
        .unwrap_or_else(|| PathBuf::from("/tmp"))
        .join("qmd")
        .join(MODEL_NAME);
    let model = LlamaModel::load_from_file(backend, &model_path, &LlamaModelParams::default())?;
    let mut ctx = model.new_context(
        backend,
        LlamaContextParams::default()
            .with_embeddings(true)
            .with_n_ctx(std::num::NonZero::new(512)),
    )?;
    let tokens = model.str_to_token(text, AddBos::Always)?;
    if tokens.is_empty() {
        return Err(anyhow::anyhow!("empty"));
    }
    let mut batch = LlamaBatch::new(tokens.len(), 1);
    for (i, &t) in tokens.iter().enumerate() {
        batch.add(t, i as i32, &[0], i == tokens.len() - 1)?;
    }
    ctx.decode(&mut batch)?;
    Ok(ctx.embeddings_seq_ith(0)?.to_vec())
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    match cli.command {
        Commands::Collection { cmd } => match cmd {
            CollectionCommands::Add { path, name, mask } => {
                let conn = open_db(&cli.db)?;
                conn.execute(
                    "INSERT OR REPLACE INTO collections (name, path, mask) VALUES (?,?,?)",
                    rusqlite::params![name, path.to_string_lossy(), mask],
                )?;
                let mut c = 0;
                fn pd(
                    dir: &Path,
                    conn: &rusqlite::Connection,
                    coll: &str,
                    c: &mut i32,
                ) -> Result<()> {
                    for e in fs::read_dir(dir)? {
                        let p = e?.path();
                        if p.is_dir() {
                            pd(&p, conn, coll, c)?;
                        } else if p.extension().and_then(|s| s.to_str()) == Some("md") {
                            let content = fs::read_to_string(&p)?;
                            let title = p
                                .file_stem()
                                .and_then(|s| s.to_str())
                                .unwrap_or("x")
                                .to_string();
                            let ps = p.to_string_lossy();
                            conn.execute("INSERT OR REPLACE INTO documents (collection, path, title, content, hash, mtime) VALUES (?,?,?,?,?,?)", rusqlite::params![coll, ps, title, content, sha256_hash(&content), get_file_mtime(&p)?])?;
                            *c += 1;
                            println!("  ✓ {}", p.display());
                        }
                    }
                    Ok(())
                }
                pd(&path, &conn, &name, &mut c)?;
                println!("✓ {} docs", c);
            }
            CollectionCommands::List => {
                let conn = open_db(&cli.db)?;
                for r in conn
                    .prepare("SELECT name, path FROM collections")?
                    .query_map([], |row| {
                        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
                    })?
                {
                    if let Ok((n, p)) = r {
                        println!("{} -> {}", n, p);
                    }
                }
            }
            CollectionCommands::Remove { name } => {
                let conn = open_db(&cli.db)?;
                conn.execute(
                    "DELETE FROM collections WHERE name=?",
                    rusqlite::params![name],
                )?;
                conn.execute(
                    "DELETE FROM documents WHERE collection=?",
                    rusqlite::params![name],
                )?;
                println!("✓");
            }
        },
        Commands::Embed => {
            let conn = open_db(&cli.db)?;
            let backend = match load_model() {
                Ok(b) => b,
                Err(e) => {
                    eprintln!("Error: {}", e);
                    return Ok(());
                }
            };
            let docs: Vec<(i64, String)> = conn.prepare("SELECT d.id, d.content FROM documents d LEFT JOIN doc_embeddings e ON d.id = e.doc_id WHERE e.doc_id IS NULL")?.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?.filter_map(|r| r.ok()).collect();
            for (id, content) in docs {
                if let Ok(emb) = embed_text(&backend, &content) {
                    let eb: Vec<u8> = emb.iter().flat_map(|f| f.to_le_bytes()).collect();
                    conn.execute(
                        "INSERT OR REPLACE INTO doc_embeddings (doc_id, embedding) VALUES (?,?)",
                        rusqlite::params![id, eb],
                    )?;
                    println!("✓ #{}", id);
                }
            }
        }
        Commands::Search { query, json, limit } => {
            let conn = open_db(&cli.db)?;
            let mut stmt = conn.prepare("SELECT d.id, d.title, d.path, bm25(documents_fts) FROM documents_fts f JOIN documents d ON d.id=f.rowid WHERE documents_fts MATCH ? LIMIT ?")?;
            let rs: Vec<_> = stmt
                .query_map(rusqlite::params![query, limit as i64], |row| {
                    Ok((
                        row.get::<_, i64>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                        row.get::<_, f32>(3)?,
                    ))
                })?
                .filter_map(|r| r.ok())
                .collect();
            if json {
                println!("{}", serde_json::to_string_pretty(&json!({"results": rs.iter().map(|(i,t,p,s)|json!({"id":i,"title":t,"path":p,"score":s})).collect::<Vec<_>>()})).unwrap());
            } else {
                for (i, t, p, s) in &rs {
                    println!("[{}] #{} {} ({})", s, i, t, p);
                }
            }
        }
        Commands::Vsearch { query, json, limit } => {
            let conn = open_db(&cli.db)?;
            let backend = match load_model() {
                Ok(b) => b,
                Err(e) => {
                    eprintln!("模型错误: {}, 回退到关键词搜索", e);
                    let mut stmt = conn.prepare("SELECT d.id, d.title, d.path, bm25(documents_fts) FROM documents_fts f JOIN documents d ON d.id=f.rowid WHERE documents_fts MATCH ? LIMIT ?")?;
                    let rs: Vec<_> = stmt
                        .query_map(rusqlite::params![query, limit as i64], |row| {
                            Ok((
                                row.get::<_, i64>(0)?,
                                row.get::<_, String>(1)?,
                                row.get::<_, String>(2)?,
                                row.get::<_, f32>(3)?,
                            ))
                        })?
                        .filter_map(|r| r.ok())
                        .collect();
                    for (i, t, _p, s) in &rs {
                        println!("[{}] #{} {} (BM25)", s, i, t);
                    }
                    return Ok(());
                }
            };
            let qemb = embed_text(&backend, &query)?;
            let qn: f32 = qemb.iter().map(|x| x * x).sum::<f32>().sqrt();
            let docs: Vec<_> = conn.prepare("SELECT d.id, d.title, d.path, e.embedding FROM doc_embeddings e JOIN documents d ON d.id=e.doc_id")?.query_map([], |row| {
                let eb: Vec<u8> = row.get(3)?; let emb: Vec<f32> = eb.chunks(4).map(|c|f32::from_le_bytes([c[0],c[1],c[2],c[3]])).collect();
                let dot: f32 = emb.iter().zip(qemb.iter()).map(|(a,b)|a*b).sum(); let en: f32 = emb.iter().map(|x|x*x).sum::<f32>().sqrt();
                Ok((row.get::<_,i64>(0)?, row.get::<_,String>(1)?, row.get::<_,String>(2)?, if en>0.0 && qn>0.0 {dot/(en*qn)} else {0.0}))
            })?.filter_map(|r| r.ok()).collect();
            let mut rs: Vec<_> = docs.into_iter().map(|(i, t, p, s)| (i, t, p, s)).collect();
            rs.sort_by(|a, b| b.3.partial_cmp(&a.3).unwrap());
            if json {
                println!("{}", serde_json::to_string_pretty(&json!({"results": rs.iter().take(limit).map(|(i,t,p,s)|json!({"id":i,"title":t,"path":p,"score":s})).collect::<Vec<_>>()})).unwrap());
            } else {
                for (i, t, p, s) in rs.iter().take(limit) {
                    println!("[{}] #{} {} ({})", s, i, t, p);
                }
            }
        }
        Commands::Get { docid, full } => {
            let conn = open_db(&cli.db)?;
            if let Ok(row) = conn.prepare("SELECT id, title, content FROM documents WHERE path LIKE ? OR title LIKE ? LIMIT 1")?.query_row(rusqlite::params![format!("%{}%", docid), format!("%{}%", docid)], |row| Ok((row.get::<_,i64>(0)?, row.get::<_,String>(1)?, row.get::<_,String>(2)?))) { println!("#{}\n{}\n\n{}", row.0, row.1, if full {row.2} else {row.2.chars().take(500).collect()}); }
        }
        Commands::Status => {
            let conn = open_db(&cli.db)?;
            let docs: i64 = conn.query_row("SELECT COUNT(*) FROM documents", [], |r| r.get(0))?;
            let embs: i64 =
                conn.query_row("SELECT COUNT(*) FROM doc_embeddings", [], |r| r.get(0))?;
            let colls: i64 =
                conn.query_row("SELECT COUNT(*) FROM collections", [], |r| r.get(0))?;
            println!(
                "Collections: {}  Documents: {}  Embeddings: {}",
                colls, docs, embs
            );
        }
        Commands::Update => {
            let conn = open_db(&cli.db)?;
            let mut c = 0;
            for (name, path) in conn
                .prepare("SELECT name, path FROM collections")?
                .query_map([], |row| {
                    Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
                })?
                .filter_map(|r| r.ok())
            {
                for e in fs::read_dir(&path)? {
                    let p = e?.path();
                    if p.is_dir() {
                        continue;
                    }
                    if p.extension().and_then(|s| s.to_str()) != Some("md") {
                        continue;
                    }
                    let content = fs::read_to_string(&p)?;
                    let mtime = get_file_mtime(&p)?;
                    let hash = sha256_hash(&content);
                    let existing: Option<(String, f64)> = conn
                        .query_row(
                            "SELECT hash, mtime FROM documents WHERE path=?",
                            rusqlite::params![p.to_string_lossy()],
                            |row| Ok((row.get(0)?, row.get(1)?)),
                        )
                        .optional()?;
                    if let Some((h, mt)) = existing {
                        if h != hash || mtime > mt {
                            conn.execute(
                                "UPDATE documents SET content=?, hash=?, mtime=? WHERE path=?",
                                rusqlite::params![content, hash, mtime, p.to_string_lossy()],
                            )?;
                            c += 1;
                        }
                    } else {
                        conn.execute("INSERT INTO documents (collection, path, title, content, hash, mtime) VALUES (?,?,?,?,?,?)", rusqlite::params![name, p.to_string_lossy(), p.file_stem().and_then(|s|s.to_str()).unwrap_or("x"), content, hash, mtime])?;
                        c += 1;
                    }
                }
            }
            println!("✓ Updated {}", c);
        }
        Commands::Mcp => {
            use mcp::{McpRequest, McpResponse, server_info, tools_list};

            let stdin = io::stdin();
            let stdout = io::stdout();
            let mut out = stdout.lock();

            let init_resp = server_info();
            writeln!(out, "{}", serde_json::to_string(&init_resp).unwrap())?;

            for line in stdin.lock().lines() {
                let line = match line {
                    Ok(l) => l,
                    Err(_) => break,
                };

                let req: McpRequest = match serde_json::from_str(&line) {
                    Ok(r) => r,
                    Err(e) => {
                        let resp = McpResponse::error(None, -32700, format!("Parse error: {}", e));
                        writeln!(out, "{}", serde_json::to_string(&resp).unwrap())?;
                        continue;
                    }
                };

                match req.method.as_str() {
                    "tools/list" => {
                        let resp = tools_list();
                        writeln!(out, "{}", serde_json::to_string(&resp).unwrap())?;
                    }
                    "tools/call" => {
                        if let Some(params) = req.params {
                            let name = params.get("name").and_then(|n| n.as_str()).unwrap_or("");
                            let args = params.get("arguments");

                            match name {
                                "qmd_search" => {
                                    let query = args
                                        .and_then(|a| a.get("query"))
                                        .and_then(|q| q.as_str())
                                        .unwrap_or("");
                                    let conn = match open_db(&cli.db) {
                                        Ok(c) => c,
                                        Err(e) => {
                                            let resp = McpResponse::error(
                                                req.id,
                                                -32603,
                                                format!("DB error: {}", e),
                                            );
                                            writeln!(
                                                out,
                                                "{}",
                                                serde_json::to_string(&resp).unwrap()
                                            )?;
                                            continue;
                                        }
                                    };

                                    let rs: Vec<_> = conn.prepare(
                                        "SELECT id, title, path, content FROM documents WHERE content LIKE ? LIMIT 10"
                                    ).unwrap().query_map(rusqlite::params![format!("%{}%", query)], |row| {
                                        Ok(json!({
                                            "id": row.get::<_, i64>(0)?,
                                            "title": row.get::<_, String>(1)?,
                                            "path": row.get::<_, String>(2)?,
                                            "preview": row.get::<_, String>(3)?.chars().take(200).collect::<String>()
                                        }))
                                    }).unwrap().filter_map(|r| r.ok()).collect();

                                    let resp = McpResponse::success(
                                        req.id,
                                        json!({"content": [{"type": "text", "text": serde_json::to_string(&rs).unwrap_or_default()}]}),
                                    );
                                    writeln!(out, "{}", serde_json::to_string(&resp).unwrap())?;
                                }
                                "qmd_collections" => {
                                    let conn = match open_db(&cli.db) {
                                        Ok(c) => c,
                                        Err(e) => {
                                            let resp = McpResponse::error(
                                                req.id,
                                                -32603,
                                                format!("DB error: {}", e),
                                            );
                                            writeln!(
                                                out,
                                                "{}",
                                                serde_json::to_string(&resp).unwrap()
                                            )?;
                                            continue;
                                        }
                                    };

                                    let cols: Vec<_> = conn.prepare("SELECT name, path FROM collections")
                                        .unwrap().query_map([], |row| {
                                            Ok(json!({"name": row.get::<_, String>(0)?, "path": row.get::<_, String>(1)?}))
                                        }).unwrap().filter_map(|r| r.ok()).collect();

                                    let resp =
                                        McpResponse::success(req.id, json!({"collections": cols}));
                                    writeln!(out, "{}", serde_json::to_string(&resp).unwrap())?;
                                }
                                _ => {
                                    let resp = McpResponse::error(
                                        req.id,
                                        -32601,
                                        format!("Unknown tool: {}", name),
                                    );
                                    writeln!(out, "{}", serde_json::to_string(&resp).unwrap())?;
                                }
                            }
                        } else {
                            let resp =
                                McpResponse::error(req.id, -32600, "Missing params".to_string());
                            writeln!(out, "{}", serde_json::to_string(&resp).unwrap())?;
                        }
                    }
                    _ => {
                        let resp = McpResponse::error(
                            req.id,
                            -32601,
                            format!("Unknown method: {}", req.method),
                        );
                        writeln!(out, "{}", serde_json::to_string(&resp).unwrap())?;
                    }
                }
                let _ = out.flush();
            }
        }
    }
    Ok(())
}
