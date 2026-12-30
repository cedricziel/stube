// What the app tells the iPhone Share extension (photos-share-import 5.2): who is signed in and in
// front, a name of each sign-in that survives a restart, the albums of the account in front, and
// a sign-out that takes the account out. The file is kept in memory; the app is the real root.

import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/backup/account_scope.dart';
import 'package:photos/backup/backup_enrollment.dart';
import 'package:photos/import/album_guard.dart';
import 'package:photos/import/share_eligibility.dart';
import 'package:photos/import/share_snapshot.dart';
import 'package:photos/import/share_snapshot_feed.dart';
import 'package:photos/import/share_snapshot_setup.dart';
import 'package:photos/main.dart';
import 'package:photos/photos_library_navigation.dart';
import 'package:stube_core/stube_core.dart';

import 'support/app_fixture.dart';

const _secondServer = 'https://second.example.org';
const _household = 'stube:identity:household:h1';

final class _Store implements SnapshotStore {
  ShareSnapshot? kept;

  @override
  Future<ShareSnapshot?> read() async => kept;

  @override
  Future<bool> delete() async {
    kept = null;
    return true;
  }

  @override
  Future<bool> write(ShareSnapshot snapshot) async {
    kept = snapshot;
    return true;
  }
}

class _Sessions extends AccountSessions {
  _Sessions(Directory base, SecretStore secrets, this.sessions)
    : super(
        base: base,
        secrets: secrets,
        hooks: const AccountSignOutHooks.none(),
      );

  final List<AccountSession> sessions;

  @override
  Future<RestoreResult> restore(List<Server> servers) async =>
      RestoreResult(sessions: List.of(sessions));

  @override
  Future<RestoreResult> restoreAccount(
    String accountKey,
    List<Server> servers,
  ) async => RestoreResult(
    sessions: [
      for (final s in sessions)
        if (s.record.accountKey == accountKey) s,
    ],
  );

  @override
  Future<SignOutOutcome> signOut(AccountSession session) async {
    sessions.removeWhere(
      (s) => s.record.accountKey == session.record.accountKey,
    );
    return const AccountSignedOut(revoked: true);
  }
}

final shownHome = home.replaceFirst('https://', '');

final _shownSecondServer = _secondServer.replaceFirst('https://', '');

void main() {
  late Phone phone;
  late AccountSession alex;
  late AccountSession bea;
  late _Store store;
  late List<String> listed;

  AccountScope scopeOf(AccountSession s) =>
      backupScopeFor(s.record.server, s.record.accountId);

  Future<void> arrange(WidgetTester tester) async {
    platform(TargetPlatform.android);
    phone = (await tester.runAsync(Phone.create))!;
    addTearDown(phone.dispose);
    final accounts = (await tester.runAsync(() async {
      final servers = [
        serverAt(home, name: 'Home server'),
        serverAt(_secondServer, name: 'Second server'),
      ];
      await phone.accounts.create(recursive: true);
      await FileServerStorage(File('${phone.root.path}/servers.json'))
          .save(servers);
      final manager = phone.sessions();
      final a = (await manager.adopt(servers[0], signedIn())) as SessionAdopted;
      final b = (await manager.adopt(
        servers[1],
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
    store = _Store();
    listed = [];
  }

  Future<void> start(WidgetTester tester) async {
    tester.view.physicalSize = const Size(390, 844);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(
      StubeApp(
        httpClient: silentNetwork(),
        openStorage: phone.open,
        secrets: phone.secrets,
        createSessions: (base) => _Sessions(base, phone.secrets, [alex, bea]),
        libraryContentBuilder: (s) => ListView(
          key: const ValueKey<String>('photos-library-scroll'),
          children: [Text('Library for ${s.record.name}')],
        ),
        shareSnapshot: ShareSnapshotSetup(
          feed: ShareSnapshotFeed(publisher: SnapshotPublisher(store: store)),
          listAlbums: (session, isCurrent) async {
            listed.add(session.record.name ?? '');
            return [
              AlbumListing(
                id: 'a-${session.record.name}',
                role: 'owner',
                name: 'Holiday of ${session.record.name}',
              ),
            ];
          },
        ),
      ),
    );
    await settle(
      tester,
      done: () => find.byType(PhotosLibraryNavigation).evaluate().isNotEmpty,
    );
    await elapse(tester);
  }

  SnapshotAccount of(AccountSession s) =>
      store.kept!.accounts.singleWhere((a) => a.scope == scopeOf(s));

  testWidgets('the_snapshot_lists_both_accounts_with_the_one_in_front', (
    tester,
  ) async {
    await arrange(tester);
    await start(tester);

    final snapshot = store.kept!;
    expect(snapshot.active, scopeOf(alex));
    expect(snapshot.accounts.map((a) => a.scope), [
      scopeOf(alex),
      scopeOf(bea),
    ]);
    expect(of(alex).household, _household);
    expect(of(alex).label, 'Alex on $shownHome');
    expect(of(alex).signIn, shareSignInId(alex.record.signInId));
    expect(of(alex).signIn, isNot(of(bea).signIn));
  });

  testWidgets('a_server_that_lists_no_photos_module_reads_as_off', (
    tester,
  ) async {
    await arrange(tester);
    await start(tester);

    // The fixture's servers list no modules, and a module nobody vouches for is off.
    expect(store.kept!.photosModuleOn, isFalse);
  });

  testWidgets('no_token_and_no_raw_sign_in_id_reach_the_file', (tester) async {
    await arrange(tester);
    await start(tester);

    final text = ShareSnapshotCodec.encode(store.kept!);

    for (final secret in [
      accessToken,
      refreshToken,
      'refresh-bea',
      alex.record.signInId!,
      alex.record.sessionId!,
    ]) {
      expect(text, isNot(contains(secret)));
    }
  });

  testWidgets('only_the_account_in_front_has_its_albums_listed', (
    tester,
  ) async {
    await arrange(tester);
    await start(tester);

    expect(listed, ['Alex']);
    expect(of(alex).albums.map((a) => a.name), ['Holiday of Alex']);
    expect(of(bea).albums, isEmpty);
  });

  testWidgets('switching_account_moves_who_is_in_front_and_nothing_else', (
    tester,
  ) async {
    await arrange(tester);
    await start(tester);
    final before = store.kept!;
    final alexIn = of(alex).signIn;
    final beaIn = of(bea).signIn;

    await tester.tap(find.byTooltip('Account'));
    await tester.pumpAndSettle();
    await tester.tap(
      find.byKey(ValueKey<String>('photos-account:Bea on $_shownSecondServer')),
    );
    await settle(tester, done: () => store.kept!.active == scopeOf(bea));
    await elapse(tester);

    final after = store.kept!;
    expect(after.active, scopeOf(bea));
    expect(after.generation, before.generation + 1);
    expect(of(alex).signIn, alexIn);
    expect(of(bea).signIn, beaIn);
    expect(listed, ['Alex', 'Bea']);
    expect(of(bea).albums.map((a) => a.name), ['Holiday of Bea']);
    // Alex's albums were seen earlier and stay as last seen.
    expect(of(alex).albums.map((a) => a.name), ['Holiday of Alex']);
  });

  testWidgets('a_sign_out_takes_the_account_and_its_albums_out', (
    tester,
  ) async {
    await arrange(tester);
    await start(tester);
    expect(store.kept!.accounts, hasLength(2));

    await tester.tap(find.byTooltip('Account'));
    await tester.pumpAndSettle();
    await tester.tap(find.widgetWithText(ListTile, 'Sign out'));
    await tester.pumpAndSettle();
    await tester.tap(find.widgetWithText(FilledButton, 'Sign out'));
    await settle(tester, done: () => store.kept!.accounts.length == 1);
    await elapse(tester);

    final text = ShareSnapshotCodec.encode(store.kept!);
    expect(store.kept!.accounts.map((a) => a.scope), [scopeOf(bea)]);
    expect(store.kept!.active, isNull);
    expect(text, isNot(contains('Holiday of Alex')));
    expect(text, isNot(contains('Alex')));
  });

  testWidgets('the_language_chosen_for_an_account_reaches_the_file', (
    tester,
  ) async {
    await arrange(tester);
    void choose(AccountSession s, String language) {
      final cache = AccountDirectories(phone.accounts).sessionCacheFor(
        s.record.server,
        s.record.accountId,
      )..createSync(recursive: true);
      File('${cache.path}/language').writeAsStringSync(language);
    }

    await start(tester);
    expect(of(alex).language, isNull);

    // The language above the app changes, as with a choice made in it.
    choose(alex, 'de-x-formal');
    tester.platformDispatcher.localesTestValue = const [Locale('de')];
    addTearDown(tester.platformDispatcher.clearLocalesTestValue);
    // No time passes on the test's clock, so no retry of a token writes it.
    for (var i = 0; i < 5; i++) {
      await tester.pump();
      await tester.runAsync(
        () => Future<void>.delayed(const Duration(milliseconds: 20)),
      );
    }

    expect(of(alex).language, 'de-x-formal');
    expect(of(bea).language, isNull);
    // The extension shows the name the app writes: in the account's language, else the phone's.
    expect(of(alex).label, 'Alex auf $shownHome');
    expect(of(bea).label, 'Bea auf $_shownSecondServer');
  });

  testWidgets('an_app_that_is_not_armed_writes_nothing', (tester) async {
    await arrange(tester);
    tester.view.physicalSize = const Size(390, 844);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(
      StubeApp(
        httpClient: silentNetwork(),
        openStorage: phone.open,
        secrets: phone.secrets,
        createSessions: (base) => _Sessions(base, phone.secrets, [alex, bea]),
      ),
    );
    await settle(tester);
    await elapse(tester);

    expect(store.kept, isNull);
  });
}
