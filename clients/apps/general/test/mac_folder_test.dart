import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:general/mac_enrollment.dart';
import 'package:general/mac_folder.dart';
import 'package:general/mac_remote_stop.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/desktop_folder.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import '../../../packages/stube_core/test/support/abort_aware_client.dart';
import '../../../packages/stube_core/test/support/fake_upload_server.dart';
import 'support/fixture.dart';

class _HubWire extends http.BaseClient {
  _HubWire(this.files, this.uploads);
  final http.Client files;
  final FakeUploadServer uploads;
  @override
  Future<http.StreamedResponse> send(http.BaseRequest request) {
    expect(request.headers['authorization'], 'Bearer $accessToken');
    return (request.url.path.startsWith('/api/v1/') ? uploads.client : files)
        .send(request);
  }
}

const root = 'stube:files:folder:00000000-0000-4000-8000-000000000001';
const folder = 'stube:files:folder:00000000-0000-4000-8000-000000000002';
const stoppedName = 'Stube-12345678-1234-4123-8123-123456789ABC';
const nextStoppedName = 'Stube-87654321-4321-4432-8432-CBA987654321';
const laterStoppedName = 'Stube-11111111-1111-4111-8111-111111111111';
const otherHousehold = 'stube:identity:household:h2';
void main() {
  late Phone phone;
  late AccountSession session;
  late bool denied;
  Completer<void>? download;
  late Map<String, String>? binding;
  late List<String> reports, contacts;
  late bool full;
  late String createdName;
  Completer<void>? contact;
  // Null for an ordinary folder, which must never ask.
  ({String state, int status, String? id}) Function()? pairing;
  void Function()? onDownload;
  Future<void> Function()? holdPairing;
  // The answer to every contact, for a server that forgot this Mac.
  late int contactStatus;
  // Null for a server without pairing support.
  List<Map<String, Object>>? listed;
  late bool failMark, failStop, loseContact, refuseReport;
  Completer<void>? report, mark, listing;
  late int reads;
  late List<String> contactKeys;
  late String local;
  late FakeUploadServer uploads;
  late http.Client transport, sessionServer;
  late int downloads, lookups;
  late bool refuseWrite, loseReply;
  late String remote;
  String? recovered;
  late bool race, opened;
  late int writes, checks;
  setUp(() async {
    phone = await Phone.create();
    session = (await phone.seed())!;
    uploads = FakeUploadServer();
    refuseWrite = loseReply = false;
    remote = 'Train';
    recovered = null;
    race = opened = false;
    lookups = downloads = writes = checks = 0;
    denied = false;
    download = null;
    binding = null;
    reports = [];
    contacts = [];
    contact = null;
    pairing = null;
    onDownload = null;
    holdPairing = null;
    failMark = failStop = loseContact = refuseReport = false;
    report = mark = listing = null;
    contactStatus = 204;
    listed = null;
    reads = 0;
    contactKeys = [];
    full = false;
    createdName = 'Stube-Test';
    local = '';
    sessionServer = MockClient((request) async {
      if (request.url.path != '/oauth/token') {
        return http.Response('{}', 404);
      }
      final header = base64Url
          .encode(utf8.encode(jsonEncode({'hh': otherHousehold})))
          .replaceAll('=', '');
      return http.Response(
        jsonEncode({
          'access_token': 'e30.$header.sig',
          'refresh_token': refreshToken,
          'expires_in': 3600,
          'scope': 'openid profile offline_access core:read core:write',
        }),
        200,
        headers: {'content-type': 'application/json'},
      );
    });
  });
  tearDown(() => phone.dispose());
  Future<void> open(
    WidgetTester tester, {
    bool waitForInspection = true,
    bool unconfirmed = false,
    StubeLanguage language = StubeLanguage.english,
    bool translated = false,
    Future<Directory> Function()? documents,
  }) async {
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
      const MethodChannel('dev.stube.general/offline'),
      (call) async {
        final args = call.arguments as Map;
        expect(args['scope'], matches(RegExp(r'^[0-9a-f]{64}$')));
        switch (call.method) {
          case 'current':
            lookups++;
            return binding;
          case 'reviewSnapshot':
            expect(args['identity'], binding!['identity']);
            return {
              'name': args['name'],
              'identity': '1:3',
              'bytes': Uint8List.fromList(utf8.encode(local)),
            };
          case 'inspect':
            return Uint8List.fromList(utf8.encode(local));
          case 'verify':
            return null;
          case 'create':
            expect(binding, isNull);
            return binding = {
              'source': args['source'] as String,
              'folder': args['folder'] as String,
              'identity': '1:2',
              'name': createdName,
            };
          case 'saveSibling':
          case 'readSibling':
          case 'showSibling':
            expect(args['identity'], '1:2');
            final sibling = File(
              '${phone.support.path}/Files-${args['slot']}/${args['name']}',
            );
            if (call.method == 'saveSibling') {
              binding!['recovery'] = 'Recovery-Trip';
              if (!sibling.existsSync()) {
                sibling.parent.createSync();
                sibling.writeAsBytesSync(args['bytes'] as Uint8List);
              }
              return digest(sibling.readAsBytesSync()) ==
                  digest(args['bytes'] as Uint8List);
            }
            if (call.method == 'showSibling') {
              if (!sibling.existsSync()) {
                throw PlatformException(code: 'missing');
              }
              opened = true;
              return null;
            }
            return sibling.readAsBytesSync();
          case 'openRecovery':
            opened = true;
            return null;
          case 'update':
            expect(args['identity'], '1:2');
            expect(args['entry'], '1:3');
            expect(utf8.decode(args['original'] as Uint8List), local);
            recovered = race ? 'Racing edit' : local;
            binding!['recovery'] = 'Recovery-Trip';
            local = utf8.decode(args['bytes'] as Uint8List);
            return !race;
          case 'install':
            expect(args['name'], 'Trip: notes.txt');
            if (local.isNotEmpty) {
              return local == utf8.decode(args['bytes'] as Uint8List);
            }
            local = utf8.decode(args['bytes'] as Uint8List);
            return true;
          case 'markControlled':
            await mark?.future;
            if (failMark) throw PlatformException(code: 'mark');
            return binding = {
              ...binding!,
              'controlled': '1',
              'pairing': args['pairing'] as String,
            };
          case 'stop':
            expect(args['identity'], binding!['identity']);
            expect(args['pairing'], binding!['pairing']);
            if (failStop) throw PlatformException(code: 'stop');
            binding = null;
            return true;
          default:
            throw StateError(call.method);
        }
      },
    );
    final client = MockClient((request) async {
      final path = request.url.path;
      if (denied) return http.Response('{}', 403);
      if (request.method == 'PUT') {
        final body = jsonDecode(request.body) as Map;
        if (body.containsKey('check')) {
          expect(request.headers['idempotency-key'], isNull);
          expect(request.headers['if-match'], '"${writes + 1}"');
          checks++;
          return http.Response('', refuseWrite ? 403 : 204);
        }
        expect(body['guarded'], {
          'name': 'Trip: notes.txt',
          'parent': folder.split(':').last,
          'blob': digest(utf8.encode(local)),
        });
        expect(request.headers['idempotency-key'], isNotNull);
        expect(request.headers['if-match'], '"${writes + 1}"');
        remote = local;
        writes++;
        if (loseReply) throw http.ClientException('Lost reply');
        return http.Response('{}', 200);
      }
      if (request.method == 'GET' && path.contains('/sync-pairings/')) {
        reads++;
        await holdPairing?.call();
        final row = pairing!();
        return http.Response(
          jsonEncode({
            'pairing_id': row.id ?? path.split('/').last,
            'label': 'work',
            'received_at': '2026-12-27T12:00:00Z',
            'stale': false,
            'state': row.state,
          }),
          row.status,
          headers: {'content-type': 'application/json'},
        );
      }
      if (path.endsWith('/sync-pairings')) {
        await listing?.future;
        return http.Response(
          jsonEncode({'items': ?listed}),
          listed == null ? 404 : 200,
          headers: {'content-type': 'application/json'},
        );
      }
      if (path.endsWith('/contact')) {
        await contact?.future;
        contactKeys.add(request.headers['idempotency-key']!);
        if (loseContact) {
          loseContact = false;
          throw http.ClientException('Lost reply');
        }
        contacts.add((jsonDecode(request.body) as Map)['kind'] as String);
        return http.Response(contactStatus == 204 ? '' : '{}', contactStatus);
      }
      if (request.method == 'POST') {
        await report?.future;
        if (refuseReport) return http.Response('{}', 403);
        reports.add((jsonDecode(request.body) as Map)['state'] as String);
        return http.Response('', 204);
      }
      if (path.endsWith('/content')) {
        downloads++;
        await download?.future;
        onDownload?.call();
        return http.Response(remote, 200);
      }
      final items = path.endsWith('/spaces')
          ? [
              {'kind': 'home', 'root': root},
            ]
          : path.contains(root.split(':').last)
          ? [
              {
                'kind': 'folder',
                'parent': root,
                'id': folder,
                'name': 'Trip',
                'origin': 'managed',
              },
            ]
          : [
              {
                'kind': 'file',
                'id': folder.replaceFirst('folder', 'file'),
                'parent': folder,
                'name': 'Trip: notes.txt',
                'origin': 'managed',
                'size': 5,
                'content_version': writes + 1,
                'blake3': digest(utf8.encode(remote)),
              },
            ];
      return http.Response(
        jsonEncode(
          path.contains('/nodes/')
              ? items.single
              : {'items': items, 'next_cursor': null},
        ),
        200,
        headers: {'content-type': 'application/json'},
      );
    });
    transport = AbortAwareClient(_HubWire(client, uploads));
    final page = MacFolderPage(
      documents:
          documents ??
          () async =>
              full ? throw const FileSystemException('full') : phone.support,
      storage: phone.sessions().durableFor(session),
      session: session,
      household: session.tokens.household!,
      httpClient: transport,
      isCurrent: () => true,
      onAuthenticationFailure: (_) async {},
      unconfirmed: unconfirmed,
    );
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        builder: (_, child) =>
            StubeLanguageScope(language: language, child: child!),
        home: translated ? StubeTranslated(child: page) : page,
      ),
    );
    await tester.pumpAndSettle();
    if (!waitForInspection) return;
    await settleOrFail(
      tester,
      done: () =>
          find.text('Looking for your offline folder…').evaluate().isEmpty &&
          find.text('Der Offline-Ordner wird gesucht …').evaluate().isEmpty,
      what: 'initial folder inspection',
    );
  }

  Future<void> tap(WidgetTester t, String label) async {
    await t.tap(find.text(label));
    await t.pumpAndSettle();
  }

  Future<void> uploader(WidgetTester t, {bool reduced = false}) async {
    final auth = signedIn();
    final sessions = AccountSessions(
      base: phone.accounts,
      secrets: phone.secrets,
      hooks: const AccountSignOutHooks.none(),
      httpClient: sessionServer,
    );
    final adoption = await real(
      t,
      () => sessions.adopt(
        serverAt(home),
        SignInSucceeded(
          account: auth.account,
          tokens: TokenSet(
            accessToken: accessToken,
            refreshToken: refreshToken,
            expiresAt: auth.tokens.expiresAt,
            scopes: [
              ...oauthBaseScopes.where(
                (scope) => !reduced || scope != 'core:write',
              ),
              'files:read',
              'files:write',
            ],
          ),
        ),
      ),
    );
    session = (adoption as SessionAdopted).session;
  }

  Future<void> pending(WidgetTester t, {bool reduced = false}) async {
    await uploader(t, reduced: reduced);
    await open(t);
    await tap(t, 'Trip');
    await tap(t, 'Create private copy');
    expect(local, 'Train');
    local = 'Draft';
    await t.pumpWidget(const SizedBox());
    await open(t);
    expect(find.textContaining('1 pending'), findsOneWidget);
    expect(uploads.seen, isEmpty);
    expect(writes, 0);
  }

  Future<void> create(WidgetTester t) async {
    await uploader(t);
    await open(t);
    await tap(t, 'Trip');
    await tap(t, 'Create private copy');
    expect(local, 'Train');
  }

  Future<void> unsent(WidgetTester t) async {
    await pending(t);
    refuseWrite = true;
    await tap(t, 'Review edit');
    await t.tap(find.text('Send'));
    await settleOrFail(
      t,
      done: () => find.text('Close').evaluate().isNotEmpty,
      what: 'denied send that leaves an unsent draft',
    );
    await tap(t, 'Close');
    refuseWrite = false;
  }

  String recoveredDraft() {
    final saved = phone.support.listSync().whereType<Directory>().singleWhere(
      (d) => d.path.contains('/Unsent-'),
    );
    return File('${saved.path}/Trip: notes.txt').readAsStringSync();
  }

  final du = RegExp(r'\b([Dd]u|[Dd]ich|[Dd]ir|[Dd]ein\w*)\b');
  final english = RegExp(r'\b(the|this|your|and|Files|Home|Stop)\b');

  /// Every text on the screen, but not names that a person chose.
  Iterable<String> words(WidgetTester t) =>
      t.widgetList<Text>(find.byType(Text)).map((text) => text.data ?? '');

  for (final (language, polite) in [
    (StubeLanguage.german, false),
    (StubeLanguage.germanFormal, true),
  ]) {
    testWidgets('the_offline_folder_is_in_german ${language.tag}', (t) async {
      void german() {
        for (final text in words(t)) {
          expect(text, isNot(matches(english)));
          if (polite) expect(text, isNot(matches(du)));
        }
      }

      await uploader(t);
      await open(t, language: language, translated: true);
      expect(find.text('Offline-Ordner'), findsOneWidget);
      expect(
        find.text(
          polite
              ? 'Wählen Sie einen Ordner aus „Eigene Dateien“.'
              : 'Wähle einen Ordner aus „Eigene Dateien“.',
        ),
        findsOneWidget,
      );
      german();
      await tap(t, 'Trip');
      expect(find.text('Eigene Dateien / Trip'), findsOneWidget);
      german();
      await tap(t, 'Private Kopie anlegen');
      expect(find.textContaining('1 gleich · 0 ausgelassen'), findsOneWidget);
      expect(
        find.textContaining(
          RegExp(r'Zuletzt vollständig geprüft: \d+\. \S+ \d{4} \d{2}:\d{2}'),
        ),
        findsOneWidget,
      );
      german();
      local = 'Draft';
      await tap(t, 'Jetzt prüfen');
      expect(find.text('Änderung ansehen'), findsOneWidget);
      german();
      await t.ensureVisible(find.text('Von einem anderen Gerät beenden'));
      await tap(t, 'Von einem anderen Gerät beenden');
      german();
      await tap(t, 'Beenden und Dateien behalten');
      expect(
        find.text('Beendet. Die Dateien bleiben auf diesem Mac.'),
        findsOneWidget,
      );
      german();
    });

    testWidgets('stopping_from_another_device_is_in_german ${language.tag}', (
      t,
    ) async {
      await t.pumpWidget(
        MaterialApp(
          theme: StubeTheme.light(),
          home: StubeLanguageScope(
            language: language,
            child: StubeTranslated(
              child: MacRemoteStopPage(
                folder: 'Trip',
                others: const [
                  (
                    id: '019b0000-0000-7000-8000-000000abc123',
                    label: 'home',
                    state: PairingState.stopRequested,
                  ),
                ],
                allow: (_) {},
                cancel: () {},
              ),
            ),
          ),
        ),
      );
      await t.pumpAndSettle();
      expect(find.text('Von einem anderen Gerät beenden'), findsOneWidget);
      expect(find.textContaining('soll beendet werden'), findsOneWidget);
      expect(find.text('Mac für die Arbeit'), findsOneWidget);
      for (final text in words(t)) {
        expect(text, isNot(matches(english)));
        if (polite) expect(text, isNot(matches(du)));
      }
    });
  }

  testWidgets('the_german_offline_folder_fits_large_text', (t) async {
    t.view.physicalSize = const Size(320, 640);
    t.view.devicePixelRatio = 1;
    t.platformDispatcher.textScaleFactorTestValue = 2;
    addTearDown(t.view.reset);
    addTearDown(t.platformDispatcher.clearTextScaleFactorTestValue);
    Future<void> press(String label) async {
      await t.ensureVisible(find.text(label));
      await t.pumpAndSettle();
      await tap(t, label);
      expect(t.takeException(), isNull);
    }

    await uploader(t);
    await open(t, language: StubeLanguage.germanFormal, translated: true);
    expect(t.takeException(), isNull);
    await press('Trip');
    await press('Private Kopie anlegen');
    local = 'Draft';
    await press('Jetzt prüfen');
    await press('Von einem anderen Gerät beenden');
    await press('Beenden und Dateien behalten');
    expect(
      find.text('Beendet. Die Dateien bleiben auf diesem Mac.'),
      findsOneWidget,
    );
  });

  testWidgets('a_message_follows_a_new_language', (t) async {
    await uploader(t);
    await open(t, translated: true);
    expect(find.text('Choose a folder in Home.'), findsOneWidget);
    await open(t, language: StubeLanguage.german, translated: true);
    expect(
      find.text('Wähle einen Ordner aus „Eigene Dateien“.'),
      findsOneWidget,
    );
    expect(find.text('Choose a folder in Home.'), findsNothing);
  });

  testWidgets('mac_confirm_receive_and_stop', (t) async {
    await open(t);
    await tap(t, 'Trip');
    expect(binding, isNull);
    expect(
      find.textContaining('Copies stay on this Mac even if you lose access'),
      findsOneWidget,
    );
    await tap(t, 'Create private copy');
    expect(local, 'Train');
    expect(reports, ['checked']);
    local = 'Edit';
    await tap(t, 'Check now');
    expect(reports.last, 'pending');
    await tap(t, 'Stop and keep files');
    expect(binding, isNull);
    expect(local, 'Edit');
    expect(reports.last, 'disconnected');
  });
  MacEnrollment enrollment() => MacEnrollment(
    phone.sessions().durableFor(session),
    digest(
      utf8.encode(
        jsonEncode([session.record.accountKey, session.tokens.household]),
      ),
    ),
  );

  const reported = (state: 'reported', status: 200, id: null);
  const stopRequested = (state: 'stop_requested', status: 200, id: null);

  /// Pair [binding] for remote control and reopen the page.
  Future<void> control(WidgetTester t) async {
    pairing = () => reported;
    await real(t, () => enrollment().enroll(binding!, MacLabel.work));
    await t.pumpWidget(const SizedBox());
    await open(t);
  }

  Future<void> check(WidgetTester t) async {
    await t.tap(find.text('Check now'));
    await t.pump();
    await settleOrFail(
      t,
      done: () =>
          find.text('Check now').evaluate().isNotEmpty ||
          find.text('Reload').evaluate().isNotEmpty,
      what: 'finished check',
    );
  }

  testWidgets('controlled_folder_checks_before_every_file_step', (t) async {
    await open(t);
    await tap(t, 'Trip');
    await tap(t, 'Create private copy');
    expect(reads, 0);
    expect(contacts, isEmpty);
    await control(t);
    remote = 'Plane';
    writes = 1;
    await check(t);
    expect(local, 'Plane');
    expect(contacts, ['register', 'check']);
    expect(reads, 3, reason: 'pass start, one download, one replacement');
    await check(t);
    expect(contacts, ['register', 'check', 'check']);
    expect(contactKeys.toSet(), hasLength(3));
  });

  for (final kind in ['new', 'replacement', 'conflict']) {
    testWidgets('stop_before_staged_install $kind', (t) async {
      if (kind == 'new') {
        // Paired without history, so the document has never been here.
        binding = {'folder': folder, 'identity': '1:2', 'name': 'Stube-Test'};
        await open(t);
      } else {
        await open(t);
        await tap(t, 'Trip');
        await tap(t, 'Create private copy');
      }
      if (kind == 'conflict') local = 'My edit';
      await control(t);
      final (before, fetched, reported) = (local, downloads, [...reports]);
      remote = 'Plane';
      writes = 1;
      onDownload = () => pairing = () => stopRequested;
      await check(t);
      expect(downloads, fetched + 1);
      expect(local, before);
      expect(recovered, isNull);
      expect(binding, isNull);
      expect(contacts.last, 'stopped');
      expect(reports, reported);
    });
  }

  for (final (name, row) in [
    ('edit_lost_after_contact', (state: '', status: 404, id: null)),
    ('server_error', (state: 'reported', status: 503, id: null)),
    ('unknown_state', (state: 'paused', status: 200, id: null)),
    ('another_pairing', (state: 'reported', status: 200, id: 'other')),
  ]) {
    testWidgets(name, (t) async {
      await pending(t);
      await control(t);
      pairing = () => row;
      final before = downloads;
      remote = 'Plane';
      await check(t);
      expect(contacts.last, 'check');
      expect(downloads, before);
      await tap(t, 'Review edit');
      await t.tap(find.text('Send'));
      await settleOrFail(
        t,
        done: () => find.text('Close').evaluate().isNotEmpty,
        what: 'refused send',
      );
      expect(uploads.seen, isEmpty);
      expect((checks, writes), (0, 0));
      expect(local, 'Draft');
    });
  }

  for (final last in [false, true]) {
    testWidgets('stop_between_chunks_blocks_publish last=$last', (t) async {
      await pending(t);
      await control(t);
      uploads.limitExtra = ', max-append-size=3';
      uploads.intercept = (request) {
        if (request.method == 'PATCH' &&
            uploads.requests('PATCH').length == (last ? 2 : 1)) {
          pairing = () => stopRequested;
        }
        return null;
      };
      await tap(t, 'Review edit');
      await t.tap(find.text('Send'));
      await settleOrFail(
        t,
        done: () => find.text('Close').evaluate().isNotEmpty,
        what: 'stopped send',
      );
      expect(uploads.requests('PATCH'), hasLength(last ? 2 : 1));
      expect(writes, 0, reason: 'nothing is published');
      expect(remote, 'Train');
      expect(local, 'Draft');
      await tap(t, 'Close');
      await settleOrFail(
        t,
        done: () => contacts.last == 'stopped',
        what: 'acknowledged stop',
      );
      expect(binding, isNull);
      expect(recoveredDraft(), 'Draft');
    });
  }

  testWidgets('lost_contact_reply_needs_fresh_read', (t) async {
    await open(t);
    await tap(t, 'Trip');
    await tap(t, 'Create private copy');
    await control(t);
    await check(t);
    final before = downloads;
    final asked = reads;
    contactKeys.clear();
    loseContact = true;
    pairing = () => stopRequested;
    remote = 'Plane';
    writes = 1;
    await check(t);
    expect(contactKeys, hasLength(3));
    expect(contactKeys.first, contactKeys[1], reason: 'the same request');
    expect(contacts.last, 'stopped');
    expect(reads, asked + 1);
    expect(downloads, before);
    expect(local, 'Train');
  });

  testWidgets('stop_while_publish_is_checked_sends_nothing', (t) async {
    await pending(t);
    await control(t);
    final held = Completer<void>();
    var waiting = false;
    holdPairing = () async {
      if (uploads.requests('PATCH').isEmpty) return;
      waiting = true;
      await held.future;
    };
    await tap(t, 'Review edit');
    await t.tap(find.text('Send'));
    await settleOrFail(t, done: () => waiting, what: 'check before publishing');
    await tap(t, 'Stop');
    held.complete();
    await settleOrFail(
      t,
      done: () => find.text('Close').evaluate().isNotEmpty,
      what: 'stopped send',
    );
    expect(writes, 0);
    expect(remote, 'Train');
    expect(local, 'Draft');
  });

  testWidgets('unconfirmed_registration_blocks_transfer', (t) async {
    await open(t);
    await tap(t, 'Trip');
    await tap(t, 'Create private copy');
    await control(t);
    denied = true;
    final before = downloads;
    await check(t);
    denied = false;
    expect(downloads, before);
    expect(enrollment().read(binding!)!.registration, isNotNull);
  });

  MacReconnect reconnect() => MacReconnect(
    session: session,
    household: session.tokens.household!,
    storage: phone.sessions().durableFor(session),
    documents: () async => phone.support,
    httpClient: transport,
    isCurrent: () => true,
    onAuthenticationFailure: (_) async {},
  );

  const remoteStop = 'Stop from another device';

  File damage() {
    final intent = phone.support
        .listSync(recursive: true)
        .whereType<File>()
        .singleWhere((f) => f.path.endsWith('/pending/intent'));
    return intent..writeAsStringSync('{"folder"');
  }

  void writable(bool value) {
    final directory = phone
        .sessions()
        .durableFor(session)
        .listSync()
        .whereType<Directory>()
        .singleWhere((d) => d.path.contains('/pairings-'));
    Process.runSync('chmod', [value ? '700' : '500', directory.path]);
  }

  Future<void> stoppedInBackground(
    WidgetTester t, {
    String name = stoppedName,
  }) async {
    createdName = name;
    await create(t);
    Directory('${phone.support.path}/$name').createSync();
    await control(t);
    await t.pumpWidget(const SizedBox());
    pairing = () => stopRequested;
    await real(t, reconnect().check);
    expect(binding, isNull);
    expect(enrollment().stopping().pending, isEmpty);
  }

  testWidgets('background_remote_stop_is_explained_on_reopen', (t) async {
    await stoppedInBackground(t);
    await open(t);
    expect(find.text('The previous folder no longer syncs'), findsOneWidget);
    expect(
      find.textContaining('Previous folder: Hub Documents / $stoppedName'),
      findsOneWidget,
    );
    expect(
      find.textContaining('Changes there stay on this Mac'),
      findsOneWidget,
    );
    expect(find.text('Trip'), findsOneWidget);
  });

  testWidgets('ended_folder_shows_while_the_server_stalls', (t) async {
    createdName = stoppedName;
    await create(t);
    Directory('${phone.support.path}/$stoppedName').createSync();
    await control(t);
    final stopping = enrollment().beginStop(binding!);
    enrollment()
      ..advance(stopping, StopStage.preserved)
      ..advance(stopping, StopStage.detached);
    binding = null;
    await t.pumpWidget(const SizedBox());
    contact = Completer<void>();
    await open(t, waitForInspection: false);
    await settleOrFail(
      t,
      done: () => find
          .text('The previous folder no longer syncs')
          .evaluate()
          .isNotEmpty,
      what: 'ended note before the server answers',
    );
    expect(find.textContaining('Hub Documents / $stoppedName'), findsOneWidget);
    expect(contacts, isEmpty);
    contact!.complete();
    await t.pumpAndSettle();
  });

  testWidgets('ended_folder_hides_after_pairing_again', (t) async {
    await stoppedInBackground(t);
    await open(t);
    expect(find.text('The previous folder no longer syncs'), findsOneWidget);
    createdName = nextStoppedName;
    await tap(t, 'Trip');
    await tap(t, 'Create private copy');
    expect(binding?['name'], nextStoppedName);
    expect(find.text('The previous folder no longer syncs'), findsNothing);
    expect(find.text('Stop and keep files'), findsOneWidget);
  });

  testWidgets('ended_folder_never_returns_after_an_ordinary_copy_stops', (
    t,
  ) async {
    await stoppedInBackground(t);
    await open(t);
    expect(find.text('The previous folder no longer syncs'), findsOneWidget);
    createdName = nextStoppedName;
    await tap(t, 'Trip');
    await tap(t, 'Create private copy');
    Directory('${phone.support.path}/$nextStoppedName').createSync();
    await tap(t, 'Stop and keep files');
    expect(binding, isNull);
    expect(find.text('The previous folder no longer syncs'), findsNothing);
    expect(find.textContaining(stoppedName), findsNothing);
    await t.pumpWidget(const SizedBox());
    await open(t);
    expect(find.text('The previous folder no longer syncs'), findsNothing);
    expect(find.textContaining(stoppedName), findsNothing);
    expect(find.text('Trip'), findsOneWidget);
    await real(t, () => Future<void>.delayed(const Duration(milliseconds: 5)));
    createdName = laterStoppedName;
    await tap(t, 'Trip');
    await tap(t, 'Create private copy');
    Directory('${phone.support.path}/$laterStoppedName').createSync();
    await control(t);
    final stoppedBefore = contacts.where((kind) => kind == 'stopped').length;
    await t.tap(find.text('Stop and keep files'));
    await settleOrFail(
      t,
      done: () =>
          binding == null &&
          contacts.where((kind) => kind == 'stopped').length > stoppedBefore &&
          find
              .textContaining(
                'Previous folder: Hub Documents / $laterStoppedName',
              )
              .evaluate()
              .isNotEmpty,
      what: 'later enrolled stop',
    );
    expect(find.text('The previous folder no longer syncs'), findsOneWidget);
    expect(find.textContaining(stoppedName), findsNothing);
  });

  testWidgets('ordinary_stop_hides_prior_folder_when_marker_fails', (t) async {
    await stoppedInBackground(t);
    await open(t);
    expect(find.text('The previous folder no longer syncs'), findsOneWidget);
    writable(false);
    addTearDown(() => writable(true));
    createdName = nextStoppedName;
    await tap(t, 'Trip');
    await tap(t, 'Create private copy');
    Directory('${phone.support.path}/$nextStoppedName').createSync();
    await tap(t, 'Stop and keep files');
    expect(binding, isNull);
    expect(find.text('The previous folder no longer syncs'), findsNothing);
    expect(find.textContaining(stoppedName), findsNothing);
  });

  testWidgets('unreadable_draft_stays_above_the_ended_folder', (t) async {
    createdName = stoppedName;
    await unsent(t);
    Directory('${phone.support.path}/$stoppedName').createSync();
    await real(t, () => enrollment().enroll(binding!, MacLabel.work));
    damage();
    await t.pumpWidget(const SizedBox());
    await open(t);
    await t.tap(find.text('Stop and keep files'));
    await settleOrFail(
      t,
      done: () =>
          binding == null &&
          contacts.contains('stopped') &&
          find
              .text('The previous folder no longer syncs')
              .evaluate()
              .isNotEmpty,
      what: 'unreadable draft and ended folder',
    );
    expect(find.text('An unsent copy could not be read'), findsOneWidget);
    expect(
      t.getTopLeft(find.text('An unsent copy could not be read')).dy,
      lessThan(
        t.getTopLeft(find.text('The previous folder no longer syncs')).dy,
      ),
    );
  });

  testWidgets('another_household_hides_the_ended_folder', (t) async {
    await stoppedInBackground(t);
    await open(t, unconfirmed: true);
    expect(find.text('The previous folder no longer syncs'), findsOneWidget);
    final switched = await real(
      t,
      () => session.tokens.switchHousehold(otherHousehold),
    );
    expect(switched, HouseholdSwitch.switched);
    await tap(t, 'Reload');
    expect(find.text('The previous folder no longer syncs'), findsNothing);
    expect(find.textContaining('Another household is active'), findsOneWidget);
  });

  testWidgets('late_ended_read_never_leaks_after_household_change', (t) async {
    await stoppedInBackground(t);
    final held = Completer<Directory>();
    await open(
      t,
      waitForInspection: false,
      unconfirmed: true,
      documents: () => held.future,
    );
    expect(find.text('The previous folder no longer syncs'), findsNothing);
    final switched = await real(
      t,
      () => session.tokens.switchHousehold(otherHousehold),
    );
    expect(switched, HouseholdSwitch.switched);
    held.complete(phone.support);
    await t.pumpAndSettle();
    expect(find.text('The previous folder no longer syncs'), findsNothing);
    expect(find.textContaining('Another household is active'), findsOneWidget);
  });

  testWidgets('ended_folder_follows_the_screen_language', (t) async {
    await stoppedInBackground(t);
    await open(t, language: StubeLanguage.german);
    expect(find.text('The previous folder no longer syncs'), findsOneWidget);
    expect(
      find.textContaining(
        'Syncing was stopped on this Mac or from another device.',
      ),
      findsOneWidget,
    );
    expect(
      find.text('Der vorherige Ordner wird nicht mehr abgeglichen'),
      findsNothing,
    );
    for (final language in [StubeLanguage.german, StubeLanguage.germanFormal]) {
      await t.pumpWidget(const SizedBox());
      await open(t, language: language, translated: true);
      expect(
        find.text('Der vorherige Ordner wird nicht mehr abgeglichen'),
        findsOneWidget,
      );
      expect(
        find.textContaining(
          'Der Abgleich wurde auf diesem Mac oder von einem anderen Gerät beendet.',
        ),
        findsOneWidget,
      );
      expect(
        find.textContaining('Vorheriger Ordner: Hub-Dokumente / $stoppedName'),
        findsOneWidget,
      );
      expect(find.text('The previous folder no longer syncs'), findsNothing);
    }
  });

  testWidgets('upgrade_keeps_unenrolled_sync', (t) async {
    await create(t);
    expect(find.text(remoteStop), findsOneWidget);
    expect(find.textContaining('only be stopped on this Mac'), findsOneWidget);
    await tap(t, remoteStop);
    expect(find.textContaining('not available'), findsOneWidget);
    expect(find.byType(RadioListTile<MacLabel>), findsNothing);
    remote = 'Plane';
    writes = 1;
    await check(t);
    expect(local, 'Plane');
    expect(contacts, isEmpty);
    expect(reads, 0);
    expect(enrollment().exists, isFalse);
  });

  testWidgets('opt_in_registers_before_the_next_transfer', (t) async {
    await create(t);
    pairing = () => reported;
    Map<String, Object> row(String tail, String label, String state) => {
      'pairing_id': '019b0000-0000-7000-8000-000000$tail',
      'label': label,
      'received_at': '2026-12-27T12:00:00Z',
      'stale': true,
      'state': state,
    };
    listed = [
      row('abc123', 'home', 'reported'),
      row('def456', 'work', 'stop_requested'),
      row('aaa999', 'travel', 'stopped'),
    ];
    await tap(t, remoteStop);
    expect(find.text('Home Mac · ABC123'), findsOneWidget);
    expect(find.text('Work Mac · DEF456 · Stop requested'), findsOneWidget);
    expect(find.textContaining('AAA999'), findsNothing);
    final allow = find.widgetWithText(FilledButton, 'Allow remote stop');
    expect(t.widget<FilledButton>(allow).onPressed, isNull);
    await tap(t, 'Cancel');
    expect(enrollment().exists, isFalse);

    await tap(t, remoteStop);
    await t.ensureVisible(find.text('Work Mac'));
    await tap(t, 'Work Mac');
    expect(contacts, isEmpty);
    await t.tap(allow);
    await t.pump();
    await settleOrFail(
      t,
      done: () => find.text('Check now').evaluate().isNotEmpty,
      what: 'first controlled check',
    );
    final saved = enrollment().read(binding!)!;
    expect(saved.label, MacLabel.work);
    expect(saved.registration, isNull);
    expect(contacts, ['register', 'check']);
    expect(find.text('Work Mac · ${saved.code}'), findsOneWidget);
    expect(find.text(remoteStop), findsNothing);
    expect(find.textContaining('verified'), findsOneWidget);
  });

  Future<void> choose(WidgetTester t) async {
    listed = [];
    await tap(t, remoteStop);
    await t.ensureVisible(find.text('Work Mac'));
    await tap(t, 'Work Mac');
  }

  testWidgets('unsaved_opt_in_keeps_ordinary_sync', (t) async {
    await create(t);
    final records = Directory(
      '${phone.sessions().durableFor(session).path}/pairings-${digest(utf8.encode(enrollment().scope))}',
    )..createSync();
    Process.runSync('chmod', ['500', records.path]);
    addTearDown(() => Process.runSync('chmod', ['700', records.path]));
    await choose(t);
    await tap(t, 'Allow remote stop');
    expect(find.textContaining('Could not set up'), findsOneWidget);
    expect(find.text(remoteStop), findsOneWidget);
    remote = 'Plane';
    writes = 1;
    await check(t);
    expect(local, 'Plane');
    expect(contacts, isEmpty);
  });

  testWidgets('partial_opt_in_pauses_until_local_stop', (t) async {
    await create(t);
    failMark = true;
    await choose(t);
    final before = downloads;
    await tap(t, 'Allow remote stop');
    expect(find.textContaining('Syncing is paused'), findsOneWidget);
    expect(find.text(remoteStop), findsNothing);
    await check(t);
    expect(downloads, before);
    expect(contacts, isEmpty, reason: 'nothing is enrolled');
    await tap(t, 'Stop and keep files');
    expect(binding, isNull);
  });

  testWidgets('failed_detach_never_looks_stopped', (t) async {
    await create(t);
    await control(t);
    failStop = true;
    await tap(t, 'Stop and keep files');
    expect(find.textContaining('Stopped'), findsNothing);
    expect(find.text('Stop and keep files'), findsOneWidget);
    expect(contacts, isEmpty);
    failStop = false;
    await tap(t, 'Stop and keep files');
    expect(binding, isNull);
    expect(contacts, ['register', 'stopped']);
  });

  for (final fails in [false, true]) {
    testWidgets('stop_during_opt_in_wins fails=$fails', (t) async {
      await create(t);
      await choose(t);
      final before = downloads;
      failMark = fails;
      mark = Completer<void>();
      await t.tap(find.text('Allow remote stop'));
      await t.pump();
      await t.tap(find.text('Stop and keep files'));
      expect(enrollment().stopping().pending, hasLength(1));
      mark!.complete();
      await settleOrFail(t, done: () => binding == null, what: 'local stop');
      await settleOrFail(
        t,
        done: () => contacts.length == 2,
        what: 'acknowledgement',
      );
      await t.pumpAndSettle();
      expect(contacts, ['register', 'stopped']);
      expect(downloads, before);
      expect(find.textContaining('Stopped.'), findsOneWidget);
    });
  }

  testWidgets('refused_report_never_denies_a_finished_update', (t) async {
    await create(t);
    await control(t);
    remote = 'Plane';
    writes = 1;
    refuseReport = true;
    await check(t);
    expect(local, 'Plane');
    expect(find.textContaining('did not confirm this Mac'), findsOneWidget);
    expect(find.textContaining('nothing was synced'), findsNothing);
  });

  testWidgets('remote_stop_without_report_says_so', (t) async {
    await create(t);
    await control(t);
    pairing = () {
      contactStatus = 404;
      return stopRequested;
    };
    await check(t);
    expect(binding, isNull);
    expect(find.textContaining('could not be shared'), findsOneWidget);
  });

  testWidgets('opt_in_needs_upload_access', (t) async {
    await open(t);
    await tap(t, 'Trip');
    await tap(t, 'Create private copy');
    listed = [];
    expect(find.textContaining('Sign in with upload access'), findsOneWidget);
    await tap(t, remoteStop);
    expect(find.byType(MacRemoteStopPage), findsNothing);
  });

  testWidgets('stalled_discovery_frees_the_page', (t) async {
    await create(t);
    listing = Completer<void>();
    await t.tap(find.text(remoteStop));
    await t.pump();
    await t.pump(const Duration(seconds: 16));
    await t.pumpAndSettle();
    expect(find.textContaining('not available'), findsOneWidget);
    expect(find.text('Check now'), findsOneWidget);
    listing!.complete();
  });

  testWidgets('damaged_history_never_hides_paused_advice', (t) async {
    await create(t);
    await control(t);
    enrollment().beginStop(binding!);
    failStop = true;
    phone
        .sessions()
        .durableFor(session)
        .listSync()
        .whereType<File>()
        .singleWhere((f) => f.path.contains('/offline-'))
        .writeAsStringSync('damaged');
    await t.pumpWidget(const SizedBox());
    await open(t);
    expect(
      find.textContaining('paused until this folder is stopped'),
      findsOneWidget,
    );
    expect(find.text('Stop and keep files'), findsOneWidget);
  });

  testWidgets('unconfirmed_mac_is_named_as_waiting', (t) async {
    await create(t);
    await control(t);
    expect(find.textContaining('has not confirmed this Mac'), findsOneWidget);
    await check(t);
    expect(find.textContaining('has not confirmed this Mac'), findsNothing);
  });

  testWidgets('back_from_the_choice_returns_to_the_folder', (t) async {
    await create(t);
    await choose(t);
    await t.binding.handlePopRoute();
    await t.pumpAndSettle();
    expect(find.byType(MacRemoteStopPage), findsNothing);
    expect(find.text('Check now'), findsOneWidget);
    expect(enrollment().exists, isFalse);
  });

  testWidgets('unreadable_records_block_sync_and_refuse_stop', (t) async {
    await create(t);
    await control(t);
    final records = phone
        .sessions()
        .durableFor(session)
        .listSync()
        .singleWhere((d) => d.path.contains('/pairings-'));
    Process.runSync('chmod', ['000', records.path]);
    addTearDown(() => Process.runSync('chmod', ['700', records.path]));
    await t.pumpWidget(const SizedBox());
    await open(t);
    expect(find.text('Stop and keep files'), findsOneWidget);
    final before = downloads;
    await check(t);
    expect(downloads, before);
    await tap(t, 'Stop and keep files');
    expect(find.textContaining('Could not save the stop'), findsOneWidget);
    expect(binding, isNotNull);
    Process.runSync('chmod', ['700', records.path]);
    await tap(t, 'Stop and keep files');
    expect(binding, isNull);
  });

  testWidgets('stalled_status_frees_the_page', (t) async {
    await create(t);
    report = Completer<void>();
    await t.tap(find.text('Stop and keep files'));
    await settleOrFail(t, done: () => binding == null, what: 'local stop');
    await t.pump(const Duration(seconds: 16));
    await t.pumpAndSettle();
    expect(find.textContaining('could not be shared'), findsOneWidget);
    expect(find.text('Reload'), findsOneWidget);
    report!.complete();
  });

  testWidgets('network_signal_keeps_an_open_choice', (t) async {
    await create(t);
    await choose(t);
    final before = lookups;
    await reconnect().check();
    await t.pumpAndSettle();
    expect(lookups, before);
    expect(
      t
          .widget<FilledButton>(
            find.widgetWithText(FilledButton, 'Allow remote stop'),
          )
          .onPressed,
      isNotNull,
    );
  });

  testWidgets('remote_stop_choice_fits_large_text', (t) async {
    t.view.physicalSize = const Size(320, 640);
    t.view.devicePixelRatio = 1;
    t.platformDispatcher.textScaleFactorTestValue = 2;
    addTearDown(t.view.reset);
    addTearDown(t.platformDispatcher.clearTextScaleFactorTestValue);
    const same = 'abc123';
    await t.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        home: MacRemoteStopPage(
          folder: 'Trip',
          others: const [
            (
              id: '019b0000-0000-7000-8000-000000$same',
              label: 'home',
              state: PairingState.reported,
            ),
            (
              id: '019b0000-0000-7000-8000-111111$same',
              label: 'home',
              state: PairingState.reported,
            ),
          ],
          allow: (_) {},
          cancel: () {},
        ),
      ),
    );
    expect(t.takeException(), isNull);
    expect(find.textContaining('000000$same'), findsOneWidget);
    expect(find.textContaining('111111$same'), findsOneWidget);
  });

  testWidgets('rollback_blocks_enrolled_sync', (t) async {
    await create(t);
    await control(t);
    await check(t);
    final before = downloads;
    remote = 'Plane';
    writes = 1;
    // The older server knows neither route.
    contactStatus = 404;
    pairing = () => (state: '', status: 404, id: null);
    await check(t);
    await real(t, reconnect().check);
    await t.pumpAndSettle();
    expect(downloads, before);
    expect(local, 'Train');
    expect(find.textContaining('did not confirm this Mac'), findsOneWidget);
    expect(find.text(remoteStop), findsNothing);
    contactStatus = 204;
    pairing = () => reported;
    await check(t);
    expect(local, 'Plane');
    expect(contacts.where((kind) => kind == 'register'), hasLength(1));
  });

  testWidgets('check_now_missing_registration', (t) async {
    await create(t);
    await control(t);
    await check(t);
    final id = enrollment().read(binding!)!.id;
    final before = downloads;
    contacts.clear();
    contactStatus = 404;
    pairing = () => (state: '', status: 404, id: null);
    await check(t);
    await check(t);
    expect(contacts, ['check', 'check'], reason: 'never registered again');
    expect(downloads, before);
    expect(enrollment().read(binding!)!.id, id);
    expect(find.textContaining('did not confirm this Mac'), findsOneWidget);
    await tap(t, 'Stop and keep files');
    await settleOrFail(t, done: () => binding == null, what: 'local stop');
    expect(local, 'Train');
  });

  for (final state in ['stop_requested', 'stopped']) {
    testWidgets('mac_reconnect_stop_before_download $state', (t) async {
      await unsent(t);
      await control(t);
      await t.pumpWidget(const SizedBox());
      pairing = () => (state: state, status: 200, id: null);
      remote = 'Plane';
      writes = 1;
      final (before, sent) = (downloads, uploads.seen.length);
      await real(t, reconnect().check);
      expect(downloads, before);
      expect(uploads.seen, hasLength(sent));
      expect(binding, isNull);
      expect(contacts, ['register', 'check', 'stopped']);
      expect(recoveredDraft(), 'Draft');
      expect(local, 'Draft');
      expect(enrollment().stopping().pending, isEmpty);
    });
  }

  testWidgets('remote_stop_during_check_now_disconnects', (t) async {
    await create(t);
    await control(t);
    remote = 'Plane';
    writes = 1;
    onDownload = () => pairing = () => stopRequested;
    await t.tap(find.text('Check now'));
    await t.pump();
    await settleOrFail(
      t,
      done: () => contacts.contains('stopped'),
      what: 'acknowledged stop',
    );
    await t.pumpAndSettle();
    expect(binding, isNull);
    expect(local, 'Train');
    expect(contacts, ['register', 'check', 'stopped']);
    expect(find.textContaining('Files kept on this Mac'), findsOneWidget);
    expect(find.text('Check now'), findsNothing);
  });

  testWidgets('revoked_grant_never_resumes', (t) async {
    await create(t);
    await control(t);
    await t.pumpWidget(const SizedBox());
    pairing = () {
      // Access ends between the stop request and its acknowledgement.
      contactStatus = 404;
      return stopRequested;
    };
    remote = 'Plane';
    writes = 1;
    final before = downloads;
    await real(t, reconnect().check);
    expect(binding, isNull);
    expect(enrollment().stopping().pending, hasLength(1));
    // Access returns, and the server claims that nothing was stopped.
    pairing = () => reported;
    contactStatus = 204;
    await real(t, reconnect().check);
    expect(contacts.last, 'stopped');
    expect(enrollment().stopping().pending, isEmpty);
    await real(t, reconnect().check);
    expect(downloads, before);
    expect(local, 'Train');
  });

  testWidgets('blocked_stop_pauses_page_and_retries', (t) async {
    await unsent(t);
    await real(t, () => enrollment().enroll(binding!, MacLabel.work));
    await t.pumpWidget(const SizedBox());
    await open(t);
    full = true;
    await tap(t, 'Stop and keep files');
    await settleOrFail(
      t,
      done: () => find.textContaining('free space').evaluate().isNotEmpty,
      what: 'failed recovery',
    );
    expect(binding, isNotNull);
    expect(contacts, isEmpty);

    await t.pumpWidget(const SizedBox());
    await open(t);
    expect(find.textContaining('free space'), findsOneWidget);
    final (before, reported) = (downloads, reports.length);
    remote = 'Plane';
    writes = 1;
    for (final action in ['Check now', 'Review edit']) {
      await tap(t, action);
      await settleOrFail(
        t,
        done: () =>
            find.textContaining('Syncing is paused').evaluate().isNotEmpty &&
            find.text('Check now').evaluate().isNotEmpty,
        what: '$action refusal',
      );
    }
    expect(find.text('Send'), findsNothing);
    expect(downloads, before);
    expect(reports, hasLength(reported));
    expect(local, 'Draft');
    expect(binding, isNotNull);

    full = false;
    await tap(t, 'Stop and keep files');
    await settleOrFail(t, done: () => binding == null, what: 'disconnect');
    await settleOrFail(
      t,
      done: () => contacts.length == 2,
      what: 'acknowledgement',
    );
    expect(contacts, ['register', 'stopped']);
    expect(local, 'Draft');
    expect(
      phone.support.listSync().where((d) => d.path.contains('/Unsent-')),
      isNotEmpty,
    );
  });

  testWidgets('stop_with_a_damaged_draft_says_what_it_kept', (t) async {
    await unsent(t);
    await real(t, () => enrollment().enroll(binding!, MacLabel.work));
    final intent = damage();
    await t.pumpWidget(const SizedBox());
    await open(t);
    full = true;
    await tap(t, 'Stop and keep files');
    await settleOrFail(
      t,
      done: () => find.textContaining('free space').evaluate().isNotEmpty,
      what: 'failed copy',
    );
    expect(binding, isNotNull);
    expect(intent.readAsStringSync(), '{"folder"');
    expect(find.text('An unsent copy could not be read'), findsNothing);

    full = false;
    await tap(t, 'Stop and keep files');
    await settleOrFail(
      t,
      done: () =>
          find.text('An unsent copy could not be read').evaluate().isNotEmpty,
      what: 'explained stop',
    );
    expect(binding, isNull);
    expect(contacts, ['register', 'stopped']);
    expect(local, 'Draft');
    expect(find.textContaining('Unreadable-'), findsOneWidget);

    // Still explained after a restart, until the member removes the copy.
    await t.pumpWidget(const SizedBox());
    await open(t);
    expect(find.textContaining('Unreadable-'), findsOneWidget);
    for (final kept in phone.support.listSync().where(
      (d) => d.path.contains('/Unreadable-'),
    )) {
      kept.deleteSync(recursive: true);
    }
    await t.pumpWidget(const SizedBox());
    await open(t);
    expect(find.text('An unsent copy could not be read'), findsNothing);
  });

  testWidgets('stalled_server_never_hides_an_unreadable_draft', (t) async {
    await unsent(t);
    await real(t, () => enrollment().enroll(binding!, MacLabel.work));
    damage();
    await t.pumpWidget(const SizedBox());
    await open(t);
    contact = Completer<void>();
    await t.tap(find.text('Stop and keep files'));
    await settleOrFail(
      t,
      done: () => find.textContaining('Unreadable-').evaluate().isNotEmpty,
      what: 'explanation before the server answers',
    );
    expect(contacts, isEmpty);
    contact!.complete();
    await settleOrFail(
      t,
      done: () => contacts.contains('stopped'),
      what: 'acknowledgement',
    );
  });

  testWidgets('unopenable_draft_never_blames_disk_space', (t) async {
    await unsent(t);
    await real(t, () => enrollment().enroll(binding!, MacLabel.work));
    final intent = damage()..deleteSync();
    Directory(intent.path).createSync();
    await t.pumpWidget(const SizedBox());
    await open(t);
    await tap(t, 'Stop and keep files');
    await settleOrFail(
      t,
      done: () => find.textContaining('cannot open').evaluate().isNotEmpty,
      what: 'named reason',
    );
    expect(binding, isNotNull);
    expect(contacts, isEmpty);
    await t.pumpWidget(const SizedBox());
    await open(t);
    expect(find.textContaining('Syncing is paused'), findsWidgets);
    expect(find.textContaining('cannot open'), findsOneWidget);
    expect(find.textContaining('ree space'), findsNothing);
  });

  testWidgets('stop_saves_its_intent_before_waiting', (t) async {
    await open(t);
    await tap(t, 'Trip');
    await tap(t, 'Create private copy');
    await real(t, () => enrollment().enroll(binding!, MacLabel.work));
    await t.pumpWidget(const SizedBox());
    await open(t);
    // Another owner holds the lock, so nothing after the tap can run.
    final previous = binding;
    final blocked = Completer<void>();
    final messenger = t.binding.defaultBinaryMessenger;
    const channel = MethodChannel('dev.stube.general/offline');
    messenger.setMockMethodCallHandler(channel, (_) async {
      await blocked.future;
      throw PlatformException(code: 'exit');
    });
    await t.tap(find.text('Stop and keep files'));
    expect(enrollment().stopping().pending, hasLength(1));
    expect(binding, previous);
    blocked.complete();
    await t.pumpAndSettle();
  });

  testWidgets('stalled_ack_keeps_stop_available', (t) async {
    await open(t);
    await tap(t, 'Trip');
    await tap(t, 'Create private copy');
    await real(t, () => enrollment().enroll(binding!, MacLabel.work));
    final old = enrollment().beginStop(binding!);
    enrollment()
      ..advance(old, StopStage.preserved)
      ..advance(old, StopStage.detached);
    binding = {'folder': folder, 'identity': '1:2', 'name': 'Stube-New'};
    contact = Completer<void>();
    await t.pumpWidget(const SizedBox());
    final opened = t.binding.clock.now();
    await open(t, waitForInspection: false);
    await settleOrFail(
      t,
      done: () => find.text('Stop and keep files').evaluate().isNotEmpty,
      what: 'local Stop while the server hangs',
    );
    expect(
      t.binding.clock.now().difference(opened),
      lessThan(const Duration(seconds: 10)),
      reason: 'shown before the request gives up',
    );
    expect(contacts, isEmpty);
    await t.tap(find.text('Stop and keep files'));
    await settleOrFail(t, done: () => binding == null, what: 'local stop');
    contact!.complete();
    await t.pumpAndSettle();
    expect(enrollment().stopping().pending.single.id, old.id);
  });

  testWidgets('unsaved_old_record_keeps_ordinary_folder_usable', (t) async {
    await open(t);
    await tap(t, 'Trip');
    await tap(t, 'Create private copy');
    await real(t, () => enrollment().enroll(binding!, MacLabel.work));
    // Its folder is gone, and nothing can record that now.
    binding = {'folder': folder, 'identity': '1:2', 'name': 'Stube-New'};
    writable(false);
    addTearDown(() => writable(true));
    await t.pumpWidget(const SizedBox());
    await open(t);
    expect(find.text('Stop and keep files'), findsOneWidget);
    final before = downloads;
    await tap(t, 'Check now');
    expect(downloads, before + 1);
    expect(contacts, isEmpty);
  });

  testWidgets('stop_that_cannot_be_saved_keeps_folder_paired', (t) async {
    await open(t);
    await tap(t, 'Trip');
    await tap(t, 'Create private copy');
    await real(t, () => enrollment().enroll(binding!, MacLabel.work));
    await t.pumpWidget(const SizedBox());
    await open(t);
    writable(false);
    await tap(t, 'Stop and keep files');
    expect(find.textContaining('Could not save the stop'), findsOneWidget);
    expect(binding, isNotNull);
    expect(contacts, isEmpty);
    writable(true);
    await tap(t, 'Stop and keep files');
    expect(binding, isNull);
    expect(contacts, ['register', 'stopped']);
  });

  testWidgets('check_now_finishes_a_recorded_stop', (t) async {
    await open(t);
    await tap(t, 'Trip');
    await tap(t, 'Create private copy');
    await real(t, () => enrollment().enroll(binding!, MacLabel.work));
    await t.pumpWidget(const SizedBox());
    await open(t);
    enrollment().beginStop(binding!);
    final before = downloads;
    await tap(t, 'Check now');
    expect(binding, isNull);
    expect(contacts, ['register', 'stopped']);
    expect(downloads, before);
    expect(find.text('Stopped. Files kept on this Mac.'), findsOneWidget);
    expect(find.text('Stop and keep files'), findsNothing);
  });

  testWidgets('damaged_pairing_record_still_stops_locally', (t) async {
    await open(t);
    await tap(t, 'Trip');
    await tap(t, 'Create private copy');
    binding = {...binding!, 'controlled': '1', 'pairing': 'lost record'};
    await t.pumpWidget(const SizedBox());
    await open(t);
    expect(find.textContaining('Syncing is paused'), findsOneWidget);
    final before = downloads;
    await tap(t, 'Check now');
    expect(downloads, before);
    await tap(t, 'Stop and keep files');
    expect(binding, isNull);
    expect(contacts, isEmpty);
    expect(local, 'Train');
    expect(find.textContaining('Status could not be shared'), findsOneWidget);
  });

  testWidgets('idle_page_without_folder_reports_old_stop', (t) async {
    await open(t);
    await tap(t, 'Trip');
    await tap(t, 'Create private copy');
    await real(t, () => enrollment().enroll(binding!, MacLabel.work));
    enrollment().beginStop(binding!);
    final stopping = enrollment().stopping().pending.single;
    enrollment()
      ..advance(stopping, StopStage.preserved)
      ..advance(stopping, StopStage.detached);
    binding = null;
    denied = true;
    await t.pumpWidget(const SizedBox());
    await open(t);
    expect(contacts, isEmpty);
    denied = false;
    final pass = MacReconnect(
      session: session,
      household: session.tokens.household!,
      storage: phone.sessions().durableFor(session),
      httpClient: transport,
      isCurrent: () => true,
      onAuthenticationFailure: (_) async {},
    );
    await pass.check();
    await t.pumpAndSettle();
    expect(contacts, ['register', 'stopped']);
    expect(enrollment().stopping().pending, isEmpty);
    expect(find.text('Trip'), findsOneWidget);
  });
  testWidgets('mac_covered_receive_restores_controls', (t) async {
    download = Completer<void>();
    await open(t);
    await tap(t, 'Trip');
    await tap(t, 'Create private copy');
    expect(binding, isNotNull);
    final nav = Navigator.of(t.element(find.byType(MacFolderPage)));
    unawaited(
      nav.push<void>(MaterialPageRoute(builder: (_) => const Scaffold())),
    );
    await t.pumpAndSettle();
    download!.complete();
    await t.pumpAndSettle();
    nav.pop();
    await t.pumpAndSettle();
    expect(local, isEmpty);
    expect(reports, isEmpty);
    await tap(t, 'Check now');
    expect(local, 'Train');
  });
  testWidgets('reopen_without_files_access_shows_pending_edit', (t) async {
    await open(t);
    await tap(t, 'Trip');
    await tap(t, 'Create private copy');
    local = 'Offline edit';
    denied = true;
    await t.pumpWidget(const SizedBox());
    await open(t);
    expect(find.textContaining('1 pending'), findsOneWidget);
    expect(find.textContaining('Last check'), findsOneWidget);
    expect(reports, ['checked']);
  });
  testWidgets('mac_denial_keeps_edits', (t) async {
    binding = {'folder': folder, 'identity': '1:2', 'name': 'Stube-Test'};
    local = 'Draft';
    denied = true;
    await open(t);
    await tap(t, 'Check now');
    expect(find.textContaining('Access denied'), findsOneWidget);
    await tap(t, 'Stop and keep files');
    expect(local, 'Draft');
    expect(binding, isNull);
    expect(reports, isEmpty);
  });

  for (final scenario in [
    'old_household_cannot_resume',
    'reconnect_during_review_never_sends',
  ]) {
    testWidgets(scenario, (t) async {
      await pending(t);
      final review = scenario.startsWith('reconnect');
      if (review) {
        await tap(t, 'Review edit');
      } else {
        await t.pumpWidget(const SizedBox());
      }
      var current = true;
      final pass = MacReconnect(
        session: session,
        household: session.tokens.household!,
        storage: phone.sessions().durableFor(session),
        httpClient: transport,
        isCurrent: () => current,
        onAuthenticationFailure: (_) async {},
      );
      final before = lookups;
      final queued = pass.check();
      if (!review) {
        current = false;
        pass.stop();
        current = true;
      }
      await queued;
      await pass.check();
      await t.pumpAndSettle();
      expect(lookups, before);
      expect(downloads, 1);
      expect(uploads.seen, isEmpty);
      expect(writes, 0);
      expect(local, 'Draft');
      if (review) expect(find.text('Send'), findsOneWidget);
    });
  }

  testWidgets('hub_reduced_grant_keeps_readable_draft', (t) async {
    await pending(t, reduced: true);
    expect(find.text('Review edit'), findsNothing);
    expect(local, 'Draft');
    expect(find.text('Check now'), findsOneWidget);
  });
  for (final mode in [
    'review_verified_document',
    'denied_review_keeps_draft',
    'denied_then_edited_again',
    'stop_keeps_pending_edit',
    'cancel',
  ]) {
    testWidgets('hub_$mode', (t) async {
      await pending(t);
      expect(find.text('Review edit'), findsOneWidget);
      await tap(t, 'Review edit');
      expect(find.text('Trip: notes.txt'), findsOneWidget);
      expect(find.text('Home / Trip'), findsOneWidget);
      expect(checks, 0);
      if (mode == 'cancel') {
        await tap(t, 'Cancel');
        expect(checks, 0);
        expect(uploads.seen, isEmpty);
        expect(local, 'Draft');
        return;
      }
      refuseWrite = mode.startsWith('denied');
      final hold = Completer<http.StreamedResponse?>();
      if (mode == 'stop_keeps_pending_edit') {
        uploads.intercept = (req) => req.method == 'PATCH' ? hold.future : null;
      }
      await t.tap(find.text('Send'));
      if (mode == 'stop_keeps_pending_edit') {
        await settleOrFail(
          t,
          done: () => uploads.requests('PATCH').isNotEmpty,
          what: 'append',
        );
        await tap(t, 'Stop');
        hold.complete(null);
      }
      await settleOrFail(
        t,
        done: () => find.text('Close').evaluate().isNotEmpty,
        what: 'review outcome',
      );
      expect(checks, 1);
      final verified = mode == 'review_verified_document';
      if (refuseWrite) expect(uploads.seen, isEmpty);
      expect(writes, verified ? 1 : 0);
      if (verified) {
        expect(uploads.requests('PATCH').single.body, utf8.encode('Draft'));
      }
      await tap(t, 'Close');
      await t.pumpWidget(const SizedBox());
      await open(t);
      expect(
        find.textContaining(verified ? '0 pending' : '1 pending'),
        findsOneWidget,
      );
      expect(local, 'Draft');
      if (verified) {
        await tap(t, 'Check now');
        expect(reports.last, 'checked');
        expect(writes, 1);
      } else {
        local = 'Later edit';
        if (mode == 'denied_then_edited_again') {
          refuseWrite = false;
          await tap(t, 'Review edit');
          await t.tap(find.text('Send'));
          await settleOrFail(
            t,
            done: () => find.text('Close').evaluate().isNotEmpty,
            what: 'new send',
          );
          expect(checks, 2);
          expect(writes, 1);
          expect(uploads.requests('PATCH').single.body, utf8.encode(local));
          await tap(t, 'Close');
        }
        await tap(t, 'Stop and keep files');
        await settleOrFail(t, done: () => binding == null, what: 'disconnect');
        final recovered = phone.support
            .listSync()
            .whereType<Directory>()
            .singleWhere((d) => d.path.contains('/Unsent-'));
        expect(
          File('${recovered.path}/Trip: notes.txt').readAsStringSync(),
          'Draft',
        );
        expect(local, 'Later edit');
      }
    });
  }

  for (final before in [true, false]) {
    testWidgets('hub_lost_response_edit_before_check_$before', (t) async {
      await pending(t);
      loseReply = true;
      for (final version in [1, 2]) {
        await tap(t, 'Review edit');
        await t.tap(find.text('Send'));
        await settleOrFail(
          t,
          done: () => find.text('Close').evaluate().isNotEmpty,
          what: 'send outcome',
        );
        expect(writes, version);
        expect(remote, version == 1 ? 'Draft' : 'Later');
        await tap(t, 'Close');
        if (version == 2) break;
        loseReply = false;
        if (before) local = 'Later';
        await tap(t, 'Check now');
        await settleOrFail(
          t,
          done: () => find.text('Check now').evaluate().isNotEmpty,
          what: 'fresh verification',
        );
        expect(writes, 1);
        local = 'Later';
        await t.pumpWidget(const SizedBox());
        await open(t);
        expect(find.text('Review edit'), findsOneWidget);
      }
    });
  }

  for (final scenario in [
    'remote_edit_updates_unchanged_copy',
    'editor_race_keeps_displaced_bytes',
    'hidden_remote_keeps_local',
    'local_change_blocks_remote_update',
  ]) {
    testWidgets(scenario, (t) async {
      await open(t);
      await tap(t, 'Trip');
      await tap(t, 'Create private copy');
      remote = 'Plane';
      writes = 1;
      race = scenario.startsWith('editor');
      denied = scenario.startsWith('hidden');
      if (scenario.startsWith('local')) local = 'My edit';
      await tap(t, 'Check now');
      expect(uploads.seen, isEmpty);
      expect(checks, 0);
      if (denied || scenario.startsWith('local')) {
        expect(local, denied ? 'Train' : 'My edit');
        expect(recovered, isNull);
        expect(reports, denied ? ['checked'] : ['checked', 'conflict']);
        return;
      }
      expect(local, 'Plane');
      expect(recovered, race ? 'Racing edit' : 'Train');
      expect(reports.last, race ? 'conflict' : 'checked');
      expect(find.text('Open recovery copies'), findsOneWidget);
      await t.pumpWidget(const SizedBox());
      await open(t);
      await tap(t, 'Open recovery copies');
      expect(opened, isTrue);
    });
  }

  for (final scenario in [
    'two_writers_keep_both',
    'receive_only_conflict',
    'receive_only_missing_saved_copy',
    'reviewed_version_changed_again',
    'local_digest_changed_during_review',
    'denied_resolution_preserves_drafts',
    'publish_reviewed_mac_edit',
    'denied_then_remote_change',
    'saved_sibling_changed',
  ]) {
    testWidgets(scenario, (t) async {
      final readOnly = scenario.startsWith('receive_only_');
      await pending(t, reduced: readOnly);
      if (scenario == 'denied_then_remote_change') {
        refuseWrite = true;
        await tap(t, 'Review edit');
        await t.tap(find.text('Send'));
        await settleOrFail(
          t,
          done: () => find.text('Close').evaluate().isNotEmpty,
          what: 'initial denial',
        );
        await tap(t, 'Close');
        refuseWrite = false;
      }
      remote = 'Plane';
      writes = 1;
      await tap(t, 'Check now');
      await settleOrFail(
        t,
        done: () => reports.length == 2,
        what: 'initial check',
      );
      expect(reports.last, 'conflict');
      expect(local, 'Draft');
      expect(find.text('Open recovery copies'), findsOneWidget);
      expect(find.text('Review both copies'), findsOneWidget);
      await t.pumpWidget(const SizedBox());
      await open(t);
      await tap(t, 'Check now');
      await settleOrFail(
        t,
        done: () => reports.length == 3,
        what: 'second check',
      );
      expect(find.text('Review both copies'), findsOneWidget);
      expect(find.text('Review edit'), findsNothing);
      await tap(t, 'Review both copies');
      expect(find.text('Files version 2'), findsOneWidget);
      await tap(t, 'Files version 2');
      expect(opened, isTrue);
      final sibling = phone.support
          .listSync()
          .whereType<Directory>()
          .singleWhere((d) => d.path.contains('/Files-'));
      final saved = File('${sibling.path}/Trip: notes.txt');
      expect(saved.readAsStringSync(), 'Plane');
      if (readOnly) expect(find.text('Send Mac copy'), findsNothing);
      if (scenario == 'receive_only_missing_saved_copy') {
        saved.deleteSync();
        await tap(t, 'Files version 2');
        expect(
          find.text(
            'Cannot show the saved copy in Finder. Close this review and check again.',
          ),
          findsOneWidget,
        );
        expect(find.textContaining('sending'), findsNothing);
        expect(find.text('Send Mac copy'), findsNothing);
        await tap(t, 'Close');
        expect(local, 'Draft');
        expect(remote, 'Plane');
        expect(uploads.seen, isEmpty);
        return;
      }
      if (readOnly || scenario == 'two_writers_keep_both') {
        await tap(t, 'Keep both');
        expect(local, 'Draft');
        expect(remote, 'Plane');
        expect(uploads.seen, isEmpty);
        return;
      }
      if (scenario == 'reviewed_version_changed_again') {
        remote = 'Train';
        writes++;
      }
      if (scenario == 'local_digest_changed_during_review') local = 'Later';
      refuseWrite = scenario == 'denied_resolution_preserves_drafts';
      if (scenario == 'saved_sibling_changed') {
        saved.writeAsStringSync('Edited');
      }
      final before = writes;
      await t.tap(find.text('Send Mac copy'));
      await settleOrFail(
        t,
        done: () => find.text('Close').evaluate().isNotEmpty,
        what: 'resolution',
      );
      await tap(t, 'Close');
      expect(
        saved.readAsStringSync(),
        scenario == 'saved_sibling_changed' ? 'Edited' : 'Plane',
      );
      if (scenario == 'saved_sibling_changed') {
        await tap(t, 'Check now');
        expect(saved.readAsStringSync(), 'Edited');
        expect(find.text('Review both copies'), findsOneWidget);
        await tap(t, 'Review both copies');
        expect(find.text('Files version 2'), findsOneWidget);
      }
      if (scenario == 'publish_reviewed_mac_edit' ||
          scenario == 'denied_then_remote_change') {
        expect(writes, before + 1);
        await settleOrFail(
          t,
          done: () => reports.last == 'checked',
          what: 'confirmed report',
        );
        expect(remote, 'Draft');
        expect(writes, before + 1);
      } else {
        expect(uploads.seen, isEmpty);
        expect(writes, before);
        expect(reports.last, 'conflict');
      }
    });
  }

  for (final scenario in [
    'foreground_and_reconnect_coalesce',
    'stop_cancels_queued_pass',
    'former_member_cannot_resume',
    'stop_during_reconnect',
    'manual_and_reconnect_coalesce',
    'idle_page_receives_on_reconnect',
    'opening_page_aborts_stalled_reconnect',
  ]) {
    testWidgets(scenario, (t) async {
      await open(t);
      await tap(t, 'Trip');
      await tap(t, 'Create private copy');
      final manual = scenario.startsWith('manual');
      final idle = scenario.startsWith('idle');
      if (!manual && !idle) await t.pumpWidget(const SizedBox());
      remote = 'Plane';
      writes = 1;
      final pass = MacReconnect(
        session: session,
        household: session.tokens.household!,
        storage: phone.sessions().durableFor(session),
        httpClient: transport,
        isCurrent: () => true,
        onAuthenticationFailure: (_) async {},
      );
      denied = scenario.startsWith('former');
      download = Completer<void>();
      if (manual) await tap(t, 'Check now');
      final first = pass.check();
      final second = pass.check();
      if (scenario == 'stop_cancels_queued_pass') pass.stop();
      if (!denied && scenario != 'stop_cancels_queued_pass') {
        await settleOrFail(
          t,
          done: () => downloads == 2,
          what: 'one automatic download',
        );
        if (scenario == 'stop_during_reconnect') pass.stop();
        if (scenario.startsWith('opening')) await open(t);
      }
      if (manual || idle || scenario.startsWith('foreground')) {
        download!.complete();
      }
      var done = false;
      unawaited(Future.wait([first, second]).then((_) => done = true));
      await settleOrFail(t, done: () => done, what: 'pass completion');
      final success = scenario.startsWith('foreground') || manual || idle;
      if (manual) {
        await settleOrFail(
          t,
          done: () => reports.length == 2,
          what: 'manual check',
        );
        expect(lookups, 2);
      }
      expect(reports, success ? ['checked', 'checked'] : ['checked']);
      expect(local, success ? 'Plane' : 'Train');
      expect(
        downloads,
        denied || scenario == 'stop_cancels_queued_pass' ? 1 : 2,
      );
      expect(uploads.seen, isEmpty);
      expect(checks, 0);
    });
  }
}
