// One signed-in account's backup on a synthetic phone: a real ledger folder in a temporary
// directory, the Files and upload fakes, a library with bytes that counts what is asked of it and
// a free-space reading a test sets. Shared by the tests of the composed backup, the Backup page
// and the app. Nothing here touches a platform, a prompt, a device or a real photo.

import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:photos/backup/account_scope.dart';
import 'package:photos/backup/background_tasks.dart';
import 'package:photos/backup/backup_access.dart';
import 'package:photos/backup/backup_enrollment.dart';
import 'package:photos/backup/backup_policy.dart';
import 'package:photos/backup/backup_registration.dart';
import 'package:photos/backup/existing_device_folders.dart'
    show ExistingDeviceFolder;
import 'package:photos/backup/library_source.dart';
import 'package:photos/backup/media_store_content.dart';
import 'package:photos/backup/native_uploads.dart';
import 'package:photos/backup/run_keeper.dart';
import 'package:photos/backup/run_progress.dart';
import 'package:photos/backup/staging_space.dart';
import 'package:photos/photos_backup_composition.dart';
import 'package:photos/photos_backup_onboarding.dart';
import 'package:photos/photos_backup_setup_form.dart';
import 'package:stube_core/hashing.dart';
import 'package:stube_core/stube_core.dart';

import '../../../../packages/stube_core/test/support/fake_upload_server.dart';
import '../backup/support/fake_files_server.dart';
import 'app_fixture.dart' show FakeSecrets;
import 'onboarding_library_fakes.dart'
    show HeldLocation, HeldRequester, HeldSettings;

final backupWorldOrigin = Uri.parse('https://home.example.test');
const backupWorldAccount = 'stube:identity:account:alex';
const backupWorldHousehold =
    'stube:core:household:01a26f42-61de-7532-a567-24ef9be60008';

Uint8List backupWorldBytes(String localId) => Uint8List.fromList([
  for (var i = 0; i < 12; i++)
    (localId.codeUnits.fold(i, (a, b) => a * 31 + b)) % 251,
]);

String backupWorldHash(String localId) =>
    (Blake3Hasher()..update(backupWorldBytes(localId))).finalizeHex();

LibraryAsset backupWorldPhoto(String id) => LibraryAsset(
  localId: id,
  kind: LibraryKind.photo,
  originalName: '$id.jpg',
  modifiedAt: DateTime.now(),
  takenAt: DateTime.now(),
);

/// A library with bytes. It counts the enumerations that are open at once, so a test can say that
/// two runs never read side by side, and can hold the read of an item.
final class WorldLibrary implements LibraryAlbumSource, ChangeStampSource {
  WorldLibrary(this.items);

  List<LibraryAsset> items;
  LibraryAccess level = LibraryAccess.full;

  /// Reading the access fails.
  bool accessFails = false;

  /// Reading through the library fails.
  bool enumerationFails = false;

  /// Holds the next read through the library, only that one, until it completes.
  Completer<void>? enumerationGate;

  /// How many items the held read was handed after it was let go.
  var handedAfterGate = 0;
  var enumerations = 0;
  var active = 0;
  var mostActive = 0;
  final opened = <String>[];

  /// Items whose bytes never come, as an original that does not download from iCloud.
  final unreadable = <String>{};
  Completer<void>? hold;
  Completer<void>? reached;

  /// Holds every read of the access until it completes.
  Completer<void>? accessGate;

  /// Album id → the ids of its assets.
  Map<String, Set<String>> members = {};

  @override
  Future<List<LibraryAlbum>> albums() async => [
    for (final MapEntry(key: id, value: ids) in members.entries)
      LibraryAlbum(id: id, name: id, count: ids.length),
  ];

  @override
  Future<Set<String>> assetsInAlbums(Set<String> albumIds) async => {
    for (final id in albumIds) ...?members[id],
  };

  @override
  Stream<LibraryListing> listing() => assets().map(LibraryListing.of);

  @override
  Future<String?> changeStamp(Set<String> albums) async =>
      level != LibraryAccess.full && level != LibraryAccess.limited
      ? null
      : [
          level.name,
          for (final item in items)
            '${item.localId}@${item.modifiedAt.millisecondsSinceEpoch}',
          for (final id in albums) '$id:${members[id]?.length}',
        ].join('|');

  @override
  Future<LibraryAsset?> named(String localId) async =>
      items.where((item) => item.localId == localId).firstOrNull;

  @override
  Future<LibraryAccess> access() async {
    if (accessFails) throw StateError('no access answer');
    final gate = accessGate;
    if (gate != null) await gate.future;
    return level;
  }

  @override
  Stream<LibraryAsset> assets() async* {
    enumerations++;
    active++;
    if (active > mostActive) mostActive = active;
    try {
      if (enumerationFails) throw const LibraryPlatformFailed('StateError');
      final held = enumerationGate;
      if (held == null) {
        yield* Stream.fromIterable(items);
      } else {
        enumerationGate = null;
        await held.future;
        for (final item in [...items]) {
          handedAfterGate++;
          yield item;
        }
      }
    } finally {
      active--;
    }
  }

  @override
  Stream<List<int>> open(String localId, String resource) async* {
    opened.add(localId);
    final gate = hold;
    if (gate != null) {
      if (reached != null && !reached!.isCompleted) reached!.complete();
      await gate.future;
    }
    if (unreadable.contains(localId)) throw const LibraryOriginalUnavailable();
    yield backupWorldBytes(localId);
  }
}

/// The free space of the staging volume, as a test says it is.
final class WorldSpace implements StagingSpaceBridge {
  WorldSpace(this.free);

  /// Null: the figure cannot be read.
  int? free;
  var reads = 0;

  @override
  Future<int> freeBytes(String path) async {
    reads++;
    final value = free;
    if (value == null) throw const StagingSpaceFailure();
    return value;
  }
}

/// The synthetic phone and server of one test. Create it with [create] (or build it and await
/// [ready] outside a widget test's fake clock) and [close] it at the end.
final class BackupWorld {
  /// The restores the server lists; null is a server that lists none.
  List<Map<String, String>>? restores;

  /// Holds back the answer to which files exist until it completes.
  Completer<void>? holdExists;

  /// A world whose library holds a photo per id of [ids]. With [claimed] the server already holds
  /// every item's content, so a run links and sends nothing; without it, each is uploaded. Await
  /// [ready] before using [session].
  BackupWorld({List<String> ids = const ['a', 'b'], bool claimed = true})
    : dir = _scratch.createTempSync('backup-world'),
      files = FakeFilesServer(),
      uploads = FakeUploadServer(),
      source = WorldLibrary([for (final id in ids) backupWorldPhoto(id)]),
      scope = backupScopeFor(backupWorldOrigin, backupWorldAccount) {
    directories = AccountDirectories(Directory('${dir.path}/app'));
    network = MockClient.streaming((request, body) async {
      final path = request.url.path;
      if (routes?.call(request.url) case final answer?) {
        return http.StreamedResponse(
          Stream.value(utf8.encode(jsonEncode(answer))),
          200,
          headers: {'content-type': 'application/json'},
        );
      }
      // A continued backup is completed only after the household is asked for again.
      if (path == '/api/v1/me/households') {
        return http.StreamedResponse(
          Stream.value(
            utf8.encode(
              jsonEncode({
                'items': [
                  {
                    'id': backupWorldHousehold,
                    'name': 'Home',
                    'role': 'member',
                    'current': true,
                    'restores': ?restores,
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
      if (path == '/api/files/v1/nodes/exists') {
        final ids =
            ((jsonDecode(utf8.decode(await body.toBytes())) as Map)['ids']
                    as List)
                .cast<String>();
        await holdExists?.future;
        bool has(String id) => files.nodes.containsKey(id.split(':').last);
        return http.StreamedResponse(
          Stream.value(
            utf8.encode(
              jsonEncode({
                'exists': ids.where(has).toList(),
                'gone': ids.where((id) => !has(id)).toList(),
              }),
            ),
          ),
          200,
          headers: {'content-type': 'application/json'},
        );
      }
      if (path.startsWith('/api/photos/v1/')) {
        return _photos(request, await body.toBytes());
      }
      final target =
          path.startsWith('/api/files/') ||
              path == '/api/v1/shares' ||
              path == '/api/v1/share-links'
          ? files.client
          : uploads.client;
      return target.send(
        http.Request(request.method, request.url)
          ..headers.addAll(request.headers)
          ..bodyBytes = await body.toBytes(),
      );
    });
    requester = HeldRequester(() => source.level = LibraryAccess.full);
    if (claimed) {
      for (final id in ids) {
        files.claimed.add(backupWorldHash(id));
        uploads.present.add(backupWorldHash(id));
      }
    } else {
      // As the server has it: content that was uploaded can be linked.
      files.before = (request) async {
        final blob = request.body?['blob'];
        if (blob is String &&
            uploads.seen.any(
              (r) =>
                  r.method == 'POST' &&
                  r.path.endsWith('/uploads') &&
                  r.headers['stube-blake3'] == blob,
            )) {
          files.claimed.add(blob);
        }
      };
    }
  }

  /// The albums the person has in Stube: title → the asset ids in it.
  final albums = <String, Set<String>>{};

  /// How many lookups answer that the server has not processed anything.
  var unprocessed = 0;

  /// The waits that were asked for.
  final slept = <Duration>[];

  /// Every Photos request answers 500.
  var albumsFail = false;

  /// The id the library gives the content [blake3].
  static String assetOf(String blake3) =>
      'stube:photos:asset:01a26f42-61de-7532-a567-${blake3.substring(0, 12)}';

  static String _albumId(int n) =>
      'stube:photos:album:01a26f42-61de-7532-a567-${'$n'.padLeft(12, '0')}';

  static Map<String, Object?> _album(int n, String title) => {
    'id': _albumId(n),
    'title': title,
    'description': '',
    'cover': null,
    'sort': 'taken_desc',
    'revision': 1,
    'role': 'owner',
    'created_at': '2026-04-01T12:00:00Z',
    'updated_at': '2026-04-01T12:00:00Z',
  };

  http.StreamedResponse _photos(http.BaseRequest request, List<int> body) {
    final path = request.url.path;
    final sent = body.isEmpty
        ? const <String, Object?>{}
        : jsonDecode(utf8.decode(body)) as Map<String, Object?>;
    if (albumsFail) {
      return http.StreamedResponse(Stream.value(const []), 500);
    }
    final Object answer;
    var status = 200;
    final headers = {'content-type': 'application/json'};
    if (path == '/api/photos/v1/assets/lookup') {
      answer = {
        'found': {
          if (unprocessed == 0)
            for (final hash in sent['blake3']! as List<Object?>)
              hash! as String: assetOf(hash as String),
        },
      };
      if (unprocessed > 0) unprocessed--;
    } else if (path == '/api/photos/v1/albums' && request.method == 'GET') {
      answer = {
        'items': [
          for (final (i, title) in albums.keys.indexed) _album(i + 1, title),
        ],
        'next_cursor': null,
      };
    } else if (path == '/api/photos/v1/albums') {
      final title = sent['title']! as String;
      albums[title] = {};
      // As `albums_rest.rs` answers: 201, the album and its Location.
      final id = _albumId(albums.length);
      status = 201;
      headers['location'] = '/api/photos/v1/albums/${id.split(':').last}';
      answer = _album(albums.length, title);
    } else {
      final n = int.parse(path.split('/')[5].split('-').last);
      final assets = [for (final a in sent['assets']! as List<Object?>) '$a'];
      albums.values.elementAt(n - 1).addAll(assets);
      answer = {'added': assets, 'skipped': <Object?>[]};
    }
    return http.StreamedResponse(
      Stream.value(utf8.encode(jsonEncode(answer))),
      status,
      headers: headers,
    );
  }

  /// A world that is ready to use.
  static Future<BackupWorld> create({
    List<String> ids = const ['a', 'b'],
    bool claimed = true,
  }) async {
    final world = BackupWorld(ids: ids, claimed: claimed);
    await world.ready();
    return world;
  }

  /// Signs the account in: makes [session].
  Future<void> ready() async {
    final locks = Directory('${dir.path}/locks')..createSync();
    final manager = TokenManager.forAccount(
      secrets: FakeSecrets(),
      accountId: backupWorldAccount,
      server: backupWorldOrigin,
      tokenEndpoint: Uri.parse('https://home.example.test/token'),
      clientId: 'stube-app-photos',
      lockDirectory: locks,
      httpClient: MockClient((_) async => http.Response('{}', 500)),
    );
    await manager.adopt(
      TokenSet(
        accessToken: 'active-token',
        refreshToken: 'refresh-token',
        expiresAt: DateTime.now().add(const Duration(hours: 1)),
        scopes: const ['openid'],
      ),
      const SignedInAccount(
        subject: backupWorldAccount,
        sessionId: 'session-1',
      ),
      server: backupWorldOrigin,
    );
    session = AccountSession(
      record: AccountRecord(
        server: backupWorldOrigin,
        accountId: backupWorldAccount,
        household: backupWorldHousehold,
      ),
      server: Server(
        origin: backupWorldOrigin,
        info: ServerInfo(name: 'Home', version: '1', modules: const {}),
      ),
      tokens: manager,
    );
  }

  /// In memory where the machine offers it. The ledger syncs every commit to disk, and on a busy
  /// disk one backup's commits alone can outlast a test's wait.
  static final _scratch = Directory('/dev/shm').existsSync()
      ? Directory('/dev/shm')
      : Directory.systemTemp;

  final Directory dir;
  late final AccountDirectories directories;
  late final AccountSession session;
  final FakeFilesServer files;
  final FakeUploadServer uploads;
  late final http.Client network;

  /// Answers, as JSON, what the fakes have no route for; null leaves the request to them.
  Object? Function(Uri url)? routes;
  final WorldLibrary source;
  final AccountScope scope;
  final space = WorldSpace(100 << 30);
  final location = HeldLocation();
  final settings = HeldSettings();
  late final HeldRequester requester;

  /// What the runs reported, in order.
  final progress = <RunProgress>[];

  /// Whether the session is still the signed-in one.
  var current = true;

  /// The network the phone is on.
  NetworkLink link = NetworkLink.wifi;

  /// Whether the phone charges.
  bool charging = false;

  /// Whether the phone saves its battery.
  bool batterySaver = false;

  /// The system's schedule, as calls on its channel.
  final scheduled = <MethodCall>[];

  /// The household the server names.
  var household = backupWorldHousehold;

  /// Answers the question for the household instead of [household], as a server that is away
  /// does by throwing or never completing.
  Future<String?> Function()? askHousehold;

  /// The time as the backup sees it: a wait of the backup moves it on.
  DateTime now = DateTime.now();

  /// How many times faster than real a wait of the backup passes.
  var pace = 1;

  /// Holds every wait of the backup until it completes; null lets each pass at once.
  Completer<void>? sleepGate;

  final _made = <PhotosBackup>[];

  /// A backup of the account, closed by [close].
  PhotosBackup makeBackup({
    RunKeeper? keeper,
    BackgroundTasks? tasks,
    NativeUploads? nativeUploads,
    bool offerAutomatic = false,
  }) {
    const channel = MethodChannel('test/background_tasks');
    TestWidgetsFlutterBinding.ensureInitialized().defaultBinaryMessenger
        .setMockMethodCallHandler(channel, (call) async {
          scheduled.add(call);
          return null;
        });
    final made = PhotosBackup(
      session: session,
      directories: directories,
      httpClient: network,
      isCurrent: () => current,
      onAuthenticationFailure: (_) async {},
      currentHousehold: () => askHousehold?.call() ?? Future.value(household),
      device: PhotosBackupDevice(
        source: source,
        requester: requester,
        settings: settings,
        location: location,
        conditions: () async => DeviceConditions(
          network: NetworkState(link: link),
          charging: charging,
          batterySaver: batterySaver,
        ),
        stagingSpace: space,
        keeper: keeper,
        nativeUploads: nativeUploads,
      ),
      tasks: tasks ?? BackgroundTasks(channel: channel),
      offerAutomatic: offerAutomatic,
      clock: () => now,
      sleep: (wait) async {
        slept.add(wait);
        await sleepGate?.future;
        now = now.add(wait * pace);
      },
    )..attach(progress.add);
    _made.add(made);
    return made;
  }

  /// Registers the device as the opt-in flow does when the person confirms (nothing is started).
  Future<void> register(
    PhotosBackup backup, {
    String name = 'Synthetic phone',
    DateTime? since,
    bool? automatic = true,
  }) async {
    final access = await backup.ports.readAccess(scope);
    await backup.ports.registerDevice(
      BackupOnboardingSubmission(
        scope: scope,
        choice: BackupSetupChoice(
          deviceName: name,
          policy: const BackupPolicy(),
          since: since,
          automatic: automatic,
        ),
        access: access,
      ),
    );
  }

  /// Leaves a Continue of an earlier device folder pending, as a restart in the middle of the
  /// setup would: the real registration writes the record, nothing is started.
  Future<void> pendContinue({
    String folder = 'Anna',
    BackupAccess access = const BackupAccess(
      media: LibraryAccess.full,
      location: true,
    ),
  }) async {
    final photos =
        files.folderAt('Photos') ??
        files.addFolder('Photos', parent: files.root.id);
    final node = files.addFolder(folder, parent: photos.id);
    await BackupRegistrar(
      session: session,
      directories: directories,
      isCurrent: () => true,
      onAuthenticationFailure: (_) async {},
      httpClient: network,
      currentHousehold: () async => household,
    ).prepareContinue(
      BackupContinueRequest(
        scope: scope,
        folder: ExistingDeviceFolder(id: node.id, name: node.name),
        policy: const BackupPolicy(),
        since: null,
        access: access,
      ),
    );
  }

  /// The names of the files in Files.
  List<String> filed() => [
    for (final n in files.nodes.values)
      if (n.kind == 'file' && n.live) n.name,
  ]..sort();

  /// Closes every backup made.
  Future<void> closeBackups() async {
    for (final backup in _made) {
      await backup.close();
    }
  }

  /// Removes the folder.
  Future<void> deleteFolder() => dir.delete(recursive: true);

  /// Closes every backup made and removes the folder.
  Future<void> close() async {
    await closeBackups();
    await deleteFolder();
  }
}
