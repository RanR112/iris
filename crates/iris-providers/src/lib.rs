//! Provider and agent adapters for Iris.
//!
//! Iris only integrates through officially supported paths. Web-session
//! cookies/tokens of free web accounts are never extracted or reused here.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use iris_common::{ProviderDescriptor, ProvidersConfig};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatMessage {
    pub role: String,
    pub content: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderRequest {
    pub conversation_id: String,
    pub messages: Vec<ChatMessage>,
    pub model: Option<String>,
    pub system_prompt: Option<String>,
    pub workspace: Option<PathBuf>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderResponse {
    pub provider: String,
    pub model: Option<String>,
    pub content: String,
    pub usage: Option<Value>,
}

#[derive(Debug, thiserror::Error)]
pub enum ProviderError {
    #[error("provider unavailable: {0}")]
    Unavailable(String),
    #[error("provider command failed: {0}")]
    Command(String),
    #[error("provider HTTP error: {0}")]
    Http(String),
    #[error("provider configuration error: {0}")]
    Config(String),
    #[error("provider request timed out")]
    Timeout,
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
}

#[async_trait]
pub trait ProviderAdapter: Send + Sync {
    fn descriptor(&self) -> ProviderDescriptor;
    async fn send(&self, request: ProviderRequest) -> Result<ProviderResponse, ProviderError>;
}

#[derive(Clone)]
pub struct ProviderRegistry {
    adapters: HashMap<String, Arc<dyn ProviderAdapter>>,
}

impl ProviderRegistry {
    pub fn new() -> Self {
        Self {
            adapters: HashMap::new(),
        }
    }

    pub fn register(&mut self, adapter: Arc<dyn ProviderAdapter>) {
        self.adapters.insert(adapter.descriptor().id, adapter);
    }

    pub fn get(&self, id: &str) -> Option<Arc<dyn ProviderAdapter>> {
        self.adapters.get(id).cloned()
    }

    pub fn descriptors(&self) -> Vec<ProviderDescriptor> {
        let mut list: Vec<_> = self.adapters.values().map(|a| a.descriptor()).collect();
        list.sort_by(|a, b| a.name.cmp(&b.name));
        list
    }

    /// Build the default registry from configuration.
    pub fn from_config(config: &ProvidersConfig) -> Self {
        let mut registry = Self::new();
        registry.register(Arc::new(EchoProvider));
        registry.register(Arc::new(OpenCodeProvider::new(
            config.opencode_command.clone(),
        )));
        registry.register(Arc::new(OpenAiCompatibleProvider::new(
            config.openai_base_url.clone(),
            config.openai_model.clone(),
            config.openai_api_key_env.clone(),
        )));
        registry
    }
}

impl Default for ProviderRegistry {
    fn default() -> Self {
        Self::new()
    }
}

// ---------------------------------------------------------------------------
// Local echo provider (works offline, useful to test the full harness loop)
// ---------------------------------------------------------------------------

pub struct EchoProvider;

#[async_trait]
impl ProviderAdapter for EchoProvider {
    fn descriptor(&self) -> ProviderDescriptor {
        ProviderDescriptor {
            id: "iris-echo".to_string(),
            name: "Iris Echo (local)".to_string(),
            kind: "local".to_string(),
            status: "ready".to_string(),
            capabilities: vec!["chat".to_string()],
            description:
                "Provider lokal untuk menguji alur chat dan context handoff tanpa akun eksternal."
                    .to_string(),
        }
    }

    async fn send(&self, request: ProviderRequest) -> Result<ProviderResponse, ProviderError> {
        let last_user = request
            .messages
            .iter()
            .rev()
            .find(|m| m.role == "user")
            .map(|m| m.content.as_str())
            .unwrap_or("(tidak ada pesan pengguna)");
        let content = format!(
            "[Iris Echo] Saya menerima {} pesan dalam konteks ini. Pesan terakhir Anda: \"{}\"",
            request.messages.len(),
            last_user
        );
        Ok(ProviderResponse {
            provider: "iris-echo".to_string(),
            model: Some("echo".to_string()),
            content,
            usage: None,
        })
    }
}

// ---------------------------------------------------------------------------
// OpenCode external runtime adapter
// ---------------------------------------------------------------------------

pub struct OpenCodeProvider {
    command: String,
}

impl OpenCodeProvider {
    pub fn new(command: String) -> Self {
        Self { command }
    }

    fn available(&self) -> bool {
        if self.command.trim().is_empty() {
            return false;
        }
        let path = Path::new(&self.command);
        if path.components().count() > 1 || path.is_absolute() {
            return path.exists();
        }
        std::process::Command::new("cmd")
            .args(["/C", "where", &self.command])
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
    }
}

#[async_trait]
impl ProviderAdapter for OpenCodeProvider {
    fn descriptor(&self) -> ProviderDescriptor {
        let available = self.available();
        ProviderDescriptor {
            id: "opencode".to_string(),
            name: "OpenCode".to_string(),
            kind: "external-agent-runtime".to_string(),
            status: if available {
                "ready".to_string()
            } else {
                "not_installed".to_string()
            },
            capabilities: vec!["chat".to_string(), "agent-runtime".to_string()],
            description: "Runtime coding agent eksternal; dipanggil lewat CLI non-interaktif."
                .to_string(),
        }
    }

    async fn send(&self, request: ProviderRequest) -> Result<ProviderResponse, ProviderError> {
        if !self.available() {
            return Err(ProviderError::Unavailable(format!(
                "perintah '{}' tidak ditemukan. Pasang OpenCode atau atur providers.opencode_command.",
                self.command
            )));
        }
        let mut prompt = String::new();
        if let Some(system) = &request.system_prompt {
            prompt.push_str(system);
            prompt.push_str("\n\n");
        }
        prompt.push_str("Riwayat percakapan (dari Iris):\n");
        for msg in &request.messages {
            prompt.push_str(&format!("[{}] {}\n", msg.role, msg.content));
        }
        prompt.push_str("\nLanjutkan percakapan di atas sebagai assistant.");

        let mut cmd = tokio::process::Command::new(&self.command);
        cmd.arg("run").arg(&prompt).kill_on_drop(true);
        if let Some(ws) = &request.workspace {
            cmd.current_dir(ws);
        }
        let output = tokio::time::timeout(Duration::from_secs(180), cmd.output())
            .await
            .map_err(|_| ProviderError::Timeout)?
            .map_err(ProviderError::Io)?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(ProviderError::Command(format!(
                "opencode run gagal ({}): {}",
                output.status,
                truncate(stderr.trim(), 800)
            )));
        }
        let content = String::from_utf8_lossy(&output.stdout).trim().to_string();
        if content.is_empty() {
            return Err(ProviderError::Command(
                "opencode run selesai tanpa output".to_string(),
            ));
        }
        Ok(ProviderResponse {
            provider: "opencode".to_string(),
            model: None,
            content,
            usage: None,
        })
    }
}

// ---------------------------------------------------------------------------
// Generic OpenAI-compatible endpoint (official API path, user supplies key)
// ---------------------------------------------------------------------------

pub struct OpenAiCompatibleProvider {
    base_url: String,
    model: String,
    api_key_env: String,
}

impl OpenAiCompatibleProvider {
    pub fn new(base_url: String, model: String, api_key_env: String) -> Self {
        Self {
            base_url: base_url.trim_end_matches('/').to_string(),
            model,
            api_key_env,
        }
    }

    fn api_key(&self) -> Option<String> {
        std::env::var(&self.api_key_env)
            .ok()
            .filter(|v| !v.trim().is_empty())
    }
}

#[async_trait]
impl ProviderAdapter for OpenAiCompatibleProvider {
    fn descriptor(&self) -> ProviderDescriptor {
        let has_key = self.api_key().is_some();
        ProviderDescriptor {
            id: "openai-compatible".to_string(),
            name: "OpenAI-compatible API".to_string(),
            kind: "http-api".to_string(),
            status: if has_key {
                "ready".to_string()
            } else {
                format!("needs_api_key:{}", self.api_key_env)
            },
            capabilities: vec!["chat".to_string()],
            description: "Endpoint chat/completions resmi; membutuhkan API key dari environment."
                .to_string(),
        }
    }

    async fn send(&self, request: ProviderRequest) -> Result<ProviderResponse, ProviderError> {
        let api_key = self.api_key().ok_or_else(|| {
            ProviderError::Config(format!(
                "environment variable {} belum diatur",
                self.api_key_env
            ))
        })?;
        let mut messages: Vec<ChatMessage> = Vec::new();
        if let Some(system) = &request.system_prompt {
            messages.push(ChatMessage {
                role: "system".to_string(),
                content: system.clone(),
            });
        }
        messages.extend(request.messages);
        let model = request.model.unwrap_or_else(|| self.model.clone());
        let url = format!("{}/chat/completions", self.base_url);
        let body = json!({ "model": model, "messages": messages, "stream": false });
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(120))
            .build()
            .map_err(|e| ProviderError::Http(e.to_string()))?;
        let resp = client
            .post(&url)
            .bearer_auth(api_key)
            .json(&body)
            .send()
            .await
            .map_err(|e| ProviderError::Http(e.to_string()))?;
        let status = resp.status();
        let value: Value = resp
            .json()
            .await
            .map_err(|e| ProviderError::Http(e.to_string()))?;
        if !status.is_success() {
            return Err(ProviderError::Http(format!(
                "HTTP {status}: {}",
                truncate(&value.to_string(), 500)
            )));
        }
        let content = value["choices"][0]["message"]["content"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        if content.is_empty() {
            return Err(ProviderError::Http(format!(
                "respons tidak memiliki choices[0].message.content: {}",
                truncate(&value.to_string(), 500)
            )));
        }
        Ok(ProviderResponse {
            provider: "openai-compatible".to_string(),
            model: Some(model),
            content,
            usage: value.get("usage").cloned(),
        })
    }
}

fn truncate(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        text.to_string()
    } else {
        let truncated: String = text.chars().take(max).collect();
        format!("{truncated}…")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn echo_provider_returns_a_response() {
        let provider = EchoProvider;
        let resp = provider
            .send(ProviderRequest {
                conversation_id: "conv_test".to_string(),
                messages: vec![ChatMessage {
                    role: "user".to_string(),
                    content: "halo iris".to_string(),
                }],
                model: None,
                system_prompt: None,
                workspace: None,
            })
            .await
            .unwrap();
        assert!(resp.content.contains("halo iris"));
    }

    #[test]
    fn registry_lists_builtin_providers() {
        let registry = ProviderRegistry::from_config(&ProvidersConfig::default());
        let ids: Vec<String> = registry.descriptors().into_iter().map(|d| d.id).collect();
        assert!(ids.contains(&"iris-echo".to_string()));
        assert!(ids.contains(&"opencode".to_string()));
        assert!(ids.contains(&"openai-compatible".to_string()));
    }
}
