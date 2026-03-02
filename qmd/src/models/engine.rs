use anyhow::Result;
use std::path::PathBuf;

pub trait LlmDriver: Send + Sync {
    fn embed(&self, text: &str) -> Result<Vec<f32>>;
    fn complete(&self, prompt: &str) -> Result<String>;
    fn driver_name(&self) -> &str;
}

pub struct RemoteDriver {
    client: reqwest::blocking::Client,
    base_url: String,
    api_key: Option<String>,
    model: String,
}

impl RemoteDriver {
    pub fn new(base_url: String, api_key: Option<String>, model: String) -> Result<Self> {
        let client = reqwest::blocking::Client::builder()
            .timeout(std::time::Duration::from_secs(120))
            .build()?;

        Ok(Self {
            client,
            base_url,
            api_key,
            model,
        })
    }

    pub fn ollama(base_url: &str, model: &str) -> Result<Self> {
        Self::new(base_url.to_string(), None, model.to_string())
    }

    pub fn openai(base_url: &str, api_key: &str, model: &str) -> Result<Self> {
        Self::new(
            base_url.to_string(),
            Some(api_key.to_string()),
            model.to_string(),
        )
    }
}

impl LlmDriver for RemoteDriver {
    fn embed(&self, text: &str) -> Result<Vec<f32>> {
        let url = format!("{}/embeddings", self.base_url);

        let mut request = self.client.post(&url);

        if let Some(ref key) = self.api_key {
            request = request.header("Authorization", format!("Bearer {}", key));
        }

        #[derive(serde::Serialize)]
        struct EmbedRequest<'a> {
            model: &'a str,
            input: &'a str,
        }

        let response = request
            .json(&EmbedRequest {
                model: &self.model,
                input: text,
            })
            .send()?
            .json::<serde_json::Value>()?;

        let embedding = response["data"][0]["embedding"]
            .as_array()
            .ok_or_else(|| anyhow::anyhow!("no embedding in response"))?
            .iter()
            .map(|v| v.as_f64().unwrap_or(0.0) as f32)
            .collect();

        Ok(embedding)
    }

    fn complete(&self, prompt: &str) -> Result<String> {
        let url = format!("{}/chat/completions", self.base_url);

        let mut request = self.client.post(&url);

        if let Some(ref key) = self.api_key {
            request = request.header("Authorization", format!("Bearer {}", key));
        }

        #[derive(serde::Serialize)]
        struct Message {
            role: String,
            content: String,
        }

        #[derive(serde::Serialize)]
        struct ChatRequest<'a> {
            model: &'a str,
            messages: Vec<Message>,
        }

        let response = request
            .json(&ChatRequest {
                model: &self.model,
                messages: vec![Message {
                    role: "user".to_string(),
                    content: prompt.to_string(),
                }],
            })
            .send()?
            .json::<serde_json::Value>()?;

        let content = response["choices"][0]["message"]["content"]
            .as_str()
            .ok_or_else(|| anyhow::anyhow!("no content in response"))?;

        Ok(content.to_string())
    }

    fn driver_name(&self) -> &str {
        "remote-api"
    }
}

pub enum InferenceEngine {
    Remote(RemoteDriver),
}

impl InferenceEngine {
    pub fn remote(base_url: &str, api_key: Option<&str>, model: &str) -> Result<Self> {
        Ok(Self::Remote(RemoteDriver::new(
            base_url.to_string(),
            api_key.map(|s| s.to_string()),
            model.to_string(),
        )?))
    }

    pub fn ollama(base_url: &str, model: &str) -> Result<Self> {
        Ok(Self::Remote(RemoteDriver::ollama(base_url, model)?))
    }

    pub fn openai(base_url: &str, api_key: &str, model: &str) -> Result<Self> {
        Ok(Self::Remote(RemoteDriver::openai(
            base_url, api_key, model,
        )?))
    }
}

impl LlmDriver for InferenceEngine {
    fn embed(&self, text: &str) -> Result<Vec<f32>> {
        match self {
            Self::Remote(d) => d.embed(text),
        }
    }

    fn complete(&self, prompt: &str) -> Result<String> {
        match self {
            Self::Remote(d) => d.complete(prompt),
        }
    }

    fn driver_name(&self) -> &str {
        match self {
            Self::Remote(d) => d.driver_name(),
        }
    }
}
