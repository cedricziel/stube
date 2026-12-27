import 'dart:convert';
import 'dart:io';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:general/mac_enrollment.dart';
import 'package:general/mac_folder.dart';
import 'package:general/mac_stop.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:stube_core/desktop_folder.dart';
import 'package:stube_core/mac_journal.dart';
import 'package:stube_core/offline_draft.dart';
import 'package:stube_core/stube_core.dart';

import 'support/fixture.dart';

const folder = 'stube:files:folder:00000000-0000-4000-8000-000000000002';
const document = (
  id: 'stube:files:file:00000000-0000-4000-8000-000000000003',
  name: 'Trip.txt',
  hash: 'baseline',
  version: 1,
);

/// Ends the process at this point: nothing after it can run.
final class _Exit extends Error {}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  const channel = MethodChannel('dev.stube.general/offline');
  final messenger =
      TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
  late Phone phone;
  late AccountSession session;
  late Map<String, String>? native;
  late List<String> calls;
  late List<({String pairing, Object? body, String key})> contacts;
  late List<String> other;
  // Fail before or after the step takes effect.
  late String? before, after;
  late bool offline, full, loseAck;

  Directory storage() => phone.sessions().durableFor(session);
  Directory documents() => Directory('${phone.support.path}/Documents');
  String scope() => digest(
    utf8.encode(
      jsonEncode([session.record.accountKey, session.tokens.household]),
    ),
  );
  Future<T> step<T>(String name, T Function() effect) async {
    calls.add(name);
    if (before == name) throw _Exit();
    final result = effect();
    if (after == name) throw _Exit();
    return result;
  }

  late http.Client server;
  MacStop stops() => MacStop(
    storage: storage(),
    scope: scope(),
    documents: () => step('documents', () {
      if (full) throw const FileSystemException('No space left');
      return documents();
    }),
  );
  MacEnrollment enrollment() => MacEnrollment(storage(), scope());
  Directory drafts() => MacStop.drafts(storage(), scope(), native!);
  Future<void> stage(String text) => OfflineDraft.stage(
    Directory('${drafts().path}/${digest(utf8.encode(document.id))}'),
    folder,
    document,
    utf8.encode(text),
  );
  List<String> recovered() => [
    for (final file in documents().listSync(recursive: true).whereType<File>())
      file.readAsStringSync(),
  ];

  /// A new process with only durable state.
  Future<void> restart({AccountSession? as}) => MacReconnect(
    session: as ?? session,
    household: (as ?? session).tokens.household!,
    storage: phone.sessions().durableFor(as ?? session),
    documents: () async =>
        full ? throw const FileSystemException('No space left') : documents(),
    httpClient: server,
    isCurrent: () => true,
    onAuthenticationFailure: (_) async {},
  ).check();

  setUp(() async {
    phone = await Phone.create();
    session = (await phone.seed())!;
    documents().createSync();
    native = {'folder': folder, 'name': 'Stube-old', 'identity': '1:2'};
    calls = [];
    contacts = [];
    other = [];
    before = after = null;
    offline = full = loseAck = false;
    server = MockClient((request) async {
      if (offline) throw http.ClientException('offline');
      final path = request.url.pathSegments;
      if (path.last != 'contact') {
        other.add(request.url.path);
        return http.Response('{}', 404);
      }
      expect(path[4], folder.split(':').last);
      contacts.add((
        pairing: path[6],
        body: jsonDecode(request.body),
        key: jsonDecode(request.headers['idempotency-key']!) as String,
      ));
      if (loseAck && request.body.contains('stopped')) {
        throw http.ClientException('lost');
      }
      return http.Response('', 204);
    });
    messenger.setMockMethodCallHandler(channel, (call) async {
      final args = call.arguments as Map<Object?, Object?>;
      expect(args['scope'], scope());
      switch (call.method) {
        case 'current':
          return native;
        case 'verify':
          return null;
        case 'markControlled':
          return native = {
            ...native!,
            'controlled': '1',
            'pairing': args['pairing']! as String,
          };
        case 'stop':
          for (final (key, field) in [
            ('folder', 'folder'),
            ('destination', 'name'),
            ('identity', 'identity'),
            ('pairing', 'pairing'),
          ]) {
            expect(args[key], native![field]);
          }
          calls.add('stop');
          if (before == 'stop') throw PlatformException(code: 'exit');
          native = null;
          if (after == 'stop') throw PlatformException(code: 'exit');
          return true;
        default:
          fail(call.method);
      }
    });
  });
  tearDown(() async {
    messenger.setMockMethodCallHandler(channel, null);
    await phone.dispose();
  });

  Future<MacPairing> enroll([MacLabel label = MacLabel.work]) =>
      enrollment().enroll(native!, label);

  test('detached_ack_after_sign_in', () async {
    final pairing = await enroll();
    await enrollment().settle(pairing, (_) async {});
    await stage('Unsent');
    final stopping = stops().begin(native!)!;
    await stops().preserve(stopping.binding, stopping, active: () => true);
    await stops().detach(stopping.binding, stopping);
    expect(native, isNull);
    expect(recovered(), ['Unsent']);
    expect(contacts, isEmpty);

    // Another household of the same account cannot see or report it.
    final elsewhere = MacEnrollment(storage(), 'f' * 64);
    expect(elsewhere.stopping().pending, isEmpty);

    await phone.sessions().signOut(session);
    final again = await phone.sessions().adopt(
      serverAt(home),
      signedIn(),
    ) as SessionAdopted;
    session = again.session;
    await restart();
    expect(contacts.single.pairing, pairing.id);
    expect(contacts.single.body, {'kind': 'stopped'});
    expect(contacts.single.key, stopping.acknowledgementKey);
    expect(other, isEmpty);
    expect(enrollment().stopping().pending, isEmpty);
    await restart();
    expect(contacts, hasLength(1));
  });

  for (final (name, set) in [
    ('intent only', () {}),
    ('before preserving', () => before = 'documents'),
    ('before detach', () => before = 'stop'),
    ('after detach, before recording it', () => after = 'stop'),
    ('before acknowledgement', () => offline = true),
  ]) {
    test('restart_at_each_detach_boundary $name', () async {
      final pairing = await enroll();
      await stage('Unsent');
      final journal = MacJournal.open(
        storage(),
        scope(),
        folder,
        'Stube-old',
        '1:2',
      )..save();
      expect(journal.checked, isNotNull);
      final stopping = stops().begin(native!)!;
      set();
      if (name != 'intent only') {
        try {
          await stops().preserve(
            stopping.binding,
            stopping,
            active: () => true,
          );
          await stops().detach(stopping.binding, stopping);
        } on Object {
          // The process ended here.
        }
      }
      if (offline) await restart();
      expect(contacts, isEmpty);
      before = after = null;
      offline = false;
      await restart();
      expect(native, isNull);
      expect(recovered(), ['Unsent']);
      expect(contacts.map((c) => c.body), [
        {'kind': 'register', 'label': 'work'},
        {'kind': 'stopped'},
      ]);
      expect(contacts.map((c) => c.pairing).toSet(), {pairing.id});
      expect(contacts.first.key, pairing.registration!.key);
      expect(contacts.last.key, stopping.acknowledgementKey);
      expect(other, isEmpty, reason: 'no transfer after a stop');
      expect(enrollment().stopping().pending, isEmpty);
      expect(
        MacJournal.open(storage(), scope(), folder, 'Stube-old', '1:2').checked,
        isNull,
      );
    });
  }

  test('stop_recovery_without_space_blocks_resume', () async {
    await enroll();
    await stage('Unsent');
    stops().begin(native!);
    full = true;
    for (var i = 0; i < 2; i++) {
      await restart();
      expect(native, isNotNull);
      expect(calls, isNot(contains('stop')));
      expect(contacts, isEmpty);
      expect(other, isEmpty, reason: 'no transfer while recovery is blocked');
      expect(enrollment().stopping().pending.single.stage, StopStage.requested);
    }
    full = false;
    await restart();
    expect(native, isNull);
    expect(recovered(), ['Unsent']);
    expect(contacts.last.body, {'kind': 'stopped'});
  });

  test('offline_stop_retries_ack_after_restart', () async {
    final pairing = await enroll();
    final stopping = stops().begin(native!)!;
    offline = true;
    await stops().preserve(stopping.binding, stopping, active: () => true);
    await stops().detach(stopping.binding, stopping);
    for (var i = 0; i < 2; i++) {
      await restart();
      expect(native, isNull);
      expect(enrollment().stopping().pending.single.id, pairing.id);
    }
    offline = false;
    // The registration arrives but the acknowledgement reply is lost.
    loseAck = true;
    await restart();
    expect(enrollment().stopping().pending.single.registration, isNull);
    loseAck = false;
    await restart();
    expect(
      contacts
          .where((c) => c.body.toString().contains('stopped'))
          .map((c) => c.key),
      everyElement(stopping.acknowledgementKey),
    );
    expect(
      contacts.where((c) => c.body.toString().contains('register')).length,
      1,
    );
    expect(enrollment().stopping().pending, isEmpty);
  });

  test('old_ack_cannot_stop_new_pairing', () async {
    final old = await enroll();
    final stopping = stops().begin(native!)!;
    await stops().preserve(stopping.binding, stopping, active: () => true);
    await stops().detach(stopping.binding, stopping);
    native = {'folder': folder, 'name': 'Stube-new', 'identity': '1:4'};
    final next = await enroll(MacLabel.home);
    await stage('Newer draft');
    calls.clear();
    await restart();
    expect(contacts.map((c) => c.pairing).toSet(), {old.id});
    expect(contacts.last.body, {'kind': 'stopped'});
    expect(calls, isEmpty);
    expect(native!['pairing'], next.id);
    expect(recovered(), isEmpty);
    expect(
      File(
        '${drafts().path}/${digest(utf8.encode(document.id))}/pending/intent',
      ).existsSync(),
      isTrue,
    );
    final kept = enrollment().read(native!)!;
    expect(kept.stopRequested, isFalse);
    expect(kept.registration, next.registration);
  });

  test('a native binding that returns is detached again before ack', () async {
    await enroll();
    final saved = native;
    final stopping = stops().begin(native!)!;
    await stops().preserve(stopping.binding, stopping, active: () => true);
    await stops().detach(stopping.binding, stopping);
    native = saved;
    before = 'stop';
    await restart();
    expect(contacts, isEmpty);
    before = null;
    await restart();
    expect(native, isNull);
    expect(contacts.last.body, {'kind': 'stopped'});
  });

  test('detach needs preserved drafts and the exact binding', () async {
    await enroll();
    final stopping = stops().begin(native!)!;
    await expectLater(
      stops().detach(stopping.binding, stopping),
      throwsStateError,
    );
    await stops().preserve(stopping.binding, stopping, active: () => true);
    native = {...native!, 'identity': '1:9'};
    await expectLater(
      stops().detach(stopping.binding, stopping),
      throwsStateError,
    );
    expect(calls, isNot(contains('stop')));
  });
}
