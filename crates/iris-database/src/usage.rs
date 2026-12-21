use iris_common::{ProviderUsageRecord, ProviderUsageSummary, now_ms};
use rusqlite::{OptionalExtension, params};

use crate::{Database, Result, conversions::parse_json};

impl Database {
    #[allow(clippy::too_many_arguments)]
    pub fn insert_provider_usage(
        &self,
        provider_id: &str,
        conversation_id: Option<&str>,
        message_id: Option<&str>,
        model: Option<&str>,
        prompt_tokens: Option<i64>,
        completion_tokens: Option<i64>,
        total_tokens: Option<i64>,
        raw_usage: Option<&serde_json::Value>,
    ) -> Result<ProviderUsageRecord> {
        let record = ProviderUsageRecord {
            id: iris_common::new_id("usage"),
            provider_id: provider_id.to_string(),
            conversation_id: conversation_id.map(str::to_string),
            message_id: message_id.map(str::to_string),
            model: model.map(str::to_string),
            prompt_tokens,
            completion_tokens,
            total_tokens,
            raw_usage: raw_usage.cloned(),
            created_at: now_ms(),
        };
        let raw = record
            .raw_usage
            .as_ref()
            .map(serde_json::to_string)
            .transpose()?;
        let conn = self.lock();
        conn.execute(
            "INSERT INTO provider_usage
                (id, provider_id, conversation_id, message_id, model,
                 prompt_tokens, completion_tokens, total_tokens, raw_usage, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                record.id,
                record.provider_id,
                record.conversation_id,
                record.message_id,
                record.model,
                record.prompt_tokens,
                record.completion_tokens,
                record.total_tokens,
                raw,
                record.created_at
            ],
        )?;
        Ok(record)
    }

    pub fn provider_usage_summary(&self, provider_id: &str) -> Result<ProviderUsageSummary> {
        let conn = self.lock();
        let summary = conn.query_row(
            "SELECT
                COUNT(*) AS requests,
                COALESCE(SUM(prompt_tokens), 0) AS prompt_tokens,
                COALESCE(SUM(completion_tokens), 0) AS completion_tokens,
                COALESCE(SUM(total_tokens), 0) AS total_tokens,
                MAX(created_at) AS last_used_at
             FROM provider_usage WHERE provider_id = ?1",
            params![provider_id],
            |row| {
                Ok(ProviderUsageSummary {
                    requests: row.get("requests")?,
                    prompt_tokens: row.get("prompt_tokens")?,
                    completion_tokens: row.get("completion_tokens")?,
                    total_tokens: row.get("total_tokens")?,
                    last_used_at: row.get("last_used_at")?,
                })
            },
        )?;
        Ok(summary)
    }

    pub fn list_provider_usage(
        &self,
        provider_id: Option<&str>,
        limit: usize,
    ) -> Result<Vec<ProviderUsageRecord>> {
        let conn = self.lock();
        let limit = limit.clamp(1, 500) as i64;
        let mut out = Vec::new();
        let sql = match provider_id {
            Some(_) => {
                "SELECT * FROM provider_usage WHERE provider_id = ?1
                 ORDER BY created_at DESC LIMIT ?2"
            }
            None => "SELECT * FROM provider_usage ORDER BY created_at DESC LIMIT ?1",
        };
        let mut stmt = conn.prepare(sql)?;
        let map_row = |row: &rusqlite::Row<'_>| -> rusqlite::Result<ProviderUsageRecord> {
            let raw: Option<String> = row.get("raw_usage")?;
            Ok(ProviderUsageRecord {
                id: row.get("id")?,
                provider_id: row.get("provider_id")?,
                conversation_id: row.get("conversation_id")?,
                message_id: row.get("message_id")?,
                model: row.get("model")?,
                prompt_tokens: row.get("prompt_tokens")?,
                completion_tokens: row.get("completion_tokens")?,
                total_tokens: row.get("total_tokens")?,
                raw_usage: raw.map(parse_json),
                created_at: row.get("created_at")?,
            })
        };
        let rows = match provider_id {
            Some(id) => stmt.query_map(params![id, limit], map_row)?,
            None => stmt.query_map(params![limit], map_row)?,
        };
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn latest_provider_usage_model(&self, provider_id: &str) -> Result<Option<String>> {
        let conn = self.lock();
        let model: Option<Option<String>> = conn
            .query_row(
                "SELECT model FROM provider_usage WHERE provider_id = ?1
                 ORDER BY created_at DESC LIMIT 1",
                params![provider_id],
                |row| row.get(0),
            )
            .optional()?;
        Ok(model.flatten())
    }
}
