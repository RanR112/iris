-- Claude-in-Chrome account slots selected manually in Iris Settings.
-- A slot and a Chrome profile key are each bound at most once at a time;
-- removing a slot row makes that Claude number available again without
-- shifting the other slots.
CREATE TABLE claude_chrome_profiles (
    slot INTEGER PRIMARY KEY CHECK (slot BETWEEN 1 AND 4),
    profile_key TEXT NOT NULL UNIQUE,
    profile_name TEXT NOT NULL,
    confirmed_at INTEGER NOT NULL
);
