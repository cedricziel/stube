// A real durable setup record for the pending-Continue tests (mobile-apps 17.2): a real session
// and the real `BackupRegistrar` write it, over the Files fake. Nothing here is a hand-built
// record except the helpers that change one on purpose.
import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:photos/backup/account_scope.dart';
import 'package:photos/backup/backup_access.dart';
import 'package:photos/backup/backup_enrollment.dart';
import 'package:photos/backup/backup_policy.dart';
import 'package:photos/backup/backup_registration.dart';
import 'package:photos/backup/existing_device_folders.dart';
import 'package:photos/backup/library_source.dart';
import 'package:stube_core/stube_core.dart';

import '../../support/app_fixture.dart' show FakeSecrets;
import 'fake_files_server.dart';

final fixtureOrigin = Uri.parse('https://home.example.test');
const fixtureAccount = 'stube:identity:account:alex';
const fixtureHousehold =
    'stube:core:household:01a26f42-61de-7532-a567-24ef9be60008';

/// One account's durable folder, and the means to put records in it.
final class PendingContinueFixture {
  PendingContinueFixture._(
    this.dir,
    this.directories,
    this.durable,
    this.scope,
    this._registrar,
    this.files,
    this._clock,
  );

  /// Creates the fixture; the caller deletes [dir] (see [dispose]).
  static Future<PendingContinueFixture> create() async {
    final dir = Directory.systemTemp.createTempSync('pending-continue');
    final locks = Directory('${dir.path}/locks')..createSync();
    final directories = AccountDirectories(Directory('${dir.path}/app'));
    final durable = directories.durableFor(fixtureOrigin, fixtureAccount);
    final scope = backupScopeFor(fixtureOrigin, fixtureAccount);
    final files = FakeFilesServer();
    final network = MockClient.streaming((request, body) async {
      final path = request.url.path;
      if (path == '/api/v1/me/households') {
        return http.StreamedResponse(
          Stream.value(
            utf8.encode(
              jsonEncode({
                'items': [
                  {
                    'id': fixtureHousehold,
                    'name': 'Home',
                    'role': 'member',
                    'current': true,
                  },
                ],
                'next_cursor': null,
              }),
            ),
          ),
          200,
          headers: {'content-type': 'application/json'},
        );
      }
      return files.client.send(
        http.Request(request.method, request.url)
          ..headers.addAll(request.headers)
          ..bodyBytes = await body.toBytes(),
      );
    });
    final tokens = TokenManager.forAccount(
      secrets: FakeSecrets(),
      accountId: fixtureAccount,
      server: fixtureOrigin,
      tokenEndpoint: Uri.parse('https://home.example.test/token'),
      clientId: 'stube-app-photos',
      lockDirectory: locks,
      httpClient: MockClient((_) async => http.Response('{}', 500)),
    );
    await tokens.adopt(
      TokenSet(
        accessToken: 'active-token',
        refreshToken: 'refresh-active-token',
        expiresAt: DateTime.now().add(const Duration(hours: 1)),
        scopes: const ['openid'],
      ),
      SignedInAccount(subject: fixtureAccount, sessionId: 'session-1'),
      server: fixtureOrigin,
    );
    final session = AccountSession(
      record: AccountRecord(
        server: fixtureOrigin,
        accountId: fixtureAccount,
        household: fixtureHousehold,
      ),
      server: Server(
        origin: fixtureOrigin,
        info: ServerInfo(name: 'Home', version: '1', modules: const {}),
      ),
      tokens: tokens,
    );
    var ids = 0;
    final clock = <DateTime>[DateTime.utc(2026, 3, 1)];
    BackupRegistrar registrar() => BackupRegistrar(
      session: session,
      directories: directories,
      isCurrent: () => true,
      onAuthenticationFailure: (_) async {},
      httpClient: network,
      currentHousehold: () async => fixtureHousehold,
      newDeviceId: () => 'dev-${++ids}',
      clock: () => clock.single,
      temporaryToken: () => '0123456789abcdef',
    );
    return PendingContinueFixture._(
      dir,
      directories,
      durable,
      scope,
      registrar,
      files,
      clock,
    );
  }

  /// The temporary directory everything lives in.
  final Directory dir;

  /// The app's account directories.
  final AccountDirectories directories;

  /// The account's durable folder.
  final Directory durable;

  /// The account.
  final AccountScope scope;

  /// The Files fake.
  final FakeFilesServer files;

  final BackupRegistrar Function() _registrar;
  final List<DateTime> _clock;

  /// Moves the registration's clock on, so the next write is stamped later.
  void advanceClock([Duration by = const Duration(minutes: 5)]) {
    _clock[0] = _clock.single.add(by);
  }

  /// Deletes everything.
  Future<void> dispose() => dir.delete(recursive: true);

  /// The record file.
  File get setupFile => File('${durable.path}/backup-setup.json');

  /// The record as written.
  String get record => setupFile.readAsStringSync();

  /// A device folder named [name] under Photos in the Files fake.
  ExistingDeviceFolder folder(String name) {
    final photos =
        files.folderAt('Photos') ??
        files.addFolder('Photos', parent: files.root.id);
    final node = files.addFolder(name, parent: photos.id);
    return ExistingDeviceFolder(id: node.id, name: node.name);
  }

  /// Writes a pending Continue of [folder] with the real registration.
  Future<void> prepareContinue(
    ExistingDeviceFolder folder, {
    BackupPolicy policy = const BackupPolicy(),
    DateTime? since,
    Set<String>? albums,
  }) async {
    await _registrar().prepareContinue(
      BackupContinueRequest(
        scope: scope,
        folder: folder,
        policy: policy,
        since: since,
        albums: albums,
        access: const BackupAccess(media: LibraryAccess.full, location: true),
      ),
    );
  }

  /// Registers this phone as a new device with the real registration (a version 1 record).
  Future<void> registerNewDevice({String name = 'Pixel 8'}) async {
    await _registrar().register(
      BackupRegistrationRequest(
        scope: scope,
        deviceName: name,
        policy: const BackupPolicy(),
        since: null,
      ),
    );
  }

  /// Changes the record's JSON in place.
  void rewrite(void Function(Map<String, Object?> json) change) {
    final json = jsonDecode(record) as Map<String, Object?>;
    change(json);
    setupFile.writeAsStringSync(jsonEncode(json));
  }
}

/// Registers the fixture's teardown.
Future<PendingContinueFixture> fixtureForTest() async {
  final fixture = await PendingContinueFixture.create();
  addTearDown(fixture.dispose);
  return fixture;
}
