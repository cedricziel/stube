// The system's background uploads follow the account list, wired into the real AppRoot: a sign-out
// purges the account's sessions through the app's own hooks, and the start purges what no listed
// account owns, but only from an account list that was really read. Synthetic data, no network, no
// device.

import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:material_ui/material_ui.dart';
import 'package:photos/main.dart';
import 'package:photos/photos_library_navigation.dart';
import 'package:stube_core/stube_core.dart';

import 'backup/support/fake_native_uploads.dart';
import 'support/app_fixture.dart';

const _secondServer = 'https://second.example.org';

final class _Net extends http.BaseClient {
  @override
  Future<http.StreamedResponse> send(http.BaseRequest request) =>
      Future.value(http.StreamedResponse(const Stream.empty(), 404));
}

class _Sessions extends AccountSessions {
  _Sessions(
    Directory base,
    SecretStore secrets,
    this.answer,
    AccountSignOutHooks hooks,
  ) : super(base: base, secrets: secrets, hooks: hooks);

  final RestoreResult Function() answer;

  @override
  Future<RestoreResult> restore(List<Server> servers) async => answer();

  @override
  Future<RestoreResult> restoreAccount(
    String accountKey,
    List<Server> servers,
  ) async => answer();
}

void main() {
  late Phone phone;
  late AccountSession alex;
  late AccountSession bea;
  late AccountSignOutHooks hooks;
  late FakeNativeUploads uploads;
  late Directory chunks;

  const alexKey = 'https://home.example.org|stube:identity:account:alex';
  const beaKey = 'https://second.example.org|stube:identity:account:bea';

  Future<void> start(
    WidgetTester tester,
    RestoreResult Function() answer, {
    bool library = true,
  }) async {
    tester.view.physicalSize = const Size(390, 844);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(
      StubeApp(
        httpClient: _Net(),
        openStorage: phone.open,
        secrets: phone.secrets,
        nativeUploads: uploads,
        createSessionsWithHooks: (base, h) {
          hooks = h;
          return _Sessions(base, phone.secrets, answer, h);
        },
        libraryContentBuilder: (s) => ListView(
          key: const ValueKey<String>('photos-library-scroll'),
          children: [Text('Library for ${s.record.name}')],
        ),
      ),
    );
    addTearDown(() async {
      await tester.pumpWidget(const SizedBox());
      await elapse(tester);
    });
    if (library) {
      await settleOrFail(
        tester,
        done: () => find.byType(PhotosLibraryNavigation).evaluate().isNotEmpty,
        what: 'the library',
        timeout: const Duration(seconds: 10),
      );
    }
    await elapse(tester);
    await tester.runAsync(() => Future<void>.delayed(Duration.zero));
  }

  setUp(() async {
    chunks = Directory.systemTemp.createTempSync('native-app');
    uploads = FakeNativeUploads(chunks);
  });
  tearDown(() => chunks.deleteSync(recursive: true));

  Future<void> arrange(WidgetTester tester) async {
    platform(TargetPlatform.android);
    phone = (await tester.runAsync(Phone.create))!;
    addTearDown(() async {
      await Process.run('chmod', ['-R', '755', phone.root.path]);
      await phone.dispose();
    });
    final accounts = (await tester.runAsync(() async {
      final second = serverAt(_secondServer, name: 'Second server');
      final servers = [serverAt(home, name: 'Home server'), second];
      final manager = phone.sessions();
      await phone.accounts.create(recursive: true);
      await FileServerStorage(File('${phone.root.path}/servers.json'))
          .save(servers);
      final a =
          (await manager.adopt(servers.first, signedIn())) as SessionAdopted;
      final b = (await manager.adopt(
        second,
        signedIn(
          account: 'stube:identity:account:bea',
          name: 'Bea',
          refresh: 'refresh-bea',
          sid: 'session-bea',
        ),
      )) as SessionAdopted;
      phone.accountsSelectionFile.writeAsStringSync(
        jsonEncode({
          'account': a.session.record.accountKey,
          'pendingServer': null,
        }),
      );
      return [a.session, b.session];
    }))!;
    alex = accounts[0];
    bea = accounts[1];
  }

  testWidgets('signing_out_purges_that_account_and_no_other', (tester) async {
    await arrange(tester);
    await start(tester, () => RestoreResult(sessions: [alex, bea]));

    await tester.runAsync(() => hooks.cancelScheduledWork(alex.record));

    expect(uploads.purged, [alexKey]);
  });

  testWidgets('a_failing_channel_does_not_stop_the_sign_out_hook', (
    tester,
  ) async {
    await arrange(tester);
    uploads.failing['purge'] = StateError('no channel');
    await start(tester, () => RestoreResult(sessions: [alex, bea]));

    await tester.runAsync(() => hooks.cancelScheduledWork(alex.record));

    expect(uploads.purged, isEmpty);
  });

  testWidgets('the_start_keeps_the_accounts_the_list_names', (tester) async {
    await arrange(tester);

    await start(tester, () => RestoreResult(sessions: [alex, bea]));

    expect(uploads.retained, hasLength(1));
    expect(uploads.retained.single, unorderedEquals([alexKey, beaKey]));
  });

  testWidgets('a_list_read_as_empty_keeps_no_one', (tester) async {
    await arrange(tester);

    await start(tester, () => const RestoreResult(), library: false);

    expect(uploads.retained, [<String>[]]);
  });

  testWidgets(
    'a_locked_phone_that_cannot_read_the_secrets_still_names_the_accounts',
    (tester) async {
      await arrange(tester);

      await start(
        tester,
        () => RestoreResult(
          unavailable: [
            UnavailableAccount(
              alex.record,
              UnavailableReason.serverNotConfigured,
            ),
            UnavailableAccount(
              bea.record,
              UnavailableReason.serverNotConfigured,
            ),
          ],
        ),
        library: false,
      );

      expect(uploads.retained.single, unorderedEquals([alexKey, beaKey]));
    },
  );

  for (final storage in [RestoreStorage.busy, RestoreStorage.unreadable]) {
    testWidgets(
      'an_account_file_that_could_not_be_read_(${storage.name})_purges_nothing',
      (tester) async {
        await arrange(tester);

        await start(
          tester,
          () => RestoreResult(storage: storage),
          library: false,
        );

        expect(uploads.retained, isEmpty);
      },
    );
  }

  testWidgets(
    'a_list_with_an_entry_that_could_not_be_understood_purges_nothing',
    (tester) async {
      await arrange(tester);

      await start(
        tester,
        () => RestoreResult(sessions: [alex], unreadableEntries: 1),
      );

      expect(uploads.retained, isEmpty);
    },
  );

  testWidgets('a_channel_that_fails_does_not_stop_the_start', (tester) async {
    await arrange(tester);
    uploads.failing['retain'] = StateError('no channel');

    await start(tester, () => RestoreResult(sessions: [alex, bea]));

    expect(find.byType(PhotosLibraryNavigation), findsOneWidget);
  });
}
