//! Photos' household settings (design D18).

use serde_json::json;
use stube_sdk::SettingsSchema;
use stube_sdk::scope::TxScope;
use stube_sdk::{ModuleCtx, Problem};

use crate::intelligence::Wants;

/// The household key that lets photos be searched for faces.
const FACE_RECOGNITION: &str = "face_recognition";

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
                FACE_RECOGNITION: {"type": "boolean", "default": false}
            }
        }),
        none,
    )
}

/// What the household in `scope` lets photo intelligence do.
///
/// # Errors
///
/// The settings service's failure: without the setting nobody may look for faces.
pub(crate) async fn wants(ctx: &ModuleCtx, scope: &TxScope) -> Result<Wants, Problem> {
    let effective = ctx.settings(scope).await?;
    Ok(Wants {
        faces: effective
            .household
            .get(FACE_RECOGNITION)
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false),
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
        assert_eq!(
            compiled().household().merged(None),
            json!({"face_recognition": false})
        );
    }

    #[test]
    fn only_the_known_switch_is_accepted() {
        let compiled = compiled();
        let household = compiled.household();

        assert_eq!(
            household.validate(&json!({"face_recognition": true})),
            Ok(())
        );
        assert!(
            household
                .validate(&json!({"face_recognition": "yes"}))
                .is_err()
        );
        assert!(
            household
                .validate(&json!({"semantic_search": true}))
                .is_err()
        );
    }
}
