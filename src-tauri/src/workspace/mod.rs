//! Workspaces: the unit of isolation.
//!
//! A workspace bundles a name, an icon, a home page and — critically — a
//! profile id. Two workspaces pointed at the same site are two independent
//! logins, because [`crate::profiles`] binds each to its own browser data
//! store.

pub mod model;
pub mod repo;
