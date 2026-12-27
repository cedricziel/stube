//! The kinds the enabled modules contribute.

use std::collections::BTreeMap;

use stube_sdk::contributions::AllContributions;
use stube_sdk::notify::NotificationKind;

/// Every notification kind of this server, by name.
#[derive(Debug, Default)]
pub struct Catalog(BTreeMap<String, NotificationKind>);

impl Catalog {
    /// The kinds among `contributions`; startup already validated them.
    #[must_use]
    pub fn from_contributions(contributions: &AllContributions) -> Self {
        contributions
            .get::<NotificationKind>()
            .map(|(_, kind)| kind.clone())
            .collect()
    }

    /// The kind called `name`.
    #[must_use]
    pub fn get(&self, name: &str) -> Option<&NotificationKind> {
        self.0.get(name)
    }

    /// The categories of the modules `on` accepts, each with one of its kinds, which
    /// carries the category's title and default.
    #[must_use]
    pub fn categories(&self, on: impl Fn(&str) -> bool) -> BTreeMap<&str, &NotificationKind> {
        self.0
            .values()
            .filter(|kind| {
                kind.kind
                    .split_once('.')
                    .is_some_and(|(module, _)| on(module))
            })
            .map(|kind| (kind.category.as_str(), kind))
            .collect()
    }
}

impl FromIterator<NotificationKind> for Catalog {
    fn from_iter<T: IntoIterator<Item = NotificationKind>>(kinds: T) -> Self {
        Self(
            kinds
                .into_iter()
                .map(|kind| (kind.kind.clone(), kind))
                .collect(),
        )
    }
}

#[cfg(test)]
mod tests {
    use stube_sdk::contributions::{Validators, collect};
    use stube_sdk::{Contributions, Manifest, Module, ModuleError, ModulesConfig, Registry};

    use super::*;

    struct Sends(&'static str, &'static str);

    impl Module for Sends {
        fn manifest(&self) -> Manifest {
            Manifest::new(self.0, "0.1.0").contract("^1")
        }

        fn contribute(&self, c: &mut Contributions) -> Result<(), ModuleError> {
            c.add(NotificationKind::new(
                format!("{}.news", self.0),
                self.1,
                "News",
            ));
            Ok(())
        }
    }

    #[test]
    fn categories_come_from_enabled_modules() {
        let mut registry = Registry::default();
        for (module, category) in [("photos", "albums"), ("files", "sharing")] {
            registry
                .register(Box::new(Sends(module, category)))
                .unwrap();
        }
        let order = registry
            .resolve(&ModulesConfig::default().disable("files"))
            .unwrap();
        let collected = collect(&order, &Validators::new()).unwrap();

        let catalog = Catalog::from_contributions(&collected.contributions);

        let categories: Vec<&str> = catalog.categories(|_| true).into_keys().collect();
        assert_eq!(categories, ["albums"]);
    }
}
