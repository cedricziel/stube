//! What tags are on (change `object-tags`): a photo and the file it is made from have the same
//! tags, because the core keeps them on the file. The module that makes its objects from those
//! of another one contributes a [`TagSubject`]. Objects without one have tags of their own.
//!
//! # WIT
//!
//! `wit/tags.wit` maps [`TagSubject`] to the guest export `tag-subject`.

use crate::BoxFuture;
use crate::content::is_own_type;
use crate::contributions::{
    AllContributions, Contribution, ContributionError, ContributionValidator, into_result,
};
use crate::ctx::ModuleCtx;
use crate::ids::GlobalId;
use crate::objects::ObjectSummary;
use crate::problem::Problem;
use crate::scope::TxScope;

/// Objects of one type of the contributing module that are made from objects of another type,
/// one from one, as `photos/asset` from `files/file`. Contributed as `Box<dyn TagSubject>`; one
/// per object type across all modules.
///
/// It checks no access: the core asks only about objects that the caller may `view`, and checks
/// each answer before anybody sees it. No method gets more than
/// [`MAX_BATCH`](crate::authz::MAX_BATCH) IDs.
pub trait TagSubject: Send + Sync {
    /// The type of the objects, `<module>/<type>`, whose `<module>` is the contributing module.
    fn object_type(&self) -> &'static str;

    /// The type that they are made from, which itself is made from nothing.
    fn original_type(&self) -> &'static str;

    /// For each of `ids` what it is made from, as `(object, original)`. Leaves out unknown ones.
    fn originals<'a>(
        &'a self,
        ctx: &'a ModuleCtx,
        scope: &'a TxScope,
        ids: &'a [GlobalId],
    ) -> BoxFuture<'a, Result<Vec<(GlobalId, GlobalId)>, Problem>>;

    /// What is made from each of `originals`, as `(original, object)`. Leaves out those from
    /// which nothing is made.
    fn made_from<'a>(
        &'a self,
        ctx: &'a ModuleCtx,
        scope: &'a TxScope,
        originals: &'a [GlobalId],
    ) -> BoxFuture<'a, Result<Vec<(GlobalId, GlobalId)>, Problem>>;

    /// Summaries of those `ids` that can have tags although the type's
    /// [`ObjectResolver`](crate::ObjectResolver) leaves them out on purpose, as the one of
    /// Photos does with videos, for which nobody can make a link. Nothing by default.
    fn unresolved<'a>(
        &'a self,
        _ctx: &'a ModuleCtx,
        _scope: &'a TxScope,
        _ids: &'a [GlobalId],
    ) -> BoxFuture<'a, Result<Vec<ObjectSummary>, Problem>> {
        Box::pin(async { Ok(Vec::new()) })
    }
}

impl Contribution for Box<dyn TagSubject> {
    const KIND: &'static str = "tag-subject";

    fn key(&self) -> Option<String> {
        Some(self.object_type().to_owned())
    }
}

/// Refuses a type of another module, and an original that is itself made from something.
pub(crate) struct TagSubjectValidator;

impl ContributionValidator for TagSubjectValidator {
    fn validate(&self, all: &AllContributions) -> Result<(), Vec<ContributionError>> {
        let made: Vec<_> = all
            .get::<Box<dyn TagSubject>>()
            .map(|(_, subject)| subject.object_type())
            .collect();
        let mut errors = Vec::new();
        for (module, subject) in all.get::<Box<dyn TagSubject>>() {
            let original = subject.original_type();
            let is_type = original.split_once('/').is_some_and(|(owner, kind)| {
                GlobalId::from_parts(owner, kind, uuid::Uuid::now_v7()).is_ok()
            });
            let reason = if !is_own_type(module, subject.object_type()) {
                format!("the object type must be `{module}/<type>`")
            } else if !is_type {
                format!("`{original}` is no object type")
            } else if made.contains(&original) {
                format!("`{original}` is itself made from something")
            } else {
                continue;
            };
            errors.push(ContributionError {
                modules: vec![module],
                kind: <Box<dyn TagSubject>>::KIND,
                item: subject.object_type().to_owned(),
                reason,
            });
        }
        into_result(errors)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contributions::{self, Contributions, Validators};
    use crate::{Manifest, Module, ModuleError, ModulesConfig, Registry};

    struct Made(&'static str, &'static str);

    impl TagSubject for Made {
        fn object_type(&self) -> &'static str {
            self.0
        }

        fn original_type(&self) -> &'static str {
            self.1
        }

        fn originals<'a>(
            &'a self,
            _: &'a ModuleCtx,
            _: &'a TxScope,
            _: &'a [GlobalId],
        ) -> BoxFuture<'a, Result<Vec<(GlobalId, GlobalId)>, Problem>> {
            Box::pin(async { Ok(Vec::new()) })
        }

        fn made_from<'a>(
            &'a self,
            _: &'a ModuleCtx,
            _: &'a TxScope,
            _: &'a [GlobalId],
        ) -> BoxFuture<'a, Result<Vec<(GlobalId, GlobalId)>, Problem>> {
            Box::pin(async { Ok(Vec::new()) })
        }
    }

    struct Offering(&'static [(&'static str, &'static str)]);

    impl Module for Offering {
        fn manifest(&self) -> Manifest {
            Manifest::new("photos", "0.1.0").contract("^1.69")
        }

        fn contribute(&self, c: &mut Contributions) -> Result<(), ModuleError> {
            for (made, original) in self.0 {
                c.add::<Box<dyn TagSubject>>(Box::new(Made(made, original)));
            }
            Ok(())
        }
    }

    fn reasons(subjects: &'static [(&'static str, &'static str)]) -> Vec<String> {
        let mut registry = Registry::default();
        registry.register(Box::new(Offering(subjects))).unwrap();
        let order = registry.resolve(&ModulesConfig::default()).unwrap();
        let found = contributions::collect(&order, &Validators::new());
        let errors = found.err().unwrap_or_default();
        errors.into_iter().map(|error| error.reason).collect()
    }

    #[test]
    fn only_own_types_are_made_from_something() {
        let none: [String; 0] = [];
        assert_eq!(reasons(&[("photos/asset", "files/file")]), none);
        for (wrong, reason) in [
            (&[("files/file", "photos/asset")], "must be `photos/<type>`"),
            (&[("photos/asset", "file")], "`file` is no object type"),
            (&[("photos/asset", "/file")], "`/file` is no object type"),
            (
                &[("photos/asset", "Files/file")],
                "`Files/file` is no object type",
            ),
            (&[("photos/asset", "photos/asset")], "is itself made from"),
        ] {
            let found = reasons(wrong);
            assert!(found[0].contains(reason), "{found:?}");
        }
        let twice = &[
            ("photos/asset", "files/file"),
            ("photos/asset", "files/folder"),
        ];
        assert_eq!(reasons(twice), ["contributed more than once"]);
    }
}
