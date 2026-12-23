import 'package:flutter_test/flutter_test.dart';
import 'package:photos/import/files_links.dart';
import 'package:photos/import/import_linker.dart';
import 'package:photos/import/import_queue.dart';
import 'package:photos/import/landing_folder.dart';
import 'package:stube_core/upload.dart';

import 'landing_support.dart';
import 'link_support.dart';

import 'planner_support.dart';
import 'support.dart';

void main() {
  late ImportQueue queue;
  late FakeFilesLinks server;
  late FakeFiles landingFiles;
  late ImportLinker linker;
  var clock = DateTime.utc(2026, 4, 1, 12);
  final bytes = bytesOf(70);
  final hash = blake3Of(bytes);

  ImportLinker linkerOn(ImportQueue q, [FilesLinks? files]) => ImportLinker(
    queue: q,
    files: files ?? server,
    landing: LandingFolders(queue: q, files: landingFiles, now: () => clock),
    now: () => clock,
    jitter: () => 1,
  );

  Future<void> itemInLinking(
    ImportQueue q, {
    String id = 'i1',
    List<int>? content,
    String? name,
  }) async {
    final data = content ?? bytes;
    await q.addItem(
      id: id,
      batchId: 'b1',
      part: 'single',
      stagedName: '$id.bin',
      displayName: name ?? 'IMG_$id.jpg',
      mediaType: 'image/jpeg',
      size: data.length,
    );
    await q.recordHash(id, blake3: blake3Of(data), size: data.length);
    await q.decide(
      id,
      ifCreateKey: (await q.item(id))!.createKey,
      state: 'linking',
      reason: 'blob_present',
    );
  }

  setUp(() async {
    clock = DateTime.utc(2026, 4, 1, 12);
    queue = await openQueue(newKey: countingKeys());
    server = FakeFilesLinks()..claims.add(hash);
    landingFiles = FakeFiles()
      ..adopt(FakeFilesLinks.landing, 'Shared to Stube');
    linker = linkerOn(queue);
    await batch(queue);
    await queue.recordLandingFolder(
      owner: ada,
      householdId: 'h1',
      folderId: FakeFilesLinks.landing,
      name: 'Shared to Stube',
      now: t0,
    );
    await queue.useLandingFolder(
      'b1',
      folderId: FakeFilesLinks.landing,
      verifiedAt: t0,
    );
    await itemInLinking(queue);
  });
  tearDown(() => queue.close());

  Future<ImportItemRow> row([String id = 'i1']) async =>
      (await queue.item(id))!;

  group('creating the file', () {
    test('a_created_file_is_the_item_and_the_item_is_done', () async {
      final outcome = await linker.link('i1');

      expect(outcome.result, LinkResult.linked);
      final r = await row();
      expect(r.state, 'done');
      expect(r.fileId, outcome.fileId);
      expect(server.sent.single.body, {
        'parent': FakeFilesLinks.landing,
        'name': 'IMG_i1.jpg',
        'blob': hash,
        'media_type': 'image/jpeg',
        'on_conflict': 'fail',
      });
      expect(server.sent.single.key, r.createKey);
    });

    test('an_item_of_an_album_batch_waits_for_its_asset', () async {
      await queue.changeAlbum('b1', albumId: 'album-1', albumRole: 'owner');

      await linker.link('i1');

      expect((await row()).state, 'waiting_asset');
    });

    test('link_lost_response_replays_the_stored_response', () async {
      server.loseNextAnswer = true;
      final first = await linker.link('i1');
      expect(first.result, LinkResult.waiting);
      expect(first.reason, 'network');
      expect((await row()).state, 'linking');
      expect(server.holding(hash), hasLength(1), reason: 'the server made it');

      clock = clock.add(const Duration(minutes: 1));
      final second = await linker.link('i1');

      expect(second.result, LinkResult.linked);
      expect(server.sent.map((s) => s.key).toSet(), hasLength(1));
      expect(server.holding(hash), hasLength(1), reason: 'nothing doubled');
      expect((await row()).fileId, second.fileId);
    });

    test('replace_is_never_sent', () async {
      server.addFile('IMG_i1.jpg', blake3: blake3Of(bytesOf(71)));
      server.addFolder('IMG_i2.jpg');
      await itemInLinking(queue, id: 'i2');

      await linker.link('i1');
      await linker.link('i2');

      expect(server.sent, isNotEmpty);
      for (final s in server.sent) {
        expect(const ['fail', 'rename'], contains(s.body['on_conflict']));
      }
      expect(OnConflict.values.map((c) => c.wire), ['fail', 'rename']);
    });

    test('an_item_that_is_not_linking_is_not_due', () async {
      await linker.link('i1');
      final sent = server.sent.length;

      final again = await linker.link('i1');

      expect(again.result, LinkResult.notDue);
      expect(server.sent, hasLength(sent));
    });

    test('a_restage_during_the_request_writes_nothing', () async {
      server.script.add(const LinkCreated('stube:files:file:late'));
      final real = server;
      final racing = _Racing(real, () => queue.restage('i1', size: 64));
      final outcome = await linkerOn(queue, racing).link('i1');

      expect(outcome.result, LinkResult.stale);
      final r = await row();
      expect(r.state, 'staged');
      expect(r.fileId, isNull);
    });
  });

  group('the name is taken (409)', () {
    test('name_conflict_same_blake3_records_the_existing_file', () async {
      final existing = server.addFile('IMG_i1.jpg', blake3: hash);

      final outcome = await linker.link('i1');

      expect(outcome.result, LinkResult.linkedExisting);
      expect(outcome.fileId, existing);
      expect((await row()).fileId, existing);
      expect((await row()).state, 'done');
      expect(server.sent, hasLength(1), reason: 'nothing created');
      expect(server.reads, ['node:$existing']);
    });

    test('same_blake3_moved_out_of_the_folder_holds_the_item', () async {
      final elsewhere = server.addFolder('Elsewhere');
      // The name is taken in the landing folder by a node that has since moved.
      server.script.add(const LinkConflict('stube:files:file:moved'));
      server.nodes['stube:files:file:moved'] = (
        name: 'IMG_i1.jpg',
        blake3: hash,
        parent: elsewhere,
      );

      final outcome = await linker.link('i1');

      expect(outcome.result, LinkResult.held);
      expect(outcome.reason, 'existing_unreadable');
      final r = await row();
      expect(r.state, 'held');
      expect(r.fileId, isNull);
      expect(server.sent, hasLength(1), reason: 'no rename, no second create');
      expect(server.reads, ['node:stube:files:file:moved']);
    });

    test('same_blake3_with_no_parent_holds_the_item', () async {
      server.script.add(const LinkConflict('stube:files:file:orphan'));
      server.nodes['stube:files:file:orphan'] = (
        name: 'IMG_i1.jpg',
        blake3: hash,
        parent: FakeFilesLinks.landing,
      );
      server.noParent.add('stube:files:file:orphan');

      final outcome = await linker.link('i1');

      expect(outcome.result, LinkResult.held);
      expect(outcome.reason, 'existing_unreadable');
      expect((await row()).state, 'held');
      expect(server.sent, hasLength(1));
    });

    test('other_blake3_moved_out_still_takes_the_rename', () async {
      server.script.add(const LinkConflict('stube:files:file:moved'));
      server.nodes['stube:files:file:moved'] = (
        name: 'IMG_i1.jpg',
        blake3: 'f' * 64,
        parent: server.addFolder('Elsewhere'),
      );

      final outcome = await linker.link('i1');

      expect(outcome.result, LinkResult.linked);
      expect(server.sent.last.body['on_conflict'], 'rename');
    });

    test('absent_blake3_without_parent_still_takes_the_rename', () async {
      server.script.add(const LinkConflict('stube:files:file:bare'));
      server.nodes['stube:files:file:bare'] = (
        name: 'IMG_i1.jpg',
        blake3: null,
        parent: FakeFilesLinks.landing,
      );
      server.noParent.add('stube:files:file:bare');

      final outcome = await linker.link('i1');

      expect(outcome.result, LinkResult.linked);
      expect(server.sent.last.body['on_conflict'], 'rename');
    });

    test('name_conflict_other_content_renames_under_a_new_key', () async {
      server.addFile('IMG_i1.jpg', blake3: blake3Of(bytesOf(72)));

      final outcome = await linker.link('i1');

      expect(outcome.result, LinkResult.linked);
      expect(server.sent, hasLength(2));
      expect(server.sent[0].body['on_conflict'], 'fail');
      expect(server.sent[1].body['on_conflict'], 'rename');
      expect(server.sent[1].key, isNot(server.sent[0].key));
      final r = await row();
      expect(server.sent[1].key, r.createKeyRename);
      expect(server.sent[0].key, r.createKey);
      expect(server.nodes[r.fileId!]!.name, 'IMG_i1.jpg (2)');
    });

    test('a_node_without_a_hash_is_renamed_around', () async {
      server.addFile('IMG_i1.jpg');

      final outcome = await linker.link('i1');

      expect(outcome.result, LinkResult.linked);
      expect(server.sent[1].body['on_conflict'], 'rename');
    });

    test('name_conflict_with_a_folder_renames_without_reading_it', () async {
      server.addFolder('IMG_i1.jpg');

      final outcome = await linker.link('i1');

      expect(outcome.result, LinkResult.linked);
      expect(server.reads, isEmpty);
      expect(server.sent[1].body['on_conflict'], 'rename');
    });

    test('a_lost_rename_answer_replays_under_the_same_rename_key', () async {
      server.addFile('IMG_i1.jpg', blake3: blake3Of(bytesOf(74)));
      // The fail body is answered 409; the rename body's answer is lost.
      final real = server;
      final lossy = _LoseSecond(real);
      final first = await linkerOn(queue, lossy).link('i1');
      expect(first.result, LinkResult.waiting);
      final key = (await row()).createKeyRename;
      expect(key, isNotNull);
      final readsAfterFirst = real.reads.length;

      clock = clock.add(const Duration(minutes: 1));
      final second = await linkerOn(queue, real).link('i1');

      expect(second.result, LinkResult.linked);
      expect(real.sent.last.body['on_conflict'], 'rename');
      expect(real.sent.last.key, key);
      // fail, rename (lost), rename again: the restart resumed the rename body.
      expect(real.sent, hasLength(3));
      expect(real.reads, hasLength(readsAfterFirst));
      expect(real.holding(hash), hasLength(1));
    });

    test('existing_node_read_denied_holds_the_item', () async {
      final existing = server.addFile('IMG_i1.jpg', blake3: hash);
      server.nodeForbidden.add(existing);

      final outcome = await linker.link('i1');

      expect(outcome.result, LinkResult.held);
      expect(outcome.reason, 'existing_unreadable');
      expect((await row()).state, 'held');
      expect(server.sent, hasLength(1), reason: 'no rename was tried');
    });

    test('a_failed_node_read_waits_and_keeps_the_key', () async {
      final existing = server.addFile('IMG_i1.jpg', blake3: hash);
      server.nodeFails.add(existing);

      final outcome = await linker.link('i1');

      expect(outcome.result, LinkResult.waiting);
      expect((await row()).state, 'linking');
      expect((await row()).createKeyRename, isNull);
    });
  });

  group('a missing blob (404)', () {
    test('missing_blob_404_uploads_then_links', () async {
      server.claims.clear();

      final first = await linker.link('i1');

      expect(first.result, LinkResult.needsUpload);
      expect((await row()).state, 'uploading');
      expect(server.holding(hash), isEmpty);

      // The upload step (next PR) claims the blob and hands the item back.
      server.claims.add(hash);
      await queue.database.customStatement(
        "UPDATE import_item SET state = 'linking', reason = NULL "
        "WHERE id = 'i1'",
      );
      final second = await linker.link('i1');

      expect(second.result, LinkResult.linked);
      expect(
        server.sent.map((s) => s.key).toSet(),
        hasLength(2),
        reason: 'the 404 said nothing was created, and the server replays it for the same key',
      );
    });
  });

  group('an answer that is definite is not asked again under its key', () {
    test(
      'a_404_of_the_server_replaces_the_key_of_the_body_that_got_it',
      () async {
        server.claims.clear();
        final before = await row();

        await linker.link('i1');

        final after = await row();
        expect(after.createKey, isNot(before.createKey));
        expect(after.createKeyRename, isNull);
      },
    );

    test('a_404_of_the_rename_body_replaces_only_that_key', () async {
      final taken = server.addFile('IMG_i1.jpg', blake3: 'f' * 64);
      server.script
        ..add(LinkConflict(taken))
        ..add(problem(404, 'not-found'));
      final before = await row();

      await linker.link('i1');

      final after = await row();
      expect(
        after.createKey,
        before.createKey,
        reason: 'the fail body was answered',
      );
      expect(after.createKeyRename, isNotNull);
      expect(after.state, 'uploading');
      expect(
        after.createKeyRename,
        isNot(server.sent.last.key),
        reason: 'the key the rename body 404 answered is not used again',
      );
    });

    test('a_404_that_is_not_the_servers_own_keeps_the_key', () async {
      server.script.add(
        LinkRejected(
          UploadServerFailure(status: 404, problemType: 'about:blank'),
        ),
      );
      final before = await row();

      await linker.link('i1');

      final after = await row();
      expect(
        after.createKey,
        before.createKey,
        reason: 'a proxy said it, not the server',
      );
      expect(after.state, isNot('uploading'));
    });

    test('a_403_of_the_create_replaces_the_key_and_holds_for_access', () async {
      server.script.add(problem(403, 'forbidden'));
      final before = await row();

      final outcome = await linker.link('i1');

      expect(outcome.reason, 'access');
      final after = await row();
      expect(after.state, 'held');
      expect(after.createKey, isNot(before.createKey));
    });
  });

  group('the key was seen with another body (422)', () {
    test('reused_key_422_lists_the_folder_before_deciding', () async {
      final made = server.addFile('IMG_i1.jpg', blake3: hash);
      server.script.add(problem(422, 'idempotency-key-reused'));

      final outcome = await linker.link('i1');

      expect(outcome.result, LinkResult.linkedExisting);
      expect(outcome.fileId, made);
      expect(server.reads, ['children:${FakeFilesLinks.landing}']);
      expect(server.sent, hasLength(1), reason: 'nothing was resent');
    });

    test('reused_key_422_never_rotates_and_resends_blindly', () async {
      final before = await row();
      server.script.add(problem(422, 'idempotency-key-reused'));

      final outcome = await linker.link('i1');

      expect(outcome.result, LinkResult.held);
      expect(outcome.reason, 'unconfirmed');
      expect(server.sent, hasLength(1));
      final after = await row();
      expect(after.state, 'held');
      expect(after.createKey, before.createKey);
      expect(after.createKeyRename, isNull);
      expect(after.keyReplaced, isNull);
    });

    test('a_422_with_a_same_named_other_file_renames', () async {
      server.addFile('IMG_i1.jpg', blake3: blake3Of(bytesOf(75)));
      server.script.add(problem(422, 'idempotency-key-reused'));

      final outcome = await linker.link('i1');

      expect(outcome.result, LinkResult.linked);
      expect(server.sent[1].body['on_conflict'], 'rename');
    });

    test('a_422_with_an_unreadable_folder_holds_for_access', () async {
      server.childrenForbidden = true;
      server.script.add(problem(422, 'idempotency-key-reused'));

      final outcome = await linker.link('i1');

      expect(outcome.reason, 'access');
      expect(server.sent, hasLength(1));
    });

    test('the_persons_retry_uses_a_new_key_once', () async {
      server.script.add(problem(422, 'idempotency-key-reused'));
      await linker.link('i1');
      final held = await row();

      await queue.retryUnconfirmed('i1');
      final retried = await row();
      expect(retried.state, 'linking');
      expect(retried.createKey, isNot(held.createKey));
      expect(retried.keyReplaced, 'create_key:user_retry');

      final outcome = await linker.link('i1');
      expect(outcome.result, LinkResult.linked);
      expect(server.sent.last.key, retried.createKey);
      await expectLater(
        queue.retryUnconfirmed('i1'),
        throwsA(isA<ImportItemNotHeld>()),
      );
    });
  });

  group('the server says wait or stop', () {
    test('rate_limited_waits_for_retry_after', () async {
      server.script.add(
        problem(429, 'rate-limited', retryAfter: const Duration(seconds: 90)),
      );

      final outcome = await linker.link('i1');

      expect(outcome.result, LinkResult.waiting);
      expect(outcome.reason, 'rate_limited');
      expect(outcome.retryAt, clock.add(const Duration(seconds: 90)));
      final r = await row();
      expect(r.state, 'linking');
      expect(r.nextAttemptAt, outcome.retryAt!.millisecondsSinceEpoch);
      expect(r.attempts, 0, reason: 'a refusal for pace is no failed attempt');
    });

    test('insufficient_storage_pauses_naming_the_scope', () async {
      server.script.add(
        problem(507, 'insufficient-storage', scope: 'household'),
      );

      final outcome = await linker.link('i1');

      expect(outcome.result, LinkResult.waiting);
      expect(outcome.reason, 'insufficient_storage:household');
      expect(
        outcome.retryAt,
        clock.add(const Duration(hours: 6)),
        reason: 'D17',
      );
      expect((await row()).reason, 'insufficient_storage:household');
    });

    test('unauthenticated_after_refresh_waits_for_sign_in', () async {
      server.script.add(
        const LinkRejected(UploadFailed(UploadFailureKind.signInRequired)),
      );

      final outcome = await linker.link('i1');

      expect(outcome.result, LinkResult.waiting);
      expect(outcome.reason, 'sign_in_required');
      expect(outcome.retryAt, isNull);
      final r = await row();
      expect(r.state, 'linking');
      expect(r.nextAttemptAt, isNull);
    });

    test('a_forbidden_create_holds_for_access', () async {
      server.script.add(problem(403, 'forbidden'));

      final outcome = await linker.link('i1');

      expect(outcome.result, LinkResult.held);
      expect(outcome.reason, 'access');
    });

    test('payload_too_large_skips_the_item', () async {
      server.script.add(problem(413, 'payload-too-large'));

      final outcome = await linker.link('i1');

      expect(outcome.result, LinkResult.skipped);
      expect(outcome.reason, 'too_large');
      final r = await row();
      expect(r.state, 'skipped');
      expect(r.reason, 'too_large');
    });

    test('a_landing_folder_that_no_longer_fits_holds_the_item', () async {
      server.script.add(problem(409, 'files:not-a-folder'));

      final outcome = await linker.link('i1');

      expect(outcome.result, LinkResult.held);
      expect(outcome.reason, 'landing_folder');
    });

    test('a_request_in_flight_waits_and_keeps_the_key', () async {
      server.script.add(problem(409, 'conflict'));

      final outcome = await linker.link('i1');

      expect(outcome.result, LinkResult.waiting);
      expect(outcome.reason, 'in_flight');
      server.script.clear();
      clock = clock.add(const Duration(minutes: 1));
      await linker.link('i1');
      expect(server.sent.map((s) => s.key).toSet(), hasLength(1));
    });

    test('a_server_error_backs_off_longer_each_time', () async {
      final waits = <Duration>[];
      for (var i = 0; i < 3; i++) {
        server.script.add(problem(503, 'unavailable'));
        final outcome = await linker.link('i1');
        waits.add(outcome.retryAt!.difference(clock));
        clock = outcome.retryAt!;
      }

      expect(waits, [
        const Duration(seconds: 1),
        const Duration(seconds: 2),
        const Duration(seconds: 4),
      ]);
      expect((await row()).attempts, 3);
    });
  });
}

// Runs [before] once, after the request has been answered.
final class _Racing implements FilesLinks {
  _Racing(this._inner, this._before);

  final FilesLinks _inner;
  final Future<void> Function() _before;

  @override
  Future<LinkResponse> createFile(
    CreateFileRequest request, {
    required String idempotencyKey,
  }) async {
    final response = await _inner.createFile(
      request,
      idempotencyKey: idempotencyKey,
    );
    await _before();
    return response;
  }

  @override
  Future<LinkedNode?> node(String id) => _inner.node(id);

  @override
  Future<ChildrenPage> children(String folderId, {String? cursor}) =>
      _inner.children(folderId, cursor: cursor);
}

// Answers the second create as lost, after the server carried it out.
final class _LoseSecond implements FilesLinks {
  _LoseSecond(this._inner);

  final FakeFilesLinks _inner;
  int _calls = 0;

  @override
  Future<LinkResponse> createFile(
    CreateFileRequest request, {
    required String idempotencyKey,
  }) async {
    if (++_calls == 2) _inner.loseNextAnswer = true;
    return _inner.createFile(request, idempotencyKey: idempotencyKey);
  }

  @override
  Future<LinkedNode?> node(String id) => _inner.node(id);

  @override
  Future<ChildrenPage> children(String folderId, {String? cursor}) =>
      _inner.children(folderId, cursor: cursor);
}
