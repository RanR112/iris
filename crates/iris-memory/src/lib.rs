//! Iris Memory: shared global and per-conversation memory.

use iris_common::{MemoryItem, MemoryScope};
use iris_database::{Database, Result};
use serde_json::Value;

#[derive(Clone)]
pub struct MemoryService {
    db: Database,
}

impl MemoryService {
    pub fn new(db: Database) -> Self {
        Self { db }
    }

    pub fn db(&self) -> &Database {
        &self.db
    }

    pub fn update(
        &self,
        scope: MemoryScope,
        conversation_id: Option<&str>,
        key: &str,
        content: &str,
        metadata: &Value,
    ) -> Result<MemoryItem> {
        self.db
            .upsert_memory(scope, conversation_id, key.trim(), content, metadata)
    }

    pub fn get(
        &self,
        scope: MemoryScope,
        conversation_id: Option<&str>,
        key: Option<&str>,
    ) -> Result<Vec<MemoryItem>> {
        match key {
            Some(key) => Ok(self
                .db
                .get_memory_item(scope, conversation_id, key)?
                .into_iter()
                .collect()),
            None => self.db.list_memory(scope, conversation_id),
        }
    }

    pub fn get_all_for(&self, conversation_id: &str) -> Result<Vec<MemoryItem>> {
        self.db.list_all_memory_for(Some(conversation_id))
    }

    /// Relevance-based retrieval used by the context builder. Memory is never
    /// blindly injected wholesale into every prompt.
    pub fn retrieve(
        &self,
        conversation_id: &str,
        query: &str,
        limit: usize,
    ) -> Result<Vec<MemoryItem>> {
        let tokens = tokenize(query);
        self.db.search_memory(Some(conversation_id), &tokens, limit)
    }
}

/// Lowercase alphanumeric tokens of length >= 3, deduplicated, capped.
pub fn tokenize(text: &str) -> Vec<String> {
    let mut tokens: Vec<String> = Vec::new();
    for raw in text.split(|c: char| !c.is_alphanumeric() && c != '_' && c != '-') {
        let token = raw
            .trim_matches(|c: char| !c.is_alphanumeric())
            .to_lowercase();
        if token.len() >= 3 && !tokens.contains(&token) {
            tokens.push(token);
        }
        if tokens.len() >= 12 {
            break;
        }
    }
    tokens
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokenization_is_stable() {
        let tokens = tokenize("Tolong perbaiki file Cargo.toml di Iris!");
        assert!(tokens.contains(&"tolong".to_string()));
        assert!(tokens.contains(&"cargo".to_string()));
        assert!(!tokens.contains(&"di".to_string()));
    }

    #[test]
    fn memory_retrieval_is_relevance_based() {
        let db = Database::open_in_memory().unwrap();
        let svc = MemoryService::new(db);
        svc.update(
            MemoryScope::Global,
            None,
            "language",
            "User prefers Indonesian",
            &serde_json::json!({}),
        )
        .unwrap();
        svc.update(
            MemoryScope::Conversation,
            Some("conv_1"),
            "stack",
            "Project uses Rust and egui",
            &serde_json::json!({}),
        )
        .unwrap();
        let hits = svc.retrieve("conv_1", "Which Rust stack?", 5).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].key, "stack");
        let none = svc.retrieve("conv_1", "banana", 5).unwrap();
        assert!(none.is_empty());
    }
}
