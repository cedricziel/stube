//! Object resolution (core-foundation design D15): a module turns its own objects'
//! global IDs into summaries another part of the system can render, without calling the
//! module. `POST /api/v1/objects/resolve` groups the IDs, checks `view` once and calls
//! the owning module's resolver.

use time::OffsetDateTime;

use crate::BoxFuture;
use crate::authz::is_valid_type_name;
use crate::contributions::{
    AllContributions, Contribution, ContributionError, ContributionValidator, into_result,
};
use crate::ctx::ModuleCtx;
use crate::ids::{AccountId, GlobalId};
use crate::problem::Problem;
use crate::scope::TxScope;

/// One object as another part of the system renders it. Every field is plain data, so a
/// search result, an activity entry or a share list can show it without calling the
/// module.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObjectSummary {
    /// The object's global ID.
    pub id: GlobalId,
    /// Its object type, e.g. `files/file`.
    pub r#type: String,
    /// The title a client shows.
    pub title: String,
    /// A secondary line, if the object has one.
    pub subtitle: Option<String>,
    /// Whether the subtitle is a path that starts in the caller's own space, so a client can
    /// name that space in the caller's language. Never `true` for somebody else's own space.
    pub in_own_space: bool,
    /// Where the object lies, when that is in the own space of somebody else.
    pub shared_space: Option<SharedSpace>,
    /// What the title and the subtitle are made of, when the module says it.
    pub line: Option<SummaryLine>,
    /// An icon name from [`crate::icons::NAMES`].
    pub icon: String,
    /// The media type, when the object has content.
    pub mime: Option<String>,
    /// When the object last changed.
    pub updated_at: OffsetDateTime,
    /// The client route that opens the object, e.g. `/files/file/<uuid>`.
    pub deep_link: String,
    /// An absolute URL to the object in the web client, when one exists.
    pub web_url: Option<String>,
    /// Whether someone other than the caller is known to have added or last changed the
    /// object, so its title may not be the caller's own words. `false` also when the
    /// module does not know.
    pub by_others: bool,
}

impl ObjectSummary {
    /// A summary with the required fields; `icon` must be a name in
    /// [`crate::icons::NAMES`].
    #[must_use]
    pub fn new(
        id: GlobalId,
        type_name: impl Into<String>,
        title: impl Into<String>,
        icon: impl Into<String>,
        updated_at: OffsetDateTime,
        deep_link: impl Into<String>,
    ) -> Self {
        Self {
            id,
            r#type: type_name.into(),
            title: title.into(),
            subtitle: None,
            in_own_space: false,
            shared_space: None,
            line: None,
            icon: icon.into(),
            mime: None,
            updated_at,
            deep_link: deep_link.into(),
            web_url: None,
            by_others: false,
        }
    }

    /// Sets the subtitle.
    #[must_use]
    pub fn with_subtitle(mut self, subtitle: impl Into<String>) -> Self {
        self.subtitle = Some(subtitle.into());
        self
    }

    /// Sets whether the subtitle is a path that starts in the caller's own space.
    #[must_use]
    pub fn with_in_own_space(mut self, in_own_space: bool) -> Self {
        self.in_own_space = in_own_space;
        self
    }

    /// Says that the object lies in the own space of somebody else, and words the subtitle
    /// (for the space itself the title) accordingly.
    #[must_use]
    pub fn with_shared_space(mut self, space: SharedSpace) -> Self {
        if space.itself {
            self.title = space.title();
            self.subtitle = None;
        } else {
            self.subtitle = Some(space.path());
        }
        self.in_own_space = false;
        self.shared_space = Some(space);
        self
    }

    /// Sets what the title and the subtitle are made of.
    #[must_use]
    pub fn with_line(mut self, line: SummaryLine) -> Self {
        self.line = Some(line);
        self
    }

    /// Sets the media type.
    #[must_use]
    pub fn with_mime(mut self, mime: impl Into<String>) -> Self {
        self.mime = Some(mime.into());
        self
    }

    /// Sets whether someone else added or last changed the object.
    #[must_use]
    pub fn with_by_others(mut self, by_others: bool) -> Self {
        self.by_others = by_others;
        self
    }

    /// Sets the absolute web URL.
    #[must_use]
    pub fn with_web_url(mut self, url: impl Into<String>) -> Self {
        self.web_url = Some(url.into());
        self
    }
}

/// The own space of somebody else, and where in it an object lies. A module names the owner's
/// account; the host adds the name for a reader who may see it. No client gets the account.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SharedSpace {
    /// Whose space it is, when somebody still owns it.
    pub owner: Option<AccountId>,
    /// The owner's name. Only the host sets it.
    pub owner_name: Option<String>,
    /// The folders from the space down to the object.
    pub folders: Vec<String>,
    /// Whether the object is the space itself.
    pub itself: bool,
}

impl SharedSpace {
    /// An object below `folders` in the space of `owner`.
    #[must_use]
    pub const fn new(owner: Option<AccountId>, folders: Vec<String>) -> Self {
        Self {
            owner,
            owner_name: None,
            folders,
            itself: false,
        }
    }

    /// The whole space of `owner`.
    #[must_use]
    pub const fn itself(owner: Option<AccountId>) -> Self {
        Self {
            owner,
            owner_name: None,
            folders: Vec::new(),
            itself: true,
        }
    }

    /// Sets the owner's name.
    #[must_use]
    pub fn with_owner_name(mut self, name: impl Into<String>) -> Self {
        self.owner_name = Some(name.into());
        self
    }

    /// The path in English, such as `Robin › Contracts`, or what the space is called for an
    /// object directly in it.
    #[must_use]
    pub fn path(&self) -> String {
        if self.folders.is_empty() {
            return self.title();
        }
        let space = self.owner_name.as_deref().unwrap_or(SHARED_FILES);
        std::iter::once(space)
            .chain(self.folders.iter().map(String::as_str))
            .collect::<Vec<_>>()
            .join(" › ")
    }

    /// What the space is called in English where it stands alone.
    #[must_use]
    pub fn title(&self) -> String {
        self.owner_name
            .as_deref()
            .map_or_else(|| SHARED_FILES.to_owned(), |name| format!("{name}'s files"))
    }
}

/// What a space is called whose owner the reader is not told.
const SHARED_FILES: &str = "Shared files";

/// The parts of a summary's English subtitle, so that a client can say them in the reader's
/// language. It holds only what the subtitle shows, and the subtitle stays as it is for
/// clients that do not know the parts.
#[non_exhaustive]
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SummaryLine {
    /// The day, as `2027-01-05`.
    pub day: Option<String>,
    /// The time on that day, as `14:00`. `None` with a day means all day.
    pub time: Option<String>,
    /// The time zone, where the subtitle names one.
    pub zone: Option<String>,
    /// What a person wrote, such as a company or a phone number.
    pub about: Option<String>,
    /// The book, calendar or other collection that holds the object.
    pub place: Option<LinePlace>,
    /// Whether the object has no title, so that the summary's title is the module's own word.
    pub untitled: bool,
}

/// The collection that a [`SummaryLine`] names.
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinePlace {
    /// The caller's own one, which the subtitle calls "Private".
    Private,
    /// The one of the whole household, which the subtitle calls "Household".
    Household,
    /// One with a name that a person gave it.
    Named(String),
}

impl SummaryLine {
    /// A line that says nothing yet.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets the day, as `2027-01-05`.
    #[must_use]
    pub fn on_day(mut self, day: impl Into<String>) -> Self {
        self.day = Some(day.into());
        self
    }

    /// Sets the time, as `14:00`, and the time zone where the subtitle names one.
    #[must_use]
    pub fn at_time(mut self, time: impl Into<String>, zone: Option<String>) -> Self {
        self.time = Some(time.into());
        self.zone = zone;
        self
    }

    /// Sets what a person wrote.
    #[must_use]
    pub fn about(mut self, about: impl Into<String>) -> Self {
        self.about = Some(about.into());
        self
    }

    /// Sets the collection that holds the object.
    #[must_use]
    pub fn in_place(mut self, place: LinePlace) -> Self {
        self.place = Some(place);
        self
    }

    /// Sets whether the object has no title.
    #[must_use]
    pub fn with_untitled(mut self, untitled: bool) -> Self {
        self.untitled = untitled;
        self
    }
}

impl LinePlace {
    /// The word for it in an English subtitle.
    #[must_use]
    pub fn english(&self) -> &str {
        match self {
            Self::Private => "Private",
            Self::Household => "Household",
            Self::Named(name) => name,
        }
    }
}

/// Turns the objects of one type into summaries. Contributed as
/// `Box<dyn ObjectResolver>`; one resolver per object type across all modules. The core
/// has already checked `view` for every id, so a resolver never checks permissions.
pub trait ObjectResolver: Send + Sync {
    /// The object type, `<module>/<type>`, whose `<module>` is the contributing module.
    fn object_type(&self) -> &'static str;

    /// Summaries of `ids`, in any order, and only for the ids given. Return partial
    /// summaries where possible: when the whole call answers `not-found`, the core
    /// retries the ids one at a time, so a single missing row does not hide the others.
    fn resolve<'a>(
        &'a self,
        ctx: &'a ModuleCtx,
        scope: &'a TxScope,
        ids: &'a [GlobalId],
    ) -> BoxFuture<'a, Result<Vec<ObjectSummary>, Problem>>;
}

impl Contribution for Box<dyn ObjectResolver> {
    const KIND: &'static str = "object-resolver";

    fn key(&self) -> Option<String> {
        Some(self.object_type().to_owned())
    }
}

/// Refuses a resolver for a type outside the contributing module.
pub(crate) struct ObjectResolverValidator;

impl ContributionValidator for ObjectResolverValidator {
    fn validate(&self, all: &AllContributions) -> Result<(), Vec<ContributionError>> {
        let mut errors = Vec::new();
        for (module, resolver) in all.get::<Box<dyn ObjectResolver>>() {
            let object_type = resolver.object_type();
            if !is_own_type(module, object_type) {
                errors.push(ContributionError {
                    modules: vec![module],
                    kind: <Box<dyn ObjectResolver>>::KIND,
                    item: object_type.to_owned(),
                    reason: format!(
                        "the object type must be `{module}/<type>` with `<type>` matching `[a-z][a-z0-9-]*`, at most 32 characters"
                    ),
                });
                continue;
            }
            // Resolution checks `view` on every id, so the type must declare it; a
            // module that forgot it would fail every resolve request otherwise.
            let declares_view = all.get::<crate::authz::AuthzTypeDef>().any(|(owner, def)| {
                owner == module
                    && format!("{owner}/{}", def.name) == object_type
                    && def
                        .permissions
                        .iter()
                        .any(|permission| permission.name == "view")
            });
            if !declares_view {
                errors.push(ContributionError {
                    modules: vec![module],
                    kind: <Box<dyn ObjectResolver>>::KIND,
                    item: object_type.to_owned(),
                    reason: "the object type declares no `view` permission, which resolution needs"
                        .to_owned(),
                });
            }
        }
        into_result(errors)
    }
}

/// Whether `module` owns `object_type` (`<module>/<type>`).
fn is_own_type(module: &str, object_type: &str) -> bool {
    object_type
        .split_once('/')
        .is_some_and(|(owner, ty)| owner == module && is_valid_type_name(ty))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contributions::{self, Contributions, Validators};
    use crate::{Manifest, Module, ModuleError, ModulesConfig, Registry};

    struct Resolver(&'static str);

    impl ObjectResolver for Resolver {
        fn object_type(&self) -> &'static str {
            self.0
        }

        fn resolve<'a>(
            &'a self,
            _: &'a ModuleCtx,
            _: &'a TxScope,
            _: &'a [GlobalId],
        ) -> BoxFuture<'a, Result<Vec<ObjectSummary>, Problem>> {
            Box::pin(async { Ok(Vec::new()) })
        }
    }

    struct Serving(&'static str, &'static [&'static str]);

    impl Module for Serving {
        fn manifest(&self) -> Manifest {
            Manifest::new(self.0, "0.1.0").contract("^1")
        }

        fn contribute(&self, c: &mut Contributions) -> Result<(), ModuleError> {
            for ty in self.1 {
                let (_, local) = ty.split_once('/').unwrap();
                c.add(crate::authz::AuthzTypeDef::new(local).permission("view", []));
                c.add::<Box<dyn ObjectResolver>>(Box::new(Resolver(ty)));
            }
            Ok(())
        }
    }

    /// Accepts every authz type: the authorization crate owns that validator, which the
    /// SDK cannot depend on.
    struct Accept;

    impl ContributionValidator for Accept {
        fn validate(&self, _: &AllContributions) -> Result<(), Vec<ContributionError>> {
            Ok(())
        }
    }

    fn collect(modules: Vec<Serving>) -> Result<(), Vec<ContributionError>> {
        let mut registry = Registry::default();
        for module in modules {
            registry.register(Box::new(module)).unwrap();
        }
        let order = registry.resolve(&ModulesConfig::default()).unwrap();
        let mut validators = Validators::new();
        validators
            .register::<crate::authz::AuthzTypeDef>(Box::new(Accept))
            .unwrap();
        contributions::collect(&order, &validators).map(|_| ())
    }

    #[test]
    fn second_resolver_for_a_type_is_refused() {
        let errors = collect(vec![
            Serving("files", &["files/file"]),
            Serving("photos", &["files/file"]),
        ])
        .unwrap_err();

        let duplicate = errors
            .iter()
            .find(|e| e.reason == "contributed more than once")
            .expect("the duplicate key is reported");
        assert_eq!(duplicate.modules, ["files", "photos"]);
        assert_eq!(duplicate.item, "files/file");
    }

    #[test]
    fn resolver_for_a_foreign_type_is_refused() {
        let errors = collect(vec![Serving("photos", &["files/file"])]).unwrap_err();

        assert_eq!(errors.len(), 1, "{errors:?}");
        assert_eq!(errors[0].kind, "object-resolver");
        assert_eq!(errors[0].item, "files/file");
        assert!(errors[0].to_string().contains("`photos/<type>`"));
    }

    #[test]
    fn resolver_without_a_view_permission_is_refused() {
        struct NoView;

        impl Module for NoView {
            fn manifest(&self) -> Manifest {
                Manifest::new("photos", "0.1.0").contract("^1")
            }

            fn contribute(&self, c: &mut Contributions) -> Result<(), ModuleError> {
                // The type exists but declares no `view` permission.
                c.add(crate::authz::AuthzTypeDef::new("album").permission("manage", []));
                c.add::<Box<dyn ObjectResolver>>(Box::new(Resolver("photos/album")));
                Ok(())
            }
        }

        let mut registry = Registry::default();
        registry.register(Box::new(NoView)).unwrap();
        let order = registry.resolve(&ModulesConfig::default()).unwrap();
        let errors = contributions::collect(&order, &Validators::new()).unwrap_err();

        let error = errors
            .iter()
            .find(|error| error.item == "photos/album")
            .expect("the resolver without a view permission is reported");
        assert!(error.reason.contains("`view` permission"));
    }

    #[test]
    fn one_resolver_per_own_type_is_accepted() {
        let result = collect(vec![
            Serving("files", &["files/file", "files/folder"]),
            Serving("contacts", &["contacts/contact"]),
        ]);
        assert!(result.is_ok(), "{result:?}");
    }
}
