//! Part of the Workflows rule API tests.

use super::*;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn export_pages_more_than_half_a_batch_of_sourced_rules() {
    let w = World::new().await;
    let source = w.table.source(w.row.id);
    let admin = w.f.admin_pool().await;
    let seeded: i64 = 501;
    // One statement creates both the sourced rules and their owner tuples.
    let result = sqlx::query(
        "WITH inserted AS ( \
           INSERT INTO m_workflows.rules \
             (household_id, id, owner_account_id, binding_id, generation, label, \
              collection_id, row_id, stock_field_id, minimum_field_id, list_id, \
              approved_scopes, enabled, revision) \
           SELECT $1, \
                  ('00000000-0000-7000-8000-' || lpad(n::text, 12, '0'))::uuid, \
                  $2, NULL, 1, 'Seeded rule', \
                  $3, $4, $5, $6, $7, ARRAY[]::text[], false, 1 \
           FROM generate_series(1, $8::bigint) AS series(n) \
           RETURNING household_id, id, owner_account_id \
         ) \
         INSERT INTO core.authz_tuples \
           (id, household_id, object_type, object_id, relation, subject_type, subject_id, created_at) \
         SELECT gen_random_uuid(), household_id, 'workflows/rule', id, 'owner', \
                'core/account', owner_account_id, now() \
         FROM inserted",
    )
    .bind(w.f.home)
    .bind(w.account)
    .bind(source.collection.to_string())
    .bind(source.row.to_string())
    .bind(source.stock.to_string())
    .bind(source.minimum.to_string())
    .bind(w.list.to_string())
    .bind(seeded)
    .execute(&admin)
    .await;
    admin.close().await;
    result.unwrap();

    let text = w.export_text(w.account).await;
    assert_eq!(
        text.matches("\"label\": \"Seeded rule\"").count(),
        501,
        "export must include every sourced rule past half a batch"
    );
    assert!(text.contains(source.collection.to_string().as_str()));
}
