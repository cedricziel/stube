//! Dates (change `calendar-birthdays`): a module shows the days on which another module's
//! objects fall, such as birthdays, without calling that module or keeping a copy. The owning
//! module contributes a [`DateSource`]; readers use [`ModuleCtx::dates`](crate::ModuleCtx::dates),
//! which needs the `dates` capability.
//!
//! Unlike a [`ContentSource`](crate::ContentSource), a source checks access itself: the
//! objects may have no access rule of their own, so the core cannot.
//!
//! # WIT
//!
//! `wit/dates.wit` maps [`Dates`] to the host interface `dates` and [`DateSource`] to the
//! guest export `date-source`.

use std::ops::Range;

use time::Date;

use crate::BoxFuture;
use crate::content::is_own_type;
use crate::contributions::{
    AllContributions, Contribution, ContributionError, ContributionValidator, into_result,
};
use crate::ctx::ModuleCtx;
use crate::ids::GlobalId;
use crate::problem::Problem;
use crate::scope::TxScope;

/// An object that falls on a day.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct DatedObject {
    /// An object of the module that offers it.
    pub object: GlobalId,
    /// Its current revision.
    pub etag: String,
    /// What to call it.
    pub title: String,
    /// The day.
    pub date: Date,
    /// The day it goes back to, when its year is known: for a birthday, the day of birth.
    pub since: Option<Date>,
}

impl DatedObject {
    /// `object`, called `title`, on `date`.
    #[must_use]
    pub const fn new(object: GlobalId, etag: String, title: String, date: Date) -> Self {
        Self {
            object,
            etag,
            title,
            date,
            since: None,
        }
    }

    /// The same, going back to `since`.
    #[must_use]
    pub const fn with_since(mut self, since: Date) -> Self {
        self.since = Some(since);
        self
    }
}

/// The dated objects in a range, by day.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct DatedObjects {
    /// One item for each day on which an object falls.
    pub items: Vec<DatedObject>,
    /// Some are missing.
    pub incomplete: bool,
}

impl DatedObjects {
    /// `items`, of which some are missing when `incomplete`.
    #[must_use]
    pub const fn new(items: Vec<DatedObject>, incomplete: bool) -> Self {
        Self { items, incomplete }
    }
}

/// Offers the dates of one kind of the contributing module, e.g. `contacts/birthday`.
/// Contributed as `Box<dyn DateSource>`; one source per kind across all modules.
pub trait DateSource: Send + Sync {
    /// The kind, `<module>/<name>`, whose `<module>` is the contributing module.
    fn kind(&self) -> &'static str;

    /// Those in `range` that the caller of `scope` may see now, at most `limit`, by day.
    /// `None` when the caller has no access to any, for example without the scope for this
    /// module. Runs in the owning module's context with the caller's own scope; the core has
    /// checked only that the module is on, so **this must check access**.
    fn dates<'a>(
        &'a self,
        ctx: &'a ModuleCtx,
        scope: &'a TxScope,
        range: Range<Date>,
        limit: usize,
    ) -> BoxFuture<'a, Result<Option<DatedObjects>, Problem>>;
}

impl Contribution for Box<dyn DateSource> {
    const KIND: &'static str = "date-source";

    fn key(&self) -> Option<String> {
        Some(self.kind().to_owned())
    }
}

/// Reads the dates that other modules offer; reached through
/// [`ModuleCtx::dates`](crate::ModuleCtx::dates).
pub trait Dates: Send + Sync {
    /// The dates of `kind` in `range` that the caller of `scope` may see now, at most `limit`,
    /// by day. `None` when nobody offers `kind`, its module is off in the household, or the
    /// caller has no access to any. A job or event scope has no caller and gets `forbidden`.
    ///
    /// Finish an open transaction first: the source begins its own.
    fn read<'a>(
        &'a self,
        scope: &'a TxScope,
        kind: &'a str,
        range: Range<Date>,
        limit: usize,
    ) -> BoxFuture<'a, Result<Option<DatedObjects>, Problem>>;
}

/// Refuses a kind outside the contributing module.
pub(crate) struct DateSourceValidator;

impl ContributionValidator for DateSourceValidator {
    fn validate(&self, all: &AllContributions) -> Result<(), Vec<ContributionError>> {
        let errors = all
            .get::<Box<dyn DateSource>>()
            .filter(|(module, source)| !is_own_type(module, source.kind()))
            .map(|(module, source)| ContributionError {
                modules: vec![module],
                kind: <Box<dyn DateSource>>::KIND,
                item: source.kind().to_owned(),
                reason: format!(
                    "the kind must be `{module}/<name>` with `<name>` matching `[a-z][a-z0-9-]*`, at most 32 characters"
                ),
            })
            .collect();
        into_result(errors)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contributions::{self, Contributions, Validators};
    use crate::{Manifest, Module, ModuleError, ModulesConfig, Registry};

    struct Source(&'static str);

    impl DateSource for Source {
        fn kind(&self) -> &'static str {
            self.0
        }

        fn dates<'a>(
            &'a self,
            _: &'a ModuleCtx,
            _: &'a TxScope,
            _: Range<Date>,
            _: usize,
        ) -> BoxFuture<'a, Result<Option<DatedObjects>, Problem>> {
            Box::pin(async { Ok(None) })
        }
    }

    struct Offering(&'static [&'static str]);

    impl Module for Offering {
        fn manifest(&self) -> Manifest {
            Manifest::new("contacts", "0.1.0").contract("^1.53")
        }

        fn contribute(&self, c: &mut Contributions) -> Result<(), ModuleError> {
            for kind in self.0 {
                c.add::<Box<dyn DateSource>>(Box::new(Source(kind)));
            }
            Ok(())
        }
    }

    fn collect(kinds: &'static [&'static str]) -> Result<(), Vec<ContributionError>> {
        let mut registry = Registry::default();
        registry.register(Box::new(Offering(kinds))).unwrap();
        let order = registry.resolve(&ModulesConfig::default()).unwrap();
        contributions::collect(&order, &Validators::new()).map(|_| ())
    }

    #[test]
    fn two_sources_of_one_kind_stop_the_start() {
        assert!(collect(&["contacts/birthday", "contacts/anniversary"]).is_ok());

        let errors = collect(&["contacts/birthday", "contacts/birthday"]).unwrap_err();

        assert_eq!(errors.len(), 1);
        assert_eq!(errors[0].item, "contacts/birthday");
        assert_eq!(errors[0].reason, "contributed more than once");
    }

    #[test]
    fn kind_of_another_module_is_refused() {
        let errors = collect(&["calendar/birthday", "birthday", "contacts/Birthday"]).unwrap_err();

        let items: Vec<_> = errors.iter().map(|error| error.item.as_str()).collect();
        assert_eq!(
            items,
            ["calendar/birthday", "birthday", "contacts/Birthday"]
        );
        assert!(errors[0].to_string().contains("`contacts/<name>`"));
    }
}
