import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:general/mac_enrollment.dart';
import 'package:general/mac_folder.dart';
import 'package:general/mac_stop.dart';
import 'package:general/texts/mac_texts.dart';
import 'package:general/texts/mac_texts_de.dart';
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
  late bool offline, full, loseAck, sticky;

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
  Future<void> restart({
    AccountSession? as,
    MacTexts says = const EnglishMacTexts(),
  }) => MacReconnect(
    says: () => says,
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
    offline = full = loseAck = sticky = false;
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
          if (!sticky) native = null;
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

  const newerStopped = 'Stube-12345678-1234-4123-8123-123456789ABC';
  const olderStopped = 'Stube-87654321-4321-4432-8432-CBA987654321';
  Directory folderOfStopped(String name) =>
      Directory('${documents().path}/$name');
  Future<MacPairing> endedRecord(String name, StopStage stage) async {
    native = {'folder': folder, 'name': name, 'identity': '1:2'};
    final pairing = await enrollment().enroll(native!, MacLabel.work);
    final stopping = stops().begin(native!)!;
    if (stage.index >= StopStage.preserved.index) {
      await stops().preserve(stopping.binding, stopping, active: () => true);
    }
    if (stage.index >= StopStage.detached.index) {
      await stops().detach(stopping.binding, stopping);
    }
    if (stage == StopStage.acknowledged) {
      enrollment().advance(stopping, StopStage.acknowledged);
    }
    return pairing;
  }

  for (final stage in [StopStage.requested, StopStage.preserved]) {
    test('ended_names_only_the_newest_finished_stop ${stage.name}', () async {
      await endedRecord(newerStopped, stage);
      folderOfStopped(newerStopped).createSync();
      expect(await stops().ended(), isNull);
    });
  }

  test('ended_names_only_the_newest_finished_stop missing folder', () async {
    await endedRecord(newerStopped, StopStage.acknowledged);
    expect(await stops().ended(), isNull);
  });

  test('ended_names_only_the_newest_finished_stop symlink folder', () async {
    await endedRecord(newerStopped, StopStage.acknowledged);
    final target = folderOfStopped('Target')..createSync();
    Link(folderOfStopped(newerStopped).path).createSync(target.path);
    expect(await stops().ended(), isNull);
  });

  test('ended_names_only_the_newest_finished_stop damaged record', () async {
    await endedRecord(newerStopped, StopStage.acknowledged);
    folderOfStopped(newerStopped).createSync();
    final directory = storage().listSync().whereType<Directory>().singleWhere(
      (d) => d.path.contains('/pairings-'),
    );
    File('${directory.path}/${digest(utf8.encode(newerStopped))}.json')
        .writeAsStringSync('damaged');
    expect(await stops().ended(), isNull);
  });

  test(
    'ended_names_only_the_newest_finished_stop damaged newer hides row',
    () async {
      await endedRecord(olderStopped, StopStage.acknowledged);
      folderOfStopped(olderStopped).createSync();
      await Future<void>.delayed(const Duration(milliseconds: 5));
      await endedRecord(newerStopped, StopStage.acknowledged);
      folderOfStopped(newerStopped).createSync();
      final directory = storage().listSync().whereType<Directory>().singleWhere(
        (d) => d.path.contains('/pairings-'),
      );
      File('${directory.path}/${digest(utf8.encode(newerStopped))}.json')
          .writeAsStringSync('damaged');
      expect(await stops().ended(), isNull);
    },
  );

  test('ended_names_only_the_newest_finished_stop invalid marker', () async {
    await endedRecord(newerStopped, StopStage.acknowledged);
    folderOfStopped(newerStopped).createSync();
    final directory = storage().listSync().whereType<Directory>().singleWhere(
      (d) => d.path.contains('/pairings-'),
    );
    File('${directory.path}/hidden-stop').writeAsStringSync('bad');
    expect(await stops().ended(), isNull);
  });

  test('ended_names_only_the_newest_finished_stop unreadable marker', () async {
    await endedRecord(newerStopped, StopStage.acknowledged);
    folderOfStopped(newerStopped).createSync();
    final directory = storage().listSync().whereType<Directory>().singleWhere(
      (d) => d.path.contains('/pairings-'),
    );
    final marker = File('${directory.path}/hidden-stop')
      ..writeAsStringSync('00000000-0000-7000-8000-000000000001');
    expect(await stops().ended(), newerStopped);
    Process.runSync('chmod', ['000', marker.path]);
    addTearDown(() => Process.runSync('chmod', ['600', marker.path]));
    expect(await stops().ended(), isNull);
  });

  test(
    'ended_names_only_the_newest_finished_stop ordinary stop hides prior row',
    () async {
      final pairing = await endedRecord(newerStopped, StopStage.acknowledged);
      folderOfStopped(newerStopped).createSync();
      final directory = storage().listSync().whereType<Directory>().singleWhere(
        (d) => d.path.contains('/pairings-'),
      );
      final record = File(
        '${directory.path}/${digest(utf8.encode(newerStopped))}.json',
      );
      final before = record.readAsStringSync();
      const ordinary = 'Stube-aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa';
      final binding = {'folder': folder, 'name': ordinary, 'identity': '1:3'};
      native = {...binding};
      await stops().detach(binding, null);
      expect(native, isNull);
      expect(record.readAsStringSync(), before);
      expect(
        File('${directory.path}/hidden-stop').readAsStringSync(),
        pairing.id,
      );
      expect(await stops().ended(), isNull);
    },
  );

  test('ended_names_only_the_newest_finished_stop ordinary stop without history writes no marker', () async {
    const ordinary = 'Stube-bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb';
    final binding = {'folder': folder, 'name': ordinary, 'identity': '1:3'};
    native = {...binding};
    await stops().detach(binding, null);
    expect(native, isNull);
    expect(storage().existsSync(), isFalse);
    expect(await stops().ended(), isNull);
  });

  test('ended_names_only_the_newest_finished_stop marker failure never blocks detach', () async {
    await endedRecord(newerStopped, StopStage.acknowledged);
    folderOfStopped(newerStopped).createSync();
    final directory = storage().listSync().whereType<Directory>().singleWhere(
      (d) => d.path.contains('/pairings-'),
    );
    Process.runSync('chmod', ['500', directory.path]);
    addTearDown(() => Process.runSync('chmod', ['700', directory.path]));
    const ordinary = 'Stube-cccccccc-cccc-4ccc-8ccc-cccccccccccc';
    final binding = {'folder': folder, 'name': ordinary, 'identity': '1:3'};
    native = {...binding};
    await stops().detach(binding, null);
    expect(native, isNull);
    expect(calls, contains('stop'));
    expect(File('${directory.path}/hidden-stop').existsSync(), isFalse);
    expect(await stops().ended(), newerStopped);
  });

  test('ended_names_only_the_newest_finished_stop invalid name', () async {
    const invalid = 'Stube-not-a-uuid';
    await endedRecord(invalid, StopStage.acknowledged);
    folderOfStopped(invalid).createSync();
    expect(await stops().ended(), isNull);
  });

  test('ended_names_only_the_newest_finished_stop traversal name', () async {
    final traversal = '$newerStopped/../existing';
    await endedRecord(traversal, StopStage.acknowledged);
    folderOfStopped(newerStopped).createSync();
    folderOfStopped('existing').createSync();
    expect(await stops().ended(), isNull);
  });

  test('ended_names_only_the_newest_finished_stop another household', () async {
    await endedRecord(newerStopped, StopStage.acknowledged);
    folderOfStopped(newerStopped).createSync();
    final other = MacStop(
      storage: storage(),
      scope: 'f' * 64,
      documents: () async => documents(),
    );
    expect(await other.ended(), isNull);
  });

  test('ended_names_only_the_newest_finished_stop another account', () async {
    await endedRecord(newerStopped, StopStage.acknowledged);
    folderOfStopped(newerStopped).createSync();
    final adoption = await phone.sessions().adopt(
      serverAt(home),
      SignInSucceeded(
        tokens: signedIn().tokens,
        account: const SignedInAccount(
          subject: 'stube:identity:account:bea',
          sessionId: 'session-2',
          name: 'Bea',
          household: 'stube:identity:household:h1',
        ),
      ),
    ) as SessionAdopted;
    final account = adoption.session;
    final other = MacStop(
      storage: phone.sessions().durableFor(account),
      scope: digest(
        utf8.encode(
          jsonEncode([account.record.accountKey, account.tokens.household]),
        ),
      ),
      documents: () async => documents(),
    );
    expect(await other.ended(), isNull);
  });

  test('ended_names_only_the_newest_finished_stop detached stop', () async {
    await endedRecord(newerStopped, StopStage.detached);
    folderOfStopped(newerStopped).createSync();
    expect(await stops().ended(), newerStopped);
  });

  test('ended_names_only_the_newest_finished_stop newest of two', () async {
    await endedRecord(olderStopped, StopStage.acknowledged);
    folderOfStopped(olderStopped).createSync();
    await Future<void>.delayed(const Duration(milliseconds: 5));
    await endedRecord(newerStopped, StopStage.acknowledged);
    folderOfStopped(newerStopped).createSync();
    expect(await stops().ended(), newerStopped);
  });

  test(
    'ended_names_only_the_newest_finished_stop missing newest never falls back',
    () async {
      await endedRecord(olderStopped, StopStage.acknowledged);
      folderOfStopped(olderStopped).createSync();
      await Future<void>.delayed(const Duration(milliseconds: 5));
      await endedRecord(newerStopped, StopStage.acknowledged);
      expect(await stops().ended(), isNull);
    },
  );

  test('ended_names_only_the_newest_finished_stop unfinished newest never falls back', () async {
    await endedRecord(olderStopped, StopStage.acknowledged);
    folderOfStopped(olderStopped).createSync();
    await Future<void>.delayed(const Duration(milliseconds: 5));
    await endedRecord(newerStopped, StopStage.requested);
    folderOfStopped(newerStopped).createSync();
    expect(await stops().ended(), isNull);
  });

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

  for (final refused in ['register', 'stopped']) {
    test('a stored refusal of $refused is retried under a new key', () async {
      final pairing = await enroll();
      final stopping = stops().begin(native!)!;
      await stops().preserve(stopping.binding, stopping, active: () => true);
      await stops().detach(stopping.binding, stopping);
      // The gateway replays a definitive refusal for a day.
      final answers = <String, int>{};
      final keys = <String>[];
      var denied = true;
      server = MockClient((request) async {
        final key = request.headers['idempotency-key']!;
        final kind = (jsonDecode(request.body) as Map)['kind'] as String;
        if (kind == refused) keys.add(key);
        final status = answers[key] ??= denied && kind == refused ? 404 : 204;
        return http.Response(status == 204 ? '' : '{}', status);
      });
      await restart();
      final pending = enrollment().stopping().pending.single;
      expect(pending.id, pairing.id);
      expect(pending.stage, StopStage.detached);
      denied = false;
      await restart();
      expect(keys, hasLength(2));
      expect(keys.toSet(), hasLength(2));
      expect(enrollment().stopping().pending, isEmpty);
    });
  }

  for (final status in [409, 503]) {
    test('an uncertain $status keeps the original keys', () async {
      final pairing = await enroll();
      final stopping = stops().begin(native!)!;
      await stops().preserve(stopping.binding, stopping, active: () => true);
      await stops().detach(stopping.binding, stopping);
      server = MockClient((_) async => http.Response('{}', status));
      await restart();
      final pending = enrollment().stopping().pending.single;
      expect(pending.registration, pairing.registration);
      expect(pending.acknowledgementKey, stopping.acknowledgementKey);
    });
  }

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
    List<Object?> sent(MacPairing pairing) => [
      for (final c in contacts)
        if (c.pairing == pairing.id) (c.body! as Map)['kind'],
    ];
    expect(sent(old), ['register', 'stopped']);
    // The new pairing starts its own pass and is never stopped.
    expect(sent(next), ['register', 'check']);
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
    expect(kept.registration, isNull);
  });

  test('a native stop that keeps the binding is not acknowledged', () async {
    await enroll();
    stops().begin(native!);
    sticky = true;
    await restart();
    expect(native, isNotNull);
    expect(contacts, isEmpty);
    expect(enrollment().stopping().pending.single.stage, StopStage.preserved);
    sticky = false;
    await restart();
    expect(contacts.last.body, {'kind': 'stopped'});
  });

  test('one unopenable draft never holds back another stop', () async {
    final names = ['Stube-a', 'Stube-b'];
    final stopped = <String, String>{};
    for (final name in names) {
      native = {'folder': folder, 'name': name, 'identity': '1:2'};
      stopped[name] = (await enroll()).id;
      stops().begin(native!);
    }
    for (final blocked in names) {
      final intent = Directory(
        '${MacStop.draft(storage(), scope(), {'folder': folder, 'name': blocked, 'identity': '1:2'}, document.id).path}/pending/intent',
      )..createSync(recursive: true);
      native = null;
      await restart();
      if (blocked == names.first) {
        expect(contacts.map((c) => c.pairing).toSet(), {stopped['Stube-b']});
        expect(
          enrollment().stopping().pending.single.binding['name'],
          'Stube-a',
        );
        intent.parent.deleteSync(recursive: true);
      }
    }
    expect(enrollment().stopping().pending, isEmpty);
  });

  File intent() => File(
    '${drafts().path}/${digest(utf8.encode(document.id))}/pending/intent',
  );
  Iterable<Directory> unreadable() => documents()
      .listSync()
      .whereType<Directory>()
      .where((d) => d.path.contains('/Unreadable-'));

  test('damaged_draft_is_kept_and_the_stop_finishes_after_restart', () async {
    final pairing = await enroll();
    await stage('Unsent');
    final damaged = intent().readAsBytesSync().sublist(0, 200);
    intent().writeAsBytesSync(damaged);
    final old = drafts();
    stops().begin(native!);

    // Without room for the bytes nothing is given up.
    full = true;
    await restart();
    expect(native, isNotNull);
    expect(contacts, isEmpty);
    expect(intent().readAsBytesSync(), damaged);

    full = false;
    await restart();
    expect(native, isNull);
    expect(contacts.last.body, {'kind': 'stopped'});
    expect(contacts.last.pairing, pairing.id);
    final kept = unreadable().single;
    expect(OfflineDraft.setAsideData(kept).readAsBytesSync(), damaged);
    expect(
      File('${kept.path}/Read me.txt').readAsStringSync(),
      contains('Stube-old'),
    );
    expect(
      old.listSync(recursive: true).whereType<File>(),
      isEmpty,
      reason: 'a later stop must not find it again',
    );
    expect(await stops().unreadable(), [
      kept.uri.pathSegments[kept.uri.pathSegments.length - 2],
    ]);

    // Another household on this Mac is not told about it.
    final elsewhere = MacStop(
      storage: storage(),
      scope: 'f' * 64,
      documents: () async => documents(),
    );
    expect(await elsewhere.unreadable(), isEmpty);
  });

  for (final (formal, look) in [
    (false, 'Sieh dort zuerst nach deiner Änderung.'),
    (true, 'Sehen Sie dort zuerst nach Ihrer Änderung.'),
  ]) {
    test('the_note_beside_an_unreadable_edit_is_in_german $formal', () async {
      await enroll();
      await stage('Unsent');
      intent().writeAsBytesSync(intent().readAsBytesSync().sublist(0, 200));
      stops().begin(native!);
      await restart(says: GermanMacTexts(formal: formal));
      final note = File('${unreadable().single.path}/Read me.txt')
          .readAsStringSync();
      expect(note, startsWith('Beim Beenden des Ordners „Stube-old“'));
      expect(note, contains('„Unreadable edit.data“'));
      expect(note, contains(look));
    });
  }

  test('missing_draft_data_never_blocks_the_stop', () async {
    await enroll();
    await stage('Unsent');
    intent().deleteSync();
    stops().begin(native!);
    await restart();
    expect(native, isNull);
    expect(
      OfflineDraft.setAsideData(unreadable().single).readAsBytesSync(),
      isEmpty,
    );
  });

  test('damaged_draft_never_holds_back_a_readable_one', () async {
    await enroll();
    await stage('Unsent');
    final other = Directory('${drafts().path}/other/pending')
      ..createSync(recursive: true);
    File('${other.path}/intent').writeAsStringSync('{');
    stops().begin(native!);
    await restart();
    expect(native, isNull);
    expect(unreadable(), hasLength(1));
    expect(recovered(), contains('Unsent'));
  });

  test('a household change during recovery keeps the folder paired', () async {
    await enroll();
    await stage('Unsent');
    final stopping = stops().begin(native!)!;
    var active = true;
    final leaving = MacStop(
      storage: storage(),
      scope: scope(),
      documents: () async {
        active = false;
        return documents();
      },
    );
    await expectLater(
      leaving.preserve(stopping.binding, stopping, active: () => active),
      throwsStateError,
    );
    expect(recovered(), isEmpty);
    active = true;
    expect(await leaving.resume(active: () => active), isTrue);
    expect(native, isNotNull);
    expect(enrollment().stopping().pending.single.stage, StopStage.requested);
  });

  test(
    'a readable record of a disconnected folder is still reported',
    () async {
      final pairing = await enroll();
      native = null;
      await restart();
      expect(contacts.map((c) => c.pairing).toSet(), {pairing.id});
      expect(contacts.last.body, {'kind': 'stopped'});
    },
  );

  test(
    'an unreadable record refuses Stop instead of losing the report',
    () async {
      await enroll();
      final file = storage()
          .listSync(recursive: true)
          .whereType<File>()
          .singleWhere((f) => f.path.contains('/pairings-'));
      Process.runSync('chmod', ['000', file.path]);
      expect(stops().permits(native!), isFalse);
      expect(() => stops().begin(native!), throwsA(isA<FileSystemException>()));
      Process.runSync('chmod', ['600', file.path]);
      expect(stops().begin(native!), isNotNull);
    },
  );

  test('permission needs registration and no stop during the check', () async {
    final pairing = await enroll();
    var asked = 0;
    void Function()? during;
    final source = DesktopFolder.forSession(
      session,
      httpClient: MockClient((request) async {
        asked++;
        during?.call();
        return http.Response(
          jsonEncode({
            'pairing_id': pairing.id,
            'label': 'work',
            'received_at': '2026-12-27T12:00:00Z',
            'stale': false,
            'state': 'reported',
          }),
          200,
        );
      }),
      isCurrent: () => true,
      onAuthenticationFailure: (_) async {},
    );
    Future<void> blocked() => expectLater(
      stops().permit(native, source),
      throwsA(isA<TransferBlocked>()),
    );
    await blocked();
    expect(asked, 0);
    await enrollment().settle(pairing, (_) async {});
    await stops().permit(native, source);
    expect(asked, 1);
    during = () => stops().begin(native!);
    await blocked();
    expect(asked, 2);
    await blocked();
    expect(asked, 2, reason: 'a local stop needs no server');
  });

  testWidgets('a check that never answers is a refusal', (t) async {
    final pairing = await enroll();
    await enrollment().settle(pairing, (_) async {});
    final source = DesktopFolder.forSession(
      session,
      httpClient: MockClient((_) => Completer<http.Response>().future),
      isCurrent: () => true,
      onAuthenticationFailure: (_) async {},
    );
    Object? outcome;
    unawaited(
      stops()
          .permit(native, source)
          .then(
            (_) => outcome = 'permitted',
            onError: (Object e) => outcome = e,
          ),
    );
    await t.pump(const Duration(seconds: 16));
    expect(outcome, isA<TransferBlocked>());
  });

  test('one refusal never holds back another report', () async {
    final stopped = <MacPairing>[];
    for (final name in ['Stube-a', 'Stube-b']) {
      native = {'folder': folder, 'name': name, 'identity': '1:2'};
      final pairing = await enroll();
      await enrollment().settle(pairing, (_) async {});
      final stopping = stops().begin(native!)!;
      await stops().preserve(stopping.binding, stopping, active: () => true);
      await stops().detach(stopping.binding, stopping);
      stopped.add(pairing);
    }
    final records = storage().listSync().whereType<Directory>().singleWhere(
      (d) => d.path.contains('/pairings-'),
    );
    final asked = <String>[];
    server = MockClient((request) async {
      asked.add(request.url.pathSegments[6]);
      return http.Response('{}', 404);
    });
    // Neither new key can be saved.
    Process.runSync('chmod', ['500', records.path]);
    await restart();
    Process.runSync('chmod', ['700', records.path]);
    expect(asked.toSet(), {for (final pairing in stopped) pairing.id});
    expect(enrollment().stopping().pending, hasLength(2));
  });

  test('a reported folder that returns unmarked stays blocked', () async {
    final unmarked = native!;
    await enroll();
    stops().begin(native!);
    await restart();
    expect(contacts.last.body, {'kind': 'stopped'});
    native = unmarked;
    contacts.clear();
    await restart();
    expect(stops().permits(native!), isFalse);
    expect(other, isEmpty);
    expect(contacts, isEmpty);
    // Local Stop still removes it.
    final again = stops().begin(native!);
    await stops().preserve(native!, again, active: () => true);
    await stops().detach(native!, again);
    expect(native, isNull);
  });

  test(
    'a reported folder that returns marked stops without a report',
    () async {
      await enroll();
      final marked = native!;
      stops().begin(marked);
      await restart();
      native = marked;
      contacts.clear();
      final again = stops().begin(marked)!;
      await stops().preserve(marked, again, active: () => true);
      await stops().detach(marked, again);
      expect(native, isNull);
      await enrollment().acknowledge(again, (_) async => fail('sent twice'));
    },
  );

  test('a stop needs the exact folder and pairing of its record', () async {
    await enroll();
    for (final (key, value) in [
      ('identity', '1:9'),
      ('folder', '$folder-other'),
      ('pairing', '019b0000-0000-7000-8000-000000abc123'),
    ]) {
      expect(stops().begin({...native!, key: value}), isNull);
      expect(enrollment().stopping().pending, isEmpty, reason: key);
    }
    expect(stops().begin(native!), isNotNull);
  });

  test('acknowledgement needs a finished, registered disconnect', () async {
    await enroll();
    final stopping = stops().begin(native!)!;
    Future<void> refused() => expectLater(
      enrollment().acknowledge(stopping, (_) async => fail('sent')),
      throwsStateError,
    );
    await refused();
    await stops().preserve(stopping.binding, stopping, active: () => true);
    await stops().detach(stopping.binding, stopping);
    await refused();
    enrollment().advance(stopping, StopStage.requested);
    expect(enrollment().reload(stopping).stage, StopStage.detached);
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
