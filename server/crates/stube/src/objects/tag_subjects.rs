//! What tags are on (object-tags design D4): asks the modules whose objects are made from those
//! of others. Each runs in its own context with the scope of the caller, and the caller of these
//! functions checks access to what they answer.

use stube_sdk::{CoreProblem, GlobalId, ModuleCtx, ObjectSummary, Principal, Problem};
use stube_sdk::{TagSubject, TxScope};

use super::{Api, MAX_RESOLVE_IDS, internal};

fn type_of(id: &GlobalId) -> String {
    format!("{}/{}", id.module(), id.type_name())
}

impl Api {
    fn tag_subjects(&self) -> impl Iterator<Item = (&'static str, &dyn TagSubject)> {
        self.0
            .contributions
            .get::<Box<dyn TagSubject>>()
            .map(|(module, subject)| (module, subject.as_ref()))
    }

    pub(super) fn has_tag_subject(&self, module: &str) -> bool {
        self.tag_subjects().any(|(owner, _)| owner == module)
    }

    /// The context of `module`, or none when it is off in the household.
    async fn running(
        &self,
        scope: &TxScope,
        module: &'static str,
    ) -> Result<Option<ModuleCtx>, Problem> {
        let modules = &self.0.household_modules;
        if !modules.is_enabled(scope.household(), module).await? {
            return Ok(None);
        }
        let contexts = &self.0.contexts;
        let ctx = contexts
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(module)
            .cloned();
        ctx.map(Some)
            .ok_or_else(|| Problem::core(CoreProblem::NotReady))
    }

    /// The type from which objects of `type_name` are made.
    pub(crate) fn original_type(&self, type_name: &str) -> Option<&'static str> {
        self.tag_subjects()
            .find(|(_, subject)| subject.object_type() == type_name)
            .map(|(_, subject)| subject.original_type())
    }

    /// What those of `ids` are made from that are made from something, as `(object, original)`.
    pub(crate) async fn originals(
        &self,
        principal: &Principal,
        ids: &[GlobalId],
    ) -> Result<Vec<(GlobalId, GlobalId)>, Problem> {
        let scope = TxScope::from_principal(principal)?;
        let mut found = Vec::new();
        for (module, subject) in self.tag_subjects() {
            let (made, original) = (subject.object_type(), subject.original_type());
            let asked = of_type(ids, made);
            if asked.is_empty() {
                continue;
            }
            let Some(ctx) = self.running(&scope, module).await? else {
                continue;
            };
            let pairs = subject.originals(&ctx, &scope, &asked).await;
            let pairs = pairs.map_err(|error| internal(&error))?;
            found.extend(
                pairs
                    .into_iter()
                    .filter(|(id, from)| asked.contains(id) && type_of(from) == original),
            );
        }
        Ok(found)
    }

    /// What is made from `originals`, as `(original, object)`.
    pub(crate) async fn made_from(
        &self,
        principal: &Principal,
        originals: &[GlobalId],
    ) -> Result<Vec<(GlobalId, GlobalId)>, Problem> {
        let scope = TxScope::from_principal(principal)?;
        let mut found = Vec::new();
        for (module, subject) in self.tag_subjects() {
            let asked = of_type(originals, subject.original_type());
            if asked.is_empty() {
                continue;
            }
            let Some(ctx) = self.running(&scope, module).await? else {
                continue;
            };
            let pairs = subject.made_from(&ctx, &scope, &asked).await;
            let pairs = pairs.map_err(|error| internal(&error))?;
            let asked: std::collections::BTreeSet<_> = asked.into_iter().collect();
            found.extend(
                pairs.into_iter().filter(|(from, id)| {
                    asked.contains(from) && type_of(id) == subject.object_type()
                }),
            );
        }
        Ok(found)
    }

    /// Those of `ids` that the caller may view and that only tags name, because the resolver of
    /// their type leaves them out.
    pub(super) async fn unresolved(
        &self,
        scope: &TxScope,
        principal: &Principal,
        ids: &[GlobalId],
    ) -> Result<Vec<ObjectSummary>, Problem> {
        let mut found = Vec::new();
        for (module, subject) in self.tag_subjects() {
            let asked = of_type(ids, subject.object_type());
            if asked.is_empty() || self.resolver(subject.object_type()).is_none() {
                continue;
            }
            let Some(ctx) = self.running(scope, module).await? else {
                continue;
            };
            let visible = self.visible(scope, principal, "view", &asked).await?;
            let visible: Vec<GlobalId> = visible.into_iter().collect();
            for ids_at_once in visible.chunks(MAX_RESOLVE_IDS) {
                let some = subject.unresolved(&ctx, scope, ids_at_once).await;
                let some = some.map_err(|error| internal(&error))?;
                let asked = ids_at_once.iter().collect();
                found.extend(some.into_iter().filter(|some| super::accepts(some, &asked)));
            }
        }
        Ok(found)
    }
}

fn of_type(ids: &[GlobalId], type_name: &str) -> Vec<GlobalId> {
    let of_type = ids.iter().filter(|id| type_of(id) == type_name);
    of_type.cloned().collect()
}
