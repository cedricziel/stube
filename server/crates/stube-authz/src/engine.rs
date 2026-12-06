//! Check evaluation (design D5): expand the principal into its subject set, then walk
//! the object's permission graph. Every error denies.

use std::collections::BTreeSet;

use sqlx::PgConnection;
use stube_sdk::authz::{AuthzError, SubjectRef};
use stube_sdk::principal::Role;
use stube_sdk::{HouseholdId, HouseholdTx, Principal, PrincipalKind};
use uuid::Uuid;

use crate::schema::HOUSEHOLD;
use crate::write::internal;

/// The most nested steps (computed usersets, arrows, group nesting) a walk takes.
pub const MAX_DEPTH: usize = 32;

/// The relation name of a household role.
#[must_use]
pub const fn role_relation(role: Role) -> &'static str {
    match role {
        Role::Owner => "owner",
        Role::Admin => "admin",
        Role::Member => "member",
        Role::Guest => "guest",
    }
}

/// `S(principal)`: every subject a tuple may name to grant the principal something.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SubjectSet {
    subjects: BTreeSet<SubjectRef>,
    /// The principal's household role, read by virtual household relations.
    role: Option<Role>,
    /// Group nesting went deeper than [`MAX_DEPTH`]; results are not cached.
    truncated: bool,
}

impl SubjectSet {
    /// Whether `subject` is in the set.
    #[must_use]
    pub fn contains(&self, subject: &SubjectRef) -> bool {
        self.subjects.contains(subject)
    }

    /// The subjects.
    pub fn iter(&self) -> impl Iterator<Item = &SubjectRef> {
        self.subjects.iter()
    }

    /// The household role the set was expanded with.
    #[must_use]
    pub const fn role(&self) -> Option<Role> {
        self.role
    }

    /// Whether group nesting was cut at [`MAX_DEPTH`].
    #[must_use]
    pub const fn truncated(&self) -> bool {
        self.truncated
    }

    /// The set as parallel arrays `(types, ids, relations)` for SQL, with `''` for a
    /// direct subject.
    pub(crate) fn columns(&self) -> (Vec<String>, Vec<Uuid>, Vec<String>) {
        let mut columns = (Vec::new(), Vec::new(), Vec::new());
        for s in &self.subjects {
            columns.0.push(s.type_name.clone());
            columns.1.push(s.id);
            columns.2.push(s.relation.clone().unwrap_or_default());
        }
        columns
    }
}

/// Expands `principal` in the transaction's household (design D5).
///
/// # Errors
///
/// [`AuthzError::HouseholdRequired`] for a principal bound to no household or to
/// another household than the transaction; [`AuthzError::Forbidden`] for a
/// non-link principal without an account; [`AuthzError::Internal`] when the
/// database fails.
pub async fn expand(tx: &mut HouseholdTx, principal: &Principal) -> Result<SubjectSet, AuthzError> {
    let household = tx.household();
    if principal.household_id() != Some(household) {
        return Err(AuthzError::HouseholdRequired);
    }
    if principal.kind() == PrincipalKind::Link {
        // Link principals hold only their link, re-checked against the live link
        // row; share links arrive with authorization group 11, so until then no link
        // is valid and the set stays empty (fail closed).
        return Ok(SubjectSet::default());
    }
    let Some(account) = principal.account_id() else {
        return Err(AuthzError::Forbidden);
    };
    let role = principal.membership_role();
    let mut set = SubjectSet {
        role,
        ..SubjectSet::default()
    };
    set.subjects
        .insert(SubjectRef::new("core/account", account.uuid()));
    for relation in role.map(household_usersets).unwrap_or_default() {
        set.subjects
            .insert(SubjectRef::new(HOUSEHOLD, household.uuid()).with_relation(*relation));
    }
    expand_groups(tx.conn(), household, &mut set).await?;
    Ok(set)
}

/// The household audiences a role belongs to: members `view` and `edit`, guests
/// `view` only.
const fn household_usersets(role: Role) -> &'static [&'static str] {
    match role {
        Role::Owner | Role::Admin | Role::Member => &["view", "edit"],
        Role::Guest => &["view"],
    }
}

/// Adds `core/group:G#member` for every group whose unexpired `member` tuples name a
/// subject already in the set, level by level up to [`MAX_DEPTH`]; the set doubles as
/// the visited set, so cycles end.
async fn expand_groups(
    conn: &mut PgConnection,
    household: HouseholdId,
    set: &mut SubjectSet,
) -> Result<(), AuthzError> {
    let mut frontier: Vec<SubjectRef> = set
        .subjects
        .iter()
        .filter(|s| s.type_name == "core/account")
        .cloned()
        .collect();
    let mut depth = 0;
    // One probe past the limit tells a chain exactly MAX_DEPTH deep from a deeper one.
    while !frontier.is_empty() && depth <= MAX_DEPTH {
        let frontier_set = SubjectSet {
            subjects: frontier.iter().cloned().collect(),
            ..SubjectSet::default()
        };
        let (types, ids, relations) = frontier_set.columns();
        let groups: Vec<Uuid> = sqlx::query_scalar(
            "SELECT DISTINCT object_id FROM core.authz_tuples \
              WHERE household_id = $1 AND object_type = 'core/group' AND relation = 'member' \
                AND (subject_type, subject_id, coalesce(subject_relation, '')) IN \
                    (SELECT * FROM unnest($2::text[], $3::uuid[], $4::text[])) \
                AND (expires_at IS NULL OR expires_at > clock_timestamp())",
        )
        .bind(household)
        .bind(types)
        .bind(ids)
        .bind(relations)
        .fetch_all(&mut *conn)
        .await
        .map_err(internal)?;
        let found = groups
            .into_iter()
            .map(|g| SubjectRef::new("core/group", g).with_relation("member"));
        if depth == MAX_DEPTH {
            // Groups beyond the limit stay out of the set; their existence marks it.
            if found.into_iter().any(|g| !set.subjects.contains(&g)) {
                set.truncated = true;
                tracing::warn!(%household, "group nesting deeper than {MAX_DEPTH}");
            }
            break;
        }
        frontier = found.filter(|g| set.subjects.insert(g.clone())).collect();
        depth += 1;
    }
    Ok(())
}

#[cfg(test)]
#[expect(
    clippy::many_single_char_names,
    reason = "tests follow the spec's names: H, X, A, B"
)]
mod tests {
    use stube_sdk::authz::{ObjectRef, SubjectRef, TupleKey, TupleWrite};
    use stube_sdk::{HouseholdId, HouseholdTx, Principal};
    use uuid::Uuid;

    use crate::test_support::{Fixture, link_principal, test_schema, user};

    fn group() -> ObjectRef {
        ObjectRef::new("core/group", Uuid::now_v7())
    }

    fn members(g: &ObjectRef) -> SubjectRef {
        SubjectRef::new("core/group", g.id).with_relation("member")
    }

    fn account_of(p: &Principal) -> SubjectRef {
        SubjectRef::new("core/account", p.account_id().unwrap().uuid())
    }

    async fn add(tx: &mut HouseholdTx, h: HouseholdId, keys: Vec<TupleKey>) {
        let writes: Vec<TupleWrite> = keys.into_iter().map(TupleWrite::permanent).collect();
        crate::write::write(tx, &test_schema(), &user(h, "admin"), &writes, &[])
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn nested_group_member_is_expanded() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let x = user(h, "member");
        let (kids, family, other) = (group(), group(), group());
        let mut tx = fx.tx(h).await;
        add(
            &mut tx,
            h,
            vec![
                TupleKey::new(kids.clone(), "member", account_of(&x)),
                TupleKey::new(family.clone(), "member", members(&kids)),
                TupleKey::new(
                    other.clone(),
                    "member",
                    SubjectRef::new("core/account", Uuid::now_v7()),
                ),
            ],
        )
        .await;

        let set = super::expand(&mut tx, &x).await.unwrap();

        assert!(set.contains(&account_of(&x)));
        assert!(set.contains(&members(&kids)) && set.contains(&members(&family)));
        assert!(!set.contains(&members(&other)));
        let view = SubjectRef::new("core/household", h.uuid()).with_relation("view");
        let edit = SubjectRef::new("core/household", h.uuid()).with_relation("edit");
        assert!(set.contains(&view) && set.contains(&edit));
        assert!(!set.truncated());

        // A guest is in the household's `view` audience only.
        let guest = user(h, "guest");
        let set = super::expand(&mut tx, &guest).await.unwrap();
        assert!(set.contains(&view) && !set.contains(&edit));
    }

    #[tokio::test]
    async fn group_chain_of_exactly_32_is_not_truncated() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let x = user(h, "member");
        let groups: Vec<ObjectRef> = (0..33).map(|_| group()).collect();
        let mut keys = vec![TupleKey::new(groups[0].clone(), "member", account_of(&x))];
        keys.extend(
            groups
                .windows(2)
                .map(|w| TupleKey::new(w[1].clone(), "member", members(&w[0]))),
        );
        let mut tx = fx.tx(h).await;
        // 32 levels: the account's group and 31 above it.
        add(&mut tx, h, keys[..32].to_vec()).await;

        let set = super::expand(&mut tx, &x).await.unwrap();
        assert!(!set.truncated());
        assert!(set.contains(&members(&groups[31])));

        // One more level is cut and marks the set.
        add(&mut tx, h, keys[32..].to_vec()).await;
        let set = super::expand(&mut tx, &x).await.unwrap();
        assert!(set.truncated());
        assert!(!set.contains(&members(&groups[32])));
    }

    #[tokio::test]
    async fn group_cycle_terminates() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let x = user(h, "member");
        let (a, b) = (group(), group());
        let mut tx = fx.tx(h).await;
        add(
            &mut tx,
            h,
            vec![
                TupleKey::new(a.clone(), "member", members(&b)),
                TupleKey::new(b.clone(), "member", members(&a)),
                TupleKey::new(a.clone(), "member", account_of(&x)),
            ],
        )
        .await;

        let set = super::expand(&mut tx, &x).await.unwrap();

        assert!(set.contains(&members(&a)) && set.contains(&members(&b)));
        assert!(!set.truncated());
        // Someone in neither group gets neither.
        let y = user(h, "member");
        let set = super::expand(&mut tx, &y).await.unwrap();
        assert!(!set.contains(&members(&a)) && !set.contains(&members(&b)));
    }

    #[tokio::test]
    async fn instance_admin_flag_adds_nothing() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let mut tx = fx.tx(h).await;
        let admin = Principal::mint(
            stube_sdk::PrincipalKind::User,
            stube_sdk::Jti::new("t"),
            ["instance:admin"].into_iter().collect(),
        )
        .with_account_id(stube_sdk::AccountId::new())
        .with_household_id(h)
        .with_membership_role(stube_sdk::principal::Role::Guest);
        let plain = user(h, "guest");

        let with_flag = super::expand(&mut tx, &admin).await.unwrap();
        let without = super::expand(&mut tx, &plain).await.unwrap();

        let view = SubjectRef::new("core/household", h.uuid()).with_relation("view");
        let expected = |p: &Principal| vec![account_of(p), view.clone()];
        assert_eq!(
            with_flag.iter().cloned().collect::<Vec<_>>(),
            expected(&admin)
        );
        assert_eq!(
            without.iter().cloned().collect::<Vec<_>>(),
            expected(&plain)
        );
        assert_eq!(with_flag.role(), without.role());
    }

    #[tokio::test]
    async fn agent_principal_expands_to_its_account() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let mut tx = fx.tx(h).await;
        let account = stube_sdk::AccountId::new();
        let agent = Principal::mint(
            stube_sdk::PrincipalKind::Agent,
            stube_sdk::Jti::new("t"),
            stube_sdk::Scopes::default(),
        )
        .with_account_id(account)
        .with_household_id(h)
        .with_membership_role(stube_sdk::principal::Role::Member);

        let set = super::expand(&mut tx, &agent).await.unwrap();

        assert!(set.contains(&SubjectRef::new("core/account", account.uuid())));
        // Until share links exist, a link principal holds nothing.
        let set = super::expand(&mut tx, &link_principal(h)).await.unwrap();
        assert_eq!(set.iter().count(), 0);
    }

    #[tokio::test]
    async fn household_less_principal_is_error() {
        let fx = Fixture::new().await;
        let h = fx.household("H").await;
        let other = fx.household("O").await;
        let mut tx = fx.tx(h).await;
        let admin = Principal::mint(
            stube_sdk::PrincipalKind::User,
            stube_sdk::Jti::new("t"),
            ["instance:admin"].into_iter().collect(),
        )
        .with_account_id(stube_sdk::AccountId::new());

        assert_eq!(
            super::expand(&mut tx, &admin).await.unwrap_err(),
            stube_sdk::AuthzError::HouseholdRequired
        );
        assert_eq!(
            super::expand(&mut tx, &user(other, "owner"))
                .await
                .unwrap_err(),
            stube_sdk::AuthzError::HouseholdRequired
        );
    }
}
