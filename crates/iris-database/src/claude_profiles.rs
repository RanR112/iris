use iris_common::{CLAUDE_ACCOUNT_SLOTS, ClaudeChromeProfileBinding, now_ms};
use rusqlite::{OptionalExtension, TransactionBehavior, params};

use crate::{Database, DbError, Result};

impl Database {
    pub fn list_claude_profile_bindings(&self) -> Result<Vec<ClaudeChromeProfileBinding>> {
        let conn = self.lock();
        let mut stmt = conn.prepare(
            "SELECT slot, profile_key, profile_name, confirmed_at
             FROM claude_chrome_profiles
             ORDER BY slot ASC",
        )?;
        let rows = stmt.query_map([], row_to_binding)?;
        let mut bindings = Vec::new();
        for row in rows {
            bindings.push(row?);
        }
        Ok(bindings)
    }

    /// Persist a user-selected Chrome profile for a free Claude slot. Each slot
    /// and Chrome profile can be bound at most once at a time; use
    /// `remove_claude_profile_binding` before reusing a slot or profile.
    pub fn confirm_claude_profile_binding(
        &self,
        slot: u8,
        profile_key: &str,
        profile_name: &str,
    ) -> Result<ClaudeChromeProfileBinding> {
        if !CLAUDE_ACCOUNT_SLOTS.contains(&slot) {
            return Err(DbError::InvalidState(format!(
                "Claude account slot must be between 1 and 4, got {slot}"
            )));
        }
        let profile_key = profile_key.trim();
        if profile_key.is_empty() {
            return Err(DbError::InvalidState(
                "Chrome profile key must not be empty".to_string(),
            ));
        }
        if profile_key.len() > 256 {
            return Err(DbError::InvalidState(
                "Chrome profile key is too long".to_string(),
            ));
        }
        let profile_name = profile_name.trim();
        let profile_name = if profile_name.is_empty() {
            profile_key
        } else {
            profile_name
        };
        if profile_name.len() > 512 {
            return Err(DbError::InvalidState(
                "Chrome profile name is too long".to_string(),
            ));
        }

        let confirmed_at = now_ms();
        let mut conn = self.lock();
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if let Some(existing) = tx
            .query_row(
                "SELECT slot, profile_key, profile_name, confirmed_at
                 FROM claude_chrome_profiles
                 WHERE profile_key = ?1",
                params![profile_key],
                row_to_binding,
            )
            .optional()?
        {
            return Err(DbError::InvalidState(format!(
                "Chrome profile '{}' is already used by Claude {}.",
                existing.profile_name, existing.slot
            )));
        }
        if let Some(existing) = tx
            .query_row(
                "SELECT slot, profile_key, profile_name, confirmed_at
                 FROM claude_chrome_profiles
                 WHERE slot = ?1",
                params![slot],
                row_to_binding,
            )
            .optional()?
        {
            return Err(DbError::InvalidState(format!(
                "Claude {slot} already uses Chrome profile '{}'. Remove it first.",
                existing.profile_name
            )));
        }
        tx.execute(
            "INSERT INTO claude_chrome_profiles (slot, profile_key, profile_name, confirmed_at)
             VALUES (?1, ?2, ?3, ?4)",
            params![slot, profile_key, profile_name, confirmed_at],
        )
        .map_err(|err| match err {
            rusqlite::Error::SqliteFailure(code, _)
                if code.code == rusqlite::ErrorCode::ConstraintViolation =>
            {
                DbError::InvalidState(format!(
                    "Claude {slot} or Chrome profile '{profile_key}' is already in use"
                ))
            }
            other => DbError::Sqlite(other),
        })?;
        tx.commit()?;
        Ok(ClaudeChromeProfileBinding {
            slot,
            profile_key: profile_key.to_string(),
            profile_name: profile_name.to_string(),
            confirmed_at,
        })
    }

    /// Remove a Claude slot binding so the number can be reassigned later.
    /// Other slots keep their numbers.
    pub fn remove_claude_profile_binding(
        &self,
        slot: u8,
    ) -> Result<Option<ClaudeChromeProfileBinding>> {
        if !CLAUDE_ACCOUNT_SLOTS.contains(&slot) {
            return Err(DbError::InvalidState(format!(
                "Claude account slot must be between 1 and 4, got {slot}"
            )));
        }
        let mut conn = self.lock();
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let existing = tx
            .query_row(
                "SELECT slot, profile_key, profile_name, confirmed_at
                 FROM claude_chrome_profiles
                 WHERE slot = ?1",
                params![slot],
                row_to_binding,
            )
            .optional()?;
        if existing.is_some() {
            tx.execute(
                "DELETE FROM claude_chrome_profiles WHERE slot = ?1",
                params![slot],
            )?;
        }
        tx.commit()?;
        Ok(existing)
    }
}

fn row_to_binding(row: &rusqlite::Row<'_>) -> rusqlite::Result<ClaudeChromeProfileBinding> {
    Ok(ClaudeChromeProfileBinding {
        slot: row.get(0)?,
        profile_key: row.get(1)?,
        profile_name: row.get(2)?,
        confirmed_at: row.get(3)?,
    })
}
