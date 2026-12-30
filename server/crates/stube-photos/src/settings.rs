//! Photos' household settings (design D18).

use serde_json::json;
use stube_sdk::SettingsSchema;
use stube_sdk::scope::TxScope;
use stube_sdk::{ModuleCtx, Problem};

use crate::intelligence::Wants;

/// The household key that lets photos be searched for faces.
const FACE_RECOGNITION: &str = "face_recognition";

/// The household key that lets photos be found by what they show.
const SEMANTIC_SEARCH: &str = "semantic_search";

/// The settings schema Photos contributes. Unknown keys are refused, so that nobody turns on
/// something this version does not have.
#[must_use]
pub fn schema() -> SettingsSchema {
    let none = json!({"type": "object", "properties": {}, "additionalProperties": false});
    SettingsSchema::new(
        json!({
            "type": "object",
            "additionalProperties": false,
            "properties": {
                FACE_RECOGNITION: {"type": "boolean", "default": false},
                SEMANTIC_SEARCH: {"type": "boolean", "default": true}
            }
        }),
        none,
    )
}

/// What the household in `scope` lets photo intelligence do.
///
/// # Errors
///
/// The settings service's failure: without the settings nobody may look into photos.
pub(crate) async fn wants(ctx: &ModuleCtx, scope: &TxScope) -> Result<Wants, Problem> {
    let effective = ctx.settings(scope).await?;
    // The service fills in the defaults, so a missing value is a fault and allows nothing.
    let is_on = |key| effective.household.get(key) == Some(&json!(true));
    Ok(Wants {
        embedding: is_on(SEMANTIC_SEARCH),
        faces: is_on(FACE_RECOGNITION),
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use stube_sdk::CompiledSettings;

    fn compiled() -> CompiledSettings {
        CompiledSettings::compile(crate::MODULE_ID, &super::schema()).unwrap()
    }

    #[test]
    fn faces_default_off() {
        let settings = compiled().household().merged(None);
        assert_eq!(settings["face_recognition"], json!(false));
    }

    #[test]
    fn semantic_search_default_on() {
        let settings = compiled().household().merged(None);
        assert_eq!(settings["semantic_search"], json!(true));
    }

    #[test]
    fn only_the_known_switches_are_accepted() {
        let compiled = compiled();
        let household = compiled.household();

        for known in ["face_recognition", "semantic_search"] {
            assert_eq!(household.validate(&json!({known: true})), Ok(()));
            assert!(household.validate(&json!({known: "yes"})).is_err());
        }
        assert!(household.validate(&json!({"unknown": true})).is_err());
    }
}
