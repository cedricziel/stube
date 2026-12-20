// Reading a pending Continue after a restart (mobile-apps 17.2): the real record, written by the
// real registration, is found; a missing, finished, new-device or unreadable one is not offered.
// Reading changes nothing.
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:photos/backup/account_scope.dart';
import 'package:photos/backup/backup_policy.dart';
import 'package:photos/backup/backup_registration.dart';
import 'package:photos/backup/existing_device_folders.dart';
import 'package:photos/backup/pending_continue.dart';

import 'support/pending_continue_fixture.dart';

void main() {
  test(
    'a_pending_continue_is_found_with_its_folder_policy_and_start_day',
    () async {
      final f = await fixtureForTest();
      final folder = f.folder('Anna');
      final since = DateTime(2026, 2, 3);
      await f.prepareContinue(
        folder,
        policy: const BackupPolicy(
          cellular: CellularUse.photosAndVideos,
          includeVideos: false,
          onlyWhileCharging: true,
        ),
        since: since,
      );

      final read = await readPendingContinue(f.durable, f.scope);

      final found = read as PendingContinueFound;
      expect(found.setup.continueFolder?.id, folder.id);
      expect(found.setup.continueFolder?.name, 'Anna');
      expect(found.setup.household, fixtureHousehold);
      expect(found.setup.policy.cellular, CellularUse.photosAndVideos);
      expect(found.setup.policy.onlyWhileCharging, isTrue);
      expect(found.setup.policy.includeVideos, isFalse);
      expect(found.setup.since, since);
      expect(found.setup.state, BackupSetupState.pending);
    },
  );

  test('reading_changes_nothing', () async {
    final f = await fixtureForTest();
    await f.prepareContinue(f.folder('Anna'));
    final before = f.record;
    final names = f.durable.listSync().map((e) => e.path).toList()..sort();

    await readPendingContinue(f.durable, f.scope);
    await readPendingContinue(f.durable, f.scope);

    expect(f.record, before);
    expect(f.durable.listSync().map((e) => e.path).toList()..sort(), names);
  });

  test('no_record_is_nothing_pending', () async {
    final f = await fixtureForTest();

    expect(
      await readPendingContinue(f.durable, f.scope),
      isA<NoPendingContinue>(),
    );
    expect(f.setupFile.existsSync(), isFalse);
  });

  test('a_finished_continue_is_nothing_pending', () async {
    final f = await fixtureForTest();
    await f.prepareContinue(f.folder('Anna'));
    f.rewrite((json) => json['state'] = 'complete');

    expect(
      await readPendingContinue(f.durable, f.scope),
      isA<NoPendingContinue>(),
    );
  });

  test('a_new_device_record_is_nothing_pending', () async {
    final f = await fixtureForTest();
    await f.registerNewDevice();
    f.rewrite((json) => json['state'] = 'pending');

    expect(
      await readPendingContinue(f.durable, f.scope),
      isA<NoPendingContinue>(),
    );
  });

  test('a_finished_new_device_record_is_nothing_pending', () async {
    final f = await fixtureForTest();
    await f.registerNewDevice();

    expect(
      await readPendingContinue(f.durable, f.scope),
      isA<NoPendingContinue>(),
    );
  });

  test(
    'a_record_that_cannot_be_trusted_is_unreadable_and_left_alone',
    () async {
      final f = await fixtureForTest();
      await f.prepareContinue(f.folder('Anna'));
      f.rewrite((json) => json['continueFolderName'] = 'Somebody else');
      final before = f.record;

      expect(
        await readPendingContinue(f.durable, f.scope),
        isA<PendingContinueUnreadable>(),
      );
      expect(f.record, before);
    },
  );

  test('bytes_that_are_not_a_record_are_unreadable_and_left_alone', () async {
    final f = await fixtureForTest();
    await f.prepareContinue(f.folder('Anna'));
    f.setupFile.writeAsStringSync('not json');

    expect(
      await readPendingContinue(f.durable, f.scope),
      isA<PendingContinueUnreadable>(),
    );
    expect(f.record, 'not json');
  });

  test('a_record_of_another_account_is_unreadable', () async {
    final f = await fixtureForTest();
    await f.prepareContinue(f.folder('Anna'));

    final read = await readPendingContinue(
      f.durable,
      AccountScope(server: f.scope.server, account: 'another-account'),
    );

    expect(read, isA<PendingContinueUnreadable>());
  });

  test('a_link_in_place_of_the_record_is_unreadable', () async {
    final f = await fixtureForTest();
    await f.prepareContinue(f.folder('Anna'));
    final target = File('${f.dir.path}/elsewhere.json')
      ..writeAsStringSync(f.record);
    f.setupFile.deleteSync();
    Link(f.setupFile.path).createSync(target.path);

    expect(
      await readPendingContinue(f.durable, f.scope),
      isA<PendingContinueUnreadable>(),
    );
  });

  group('a pending Continue prepared again', () {
    Future<(BackupSetup, BackupSetup)> rewritten(
      PendingContinueFixture f,
      ExistingDeviceFolder folder,
    ) async {
      await f.prepareContinue(folder, since: DateTime(2026, 2, 3));
      final before = await readPendingContinue(f.durable, f.scope);
      f.advanceClock();
      await f.prepareContinue(folder, since: DateTime(2026, 2, 3));
      final after = await readPendingContinue(f.durable, f.scope);
      return (
        (before as PendingContinueFound).setup,
        (after as PendingContinueFound).setup,
      );
    }

    test(
      'only the confirmation time moves and it is the same Continue',
      () async {
        final f = await fixtureForTest();
        final (before, after) = await rewritten(f, f.folder('Anna'));

        expect(before.matches(after), isFalse);
        expect(isRepreparedSetup(before, after), isTrue);
        expect(isRepreparedSetup(before, before), isTrue);
      },
    );

    test('an earlier confirmation time is not a rewrite', () async {
      final f = await fixtureForTest();
      final (before, after) = await rewritten(f, f.folder('Anna'));

      expect(isRepreparedSetup(after, before), isFalse);
    });

    for (final (name, change)
        in <(String, void Function(Map<String, Object?>))>[
          ('start day', (json) => json['since'] = null),
          ('device', (json) => json['deviceId'] = 'dev-9'),
          (
            'household',
            (json) => json['household'] = 'stube:core:household:other',
          ),
          (
            'policy',
            (json) {
              final policy = Map<String, Object?>.of(
                json['policy']! as Map<String, Object?>,
              );
              policy['includeVideos'] = false;
              json['policy'] = policy;
            },
          ),
        ]) {
      test('another $name is not', () async {
        final f = await fixtureForTest();
        final (before, _) = await rewritten(f, f.folder('Anna'));
        f.rewrite(change);

        final read = await readPendingContinue(f.durable, f.scope);

        expect(read, isA<PendingContinueFound>());
        expect(
          isRepreparedSetup(before, (read as PendingContinueFound).setup),
          isFalse,
        );
      });
    }

    test('another folder is not', () async {
      final f = await fixtureForTest();
      final (before, _) = await rewritten(f, f.folder('Anna'));
      final other = f.folder('Anna');
      f.rewrite((json) => json['continueFolderId'] = other.id);

      final read = await readPendingContinue(f.durable, f.scope);

      expect(
        isRepreparedSetup(before, (read as PendingContinueFound).setup),
        isFalse,
      );
    });

    test('a finished record is not', () async {
      final f = await fixtureForTest();
      final (before, _) = await rewritten(f, f.folder('Anna'));
      f.rewrite((json) => json['state'] = 'complete');
      final read = await readPendingContinue(f.durable, f.scope);

      expect(read, isA<NoPendingContinue>());
      final finished = readBackupSetup(f.durable, f.scope);
      expect(isRepreparedSetup(before, (await finished)!), isFalse);
    });
  });
}
