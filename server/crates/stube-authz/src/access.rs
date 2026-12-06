//! Not found versus forbidden (design D10).

use stube_sdk::authz::{Access, AuthzError, ObjectRef};
use stube_sdk::{HouseholdTx, Principal};

use crate::engine::Engine;

impl Engine {
    /// [`Access::Allowed`] when `principal` holds `required` on `object`; otherwise
    /// [`Access::Forbidden`] when it holds the type's visibility permission (it sees
    /// the object) and [`Access::NotFound`] when it does not, which is also what a
    /// nonexistent object yields.
    ///
    /// # Errors
    ///
    /// As [`Engine::check`].
    pub async fn access(
        &self,
        tx: &mut HouseholdTx,
        principal: &Principal,
        required: &str,
        object: &ObjectRef,
    ) -> Result<Access, AuthzError> {
        if self.check(tx, principal, required, object).await? {
            return Ok(Access::Allowed);
        }
        let visibility = self
            .schema()
            .get(&object.type_name)
            .map(|ty| ty.def().visibility.clone())
            .ok_or_else(|| AuthzError::Undeclared {
                type_name: object.type_name.clone(),
                name: None,
            })?;
        if self.check(tx, principal, &visibility, object).await? {
            Ok(Access::Forbidden)
        } else {
            Ok(Access::NotFound)
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use stube_sdk::authz::{Access, ObjectRef, SubjectRef, TupleKey, TupleWrite};
    use uuid::Uuid;

    use crate::engine::Engine;
    use crate::test_support::{Fixture, test_schema, user};

    #[tokio::test]
    async fn invisible_object_is_not_found() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let x = user(h, "member");
        let engine = Engine::new(Arc::new(test_schema()));
        let mut tx = fx.tx(h).await;
        let existing = ObjectRef::new("files/folder", Uuid::now_v7());
        let owner = SubjectRef::new("core/account", Uuid::now_v7());
        let add = [TupleWrite::permanent(TupleKey::new(
            existing.clone(),
            "owner",
            owner,
        ))];
        engine
            .write(&mut tx, &user(h, "admin"), &add, &[])
            .await
            .unwrap();
        let missing = ObjectRef::new("files/folder", Uuid::now_v7());

        // An object X cannot see and one that does not exist look the same.
        assert_eq!(
            engine
                .access(&mut tx, &x, "delete", &existing)
                .await
                .unwrap(),
            Access::NotFound
        );
        assert_eq!(
            engine
                .access(&mut tx, &x, "delete", &missing)
                .await
                .unwrap(),
            Access::NotFound
        );
        assert_eq!(
            Access::NotFound.require().unwrap_err().type_uri(),
            "urn:stube:problem:not-found"
        );
    }

    #[tokio::test]
    async fn visible_but_not_editable_is_forbidden() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let x = user(h, "member");
        let engine = Engine::new(Arc::new(test_schema()));
        let mut tx = fx.tx(h).await;
        let f = ObjectRef::new("files/folder", Uuid::now_v7());
        let viewer = SubjectRef::new("core/account", x.account_id().unwrap().uuid());
        let add = [TupleWrite::permanent(TupleKey::new(
            f.clone(),
            "viewer",
            viewer,
        ))];
        engine
            .write(&mut tx, &user(h, "admin"), &add, &[])
            .await
            .unwrap();

        assert_eq!(
            engine.access(&mut tx, &x, "delete", &f).await.unwrap(),
            Access::Forbidden
        );
        assert_eq!(
            engine.access(&mut tx, &x, "view", &f).await.unwrap(),
            Access::Allowed
        );
        assert_eq!(
            Access::Forbidden.require().unwrap_err().type_uri(),
            "urn:stube:problem:forbidden"
        );
    }
}
