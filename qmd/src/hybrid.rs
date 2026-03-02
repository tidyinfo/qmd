use anyhow::Result;
use std::collections::HashMap;

const RRF_K: f32 = 60.0;
const RRF_BONUS: f32 = 0.05;
const RERANK_TOP_K: usize = 30;

#[derive(Debug, Clone)]
pub struct SearchResult {
    pub doc_id: i64,
    pub title: String,
    pub path: String,
    pub content: String,
    pub score: f32,
    pub source: SearchSource,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchSource {
    BM25,
    Vector,
    Hybrid,
    Reranked,
}

pub struct HybridSearchEngine {
    conn: rusqlite::Connection,
}

impl HybridSearchEngine {
    pub fn new(conn: rusqlite::Connection) -> Self {
        Self { conn }
    }

    pub fn search_bm25(
        &self,
        query: &str,
        limit: usize,
    ) -> Result<Vec<(i64, String, String, f32)>> {
        let mut stmt = self.conn.prepare(
            "SELECT d.id, d.title, d.path, bm25(documents_fts) as score 
             FROM documents_fts f 
             JOIN documents d ON d.id = f.rowid 
             WHERE documents_fts MATCH ? 
             ORDER BY score 
             LIMIT ?",
        )?;

        let results = stmt.query_map(rusqlite::params![query, limit as i64], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, f32>(3)?,
            ))
        })?;

        let ranked: Vec<_> = results.filter_map(|r| r.ok()).collect();

        Ok(ranked
            .into_iter()
            .map(|(id, title, path, score)| {
                let normalized = if score > 0.0 { -score } else { score.abs() };
                (id, title, path, normalized)
            })
            .collect())
    }

    pub fn search_vector(
        &self,
        query_embedding: &[f32],
    ) -> Result<Vec<(i64, String, String, f32)>> {
        let query_norm: f32 = query_embedding.iter().map(|x| x * x).sum::<f32>().sqrt();
        if query_norm == 0.0 {
            return Ok(Vec::new());
        }

        let mut stmt = self.conn.prepare(
            "SELECT d.id, d.title, d.path, e.embedding 
             FROM doc_embeddings e 
             JOIN documents d ON d.id = e.doc_id",
        )?;

        let mut results: Vec<(i64, String, String, f32)> = stmt
            .query_map([], |row| {
                let doc_id: i64 = row.get(0)?;
                let title: String = row.get(1)?;
                let path: String = row.get(2)?;
                let embedding_bytes: Vec<u8> = row.get(3)?;

                let embedding: Vec<f32> = embedding_bytes
                    .chunks(4)
                    .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]))
                    .collect();

                let dot: f32 = embedding
                    .iter()
                    .zip(query_embedding.iter())
                    .map(|(a, b)| a * b)
                    .sum();
                let emb_norm: f32 = embedding.iter().map(|x| x * x).sum::<f32>().sqrt();

                let cosine = if emb_norm > 0.0 && query_norm > 0.0 {
                    dot / (emb_norm * query_norm)
                } else {
                    0.0
                };

                Ok((doc_id, title, path, cosine))
            })?
            .filter_map(|r| r.ok())
            .collect();

        results.sort_by(|a, b| b.3.partial_cmp(&a.3).unwrap_or(std::cmp::Ordering::Equal));

        Ok(results)
    }

    pub fn rrf_fusion(
        &self,
        bm25_results: &[(i64, String, String, f32)],
        vector_results: &[(i64, String, String, f32)],
    ) -> Vec<(i64, String, String, f32, SearchSource)> {
        let mut scores: HashMap<i64, (f32, SearchSource)> = HashMap::new();
        let mut titles: HashMap<i64, String> = HashMap::new();
        let mut paths: HashMap<i64, String> = HashMap::new();

        let bm25_first = bm25_results.first().map(|r| r.0);

        for (rank, (id, title, path, _score)) in bm25_results.iter().enumerate() {
            let rank = rank + 1;
            let rrf_score = 1.0 / (RRF_K + rank as f32);
            let entry = scores.entry(*id).or_insert((0.0, SearchSource::BM25));
            entry.0 += rrf_score;
            if Some(*id) == bm25_first {
                entry.0 += RRF_BONUS;
            }
            titles.insert(*id, title.clone());
            paths.insert(*id, path.clone());
        }

        let vec_first = vector_results.first().map(|r| r.0);

        for (rank, (id, title, path, _score)) in vector_results.iter().enumerate() {
            let rank = rank + 1;
            let rrf_score = 1.0 / (RRF_K + rank as f32);
            let entry = scores.entry(*id).or_insert((0.0, SearchSource::Vector));
            entry.0 += rrf_score;
            if entry.1 == SearchSource::BM25 {
                entry.1 = SearchSource::Hybrid;
            }
            if Some(*id) == vec_first {
                entry.0 += RRF_BONUS;
            }
            titles.insert(*id, title.clone());
            paths.insert(*id, path.clone());
        }

        let mut sorted: Vec<_> = scores
            .into_iter()
            .map(|(id, (score, source))| {
                let title = titles.remove(&id).unwrap_or_default();
                let path = paths.remove(&id).unwrap_or_default();
                (id, title, path, score, source)
            })
            .collect();

        sorted.sort_by(|a, b| b.3.partial_cmp(&a.3).unwrap_or(std::cmp::Ordering::Equal));

        sorted
    }

    pub fn search_hybrid(
        &self,
        query: &str,
        query_embedding: &[f32],
        limit: usize,
    ) -> Result<Vec<SearchResult>> {
        let bm25_results = self.search_bm25(query, limit * 2)?;
        let vector_results = self.search_vector(query_embedding)?;

        let fused = self.rrf_fusion(&bm25_results, &vector_results);

        let results: Vec<SearchResult> = fused
            .into_iter()
            .take(limit)
            .map(|(id, title, path, score, source)| {
                let content = self.get_doc_content(id).unwrap_or_default();
                SearchResult {
                    doc_id: id,
                    title,
                    path,
                    content,
                    score,
                    source,
                }
            })
            .collect();

        Ok(results)
    }

    fn get_doc_content(&self, doc_id: i64) -> Result<String> {
        let content: String = self.conn.query_row(
            "SELECT content FROM documents WHERE id = ?",
            [doc_id],
            |row| row.get(0),
        )?;
        Ok(content)
    }

    pub fn search_with_rerank(
        &self,
        query: &str,
        query_embedding: &[f32],
        reranker: Option<&dyn crate::models::LlmDriver>,
        limit: usize,
    ) -> Result<Vec<SearchResult>> {
        let mut results = self.search_hybrid(query, query_embedding, RERANK_TOP_K)?;

        if let Some(reranker) = reranker {
            for result in &mut results {
                let prompt = format!(
                    "Query: {}\n\nDocument:\n{}\n\nDoes this document answer the query? Rate 0-1:",
                    query,
                    &result.content[..result.content.len().min(2000)]
                );

                if let Ok(score_str) = reranker.complete(&prompt) {
                    if let Some(score) = self.parse_rerank_score(&score_str) {
                        result.score = score;
                        result.source = SearchSource::Reranked;
                    }
                }
            }

            results.sort_by(|a, b| {
                b.score
                    .partial_cmp(&a.score)
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
        }

        results.truncate(limit);
        Ok(results)
    }

    fn parse_rerank_score(&self, response: &str) -> Option<f32> {
        let clean = response.trim().to_lowercase();

        if let Some(pos) = clean.find("0.") {
            let end = std::cmp::min(pos + 4, clean.len());
            let candidate = &clean[pos..end];
            if let Ok(s) = candidate.parse::<f32>() {
                return Some(s.min(1.0).max(0.0));
            }
        }

        if clean.contains("1.") || clean.contains("yes") || clean.contains("relevant") {
            return Some(1.0);
        }
        if clean.contains("0.") || clean.contains("no") || clean.contains("irrelevant") {
            return Some(0.0);
        }

        None
    }
}

pub fn normalize_bm25_score(score: f32) -> f32 {
    if score > 0.0 { -score } else { score.abs() }
}
