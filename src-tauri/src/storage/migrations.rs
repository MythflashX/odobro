//! Forward-only schema migrations keyed off SQLite's `user_version` pragma.
//!
//! Each entry runs exactly once, in order. Never edit a shipped migration —
//! append a new one instead.

use rusqlite::Connection;

use crate::error::Result;

/// Ordered list of migration scripts. Index + 1 is the resulting `user_version`.
const MIGRATIONS: &[&str] = &[
    // v1 — initial schema
    r#"
    CREATE TABLE workspaces (
        id            TEXT PRIMARY KEY NOT NULL,
        name          TEXT NOT NULL,
        icon          TEXT NOT NULL DEFAULT 'globe',
        accent        TEXT,
        base_url      TEXT NOT NULL,
        profile_id    TEXT NOT NULL UNIQUE,
        position      INTEGER NOT NULL,
        settings      TEXT NOT NULL DEFAULT '{}',
        created_at    INTEGER NOT NULL,
        updated_at    INTEGER NOT NULL
    );

    CREATE INDEX idx_workspaces_position ON workspaces (position);

    CREATE TABLE preferences (
        key   TEXT PRIMARY KEY NOT NULL,
        value TEXT NOT NULL
    );

    CREATE TABLE plugins (
        id        TEXT PRIMARY KEY NOT NULL,
        enabled   INTEGER NOT NULL DEFAULT 1,
        manifest  TEXT NOT NULL,
        installed_at INTEGER NOT NULL
    );
    "#,
];

/// The `user_version` a freshly migrated database reports.
pub const LATEST_VERSION: i64 = MIGRATIONS.len() as i64;

/// Applies every migration newer than the database's current `user_version`.
pub fn apply(conn: &Connection) -> Result<()> {
    let current: i64 = conn.pragma_query_value(None, "user_version", |row| row.get(0))?;
    if current >= LATEST_VERSION {
        // The common case on every launch after the first — skip the loop
        // entirely rather than re-checking each migration.
        return Ok(());
    }

    for (index, script) in MIGRATIONS.iter().enumerate() {
        let version = index as i64 + 1;
        if version <= current {
            continue;
        }
        conn.execute_batch(script)?;
        // `pragma_update` will not interpolate a bound parameter here, so the
        // version is formatted in. It is derived from a compile-time constant,
        // never from user input.
        conn.pragma_update(None, "user_version", version)?;
        tracing::debug!(version, "applied migration");
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn is_idempotent() {
        let conn = Connection::open_in_memory().unwrap();
        apply(&conn).unwrap();
        // A second run must not fail on "table already exists".
        apply(&conn).unwrap();

        let version: i64 = conn
            .pragma_query_value(None, "user_version", |r| r.get(0))
            .unwrap();
        assert_eq!(version, LATEST_VERSION);
    }

    #[test]
    fn creates_expected_tables() {
        let conn = Connection::open_in_memory().unwrap();
        apply(&conn).unwrap();

        for table in ["workspaces", "preferences", "plugins"] {
            let found: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?1",
                    [table],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(found, 1, "missing table {table}");
        }
    }
}
