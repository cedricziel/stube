BEGIN;
SELECT set_config('stube.scope', 'instance', true);
INSERT INTO core.households (id, name) VALUES
  ('10000000-0000-7000-8000-000000000001', 'Compatibility fixture one'),
  ('20000000-0000-7000-8000-000000000002', 'Compatibility fixture two');

SELECT set_config('stube.scope', '', true);
SELECT set_config('stube.household_id', '10000000-0000-7000-8000-000000000001', true);
INSERT INTO core.blobs (household_id, hash, size, sha256, media_type, state, unreferenced_since)
VALUES ('10000000-0000-7000-8000-000000000001', decode(repeat('a1', 32), 'hex'), 128, decode(repeat('c3', 32), 'hex'), 'application/octet-stream', 'present', NULL);
INSERT INTO core.blob_refs (household_id, hash, owner_module, owner_type, owner_id, hint)
VALUES ('10000000-0000-7000-8000-000000000001', decode(repeat('a1', 32), 'hex'), 'files', 'file', '30000000-0000-7000-8000-000000000003', 'compatibility fixture');
INSERT INTO core.search_documents
  (household_id, object_id, kind, revision, title, body, lang, facets, created_at, updated_at, generation, tsv)
VALUES ('10000000-0000-7000-8000-000000000001', '30000000-0000-7000-8000-000000000003', 'file', 1, 'First fixture document', 'alpha restore record', 'simple', '{}', now(), now(), 1, to_tsvector('simple', 'alpha restore record'));
INSERT INTO core.search_embeddings (household_id, object_id, space, embedding)
VALUES ('10000000-0000-7000-8000-000000000001', '30000000-0000-7000-8000-000000000003', 'compatibility', '[0.1, 0.2, 0.3]'::vector);
INSERT INTO core.jobs (id, household_id, queue, kind, module, payload, state, run_at)
VALUES ('40000000-0000-7000-8000-000000000004', '10000000-0000-7000-8000-000000000001', 'default', 'compatibility.probe', 'files', '{"fixture":"one"}', 'scheduled', '2099-01-01 00:00:00+00');

SELECT set_config('stube.household_id', '20000000-0000-7000-8000-000000000002', true);
INSERT INTO core.blobs (household_id, hash, size, sha256, media_type, state, unreferenced_since)
VALUES ('20000000-0000-7000-8000-000000000002', decode(repeat('b2', 32), 'hex'), 256, decode(repeat('d4', 32), 'hex'), 'application/octet-stream', 'present', NULL);
INSERT INTO core.blob_refs (household_id, hash, owner_module, owner_type, owner_id, hint)
VALUES ('20000000-0000-7000-8000-000000000002', decode(repeat('b2', 32), 'hex'), 'files', 'file', '50000000-0000-7000-8000-000000000005', 'compatibility fixture');
INSERT INTO core.search_documents
  (household_id, object_id, kind, revision, title, body, lang, facets, created_at, updated_at, generation, tsv)
VALUES ('20000000-0000-7000-8000-000000000002', '50000000-0000-7000-8000-000000000005', 'file', 1, 'Second fixture document', 'beta restore record', 'simple', '{}', now(), now(), 1, to_tsvector('simple', 'beta restore record'));
INSERT INTO core.search_embeddings (household_id, object_id, space, embedding)
VALUES ('20000000-0000-7000-8000-000000000002', '50000000-0000-7000-8000-000000000005', 'compatibility', '[0.4, 0.5, 0.6]'::vector);
INSERT INTO core.jobs (id, household_id, queue, kind, module, payload, state, run_at)
VALUES ('60000000-0000-7000-8000-000000000006', '20000000-0000-7000-8000-000000000002', 'default', 'compatibility.probe', 'files', '{"fixture":"two"}', 'scheduled', '2099-01-01 00:00:00+00');
COMMIT;
