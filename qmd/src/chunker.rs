use std::path::Path;

const DEFAULT_CHUNK_SIZE: usize = 900;
const DEFAULT_OVERLAP: usize = 135;

#[derive(Debug, Clone)]
pub struct Chunk {
    pub content: String,
    pub start_line: usize,
    pub end_line: usize,
    pub title_path: String,
    pub file_path: String,
}

pub struct SmartChunker {
    max_tokens: usize,
    overlap: usize,
}

impl SmartChunker {
    pub fn new(max_tokens: usize, overlap: usize) -> Self {
        Self {
            max_tokens,
            overlap,
        }
    }

    pub fn default() -> Self {
        Self::new(DEFAULT_CHUNK_SIZE, DEFAULT_OVERLAP)
    }

    pub fn chunk_file(&self, file_path: &Path, content: &str) -> Vec<Chunk> {
        let file_path_str = file_path.to_string_lossy().to_string();
        let title_path = self.extract_title_path(content, &file_path_str);
        self.chunk_content(content, &file_path_str, &title_path)
    }

    fn extract_title_path(&self, content: &str, file_path: &str) -> String {
        let file_name = Path::new(file_path)
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "Unknown".to_string());

        for line in content.lines() {
            let trimmed = line.trim();
            if trimmed.starts_with("# ") {
                return format!("{} > {}", file_name, trimmed.trim_start_matches('#').trim());
            }
        }

        file_name
    }

    pub fn chunk_content(&self, content: &str, file_path: &str, title_path: &str) -> Vec<Chunk> {
        let lines: Vec<&str> = content.lines().collect();
        if lines.is_empty() {
            return Vec::new();
        }

        let mut chunks = Vec::new();
        let mut start = 0;

        while start < lines.len() {
            let mut end = start;
            let mut token_count = 0;

            while end < lines.len() && token_count < self.max_tokens {
                token_count += self.estimate_tokens(lines[end]);
                end += 1;
            }

            if end > start {
                let chunk_lines: Vec<&str> = lines[start..end].to_vec();
                chunks.push(Chunk {
                    content: chunk_lines.join("\n"),
                    start_line: start + 1,
                    end_line: end,
                    title_path: title_path.to_string(),
                    file_path: file_path.to_string(),
                });
            }

            let overlap_tokens = self.overlap;
            let mut overlap_count = 0;
            let mut new_start = start;

            for i in (start..end).rev() {
                overlap_count += self.estimate_tokens(lines[i]);
                new_start = i;
                if overlap_count >= overlap_tokens {
                    break;
                }
            }

            if new_start == start {
                new_start = (start + 1).min(lines.len().saturating_sub(1));
            }

            start = new_start;
        }

        chunks
    }

    fn estimate_tokens(&self, text: &str) -> usize {
        text.chars().count() / 4
    }

    pub fn find_split_points(&self, content: &str) -> Vec<usize> {
        let mut points = Vec::new();
        let lines: Vec<&str> = content.lines().collect();

        for (i, line) in lines.iter().enumerate() {
            let trimmed = line.trim();
            if trimmed.starts_with("# ")
                || trimmed.starts_with("## ")
                || trimmed.starts_with("### ")
            {
                if i > 0 {
                    points.push(i);
                }
            }
        }

        points.dedup();
        points
    }
}

impl Default for SmartChunker {
    fn default() -> Self {
        Self::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_estimate_tokens() {
        let chunker = SmartChunker::default();
        assert_eq!(chunker.estimate_tokens("hello world"), 2);
    }

    #[test]
    fn test_chunk_content() {
        let chunker = SmartChunker::new(10, 3);
        let content = "line1\nline2\nline3\nline4\nline5";
        let chunks = chunker.chunk_content(content, "test.md", "Test");
        assert!(!chunks.is_empty());
    }
}
