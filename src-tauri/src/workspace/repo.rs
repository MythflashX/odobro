//! Persistence for workspaces. Pure data access — no webview or UI concerns.

use rusqlite::{Connection, Row};
use uuid::Uuid;

use crate::error::{Error, Result};
use crate::storage::{now_ms, Database};

use super::model::{NewWorkspace, Workspace, WorkspacePatch, WorkspaceSettings};

const SELECT: &str = "SELECT id, name, icon, accent, base_url, profile_id, position, settings, \
                      created_at, updated_at FROM workspaces";

/// Default landing page for a workspace created without one.
const DEFAULT_BASE_URL: &str = "about:blank";

fn map_row(row: &Row<'_>) -> rusqlite::Result<Workspace> {
    let settings_json: String = row.get("settings")?;
    // A settings blob written by a newer build may not parse. Falling back to
    // defaults keeps the workspace usable instead of hiding it from the list.
    let settings = serde_json::from_str::<WorkspaceSettings>(&settings_json)
        .unwrap_or_default()
        .normalized();

    Ok(Workspace {
        id: row.get("id")?,
        name: row.get("name")?,
        icon: row.get("icon")?,
        accent: row.get("accent")?,
        base_url: row.get("base_url")?,
        profile_id: row.get("profile_id")?,
        position: row.get("position")?,
        settings,
        created_at: row.get("created_at")?,
        updated_at: row.get("updated_at")?,
    })
}

/// Returns every workspace in display order.
pub fn list(db: &Database) -> Result<Vec<Workspace>> {
    db.with(|conn| {
        let sql = format!("{SELECT} ORDER BY position ASC, created_at ASC");
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map([], map_row)?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    })
}

/// Returns a single workspace, or `NotFound`.
pub fn get(db: &Database, id: &str) -> Result<Workspace> {
    db.with(|conn| get_with(conn, id))
}

fn get_with(conn: &Connection, id: &str) -> Result<Workspace> {
    let sql = format!("{SELECT} WHERE id = ?1");
    conn.query_row(&sql, [id], map_row)
        .map_err(|e| match e {
            rusqlite::Error::QueryReturnedNoRows => Error::not_found("workspace", id),
            other => other.into(),
        })
}

fn next_position(conn: &Connection) -> Result<i64> {
    let max: Option<i64> = conn.query_row("SELECT MAX(position) FROM workspaces", [], |r| r.get(0))?;
    Ok(max.map_or(0, |m| m + 1))
}

/// Validates and normalizes a URL entered by the user.
///
/// Accepts bare hosts (`example.com` becomes `https://example.com/`) because
/// typing a scheme in an address bar is friction, but rejects anything that
/// still will not parse so a broken URL cannot be persisted.
///
/// A bare *local* host gets `http` instead — see [`default_scheme_for`].
pub fn normalize_url(input: &str) -> Result<String> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Ok(DEFAULT_BASE_URL.to_string());
    }
    if trimmed == "about:blank" {
        return Ok(trimmed.to_string());
    }

    let candidate = if trimmed.contains("://") {
        trimmed.to_string()
    } else {
        format!("{}://{trimmed}", default_scheme_for(trimmed))
    };

    let url = url::Url::parse(&candidate)?;
    match url.scheme() {
        "http" | "https" | "file" => Ok(url.to_string()),
        scheme => Err(Error::invalid(format!(
            "unsupported url scheme `{scheme}` — only http, https and file are allowed"
        ))),
    }
}

/// Appends the workspace's pinned database to a URL, Odoo-style (`?db=`).
///
/// Only fires when a database is pinned, the URL is http(s), it targets the
/// workspace's own host and port, and no `db` parameter is present already —
/// so browsing another instance from the same workspace, or a URL that pins
/// its own database, is left alone. Anything unparseable passes through
/// untouched; this is a convenience, never a gate.
pub fn pin_database(url: &str, workspace: &crate::workspace::model::Workspace) -> String {
    let Some(db) = workspace
        .settings
        .database
        .as_deref()
        .map(str::trim)
        .filter(|db| !db.is_empty())
    else {
        return url.to_string();
    };

    let (Ok(mut parsed), Ok(base)) = (url::Url::parse(url), url::Url::parse(&workspace.base_url))
    else {
        return url.to_string();
    };

    let same_host = parsed.scheme().starts_with("http")
        && parsed.host_str().is_some()
        && parsed.host_str() == base.host_str()
        && parsed.port_or_known_default() == base.port_or_known_default();
    let already_pinned = parsed.query_pairs().any(|(key, _)| key == "db");

    if same_host && !already_pinned {
        parsed.query_pairs_mut().append_pair("db", db);
    }
    parsed.to_string()
}

/// Picks the scheme to assume for a URL typed without one.
///
/// `https` for the public web, but `http` for anything that resolves to this
/// machine or a private network. A dev server on `localhost:3000` almost never
/// speaks TLS, and silently upgrading it produces a handshake error rather
/// than a page — which reads as a browser bug, because it is one.
///
/// Hosts that could plausibly hold a public certificate are left on `https`;
/// this only relaxes the cases where one is impossible or vanishingly rare.
fn default_scheme_for(input: &str) -> &'static str {
    // Strip anything that is not the authority: path, query, fragment, and any
    // `user:pass@` prefix.
    let authority = input
        .split(['/', '?', '#'])
        .next()
        .unwrap_or_default()
        .rsplit('@')
        .next()
        .unwrap_or_default();

    // A bracketed IPv6 literal is the one case where `:` is not a port marker.
    let host = match authority.strip_prefix('[') {
        Some(rest) => rest.split(']').next().unwrap_or_default(),
        None => authority.split(':').next().unwrap_or_default(),
    };

    if is_local_host(host) {
        "http"
    } else {
        "https"
    }
}

/// Whether `host` names this machine or a private network.
fn is_local_host(host: &str) -> bool {
    let host = host.trim_end_matches('.').to_ascii_lowercase();

    if host == "localhost" || host.ends_with(".localhost") {
        return true;
    }
    // `.local` is mDNS: names resolved on the LAN, never publicly certified.
    if host.ends_with(".local") {
        return true;
    }

    match host.parse::<std::net::IpAddr>() {
        Ok(std::net::IpAddr::V4(v4)) => {
            v4.is_loopback() || v4.is_private() || v4.is_link_local() || v4.is_unspecified()
        }
        Ok(std::net::IpAddr::V6(v6)) => {
            // `is_unique_local`/`is_unicast_link_local` are still unstable, so
            // the two prefixes are matched directly: fc00::/7 and fe80::/10.
            let first = v6.segments()[0];
            v6.is_loopback()
                || v6.is_unspecified()
                || (first & 0xfe00) == 0xfc00
                || (first & 0xffc0) == 0xfe80
        }
        // Not an IP literal, and not a name we recognise as local.
        Err(_) => false,
    }
}

/// Inserts a new workspace along with a freshly minted profile id.
pub fn create(db: &Database, input: NewWorkspace) -> Result<Workspace> {
    let name = input.name.trim();
    if name.is_empty() {
        return Err(Error::invalid("workspace name cannot be empty"));
    }

    let base_url = normalize_url(input.base_url.as_deref().unwrap_or(""))?;
    let settings = input.settings.unwrap_or_default().normalized();
    let now = now_ms();

    let workspace = Workspace {
        id: Uuid::new_v4().to_string(),
        name: name.to_string(),
        icon: input.icon.unwrap_or_else(|| "globe".to_string()),
        accent: input.accent,
        base_url,
        profile_id: Uuid::new_v4().to_string(),
        position: 0, // replaced inside the transaction
        settings,
        created_at: now,
        updated_at: now,
    };

    db.transaction(|tx| {
        let position = next_position(tx)?;
        tx.execute(
            "INSERT INTO workspaces (id, name, icon, accent, base_url, profile_id, position, \
             settings, created_at, updated_at) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
            rusqlite::params![
                workspace.id,
                workspace.name,
                workspace.icon,
                workspace.accent,
                workspace.base_url,
                workspace.profile_id,
                position,
                serde_json::to_string(&workspace.settings)?,
                workspace.created_at,
                workspace.updated_at,
            ],
        )?;
        get_with(tx, &workspace.id)
    })
}

/// Applies a partial update.
pub fn update(db: &Database, id: &str, patch: WorkspacePatch) -> Result<Workspace> {
    db.transaction(|tx| {
        let mut ws = get_with(tx, id)?;

        if let Some(name) = patch.name {
            let name = name.trim().to_string();
            if name.is_empty() {
                return Err(Error::invalid("workspace name cannot be empty"));
            }
            ws.name = name;
        }
        if let Some(icon) = patch.icon {
            ws.icon = icon;
        }
        if let Some(accent) = patch.accent {
            ws.accent = accent;
        }
        if let Some(base_url) = patch.base_url {
            ws.base_url = normalize_url(&base_url)?;
        }
        if let Some(settings) = patch.settings {
            ws.settings = settings.normalized();
        }
        ws.updated_at = now_ms();

        tx.execute(
            "UPDATE workspaces SET name=?2, icon=?3, accent=?4, base_url=?5, settings=?6, \
             updated_at=?7 WHERE id=?1",
            rusqlite::params![
                ws.id,
                ws.name,
                ws.icon,
                ws.accent,
                ws.base_url,
                serde_json::to_string(&ws.settings)?,
                ws.updated_at,
            ],
        )?;
        Ok(ws)
    })
}

/// Deletes a workspace and returns the record so the caller can clean up its
/// profile directory on disk.
pub fn delete(db: &Database, id: &str) -> Result<Workspace> {
    db.transaction(|tx| {
        let ws = get_with(tx, id)?;
        tx.execute("DELETE FROM workspaces WHERE id = ?1", [id])?;
        Ok(ws)
    })
}

/// Copies a workspace's configuration under a new name.
///
/// The clone gets a **new profile id**, so it starts logged out. Duplicating is
/// for "same site, second account", which is the whole point of the app.
pub fn duplicate(db: &Database, id: &str) -> Result<Workspace> {
    let source = get(db, id)?;
    create(
        db,
        NewWorkspace {
            name: unique_name(db, &source.name)?,
            icon: Some(source.icon),
            accent: source.accent,
            base_url: Some(source.base_url),
            settings: Some(source.settings),
        },
    )
}

/// Produces `"Name copy"`, `"Name copy 2"`, … avoiding existing names.
fn unique_name(db: &Database, base: &str) -> Result<String> {
    let existing: Vec<String> = db.with(|conn| {
        let mut stmt = conn.prepare("SELECT name FROM workspaces")?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    })?;

    let candidate = format!("{base} copy");
    if !existing.iter().any(|n| n == &candidate) {
        return Ok(candidate);
    }
    for n in 2..1000 {
        let candidate = format!("{base} copy {n}");
        if !existing.iter().any(|x| x == &candidate) {
            return Ok(candidate);
        }
    }
    Err(Error::Conflict("too many copies of that workspace".into()))
}

/// Rewrites display order from an explicit list of ids.
pub fn reorder(db: &Database, ordered_ids: &[String]) -> Result<Vec<Workspace>> {
    db.transaction(|tx| {
        for (index, id) in ordered_ids.iter().enumerate() {
            let changed = tx.execute(
                "UPDATE workspaces SET position = ?2 WHERE id = ?1",
                rusqlite::params![id, index as i64],
            )?;
            if changed == 0 {
                return Err(Error::not_found("workspace", id));
            }
        }
        let sql = format!("{SELECT} ORDER BY position ASC, created_at ASC");
        let mut stmt = tx.prepare(&sql)?;
        let rows = stmt.query_map([], map_row)?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    })
}

/// Replaces a workspace's profile id, returning `(old_profile_id, workspace)`.
///
/// Used by "Reset workspace": the record keeps its identity and settings while
/// its browser data is orphaned for deletion.
pub fn rotate_profile(db: &Database, id: &str) -> Result<(String, Workspace)> {
    db.transaction(|tx| {
        let ws = get_with(tx, id)?;
        let old = ws.profile_id.clone();
        let new_profile = Uuid::new_v4().to_string();
        tx.execute(
            "UPDATE workspaces SET profile_id = ?2, updated_at = ?3 WHERE id = ?1",
            rusqlite::params![id, new_profile, now_ms()],
        )?;
        Ok((old, get_with(tx, id)?))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db() -> Database {
        Database::open_in_memory().unwrap()
    }

    fn new(name: &str) -> NewWorkspace {
        NewWorkspace {
            name: name.into(),
            icon: None,
            accent: None,
            base_url: Some("example.com".into()),
            settings: None,
        }
    }

    #[test]
    fn pin_database_appends_only_on_the_workspace_host() {
        let db = db();
        let mut ws = create(
            &db,
            NewWorkspace {
                name: "Odoo".into(),
                icon: None,
                accent: None,
                base_url: Some("http://localhost:9018".into()),
                settings: None,
            },
        )
        .unwrap();
        ws.settings.database = Some("pti-live-4-7-26".into());

        assert_eq!(
            pin_database("http://localhost:9018/odoo", &ws),
            "http://localhost:9018/odoo?db=pti-live-4-7-26"
        );
        // Another instance browsed from the same workspace is left alone.
        assert_eq!(
            pin_database("http://localhost:9099/odoo", &ws),
            "http://localhost:9099/odoo"
        );
        // An explicit db in the URL always wins.
        assert_eq!(
            pin_database("http://localhost:9018/odoo?db=other", &ws),
            "http://localhost:9018/odoo?db=other"
        );
        // Non-web URLs pass through untouched.
        assert_eq!(pin_database("about:blank", &ws), "about:blank");

        ws.settings.database = Some("   ".into());
        assert_eq!(
            pin_database("http://localhost:9018/odoo", &ws),
            "http://localhost:9018/odoo"
        );
        ws.settings.database = None;
        assert_eq!(
            pin_database("http://localhost:9018/odoo", &ws),
            "http://localhost:9018/odoo"
        );
    }

    #[test]
    fn create_assigns_increasing_positions() {
        let db = db();
        let a = create(&db, new("A")).unwrap();
        let b = create(&db, new("B")).unwrap();
        assert_eq!(a.position, 0);
        assert_eq!(b.position, 1);
    }

    #[test]
    fn create_normalizes_bare_host() {
        let db = db();
        let ws = create(&db, new("A")).unwrap();
        assert_eq!(ws.base_url, "https://example.com/");
    }

    #[test]
    fn create_rejects_blank_name() {
        let db = db();
        let err = create(&db, new("   ")).unwrap_err();
        assert_eq!(err.kind(), "invalid");
    }

    #[test]
    fn normalize_url_rejects_dangerous_schemes() {
        assert!(normalize_url("javascript:alert(1)").is_err());
        assert!(normalize_url("data:text/html,<h1>x").is_err());
        assert!(normalize_url("https://ok.dev").is_ok());
        assert_eq!(normalize_url("").unwrap(), "about:blank");
    }

    #[test]
    fn a_bare_public_host_is_assumed_to_be_https() {
        assert_eq!(normalize_url("example.com").unwrap(), "https://example.com/");
        assert_eq!(
            normalize_url("api.example.com:8443/v1").unwrap(),
            "https://api.example.com:8443/v1"
        );
    }

    /// The regression: a dev server does not speak TLS, so upgrading it turns
    /// a working address into a handshake error.
    #[test]
    fn a_bare_local_host_is_assumed_to_be_http() {
        for input in [
            "localhost:9099",
            "localhost",
            "127.0.0.1:8080",
            "0.0.0.0:3000",
            "192.168.1.20",
            "10.0.0.5:5173",
            "172.16.4.4",
            "[::1]:9099",
            "app.localhost:1234",
            "printer.local",
        ] {
            let url = normalize_url(input).unwrap();
            assert!(
                url.starts_with("http://"),
                "`{input}` should default to http, got `{url}`"
            );
        }
    }

    #[test]
    fn an_explicit_scheme_always_wins() {
        assert_eq!(
            normalize_url("https://localhost:9099").unwrap(),
            "https://localhost:9099/"
        );
        assert_eq!(
            normalize_url("http://example.com").unwrap(),
            "http://example.com/"
        );
    }

    #[test]
    fn a_public_host_that_merely_looks_local_stays_https() {
        // Substrings, not suffixes: none of these resolve to this machine.
        for input in ["localhost.example.com", "notlocalhost", "10.0.0.5.example.com"] {
            assert!(
                normalize_url(input).unwrap().starts_with("https://"),
                "`{input}` should not be treated as local"
            );
        }
    }

    #[test]
    fn credentials_do_not_hide_the_host() {
        assert!(normalize_url("user:pw@localhost:9099")
            .unwrap()
            .starts_with("http://"));
        assert!(normalize_url("user@example.com/x")
            .unwrap()
            .starts_with("https://"));
    }

    #[test]
    fn each_workspace_gets_a_distinct_profile() {
        let db = db();
        let a = create(&db, new("A")).unwrap();
        let b = create(&db, new("B")).unwrap();
        assert_ne!(a.profile_id, b.profile_id);
    }

    #[test]
    fn duplicate_creates_a_fresh_profile() {
        let db = db();
        let a = create(&db, new("Mail")).unwrap();
        let copy = duplicate(&db, &a.id).unwrap();

        assert_eq!(copy.name, "Mail copy");
        assert_eq!(copy.base_url, a.base_url);
        assert_ne!(
            copy.profile_id, a.profile_id,
            "a duplicate must start logged out"
        );
    }

    #[test]
    fn duplicate_twice_does_not_collide() {
        let db = db();
        let a = create(&db, new("Mail")).unwrap();
        duplicate(&db, &a.id).unwrap();
        let second = duplicate(&db, &a.id).unwrap();
        assert_eq!(second.name, "Mail copy 2");
    }

    #[test]
    fn update_can_clear_accent() {
        let db = db();
        let ws = create(
            &db,
            NewWorkspace {
                accent: Some("#ff0000".into()),
                ..new("A")
            },
        )
        .unwrap();

        let cleared = update(
            &db,
            &ws.id,
            WorkspacePatch {
                accent: Some(None),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(cleared.accent, None);

        // An absent key leaves the value alone.
        let untouched = update(&db, &ws.id, WorkspacePatch::default()).unwrap();
        assert_eq!(untouched.accent, None);
    }

    #[test]
    fn reorder_rewrites_positions() {
        let db = db();
        let a = create(&db, new("A")).unwrap();
        let b = create(&db, new("B")).unwrap();
        let c = create(&db, new("C")).unwrap();

        let ordered = reorder(&db, &[c.id.clone(), a.id.clone(), b.id.clone()]).unwrap();
        assert_eq!(
            ordered.iter().map(|w| w.name.as_str()).collect::<Vec<_>>(),
            vec!["C", "A", "B"]
        );
    }

    #[test]
    fn reorder_is_atomic_when_an_id_is_bogus() {
        let db = db();
        let a = create(&db, new("A")).unwrap();
        let b = create(&db, new("B")).unwrap();

        let err = reorder(&db, &[b.id.clone(), "nope".into(), a.id.clone()]).unwrap_err();
        assert_eq!(err.kind(), "not_found");

        // The partial write must have rolled back.
        let after = list(&db).unwrap();
        assert_eq!(after[0].name, "A");
    }

    #[test]
    fn rotate_profile_keeps_identity_but_swaps_storage() {
        let db = db();
        let ws = create(&db, new("A")).unwrap();
        let (old, rotated) = rotate_profile(&db, &ws.id).unwrap();

        assert_eq!(old, ws.profile_id);
        assert_eq!(rotated.id, ws.id);
        assert_eq!(rotated.name, ws.name);
        assert_ne!(rotated.profile_id, ws.profile_id);
    }

    #[test]
    fn get_missing_reports_not_found() {
        let db = db();
        assert_eq!(get(&db, "missing").unwrap_err().kind(), "not_found");
    }

    #[test]
    fn corrupt_settings_blob_falls_back_to_defaults() {
        let db = db();
        let ws = create(&db, new("A")).unwrap();
        db.with(|c| {
            c.execute(
                "UPDATE workspaces SET settings = 'not json' WHERE id = ?1",
                [&ws.id],
            )?;
            Ok(())
        })
        .unwrap();

        let recovered = get(&db, &ws.id).unwrap();
        assert!(recovered.settings.javascript_enabled);
    }
}
