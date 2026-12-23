// The app's side of the iPhone extension's hand-off (design 5.4): a confirmed batch in the App Group
// inbox is moved into the account's staging area with one rename, keeps working after a crash
// between any two steps, survives an authentication failure, never goes to another account, and
// goes away with an explicit sign-out.

import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:photos/import/import_queue.dart';
import 'package:photos/import/inbox_takeover.dart';
import 'package:photos/import/staging_adoption.dart';
import 'package:photos/import/staging_area.dart';

import 'staging_support.dart';
import 'support.dart';

const _batch = '11111111-2222-4333-8444-555555555555';

/// Sets a folder's modification time (`dart:io` can only do it for a file).
void _touch(Directory directory, DateTime at) {
  final local = at.toLocal();
  String two(int n) => n.toString().padLeft(2, '0');
  final stamp =
      '${local.year}${two(local.month)}${two(local.day)}${two(local.hour)}${two(local.minute)}';
  final result = Process.runSync('touch', ['-t', stamp, directory.path]);
  if (result.exitCode != 0) throw StateError('touch failed');
}

void main() {
  late World world;
  late Directory phoneGroup;
  late ShareInbox inbox;
  late StagingArea area;
  late ImportQueue queue;

  setUp(() async {
    world = World();
    phoneGroup = Directory.systemTemp.createTempSync('group-');
    inbox = ShareInbox(Directory('${phoneGroup.path}/share-inbox'));
    area = world.area(ada);
    queue = await openQueue();
  });
  tearDown(() async {
    await queue.close();
    world.dispose();
    phoneGroup.deleteSync(recursive: true);
  });

  /// A batch as the extension leaves it, in [scope]'s folder of the inbox (or in `pending/`).
  Directory put({
    String id = _batch,
    AccountScope scope = ada,
    String phase = 'confirmed',
    String signIn = 's1',
    bool pending = false,
    String? lease,
    String? owner,
    DateTime? modified,
  }) {
    final directory = Directory(
      pending
          ? '${inbox.root.path}/pending/$id'
          : '${inbox.accountDirectory(scope).path}/$id',
    )..createSync(recursive: true);
    File('${directory.path}/i0').writeAsBytesSync(List.filled(64, 0x5a));
    if (phase != 'staging') {
      File('${directory.path}/manifest.json').writeAsStringSync(
        jsonEncode({
          'v': 1,
          'batch_id': id,
          'owner':
              owner ??
              '${StagingArea.keyOf(scope.server)}/${StagingArea.keyOf(scope.account)}',
          'phase': phase,
          'created_at': 1798027200000,
          'confirmed_at': phase == 'confirmed' ? 1798027260000 : null,
          'household_id': 'h1',
          'items': [
            {
              'id': 'i0',
              'display_name': 'IMG_1.heic',
              'group_id': null,
              'media_type': 'image/heic',
              'part': 'single',
              'size': 64,
            },
          ],
          'origin': 'share-extension',
          'sign_in': signIn,
          if (phase == 'confirmed')
            'choices': {
              'ack': null,
              'album': null,
              'cellular': false,
              'role': null,
            },
        }),
      );
    }
    if (lease != null) File('${directory.path}/lease').writeAsStringSync(lease);
    if (modified != null) _touch(directory, modified);
    return directory;
  }

  test('a_confirmed_inbox_batch_is_moved_in_and_adopted_once', () async {
    final from = put();

    final report = await area.takeOver(inbox);

    expect(report.taken, [_batch]);
    expect(from.existsSync(), isFalse, reason: 'moved by rename, not copied');
    expect(
      File('${area.accountDirectory.path}/$_batch/i0').existsSync(),
      isTrue,
    );
    final waiting = await area.pendingAdoption();
    expect([for (final w in waiting) w.batchId], [_batch]);
    expect(await area.adopt(_batch, queue), isTrue);
    expect((await queue.items(_batch)).single.displayName, 'IMG_1.heic');
  });

  test('the_owner_is_written_for_the_accounts_epoch', () async {
    final epoch = world.area(ada, epoch: 2);
    put();

    final report = await epoch.takeOver(inbox);

    expect(report.taken, [_batch]);
    final manifest = jsonDecode(
      File('${epoch.accountDirectory.path}/$_batch/manifest.json')
          .readAsStringSync(),
    ) as Map<String, Object?>;
    expect(manifest['owner'], epoch.ownerMarker);
    expect(manifest['origin'], 'share-extension');
    expect(
      [for (final w in await epoch.pendingAdoption()) w.batchId],
      [_batch],
    );
  });

  test('taking_over_twice_creates_one_batch', () async {
    put();
    await area.takeOver(inbox);
    await area.adopt(_batch, queue);

    final again = await area.takeOver(inbox);

    expect(again.taken, isEmpty);
    expect((await queue.batches()).where((b) => b.id == _batch), hasLength(1));
  });

  test(
    'a_crash_between_the_rename_and_the_owner_is_finished_by_the_next_start',
    () async {
      final epoch = world.area(ada, epoch: 2);
      final from = put();
      // The rename happened, the owner was not written.
      epoch.accountDirectory.createSync(recursive: true);
      from.renameSync('${epoch.accountDirectory.path}/$_batch');
      expect(
        await epoch.pendingAdoption(),
        isEmpty,
        reason: 'the owner is wrong',
      );

      final report = await epoch.takeOver(inbox);

      expect(report.finished, [_batch]);
      expect(
        [for (final w in await epoch.pendingAdoption()) w.batchId],
        [_batch],
      );
    },
  );

  test(
    'a_batch_the_app_already_holds_is_not_taken_twice_and_the_inbox_copy_goes',
    () async {
      put();
      await area.takeOver(inbox);
      final stale = put();

      final report = await area.takeOver(inbox);

      expect(report.duplicates, [_batch]);
      expect(stale.existsSync(), isFalse);
      expect(
        Directory('${area.accountDirectory.path}/$_batch').existsSync(),
        isTrue,
      );
    },
  );

  test(
    'a_batch_of_an_explicitly_ended_sign_in_is_deleted_never_adopted',
    () async {
      final from = put(signIn: 'old');

      final report = await area.takeOver(inbox, endedSignIns: {'old'});

      expect(report.endedSignIn, [_batch]);
      expect(from.existsSync(), isFalse);
      expect(await area.pendingAdoption(), isEmpty);
    },
  );

  test('a_batch_of_another_sign_in_that_ended_by_an_authentication_failure_is_taken', () async {
    put(signIn: 'ended-by-401');

    final report = await area.takeOver(
      inbox,
      endedSignIns: {'ended-explicitly'},
    );

    expect(report.taken, [_batch]);
  });

  test('a_batch_waiting_for_another_account_is_never_taken', () async {
    final theirs = put(scope: grace);

    final report = await area.takeOver(inbox);

    expect(report.taken, isEmpty);
    expect(theirs.existsSync(), isTrue);
    expect(await area.pendingAdoption(), isEmpty);
  });

  test('a_batch_that_is_not_confirmed_is_left_alone', () async {
    put(id: 'unconfirmed-1', phase: 'unconfirmed');
    put(id: 'copying-1', phase: 'staging');

    final report = await area.takeOver(inbox);

    expect(report.taken, isEmpty);
    expect(report.skipped, unorderedEquals(['unconfirmed-1', 'copying-1']));
    expect(await area.pendingAdoption(), isEmpty);
  });

  test('a_link_in_the_inbox_is_never_followed', () async {
    final elsewhere = Directory.systemTemp.createTempSync('elsewhere-');
    addTearDown(() => elsewhere.deleteSync(recursive: true));
    File('${elsewhere.path}/secret').writeAsStringSync('x');
    final folder = inbox.accountDirectory(ada)..createSync(recursive: true);
    Link('${folder.path}/linked').createSync(elsewhere.path);

    final report = await area.takeOver(inbox);

    expect(report.taken, isEmpty);
    expect(File('${elsewhere.path}/secret').existsSync(), isTrue);
  });

  test('deleting_an_account_removes_its_inbox_and_asks_again_only_when_something_stays', () async {
    put();
    put(scope: grace, id: 'other');

    expect(await inbox.deleteAccount(ada), isTrue);

    expect(inbox.accountDirectory(ada).existsSync(), isFalse);
    expect(inbox.accountDirectory(grace).existsSync(), isTrue);
    expect(
      await inbox.deleteAccount(ada),
      isTrue,
      reason: 'nothing there is done',
    );
  });

  group('the_sweep', () {
    final now = DateTime.utc(2026, 12, 23, 12);
    const ttl = Duration(hours: 24);
    String ms(DateTime t) => '${t.millisecondsSinceEpoch}';

    test('takes_an_unconfirmed_batch_by_the_age_of_its_lease', () async {
      final old = put(
        id: 'old-1',
        pending: true,
        phase: 'staging',
        lease: ms(now.subtract(const Duration(hours: 25))),
      );
      final fresh = put(
        id: 'fresh-1',
        pending: true,
        phase: 'staging',
        lease: ms(now.subtract(const Duration(minutes: 1))),
      );

      final removed = await inbox.sweep(ttl: ttl, now: now);

      expect(removed, [old.path]);
      expect(
        fresh.existsSync(),
        isTrue,
        reason: 'a copy still going is never touched',
      );
    });

    test('takes_a_batch_with_no_lease_by_the_time_of_its_folder', () async {
      final old = put(
        id: 'old-2',
        pending: true,
        phase: 'staging',
        modified: now.subtract(const Duration(hours: 30)),
      );
      final fresh = put(
        id: 'fresh-2',
        pending: true,
        phase: 'staging',
        modified: now,
      );

      await inbox.sweep(ttl: ttl, now: now);

      expect(old.existsSync(), isFalse);
      expect(fresh.existsSync(), isTrue);
    });

    test('takes_an_unconfirmed_batch_in_an_accounts_folder_too', () async {
      final old = put(
        id: 'old-3',
        phase: 'unconfirmed',
        modified: now.subtract(const Duration(hours: 30)),
      );

      await inbox.sweep(ttl: ttl, now: now);

      expect(old.existsSync(), isFalse);
    });

    test('never_removes_a_confirmed_batch_whatever_its_age', () async {
      final confirmed = put(modified: now.subtract(const Duration(days: 90)));

      final removed = await inbox.sweep(ttl: ttl, now: now);

      expect(removed, isEmpty);
      expect(confirmed.existsSync(), isTrue);
    });

    test(
      'a_manifest_that_is_there_but_cannot_be_read_keeps_its_batch',
      () async {
        final old = now.subtract(const Duration(days: 90));
        final broken = put(id: 'broken', modified: old);
        File('${broken.path}/manifest.json')
            .writeAsStringSync('{"phase": "conf');
        final unreadable = put(id: 'unreadable', modified: old);
        File('${unreadable.path}/manifest.json')
          ..deleteSync()
          ..createSync();
        Process.runSync('chmod', ['000', '${unreadable.path}/manifest.json']);
        addTearDown(
          () => Process.runSync('chmod', [
            '644',
            '${unreadable.path}/manifest.json',
          ]),
        );
        final missing = put(id: 'missing', phase: 'staging', modified: old);

        final removed = await inbox.sweep(ttl: ttl, now: now);

        expect(
          broken.existsSync(),
          isTrue,
          reason: 'not a manifest we can judge',
        );
        expect(unreadable.existsSync(), isTrue);
        expect(
          missing.existsSync(),
          isFalse,
          reason: 'no manifest at all is a dead copy',
        );
        expect(removed, [missing.path]);
      },
    );

    test('a_folder_the_sweep_cannot_list_does_not_stop_it', () async {
      final old = now.subtract(const Duration(days: 90));
      final stale = put(
        id: 'stale',
        phase: 'staging',
        pending: true,
        modified: old,
      );
      final other = put(
        id: 'other',
        phase: 'staging',
        scope: const AccountScope(
          server: 'https://home.example',
          account: 'bea',
        ),
        modified: old,
      );
      final folder = other.parent.parent;
      Process.runSync('chmod', ['000', other.parent.path]);
      addTearDown(() => Process.runSync('chmod', ['755', other.parent.path]));

      final removed = await inbox.sweep(ttl: ttl, now: now);

      expect(folder.existsSync(), isTrue);
      expect(removed, [
        stale.path,
      ], reason: 'the folder it could list was swept');
    });
  });
}
