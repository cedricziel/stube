//! Export and import contracts (design D17): a module writes its household or account
//! data into an archive under standard formats other software can read.

use std::collections::BTreeSet;

use serde::Serialize;

use crate::BoxFuture;
use crate::contributions::{
    AllContributions, Contribution, ContributionError, ContributionValidator, into_result,
};
use crate::ctx::ModuleCtx;
use crate::ids::AccountId;
use crate::problem::Problem;
use crate::scope::TxScope;

/// One standard format an exporter writes, e.g. iCalendar RFC 5545 as `.ics`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[non_exhaustive]
pub struct ExportFormat {
    /// The format's name, e.g. `icalendar`.
    pub name: &'static str,
    /// The standard it follows, e.g. `RFC 5545`.
    pub standard: &'static str,
    /// The file extension without a dot, e.g. `ics`; `*` when the files keep their own.
    pub ext: &'static str,
}

impl ExportFormat {
    /// A format with `name`, `standard` and `ext`.
    #[must_use]
    pub const fn new(name: &'static str, standard: &'static str, ext: &'static str) -> Self {
        Self {
            name,
            standard,
            ext,
        }
    }
}

/// Whose data an export covers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum ExportTarget {
    /// The whole household.
    Household,
    /// One account's own data in the household.
    Account(AccountId),
}

/// A file an exporter writes into the archive.
pub struct FileWriter<'a> {
    inner: &'a mut (dyn std::io::Write + Send),
}

impl std::fmt::Debug for FileWriter<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FileWriter").finish_non_exhaustive()
    }
}

impl FileWriter<'_> {
    /// A writer over `inner`; only the export host builds these.
    #[doc(hidden)]
    #[must_use]
    pub const fn new(inner: &mut (dyn std::io::Write + Send)) -> FileWriter<'_> {
        FileWriter { inner }
    }

    /// Writes the whole buffer.
    ///
    /// # Errors
    ///
    /// `internal` when writing the archive fails.
    pub fn write_all(&mut self, bytes: &[u8]) -> Result<(), Problem> {
        self.inner
            .write_all(bytes)
            .map_err(|error| Problem::internal(&error))
    }
}

/// The archive an exporter writes into.
pub trait ExportSink: Send {
    /// Starts the file at `path`, relative to the module's folder; the returned writer
    /// appends its bytes.
    fn file<'a>(&'a mut self, path: &'a str) -> BoxFuture<'a, Result<FileWriter<'a>, Problem>>;
}

/// A module's exporter: the formats it writes and the code that writes them.
pub trait Exporter: Send + Sync {
    /// The formats the module exports.
    fn formats(&self) -> &'static [ExportFormat];

    /// Writes the data `target` covers in `scope` into `out`, under the module's folder.
    ///
    /// # Errors
    ///
    /// Any failure aborts the export and marks it failed.
    fn export<'a>(
        &'a self,
        ctx: &'a ModuleCtx,
        scope: &'a TxScope,
        target: ExportTarget,
        out: &'a mut dyn ExportSink,
    ) -> BoxFuture<'a, Result<(), Problem>>;
}

/// A file an importer reads from an archive.
pub struct FileReader<'a> {
    inner: &'a mut (dyn std::io::Read + Send),
}

impl std::fmt::Debug for FileReader<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FileReader").finish_non_exhaustive()
    }
}

impl FileReader<'_> {
    /// A reader over `inner`; only an import host builds these.
    #[doc(hidden)]
    #[must_use]
    pub const fn new(inner: &mut (dyn std::io::Read + Send)) -> FileReader<'_> {
        FileReader { inner }
    }

    /// Reads the rest of the file into `bytes`.
    ///
    /// # Errors
    ///
    /// `internal` when reading the archive fails.
    pub fn read_to_end(&mut self, bytes: &mut Vec<u8>) -> Result<(), Problem> {
        self.inner
            .read_to_end(bytes)
            .map(|_| ())
            .map_err(|error| Problem::internal(&error))
    }
}

/// The archive an importer reads from.
pub trait ImportSource: Send {
    /// Opens `path`, relative to the module's folder; `not-found` when absent.
    fn file<'a>(&'a mut self, path: &'a str) -> BoxFuture<'a, Result<FileReader<'a>, Problem>>;
}

/// A module's importer for the formats it reads.
pub trait Importer: Send + Sync {
    /// The formats the module imports.
    fn formats(&self) -> &'static [ExportFormat];

    /// Reads `source` into the household or account `target` in `scope`.
    ///
    /// # Errors
    ///
    /// Any failure aborts the import.
    fn import<'a>(
        &'a self,
        ctx: &'a ModuleCtx,
        scope: &'a TxScope,
        target: ExportTarget,
        source: &'a mut dyn ImportSource,
    ) -> BoxFuture<'a, Result<(), Problem>>;
}

impl Contribution for Box<dyn Exporter> {
    const KIND: &'static str = "exporter";
}

impl Contribution for Box<dyn Importer> {
    const KIND: &'static str = "importer";
}

/// Refuses a module with two exporters or importers, or formats that are incomplete.
#[derive(Debug)]
pub struct ExporterValidator;

impl ContributionValidator for ExporterValidator {
    fn validate(&self, all: &AllContributions) -> Result<(), Vec<ContributionError>> {
        let exporters: Vec<_> = all.get::<Box<dyn Exporter>>().collect();
        let importers: Vec<_> = all.get::<Box<dyn Importer>>().collect();
        let mut errors = Vec::new();
        for (kind, modules) in [
            (
                "exporter",
                exporters
                    .iter()
                    .map(|(m, _)| *m)
                    .collect::<Vec<&'static str>>(),
            ),
            (
                "importer",
                importers
                    .iter()
                    .map(|(m, _)| *m)
                    .collect::<Vec<&'static str>>(),
            ),
        ] {
            let mut seen = BTreeSet::new();
            for module in modules {
                if !seen.insert(module) {
                    errors.push(ContributionError {
                        modules: vec![module],
                        kind,
                        item: module.to_owned(),
                        reason: "contributed more than once".to_owned(),
                    });
                }
            }
        }
        for (module, exporter) in exporters {
            check_formats(&mut errors, module, "exporter", exporter.formats());
        }
        for (module, importer) in importers {
            check_formats(&mut errors, module, "importer", importer.formats());
        }
        into_result(errors)
    }
}

fn check_formats(
    errors: &mut Vec<ContributionError>,
    module: &'static str,
    kind: &'static str,
    formats: &[ExportFormat],
) {
    if formats.is_empty() {
        errors.push(ContributionError {
            modules: vec![module],
            kind,
            item: module.to_owned(),
            reason: "declares no formats".to_owned(),
        });
        return;
    }
    for format in formats {
        if format.name.is_empty() || format.standard.is_empty() || format.ext.is_empty() {
            errors.push(ContributionError {
                modules: vec![module],
                kind,
                item: format.name.to_owned(),
                reason: "a format needs a name, a standard and an extension".to_owned(),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_keeps_its_standard_and_extension() {
        let format = ExportFormat::new("icalendar", "RFC 5545", "ics");

        assert_eq!(format.name, "icalendar");
        assert_eq!(format.standard, "RFC 5545");
        assert_eq!(format.ext, "ics");
    }
}
