use anyhow::{Context, Result};
use futures::stream::StreamExt;
use indicatif::{ProgressBar, ProgressStyle};
use std::path::PathBuf;
use tokio::fs;
use tokio::io::AsyncWriteExt;

const MODEL_LIST: &[(&str, &str)] = &[
    (
        "all-MiniLM-L6-v2.Q8_0.gguf",
        "leliuga/all-MiniLM-L6-v2-GGUF",
    ),
    (
        "bge-reranker-v2-m3-Q4_K_M.gguf",
        "BAAI/bge-reranker-v2-m3-GGUF",
    ),
    (
        "Llama-3.2-1B-Instruct-Q8_0.gguf",
        "hdrake/Llama-3.2-1B-Instruct-GGUF",
    ),
];

const MIRROR_PRIORITY: &[&str] = &[
    "https://hf-mirror.com",
    "https://ghproxy.com",
    "https://huggingface.co",
];

pub struct ModelManager {
    cache_dir: PathBuf,
}

impl ModelManager {
    pub fn new() -> Result<Self> {
        let cache_dir = dirs::cache_dir()
            .ok_or_else(|| anyhow::anyhow!("no cache directory"))?
            .join("qmd")
            .join("models");
        Ok(Self { cache_dir })
    }

    pub fn with_dir(cache_dir: PathBuf) -> Self {
        Self {
            cache_dir: cache_dir.join("models"),
        }
    }

    pub fn models_dir(&self) -> &PathBuf {
        &self.cache_dir
    }

    pub fn get_model_path(&self, model_name: &str) -> PathBuf {
        self.cache_dir.join(model_name)
    }

    pub fn model_exists(&self, model_name: &str) -> bool {
        self.get_model_path(model_name).exists()
    }

    pub fn list_models(&self) -> Vec<(String, String, bool)> {
        MODEL_LIST
            .iter()
            .map(|(name, repo)| {
                let exists = self.model_exists(name);
                (name.to_string(), repo.to_string(), exists)
            })
            .collect()
    }

    pub async fn download_model(&self, model_name: &str) -> Result<PathBuf> {
        let model_path = self.get_model_path(model_name);

        if model_path.exists() {
            println!("模型已存在: {}", model_name);
            return Ok(model_path);
        }

        let repo = MODEL_LIST
            .iter()
            .find(|(name, _)| *name == model_name)
            .map(|(_, repo)| repo)
            .context("model not in清单")?;

        fs::create_dir_all(&self.cache_dir).await?;

        println!("下载模型: {}", model_name);
        println!("仓库: {}", repo);

        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(300))
            .build()?;

        let mut last_error = None;

        for mirror in MIRROR_PRIORITY {
            let url = format!("{}/{}/resolve/main/{}", mirror, repo, model_name);
            println!("尝试: {}", url);

            match self.download_from_url(&client, &url, &model_path).await {
                Ok(_) => {
                    println!("✓ 下载完成: {}", model_name);
                    return Ok(model_path);
                }
                Err(e) => {
                    let err_msg = format!("{}", e);
                    last_error = Some(e);
                    eprintln!("✗ {} 失败: {}", mirror, err_msg);
                }
            }
        }

        Err(last_error.unwrap_or_else(|| anyhow::anyhow!("所有镜像均失败")))
    }

    async fn download_from_url(
        &self,
        client: &reqwest::Client,
        url: &str,
        dest: &PathBuf,
    ) -> Result<()> {
        let response = client.get(url).send().await?.error_for_status()?;

        let total_size = response.content_length().unwrap_or(0);

        let pb = ProgressBar::new(total_size);
        pb.set_style(
            ProgressStyle::default_bar()
                .template("{bar:40} {bytes}/{total_bytes} ({percent}%) {speed}")
                .unwrap()
                .progress_chars("##-"),
        );

        let temp_path = dest.with_extension("tmp");

        let mut file = fs::File::create(&temp_path).await?;
        let mut downloaded: u64 = 0;

        let mut stream = response.bytes_stream();
        let mut buf = vec![0u8; 8192];

        while let Some(chunk) = stream.next().await {
            let chunk = chunk?;
            let len = chunk.len();
            file.write_all(&chunk).await?;
            downloaded += len as u64;
            pb.set_position(downloaded);
        }

        pb.finish();

        fs::rename(&temp_path, dest).await?;

        Ok(())
    }

    pub async fn ensure_model(&self, model_name: &str) -> Result<PathBuf> {
        if self.model_exists(model_name) {
            return Ok(self.get_model_path(model_name));
        }
        self.download_model(model_name).await
    }

    pub async fn download_all(&self) -> Result<Vec<PathBuf>> {
        let mut paths = Vec::new();
        for (name, _) in MODEL_LIST {
            let path = self.download_model(name).await?;
            paths.push(path);
        }
        Ok(paths)
    }
}

impl Default for ModelManager {
    fn default() -> Self {
        Self::new().unwrap_or_else(|_| Self::with_dir(PathBuf::from("/tmp/qmd_models")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_model_list() {
        let manager = ModelManager::new().unwrap();
        let models = manager.list_models();
        assert!(!models.is_empty());
        assert_eq!(models[0].0, "all-MiniLM-L6-v2.Q8_0.gguf");
    }

    #[test]
    fn test_model_path() {
        let manager = ModelManager::new().unwrap();
        let path = manager.get_model_path("test.gguf");
        assert!(path.to_string_lossy().contains("test.gguf"));
    }
}
