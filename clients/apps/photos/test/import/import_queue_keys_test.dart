import 'dart:io';

import 'package:drift/drift.dart' show Value;
import 'package:drift/native.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/import/import_queue.dart';

import 'support.dart';

void main() {
  test('idempotency_keys_are_stored_before_the_request', () async {
    final dir = Directory.systemTemp.createTempSync('import-queue-');
    addTearDown(() => dir.deleteSync(recursive: true));
    final file = File('${dir.path}/queue.db');
    final q = await openQueue(executor: NativeDatabase(file));
    await batch(q);
    final created = await item(q);
    // The add and create keys exist the moment the item does.
    expect(created.createKey, 'k0');
    expect(created.addKey, 'k1');
    expect(created.createKeyRename, isNull);
    final rename = await q.renameKeyFor('i1');
    await q.close();

    // A process that dies after the call returned finds the same keys on disk.
    final again = await openQueue(executor: NativeDatabase(file));
    addTearDown(again.close);
    final stored = (await again.item('i1'))!;
    expect(stored.createKey, 'k0');
    expect(stored.addKey, 'k1');
    expect(stored.createKeyRename, rename);
  });

  test('each_key_belongs_to_one_request_body', () async {
    final draws = ['dup', 'dup', 'dup', 'k3', 'k4', 'k5', 'k6'].iterator;
    final q = await openQueue(
      newKey: () {
        draws.moveNext();
        return draws.current;
      },
    );
    addTearDown(q.close);
    await batch(q);
    // `dup` is drawn three times; a key already in use is never handed out again.
    final one = await item(q);
    expect([one.createKey, one.addKey], ['dup', 'k3']);

    // The rename body takes its own key, once, and keeps it.
    final rename = await q.renameKeyFor('i1');
    expect(rename, 'k4');
    expect(await q.renameKeyFor('i1'), rename);
    expect((await q.item('i1'))!.createKeyRename, rename);

    // Another item never shares a key with this one.
    final two = await item(q, id: 'i2');
    final keys = [
      one.createKey, one.addKey, rename, two.createKey, two.addKey, //
    ];
    expect(keys.toSet(), hasLength(keys.length));

    expect(() => q.renameKeyFor('missing'), throwsA(isA<ImportUnknownItem>()));
  });

  group('a key is stable per request body', () {
    // An item that got as far as it can: hashed, uploaded, linked and added.
    Future<ImportItemRow> advanced(ImportQueue q) async {
      await batch(q);
      await item(q);
      await q.recordHash('i1', blake3: hash, size: 42);
      await q.saveUploadState(
        'k0',
        blake3: hash,
        size: 42,
        key: 'up-1',
        path: '/api/files/v1/uploads/u1',
      );
      await q.renameKeyFor('i1');
      await q.database.customStatement(
        "UPDATE import_item SET file_id = 'f1', asset_id = 'a1', "
        "album_added = 1 WHERE id = 'i1'",
      );
      return (await q.item('i1'))!;
    }

    test('same_body_restart_keeps_every_key', () async {
      final dir = Directory.systemTemp.createTempSync('import-queue-');
      addTearDown(() => dir.deleteSync(recursive: true));
      final file = File('${dir.path}/queue.db');
      final first = await openQueue(executor: NativeDatabase(file));
      final before = await advanced(first);
      await first.close();

      // A restart repeats every step with the same bodies, and no key moves.
      final q = await openQueue(executor: NativeDatabase(file));
      addTearDown(q.close);
      await q.recordHash('i1', blake3: hash, size: 42);
      await q.saveUploadState(
        'k0',
        blake3: hash,
        size: 42,
        key: 'up-1',
        path: '/api/files/v1/uploads/u1',
      );
      expect(await q.renameKeyFor('i1'), before.createKeyRename);
      expect(await q.item('i1'), before);
    });

    test('changed_bytes_or_size_is_rejected_or_invalidates_all_affected_state_atomically', () async {
      final q = await openQueue();
      addTearDown(q.close);
      final before = await advanced(q);

      // Changed bytes, then changed size: rejected, and nothing moved.
      for (final (blake3, size) in [(otherHash, 42), (hash, 43)]) {
        await expectLater(
          q.recordHash('i1', blake3: blake3, size: size),
          throwsA(isA<ImportContentChanged>()),
        );
        expect(await q.item('i1'), before);
      }

      // Restaging is the one way to new bytes; it drops all state that came
      // from the old ones in one step.
      await q.restage('i1', size: 43);
      final staged = (await q.item('i1'))!;
      expect(staged.size, 43);
      for (final cleared in [
        staged.blake3,
        staged.uploadKey,
        staged.uploadPath,
        staged.createKeyRename,
        staged.fileId,
        staged.assetId,
      ]) {
        expect(cleared, isNull);
      }
      expect(staged.albumAdded, isFalse);
      expect(staged.state, 'staged');
      // No key of the old bytes survives next to the new ones.
      final old = {
        before.createKey,
        before.createKeyRename,
        before.addKey,
        'up-1',
      };
      expect({staged.createKey, staged.addKey}.intersection(old), isEmpty);
      await q.recordHash('i1', blake3: otherHash, size: 43);
      expect((await q.item('i1'))!.blake3, otherHash);
    });

    test('restage_is_all_or_nothing', () async {
      var failing = false;
      var n = 0;
      final q = await openQueue(
        newKey: () {
          if (failing && n++ >= 1) throw StateError('no entropy');
          return failing ? 'r$n' : 'k${n++}';
        },
      );
      addTearDown(q.close);
      final before = await advanced(q);
      failing = true;
      n = 0;
      await expectLater(
        q.restage('i1', size: 43),
        throwsA(isA<ImportWriteFailed>()),
      );
      expect(await q.item('i1'), before);
    });

    test(
      'replace_add_key_only_leaves_file_upload_and_create_keys_untouched',
      () async {
        final q = await openQueue();
        addTearDown(q.close);
        final before = await advanced(q);
        final fresh = await q.replaceAddKey('i1');
        expect(fresh, isNot(before.addKey));
        final after = (await q.item('i1'))!;
        expect(after.addKey, fresh);
        expect(after.keyReplaced, 'add_key:album_changed');
        // Everything but the add key (and the marker) is exactly as it was.
        expect(
          after.copyWith(addKey: before.addKey, keyReplaced: const Value(null)),
          before,
        );
        await expectLater(
          q.replaceAddKey('missing'),
          throwsA(isA<ImportUnknownItem>()),
        );
      },
    );

    test(
      'replace_add_key_for_a_changed_album_is_the_only_way_an_add_key_changes',
      () async {
        final q = await openQueue();
        addTearDown(q.close);
        final before = await advanced(q);
        // Every other operation, repeated, leaves the add key alone.
        await q.recordHash('i1', blake3: hash, size: 42);
        await q.renameKeyFor('i1');
        await q.clearUploadState('k0');
        await q.saveUploadState('k0', blake3: hash, size: 42, key: 'up-2');
        await q.replaceCreateKey(
          'i1',
          body: CreateBody.fail,
          reason: CreateKeyReplacement.userRetry,
        );
        expect((await q.item('i1'))!.addKey, before.addKey);
        await q.replaceAddKey('i1');
        expect((await q.item('i1'))!.addKey, isNot(before.addKey));
      },
    );

    test(
      'replace_create_key_is_explicit_and_never_happens_on_normal_retry',
      () async {
        final q = await openQueue();
        addTearDown(q.close);
        final before = await advanced(q);
        // A retry of any kind keeps both create keys.
        await q.recordHash('i1', blake3: hash, size: 42);
        await q.renameKeyFor('i1');
        await q.clearUploadState('k0');
        final same = (await q.item('i1'))!;
        expect(
          [same.createKey, same.createKeyRename],
          [before.createKey, before.createKeyRename],
        );

        final fail = await q.replaceCreateKey(
          'i1',
          body: CreateBody.fail,
          reason: CreateKeyReplacement.reuseReconciled,
        );
        var row = (await q.item('i1'))!;
        expect(fail, isNot(before.createKey));
        expect(row.createKey, fail);
        expect(row.createKeyRename, before.createKeyRename);
        expect(row.keyReplaced, 'create_key:reuse_reconciled');

        final rename = await q.replaceCreateKey(
          'i1',
          body: CreateBody.rename,
          reason: CreateKeyReplacement.userRetry,
        );
        row = (await q.item('i1'))!;
        expect(rename, isNot(before.createKeyRename));
        expect([row.createKey, row.createKeyRename], [fail, rename]);
        expect(row.addKey, before.addKey);
        expect(row.keyReplaced, 'create_key_rename:user_retry');
      },
    );

    test('a_key_is_never_shared_between_two_request_bodies', () async {
      // Each draw answers with a key another body already holds first.
      final draws = <String>[];
      var n = 0;
      final q = await openQueue(
        newKey: () => draws.isEmpty ? 'u${n++}' : draws.removeAt(0),
      );
      addTearDown(q.close);
      await batch(q);
      final one = await item(q);
      await item(q, id: 'i2');
      final two = (await q.item('i2'))!;
      final taken = {one.createKey, one.addKey, two.createKey, two.addKey};
      for (final replace in <Future<String> Function()>[
        () => q.replaceAddKey('i2'),
        () => q.replaceCreateKey(
          'i2',
          body: CreateBody.fail,
          reason: CreateKeyReplacement.userRetry,
        ),
        () => q.renameKeyFor('i2'),
      ]) {
        final current = (await q.item('i2'))!;
        draws
          ..clear()
          ..addAll([
            one.createKey,
            one.addKey,
            current.createKey,
            current.addKey,
          ]);
        final key = await replace();
        expect(taken, isNot(contains(key)));
        taken.add(key);
      }
      final row = (await q.item('i2'))!;
      final all = [row.createKey, row.createKeyRename, row.addKey];
      expect(all.toSet(), hasLength(3));
    });

    test('changes_album_and_replaces_add_key_atomically', () async {
      var n = 0;
      var failAt = -1;
      final q = await openQueue(
        newKey: () {
          if (n == failAt) throw StateError('no entropy');
          return 'k${n++}';
        },
      );
      addTearDown(q.close);
      await q.createBatch(
        id: 'b1',
        owner: ada,
        householdId: 'h1',
        createdAt: t0,
        albumId: 'album-1',
        albumRole: 'owner',
      );
      final todo = await item(q);
      await item(q, id: 'i2');
      // The second item already joined the first album; it stays there.
      await q.database.customStatement(
        "UPDATE import_item SET album_added = 1 WHERE id = 'i2'",
      );
      await q.database.customStatement(
        "UPDATE import_batch SET album_ack = 'album-1@1' WHERE id = 'b1'",
      );
      final done = (await q.item('i2'))!;

      // A failure while drawing the new key rolls the whole change back.
      failAt = n;
      await expectLater(
        q.changeAlbum('b1', albumId: 'album-2', albumRole: 'owner'),
        throwsA(isA<ImportWriteFailed>()),
      );
      failAt = -1;
      expect((await q.batch('b1'))!.albumId, 'album-1');
      expect(await q.item('i1'), todo);

      await q.changeAlbum('b1', albumId: 'album-2', albumRole: 'owner');
      final batchRow = (await q.batch('b1'))!;
      expect([batchRow.albumId, batchRow.albumRole], ['album-2', 'owner']);
      // The acknowledgement for the first album does not carry over.
      expect(batchRow.albumAck, isNull);
      final changed = (await q.item('i1'))!;
      expect(changed.addKey, isNot(todo.addKey));
      expect(changed.keyReplaced, 'add_key:album_changed');
      expect(
        changed.copyWith(addKey: todo.addKey, keyReplaced: const Value(null)),
        todo,
      );
      expect(await q.item('i2'), done);

      // The same album again changes nothing, keys included.
      await q.changeAlbum('b1', albumId: 'album-2', albumRole: 'owner');
      expect((await q.item('i1'))!, changed);
    });
  });
}
