use std::collections::BTreeMap;

use stube_sdk::household_modules::HouseholdModules;
use stube_sdk::{CoreProblem, Principal, Problem};

pub(crate) async fn authorized_source_permissions(
    principal: &Principal,
    household_modules: &dyn HouseholdModules,
    source_permissions: &BTreeMap<String, String>,
) -> Result<BTreeMap<String, String>, Problem> {
    if !principal.scopes().has("core:read") {
        return Err(Problem::core(CoreProblem::Forbidden));
    }
    let household = principal
        .household_id()
        .ok_or_else(|| Problem::core(CoreProblem::HouseholdRequired))?;
    let enabled_modules = household_modules.enabled_set(household).await?;
    Ok(source_permissions
        .iter()
        .filter_map(|(type_name, permission)| {
            let (module, _) = type_name.split_once('/')?;
            (enabled_modules.contains(module) && principal.scopes().has(&format!("{module}:read")))
                .then(|| (type_name.clone(), permission.clone()))
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use stube_sdk::{HouseholdId, Jti, Principal, PrincipalKind, Scopes};

    use super::authorized_source_permissions;
    use crate::testing::EnabledModules;

    fn principal(scopes: &[&str]) -> Principal {
        Principal::mint(
            PrincipalKind::User,
            Jti::new("search-scope-test"),
            scopes.iter().copied().collect::<Scopes>(),
        )
        .with_household_id(HouseholdId::new())
    }

    fn source_permissions() -> BTreeMap<String, String> {
        BTreeMap::from([
            ("files/file".to_owned(), "view".to_owned()),
            ("notes/note".to_owned(), "view".to_owned()),
        ])
    }

    async fn visible_sources(
        modules: &EnabledModules,
        scopes: &[&str],
    ) -> Result<BTreeMap<String, String>, stube_sdk::Problem> {
        authorized_source_permissions(&principal(scopes), modules, &source_permissions()).await
    }

    #[tokio::test]
    async fn files_only_token_sees_only_files() {
        let modules = EnabledModules::with_ids(&["files", "notes"]);

        let visible = visible_sources(&modules, &["core:read", "files:read"])
            .await
            .unwrap();

        assert_eq!(
            visible.keys().map(String::as_str).collect::<Vec<_>>(),
            ["files/file"]
        );
    }

    #[tokio::test]
    async fn missing_core_read_is_forbidden() {
        let modules = EnabledModules::with_ids(&["files"]);

        let problem = visible_sources(&modules, &["files:read"])
            .await
            .unwrap_err();

        assert_eq!(problem.type_uri(), "urn:stube:problem:forbidden");
    }

    #[tokio::test]
    async fn no_module_scope_returns_empty() {
        let modules = EnabledModules::with_ids(&["files", "notes"]);

        let visible = visible_sources(&modules, &["core:read"]).await.unwrap();

        assert!(visible.is_empty());
    }

    #[tokio::test]
    async fn disabled_module_hidden_and_reenabled_visible() {
        let modules = EnabledModules::with_ids(&[]);
        let scopes = ["core:read", "files:read"];
        let disabled = visible_sources(&modules, &scopes).await.unwrap();
        modules.enable("files");
        let enabled = visible_sources(&modules, &scopes).await.unwrap();

        assert!(disabled.is_empty());
        assert_eq!(
            enabled.keys().map(String::as_str).collect::<Vec<_>>(),
            ["files/file"]
        );
    }
}
