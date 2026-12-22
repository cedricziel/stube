// A recovery marker of an older build carries no attempt id. It is still history: the ledger
// records it, as an unresolved entry of unknown cause, before anything rewrites the file, and what
// the ledger last published is exactly what it last wrote, a file that could not be read as a whole
// included (photos-share-import, sign-out attempt ledger).
//
// Raw JSON in a real selection file in a temp folder, read again from disk between steps; nothing
// here sleeps.

import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:photos/account_selection.dart';
import 'package:photos/sign_out_ledger.dart';

const _origin = 'https://home.example.org';

Map<String, Object?> _marker(String account, {String? attemptId}) => {
  'accountKey': account,
  'server': _origin,
  'status': 'pending',
  'attemptId': ?attemptId,
};

Map<String, Object?> _entry(
  String id,
  String account, {
  String outcome = 'completed',
  bool acknowledged = false,
}) => {
  'attemptId': id,
  'accountKey': account,
  'server': _origin,
  'cause': 'explicit',
  'outcome': outcome,
  if (acknowledged) 'acknowledged': true,
};

void main() {
  late Directory dir;
  late File file;
  late int made;
  late bool failWrites;

  String descending() => String.fromCharCode(0x7a - made++); // z, y, x, ...

  AccountSelection reopen({bool failing = false}) => AccountSelection(
    file,
    log: (_) {},
    newAttemptId: descending,
    writeFile: failing
        ? (target, contents) async {
            if (failWrites) throw const SelectionWriteException();
            await writeSelectionFile(target, contents);
          }
        : null,
  );

  setUp(() {
    dir = Directory.systemTemp.createTempSync('ledger-marker');
    file = File('${dir.path}/selection.json');
    made = 0;
    failWrites = false;
  });

  tearDown(() => dir.deleteSync(recursive: true));

  Map<String, Object?> stored() =>
      jsonDecode(file.readAsStringSync()) as Map<String, Object?>;

  void seed({
    Map<String, Object?>? marker,
    List<Map<String, Object?>>? entries,
    Map<String, Object?> fences = const {},
    Object? ledger,
  }) => file.writeAsStringSync(
    jsonEncode({
      'account': 'zed',
      'signOutRecovery': ?marker,
      if (fences.isNotEmpty) 'signOutFences': fences,
      'signOutAttempts': ?(entries ?? ledger),
    }),
  );

  Future<ImportGateRead> gateOf(String key, {bool data = true}) =>
      reopen().read(key, hasData: data);

  Future<Set<String>> open(String key) => reopen().openEntries(key);

  Future<Selection> load() => reopen().load();

  Future<SignOutRecoveryAttempt> begin(String key) =>
      reopen().beginSignOut(key, _origin);

  // The id the entry of alex's marker is written under.
  Future<String> markerId([String key = 'alex']) async {
    final ids = await open(key);
    expect(ids, hasLength(1));
    return ids.single;
  }

  group('a marker with no attempt id is unresolved history', () {
    test(
      'it is read as owed, never as clean, and a clean file creates nothing',
      () async {
        seed(marker: _marker('alex'));

        final read = await gateOf('alex');
        expect(read.gate, ImportGate.ambiguous);
        expect(read.attemptIds, hasLength(1));
        expect((await gateOf('alex', data: false)).gate, ImportGate.settle);
        expect(
          (await gateOf('bea')).gate,
          ImportGate.clean,
          reason: 'it is alex\'s history',
        );

        file.writeAsStringSync(jsonEncode({'account': 'zed'}));
        final clean = await load();
        expect(clean.signOutAttempts, isEmpty);
        expect(clean.signOutFences, isEmpty);
        expect((await gateOf('alex')).gate, ImportGate.clean);
      },
    );

    test('a new sign-out of the same account leaves it owed', () async {
      seed(marker: _marker('alex'));
      final id = await markerId();

      final attempt = await begin('alex');
      await reopen().updateSignOutStatus(
        attempt,
        SignOutRecoveryStatus.completed,
      );

      expect(await open('alex'), {id, attempt.attemptId});
      expect((await gateOf('alex')).gate, ImportGate.owedExplicit);
      expect((await gateOf('alex', data: false)).gate, ImportGate.settle);
      expect(
        (await load()).signOutAttempts[id]?.cause,
        isNull,
        reason: 'unknown cause',
      );
    });

    test(
      'another account signing out leaves it owed, also read again',
      () async {
        seed(marker: _marker('alex'));
        final id = await markerId();

        await begin('bea');
        await begin('carol');

        expect(await open('alex'), {id});
        expect((await gateOf('alex')).gate, ImportGate.ambiguous);
        expect((await gateOf('alex', data: false)).gate, ImportGate.settle);
        expect(await open('bea'), hasLength(1));
      },
    );

    test('a sign-in that consumes the marker does not settle it', () async {
      seed(marker: _marker('alex'));
      final id = await markerId();

      final signingIn = reopen();
      await signingIn.load();
      await signingIn.selectAfterSignIn('alex');

      expect((await load()).signOutRecovery, isNull);
      expect(await open('alex'), {id});
    });

    test(
      'acknowledged, it stays settled while the file still carries the marker',
      () async {
        seed(marker: _marker('alex'));
        final id = await markerId();
        final store = reopen();
        await store.acknowledge('alex', await store.openEntries('alex'));

        expect(stored()['signOutRecovery'], isNotNull, reason: 'still carried');
        expect(
          (stored()['signOutRecovery'] as Map).containsKey('attemptId'),
          isFalse,
        );
        expect((await gateOf('alex')).gate, ImportGate.clean);
        expect(await open('alex'), isEmpty);

        // Rewrites that have nothing to do with it do not bring it back or add a second one.
        await reopen().select('yan');
        await reopen().select('xav');
        expect((await gateOf('alex')).gate, ImportGate.clean);
        final ledger = (await load()).signOutAttempts;
        expect(ledger.keys, [id], reason: 'one entry for the one marker');
        expect(ledger[id]?.acknowledged, isTrue);

        // A sign-out that is rolled back restores the marker; still nothing is owed.
        final attempt = await begin('alex');
        expect(await reopen().rollbackSignOut(attempt), isTrue);
        expect((await load()).signOutRecovery?.attemptId, isNull);
        expect((await gateOf('alex')).gate, ImportGate.clean);
        expect(await open('alex'), isEmpty);
      },
    );

    test(
      'settled by a clean cleanup that lists it, it stays settled',
      () async {
        seed(marker: _marker('alex'));
        final id = await markerId();

        final attempt = await begin('alex');
        await reopen().updateSignOutStatus(
          attempt,
          SignOutRecoveryStatus.completed,
          importCleaned: true,
          covered: {id, attempt.attemptId},
        );

        expect((await gateOf('alex')).gate, ImportGate.clean);
        expect(await open('alex'), isEmpty);
        await reopen().select('yan');
        expect((await gateOf('alex')).gate, ImportGate.clean);
      },
    );

    test('a marker with an attempt id is unchanged', () async {
      seed(marker: _marker('alex', attemptId: 'old-attempt'));

      final read = await load();
      expect(read.signOutFences, {'alex': 'old-attempt'});
      expect(read.signOutAttempts, isEmpty, reason: 'nothing is made up');
      expect(await open('alex'), {'old-attempt'});
      expect((await gateOf('alex')).gate, ImportGate.ambiguous);
    });

    test(
      'a marker whose account has a fence of an older file is explained by it',
      () async {
        seed(marker: _marker('alex'), fences: {'alex': 'old-attempt'});

        final read = await load();
        expect(read.signOutFences, {'alex': 'old-attempt'});
        expect(read.signOutAttempts, isEmpty);
        expect(await open('alex'), {'old-attempt'});
      },
    );

    for (final reversed in [false, true]) {
      final order = reversed ? 'reversed' : 'as written';

      test('[$order] its id never takes one the file already uses', () async {
        // Carol's entry already uses the candidate; dora's fence uses the next variant; and a
        // conflict on the one after that removes that id from the ledger.
        final entries = [
          _entry('marker-alex', 'carol'),
          _entry('marker-alex#3', 'erin'),
          _entry('marker-alex#3', 'erin', outcome: 'begun'),
        ];
        seed(
          marker: _marker('alex'),
          entries: reversed ? entries.reversed.toList() : entries,
          fences: {'dora': 'marker-alex#2'},
        );

        final read = await load();
        final id = await markerId();
        expect(id, 'marker-alex#4');
        expect(read.signOutFences['alex'], id);
        expect(read.signOutAttempts['marker-alex']?.accountKey, 'carol');
        expect(
          read.signOutAttempts.values.where((a) => a.attemptId == id),
          hasLength(1),
        );
        expect(read.signOutFences['dora'], 'marker-alex#2');
        expect((await gateOf('alex')).gate, ImportGate.ambiguous);
        expect((await gateOf('carol')).gate, ImportGate.owedExplicit);
      });
    }

    test('a ledger that is damaged as well keeps both', () async {
      seed(marker: _marker('alex'), ledger: 5);

      final ids = await open('alex');
      expect(ids, hasLength(2));
      expect(ids, contains('damaged-ledger'));
      await begin('bea');
      expect(await open('alex'), ids);
    });
  });

  group('what was written is what is published', () {
    Future<void> expectPublished(AccountSelection store) async {
      final entry = store.attemptOf('damaged-ledger');
      expect(entry, isNotNull, reason: 'the entry the file now holds');
      expect(entry, (await load()).signOutAttempts['damaged-ledger']);
    }

    test('a change on a file that could not be read as a whole', () async {
      file.writeAsStringSync('{not json');
      final store = reopen();
      await store.select('alex');

      await expectPublished(store);
    });

    test('a sign-out that begins on such a file', () async {
      file.writeAsStringSync('{not json');
      final store = reopen();
      await store.beginSignOut('alex', _origin);

      await expectPublished(store);
    });

    test('a revoked sign-out recorded on such a file', () async {
      final attempt = await begin('alex');
      file.writeAsStringSync('{not json');
      final store = reopen();
      await store.recordRevokedSignOut(attempt);

      await expectPublished(store);
    });

    // A store that owes a release it could not save (alex signed in again), on a file that has
    // since become unreadable: the next write of either path takes the release over.
    Future<(AccountSelection, SignOutRecoveryAttempt)> owingRelease() async {
      file.writeAsStringSync(
        jsonEncode({
          'account': 'zed',
          'revokedAccounts': ['alex'],
        }),
      );
      final attempt = await begin('bea');
      final store = reopen(failing: true);
      await store.load();
      failWrites = true;
      await expectLater(
        store.selectAfterSignIn('alex'),
        throwsA(isA<SelectionWriteException>()),
      );
      failWrites = false;
      file.writeAsStringSync('{not json');
      return (store, attempt);
    }

    test('a status update on such a file', () async {
      final (store, attempt) = await owingRelease();
      await store.updateSignOutStatus(attempt, SignOutRecoveryStatus.completed);

      await expectPublished(store);
    });

    test('a rollback on such a file', () async {
      final (store, attempt) = await owingRelease();
      await store.rollbackSignOut(attempt);

      await expectPublished(store);
    });

    test('a readable file publishes what it wrote and nothing else', () async {
      final store = reopen();
      await store.select('alex');
      final before = file.readAsStringSync();

      expect(store.attemptOf('damaged-ledger'), isNull);
      await store.select('alex');
      expect(file.readAsStringSync(), before, reason: 'byte-identical');
      expect((await load()).account, 'alex');
    });

    test('a write that fails publishes nothing new', () async {
      file.writeAsStringSync('{not json');
      final store = reopen(failing: true);
      await store.load();
      failWrites = true;
      await expectLater(
        store.select('alex'),
        throwsA(isA<SelectionWriteException>()),
      );

      expect(store.attemptOf('damaged-ledger'), isNull);
      expect(file.readAsStringSync(), '{not json');
      failWrites = false;
      await store.select('alex');
      await expectPublished(store);
    });
  });
}
