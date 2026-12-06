//! Embedded schema migrations.

/// One forward-only schema migration of a module or core component.
///
/// Versions of one source run 1, 2, … without gaps. Migrations change schema
/// only; data changes are jobs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Migration {
    /// Position in the source, starting at 1.
    pub version: u32,
    /// Short description, recorded with the version.
    pub name: &'static str,
    /// The SQL, run in one transaction with the source's schema first on the
    /// `search_path`.
    pub sql: &'static str,
}
