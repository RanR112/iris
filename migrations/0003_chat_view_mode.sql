-- Chat display mode is stored per conversation (presentation-only).

ALTER TABLE conversations ADD COLUMN view_mode TEXT NOT NULL DEFAULT 'combined';
