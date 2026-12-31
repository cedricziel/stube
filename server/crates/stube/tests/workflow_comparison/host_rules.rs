use super::*;
use stube_sdk::{Jti, PrincipalKind};

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[expect(
    clippy::too_many_lines,
    reason = "one scenario for every hidden or missing source and target"
)]
async fn hidden_source_or_list_matches_missing() {
    let w = World::new().await;
    let actor = full(&w);
    let own_table = table(&w.pantry, "pantry", &actor, "Own").await;
    let list_a = list(&w.lists, w.f.home, w.f.account, "Own list").await;
    let approvals = w.rules.comparison_approvals().unwrap();

    let mut problems = Vec::new();

    let stranger = w.f.stranger().await;
    let other_actor = member(stranger, w.f.other, &[]);
    let other_table = table(&w.pantry, "pantry", &other_actor, "Other household").await;
    let result = checked(
        &w,
        approvals,
        &actor,
        &other_table.source,
        &list_a,
        input(&list_a, "Oat milk"),
    )
    .await;
    problems.push(hidden(result));

    let private_account = w.f.new_member().await;
    let private_actor = member(private_account, w.f.home, &[]);
    let private_table = table(&w.pantry, "pantry", &private_actor, "Private").await;
    let result = checked(
        &w,
        approvals,
        &actor,
        &private_table.source,
        &list_a,
        input(&list_a, "Oat milk"),
    )
    .await;
    problems.push(hidden(result));

    let missing = ComparisonSource {
        collection: gid("pantry", "collection", Uuid::now_v7()),
        row: gid("pantry", "record", Uuid::now_v7()),
        stock: gid("pantry", "field", Uuid::now_v7()),
        minimum: gid("pantry", "field", Uuid::now_v7()),
    };
    let result = checked(
        &w,
        approvals,
        &actor,
        &missing,
        &list_a,
        input(&list_a, "Oat milk"),
    )
    .await;
    problems.push(hidden(result));

    let plain_table = table(&w.plain, "plain", &actor, "Plain").await;
    let result = checked(
        &w,
        approvals,
        &actor,
        &plain_table.source,
        &list_a,
        input(&list_a, "Oat milk"),
    )
    .await;
    problems.push(hidden(result));

    let ghost = ComparisonSource {
        collection: gid("ghost", "collection", Uuid::now_v7()),
        row: gid("ghost", "record", Uuid::now_v7()),
        stock: gid("ghost", "field", Uuid::now_v7()),
        minimum: gid("ghost", "field", Uuid::now_v7()),
    };
    let result = checked(
        &w,
        approvals,
        &actor,
        &ghost,
        &list_a,
        input(&list_a, "Oat milk"),
    )
    .await;
    problems.push(hidden(result));

    let hidden_list = list(&w.lists, w.f.home, private_account, "Private list").await;
    let result = checked(
        &w,
        approvals,
        &actor,
        &own_table.source,
        &hidden_list,
        input(&hidden_list, "Oat milk"),
    )
    .await;
    problems.push(hidden(result));

    let missing_list = gid("lists", "list", Uuid::now_v7());
    let result = checked(
        &w,
        approvals,
        &actor,
        &own_table.source,
        &missing_list,
        input(&missing_list, "Oat milk"),
    )
    .await;
    problems.push(hidden(result));

    w.toggle("pantry", false);
    let result = checked(
        &w,
        approvals,
        &actor,
        &own_table.source,
        &list_a,
        input(&list_a, "Oat milk"),
    )
    .await;
    problems.push(hidden(result));

    w.toggle("pantry", true);
    w.toggle("lists", false);
    let result = checked(
        &w,
        approvals,
        &actor,
        &own_table.source,
        &list_a,
        input(&list_a, "Oat milk"),
    )
    .await;
    problems.push(hidden(result));

    assert!(problems.windows(2).all(|pair| pair[0] == pair[1]));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn missing_scope_is_forbidden() {
    let w = World::new().await;
    let actor = full(&w);
    let table = table(&w.pantry, "pantry", &actor, "Pantry").await;
    let list_a = list(&w.lists, w.f.home, w.f.account, "Groceries").await;
    let rule = gid("rules", "rule", Uuid::now_v7());
    let approvals = w.rules.comparison_approvals().unwrap();
    let binding = Uuid::now_v7();
    let mut tx = w.begin(&actor).await;
    approvals
        .bind(&actor, &mut tx, &table.source, binding, 1, CONSUMER)
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let no_read = scoped(&actor, &[WRITE_SCOPE]);
    let spec = approval(
        &rule,
        binding,
        &table.source,
        &list_a,
        input(&list_a, "Oat milk"),
    );
    let result = checked(
        &w,
        approvals,
        &no_read,
        &table.source,
        &list_a,
        input(&list_a, "Oat milk"),
    )
    .await;
    forbidden(result);
    let fresh = Uuid::now_v7();
    let mut tx = w.begin(&no_read).await;
    let bind = approvals
        .bind(&no_read, &mut tx, &table.source, fresh, 1, CONSUMER)
        .await;
    tx.rollback().await.unwrap();
    forbidden(bind);
    assert_eq!(binding_count(&w.f, fresh).await, 0);
    forbidden(confirmed(&w, approvals, &no_read, &spec).await);
    assert_eq!(approval_count(&w.f, binding).await, 0);

    let no_write = scoped(&actor, &[READ_SCOPE]);
    let result = checked(
        &w,
        approvals,
        &no_write,
        &table.source,
        &list_a,
        input(&list_a, "Oat milk"),
    )
    .await;
    forbidden(result);
    forbidden(confirmed(&w, approvals, &no_write, &spec).await);
    assert_eq!(approval_count(&w.f, binding).await, 0);

    let read_only_binding = Uuid::now_v7();
    let mut tx = w.begin(&no_write).await;
    approvals
        .bind(
            &no_write,
            &mut tx,
            &table.source,
            read_only_binding,
            1,
            CONSUMER,
        )
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(binding_count(&w.f, read_only_binding).await, 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[expect(
    clippy::too_many_lines,
    reason = "the grant loss and the disabled source scenarios share the same steps"
)]
async fn turning_off_works_without_the_source() {
    {
        let w = World::new().await;
        let creator_account = w.f.new_member().await;
        let owner_account = w.f.new_member().await;
        let creator = member(creator_account, w.f.home, &[READ_SCOPE, WRITE_SCOPE]);
        let owner = member(owner_account, w.f.home, &[]);
        let table = table(&w.pantry, "pantry", &owner, "Shared").await;
        let revision = grant(
            &w.pantry,
            &owner,
            table.id,
            table.revision,
            creator_account,
            Some(Role::Reader),
        )
        .await;
        let list_a = list(&w.lists, w.f.home, creator_account, "Groceries").await;
        let rule = gid("rules", "rule", Uuid::now_v7());
        let approvals = w.rules.comparison_approvals().unwrap();
        let binding = Uuid::now_v7();

        let mut tx = w.begin(&creator).await;
        approvals
            .bind(&creator, &mut tx, &table.source, binding, 1, CONSUMER)
            .await
            .unwrap();
        let spec = approval(
            &rule,
            binding,
            &table.source,
            &list_a,
            input(&list_a, "Oat milk"),
        );
        approvals.confirm(&creator, &mut tx, spec).await.unwrap();
        tx.commit().await.unwrap();
        assert_eq!(approval_count(&w.f, binding).await, 1);

        let other_account = w.f.new_member().await;
        let other = member(other_account, w.f.home, &[READ_SCOPE, WRITE_SCOPE]);
        let mut tx = w.begin(&other).await;
        let denied = approvals
            .disable(&other, &mut tx, binding, 1, CONSUMER)
            .await;
        tx.rollback().await.unwrap();
        hidden(denied);
        assert_eq!(
            binding_state(&w.f, binding).await.unwrap().0,
            Some(table.id)
        );

        grant(&w.pantry, &owner, table.id, revision, creator_account, None).await;
        let disable_actor = member(creator_account, w.f.home, &[]);
        let mut tx = w.begin(&disable_actor).await;
        approvals
            .disable(&disable_actor, &mut tx, binding, 1, CONSUMER)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        assert_eq!(binding_state(&w.f, binding).await.unwrap().0, None);
    }

    {
        let w = World::new().await;
        let creator_account = w.f.new_member().await;
        let owner_account = w.f.new_member().await;
        let creator = member(creator_account, w.f.home, &[READ_SCOPE, WRITE_SCOPE]);
        let owner = member(owner_account, w.f.home, &[]);
        let table = table(&w.pantry, "pantry", &owner, "Shared").await;
        grant(
            &w.pantry,
            &owner,
            table.id,
            table.revision,
            creator_account,
            Some(Role::Reader),
        )
        .await;
        let list_a = list(&w.lists, w.f.home, creator_account, "Groceries").await;
        let rule = gid("rules", "rule", Uuid::now_v7());
        let approvals = w.rules.comparison_approvals().unwrap();
        let binding = Uuid::now_v7();

        let mut tx = w.begin(&creator).await;
        approvals
            .bind(&creator, &mut tx, &table.source, binding, 1, CONSUMER)
            .await
            .unwrap();
        let spec = approval(
            &rule,
            binding,
            &table.source,
            &list_a,
            input(&list_a, "Oat milk"),
        );
        approvals.confirm(&creator, &mut tx, spec).await.unwrap();
        tx.commit().await.unwrap();

        w.toggle("pantry", false);
        let other_account = w.f.new_member().await;
        let other = member(other_account, w.f.home, &[READ_SCOPE, WRITE_SCOPE]);
        let mut tx = w.begin(&other).await;
        let denied = approvals
            .disable(&other, &mut tx, binding, 1, CONSUMER)
            .await;
        tx.rollback().await.unwrap();
        hidden(denied);
        assert_eq!(
            binding_state(&w.f, binding).await.unwrap().0,
            Some(table.id)
        );

        let disable_actor = member(creator_account, w.f.home, &[]);
        let mut tx = w.begin(&disable_actor).await;
        approvals
            .disable(&disable_actor, &mut tx, binding, 1, CONSUMER)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        assert_eq!(binding_state(&w.f, binding).await.unwrap().0, None);
    }
}

struct Calls<'a> {
    w: &'a World,
    approvals: &'a dyn ComparisonApprovals,
    source: &'a ComparisonSource,
    list: &'a GlobalId,
    rule: &'a GlobalId,
    live: Uuid,
}

impl Calls<'_> {
    async fn refused(
        &self,
        caller: &Principal,
        actor: &Principal,
        fresh: Uuid,
    ) -> [Result<(), Problem>; 4] {
        let mut tx = self.w.begin(actor).await;
        let checked = self
            .approvals
            .check(
                caller,
                &mut tx,
                &check(self.source, self.list, input(self.list, "Oat milk")),
            )
            .await;
        tx.rollback().await.unwrap();
        let mut tx = self.w.begin(actor).await;
        let bound = self
            .approvals
            .bind(caller, &mut tx, self.source, fresh, 1, CONSUMER)
            .await;
        tx.rollback().await.unwrap();
        let mut tx = self.w.begin(actor).await;
        let disabled = self
            .approvals
            .disable(caller, &mut tx, self.live, 1, CONSUMER)
            .await;
        tx.rollback().await.unwrap();
        let spec = approval(
            self.rule,
            self.live,
            self.source,
            self.list,
            input(self.list, "Oat milk"),
        );
        let mut tx = self.w.begin(actor).await;
        let confirmed = self.approvals.confirm(caller, &mut tx, spec).await;
        tx.rollback().await.unwrap();
        [checked, bound, disabled, confirmed]
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn member_rules_refuse_other_callers() {
    let w = World::new().await;
    let actor = full(&w);
    let table = table(&w.pantry, "pantry", &actor, "Pantry").await;
    let list_a = list(&w.lists, w.f.home, w.f.account, "Groceries").await;
    let rule = gid("rules", "rule", Uuid::now_v7());
    let approvals = w.rules.comparison_approvals().unwrap();
    let live = Uuid::now_v7();
    let mut tx = w.begin(&actor).await;
    approvals
        .bind(&actor, &mut tx, &table.source, live, 1, CONSUMER)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let active = Some(table.source.collection.uuid());
    let calls = Calls {
        w: &w,
        approvals,
        source: &table.source,
        list: &list_a,
        rule: &rule,
        live,
    };

    let scopes = Scopes::from_iter([READ_SCOPE, WRITE_SCOPE]);
    let link = Principal::mint_link(
        gid("core", "link", Uuid::now_v7()),
        w.f.home,
        Jti::new("link"),
        scopes.clone(),
    );
    let roleless = Principal::mint(PrincipalKind::User, Jti::new("roleless"), scopes)
        .with_account_id(w.f.account)
        .with_household_id(w.f.home);
    for caller in [&link, &roleless] {
        let fresh = Uuid::now_v7();
        let results = calls.refused(caller, &actor, fresh).await;
        for result in results {
            forbidden(result);
        }
        assert_eq!(binding_count(&w.f, fresh).await, 0);
        assert_eq!(binding_state(&w.f, live).await.unwrap().0, active);
        assert_eq!(approval_count(&w.f, live).await, 0);
    }

    let foreign_account = w.f.stranger().await;
    let foreign = member(foreign_account, w.f.other, &[READ_SCOPE, WRITE_SCOPE]);
    let fresh = Uuid::now_v7();
    let results = calls.refused(&foreign, &actor, fresh).await;
    let problems = results.map(hidden);
    assert!(problems.windows(2).all(|pair| pair[0] == pair[1]));
    assert_eq!(binding_count(&w.f, fresh).await, 0);
    assert_eq!(binding_state(&w.f, live).await.unwrap().0, active);
    assert_eq!(approval_count(&w.f, live).await, 0);
}
