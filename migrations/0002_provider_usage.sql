-- Phase 4: provider usage tracking (raw API usage normalized at write time).

CREATE TABLE provider_usage (
    id TEXT PRIMARY KEY,
    provider_id TEXT NOT NULL,
    conversation_id TEXT,
    message_id TEXT,
    model TEXT,
    prompt_tokens INTEGER,
    completion_tokens INTEGER,
    total_tokens INTEGER,
    raw_usage TEXT,
    created_at INTEGER NOT NULL
);

CREATE INDEX idx_provider_usage_provider ON provider_usage(provider_id, created_at DESC);
