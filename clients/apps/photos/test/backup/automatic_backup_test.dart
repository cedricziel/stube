// The person's choice to keep backing up automatically, and what saving a changed setting does to
// the system's uploads at once.

import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:photos/backup/account_scope.dart';
import 'package:photos/backup/automatic_backup.dart';
import 'package:photos/backup/backup_policy.dart';
import 'package:photos/backup/ledger_upload_state_store.dart';
import 'package:photos/backup/native_uploads.dart';

import 'support/fake_native_uploads.dart';

const _scope = AccountScope(server: 'https://home.example.org', account: 'ada');
final _key = nativeAccountKey(_scope);

void main() {
  late Directory dir;
  late Directory chunks;
  late FakeNativeUploads uploads;
  late AutomaticBackupSwitch file;
  var policy = const BackupPolicy();
  final photo = ItemKeyCodec.encode('p1', 'photo');

  AutomaticBackupControl control({NativeUploads? over}) =>
      AutomaticBackupControl(
        switchFile: file,
        uploads: over ?? uploads,
        accountKey: _key,
        policy: () async => policy,
        wanted: (_) async => true,
      );

  Future<void> chunkOf(NativeTransferPolicy transfer) async {
    File('${chunks.path}/c').writeAsBytesSync([1, 2, 3]);
    await uploads.submit(
      _key,
      transfer,
      id: 'c',
      itemKey: photo,
      file: 'c',
      url: 'https://home.example.org/api/v1/uploads/u',
      offset: 0,
      length: 3,
      headers: const {},
      authorization: 'Bearer t',
    );
  }

  setUp(() {
    dir = Directory.systemTemp.createTempSync('automatic');
    chunks = Directory('${dir.path}/chunks')..createSync();
    uploads = FakeNativeUploads(chunks);
    file = AutomaticBackupSwitch(Directory('${dir.path}/durable'), _scope);
    policy = const BackupPolicy();
  });
  tearDown(() => dir.deleteSync(recursive: true));

  group('the switch', () {
    test('is_off_until_the_person_turns_it_on', () async {
      expect(await file.isOn(), isFalse);

      await file.write(on: true);
      expect(await file.isOn(), isTrue);

      await file.write(on: false);
      expect(await file.isOn(), isFalse);
      expect(
        Directory('${dir.path}/durable').listSync().map((e) => e.path),
        isNot(contains(endsWith('.tmp'))),
        reason: 'the write is atomic and leaves no temporary file',
      );
    });

    test(
      'is_off_for_a_file_that_cannot_be_read_or_is_another_accounts',
      () async {
        await file.write(on: true);
        final path = '${dir.path}/durable/$automaticBackupFileName';

        File(path).writeAsStringSync('{not json');
        expect(await file.isOn(), isFalse);

        File(path).writeAsStringSync(
          '{"version":1,"server":"https://home.example.org","account":"bea","automatic":true}',
        );
        expect(await file.isOn(), isFalse);

        File(path).writeAsStringSync(
          '{"version":2,"server":"https://home.example.org","account":"ada","automatic":true}',
        );
        expect(await file.isOn(), isFalse);
      },
    );
  });

  group('saving a setting', () {
    test(
      'turning_automatic_backup_off_stops_and_drops_what_the_system_holds_now',
      () async {
        await file.write(on: true);
        await chunkOf(NativeTransferPolicy.wifiOnly);

        final done = await control().setAutomatic(on: false);

        expect(done.inEffect, isTrue);
        expect(await file.isOn(), isFalse);
        expect(uploads.chunks, isEmpty);
        expect(chunks.listSync(), isEmpty);
      },
    );

    test(
      'turning_it_off_stops_the_uploads_even_when_the_policy_cannot_be_read',
      () async {
        await file.write(on: true);
        await chunkOf(NativeTransferPolicy.wifiOnly);
        final unreadable = AutomaticBackupControl(
          switchFile: file,
          uploads: uploads,
          accountKey: _key,
          policy: () async => throw StateError('policy file unreadable'),
          wanted: (_) async => true,
        );

        final done = await unreadable.setAutomatic(on: false);

        expect(done.inEffect, isTrue);
        expect(uploads.chunks, isEmpty);
        expect(chunks.listSync(), isEmpty);
      },
    );

    test(
      'a_task_that_does_not_stop_is_reported_so_the_screen_can_say_so',
      () async {
        await chunkOf(NativeTransferPolicy.wifiOnly);
        uploads.quiet = false;

        final done = await control().setAutomatic(on: false);

        expect(done.inEffect, isFalse);
        expect(done.stillRunning, 1);
        expect(
          await file.isOn(),
          isFalse,
          reason: 'the choice is saved anyway',
        );
      },
    );

    test(
      'going_from_mobile_data_to_wifi_only_moves_the_chunk_at_once',
      () async {
        await file.write(on: true);
        await chunkOf(NativeTransferPolicy.mobileData);
        expect(uploads.chunks.single.running, isTrue);

        final done = await control()
            .apply(); // the policy saved now is Wi-Fi only

        expect(done.inEffect, isTrue);
        expect(uploads.chunks.single.running, isFalse);
        expect(uploads.chunks.single.session, endsWith('.w'));
      },
    );

    test('turning_it_on_changes_nothing_the_system_holds', () async {
      await chunkOf(NativeTransferPolicy.wifiOnly);

      final done = await control().setAutomatic(on: true);

      expect(done.inEffect, isTrue);
      expect(await file.isOn(), isTrue);
      expect(uploads.chunks.single.running, isTrue);
    });

    test('a_channel_that_fails_leaves_the_choice_saved_and_says_so', () async {
      uploads.failing['stopAll'] = StateError('no channel');

      final done = await control().setAutomatic(on: false);

      expect(done.failed, isTrue);
      expect(done.inEffect, isFalse);
      expect(await file.isOn(), isFalse);
    });

    test(
      'where_there_are_no_system_uploads_the_setting_is_just_saved',
      () async {
        final done = await AutomaticBackupControl(
          switchFile: file,
          uploads: null,
          accountKey: _key,
          policy: () async => policy,
          wanted: (_) async => true,
        ).setAutomatic(on: true);

        expect(done.inEffect, isTrue);
        expect(await file.isOn(), isTrue);
      },
    );
  });
}
