use iris_common::{ProviderAccount, ProviderDescriptor, now_ms};
use rusqlite::{OptionalExtension, params};

use crate::{
    Database, Result,
    conversions::{row_to_account, row_to_provider},
};

impl Database {
    pub fn upsert_provider(
        &self,
        id: &str,
        name: &str,
        kind: &str,
        status: &str,
        capabilities: &[String],
    ) -> Result<()> {
        let conn = self.lock();
        conn.execute(
            "INSERT INTO providers (id, name, kind, status, capabilities, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(id) DO UPDATE SET
                name = excluded.name,
                kind = excluded.kind,
                status = excluded.status,
                capabilities = excluded.capabilities,
                updated_at = excluded.updated_at",
            params![
                id,
                name,
                kind,
                status,
                serde_json::to_string(capabilities)?,
                now_ms()
            ],
        )?;
        Ok(())
    }

    pub fn list_providers(&self) -> Result<Vec<ProviderDescriptor>> {
        let conn = self.lock();
        let mut stmt = conn.prepare("SELECT * FROM providers ORDER BY name ASC")?;
        let rows = stmt.query_map([], row_to_provider)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn add_account(&self, provider_id: &str, label: &str) -> Result<ProviderAccount> {
        let account = ProviderAccount {
            id: iris_common::new_id("acct"),
            provider_id: provider_id.to_string(),
            label: label.to_string(),
            connection_status: "disconnected".to_string(),
            created_at: now_ms(),
        };
        let conn = self.lock();
        conn.execute(
            "INSERT INTO accounts (id, provider_id, label, connection_status, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                account.id,
                account.provider_id,
                account.label,
                account.connection_status,
                account.created_at
            ],
        )?;
        Ok(account)
    }

    pub fn list_accounts(&self, provider_id: Option<&str>) -> Result<Vec<ProviderAccount>> {
        let conn = self.lock();
        let mut out = Vec::new();
        match provider_id {
            Some(provider) => {
                let mut stmt = conn.prepare(
                    "SELECT * FROM accounts WHERE provider_id = ?1 ORDER BY created_at ASC",
                )?;
                let rows = stmt.query_map(params![provider], row_to_account)?;
                for row in rows {
                    out.push(row?);
                }
            }
            None => {
                let mut stmt = conn.prepare("SELECT * FROM accounts ORDER BY created_at ASC")?;
                let rows = stmt.query_map([], row_to_account)?;
                for row in rows {
                    out.push(row?);
                }
            }
        }
        Ok(out)
    }

    pub fn set_account_status(&self, account_id: &str, status: &str) -> Result<()> {
        let conn = self.lock();
        let changed = conn.execute(
            "UPDATE accounts SET connection_status = ?1 WHERE id = ?2",
            params![status, account_id],
        )?;
        if changed == 0 {
            return Err(crate::DbError::NotFound(format!("account {account_id}")));
        }
        Ok(())
    }

    pub fn get_account(&self, id: &str) -> Result<Option<ProviderAccount>> {
        let conn = self.lock();
        let account = conn
            .query_row(
                "SELECT * FROM accounts WHERE id = ?1",
                params![id],
                row_to_account,
            )
            .optional()?;
        Ok(account)
    }

    /// Record/update the metadata row for a provider API key stored in the
    /// platform credential manager. The secret itself never reaches SQLite.
    pub fn upsert_credential_account(
        &self,
        provider_id: &str,
        connected: bool,
    ) -> Result<ProviderAccount> {
        let id = format!("acct_{provider_id}_credential");
        let label = "API key (Windows Credential Manager)";
        let status = if connected {
            "connected"
        } else {
            "disconnected"
        };
        let now = now_ms();
        let conn = self.lock();
        conn.execute(
            "INSERT INTO accounts (id, provider_id, label, connection_status, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(id) DO UPDATE SET
                label = excluded.label,
                connection_status = excluded.connection_status",
            params![id, provider_id, label, status, now],
        )?;
        Ok(ProviderAccount {
            id,
            provider_id: provider_id.to_string(),
            label: label.to_string(),
            connection_status: status.to_string(),
            created_at: now,
        })
    }
}
