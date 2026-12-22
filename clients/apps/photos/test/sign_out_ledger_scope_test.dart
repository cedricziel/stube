// Three things the sign-out attempt ledger must keep apart (photos-share-import, sign-out attempt
// ledger): a sign-in that read nothing releases nothing, an unreadable file owes the same to
// `openEntries` as to `read`, and one account's attempt or acknowledgement never settles or hides
// the history another account's fence alone carries.
//
// Real selection file in a temp folder, read again from disk between steps; nothing here sleeps.

import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:photos/account_selection.dart';
import 'package:photos/sign_out_ledger.dart';

const _origin = 'https://home.example.org';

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

  String descending() => String.fromCharCode(0x7a - made++); // z, y, x, ...

  AccountSelection reopen() =>
      AccountSelection(file, log: (_) {}, newAttemptId: descending);

  setUp(() {
    dir = Directory.systemTemp.createTempSync('ledger-scope');
    file = File('${dir.path}/selection.json');
    made = 0;
  });

  tearDown(() => dir.deleteSync(recursive: true));

  Future<ImportGateRead> gateOf(String key, {bool data = true}) =>
      reopen().read(key, hasData: data);

  Future<Set<String>> open(String key) => reopen().openEntries(key);

  Future<Map<String, SignOutAttempt>> ledger() async =>
      (await reopen().load()).signOutAttempts;

  Future<SignOutRecoveryAttempt> begin(
    String key, {
    SignOutCause cause = SignOutCause.explicit,
  }) => reopen().beginSignOut(key, _origin, cause: cause);

  group('a sign-in that read nothing releases no failure', () {
    test(
      'a failure that began while it waited stays open and owed to a sign-in',
      () async {
        // The store has no snapshot: its reads failed, or the first one has not run.
        final signingIn = reopen();
        final failure = await begin('alex', cause: SignOutCause.authFailure);
        await reopen().updateSignOutStatus(
          failure,
          SignOutRecoveryStatus.completed,
        );
        expect((await gateOf('alex')).gate, ImportGate.waitForSignIn);

        await signingIn.selectAfterSignIn('alex');

        expect((await gateOf('alex')).gate, ImportGate.waitForSignIn);
        expect(await open('alex'), contains(failure.attemptId));
        expect((await ledger())[failure.attemptId]?.acknowledged, isFalse);
      },
    );

    test(
      'and it still signs the account in when nothing came between',
      () async {
        await reopen().selectAfterSignIn('alex');

        final read = await reopen().load();
        expect(read.account, 'alex');
        expect((await gateOf('alex')).gate, ImportGate.clean);
      },
    );

    test(
      'with a snapshot, only the failures it observed are released',
      () async {
        final seen = await begin('alex', cause: SignOutCause.authFailure);
        await reopen().updateSignOutStatus(
          seen,
          SignOutRecoveryStatus.completed,
        );
        final signingIn = reopen();
        await signingIn.load();
        final later = await begin('alex', cause: SignOutCause.authFailure);
        await reopen().updateSignOutStatus(
          later,
          SignOutRecoveryStatus.completed,
        );

        await signingIn.selectAfterSignIn('alex');

        expect(await open('alex'), {later.attemptId});
        expect((await ledger())[seen.attemptId]?.acknowledged, isTrue);
      },
    );
  });

  group(
    'openEntries says what read says about a file it cannot read as a whole',
    () {
      final cases = {
        'not JSON': '{not json',
        'not an object': '[1, 2]',
        'a ledger of the wrong type': jsonEncode({
          'account': 'zed',
          'signOutAttempts': 5,
        }),
      };

      for (final MapEntry(key: name, value: text) in cases.entries) {
        test('$name: the same ids open for every account', () async {
          file.writeAsStringSync(text);

          for (final account in ['alex', 'bea']) {
            final read = await gateOf(account);
            expect(read.attemptIds, {'damaged-ledger'}, reason: account);
            expect(await open(account), read.attemptIds, reason: account);
          }
        });
      }

      test(
        'a file that cannot be read at all is unavailable to both',
        () async {
          Directory(file.path).createSync();

          await expectLater(
            gateOf('alex'),
            throwsA(isA<SelectionUnavailable>()),
          );
          await expectLater(open('alex'), throwsA(isA<SelectionUnavailable>()));
        },
      );

      test('a cleanup that took the snapshot before the file was written settles the damage for its account only', () async {
        file.writeAsStringSync('{not json');
        final snapshot = await open('alex');
        final attempt = await begin('alex');

        await reopen().updateSignOutStatus(
          attempt,
          SignOutRecoveryStatus.completed,
          importCleaned: true,
          covered: {...snapshot, attempt.attemptId},
        );

        expect((await gateOf('alex')).gate, ImportGate.clean);
        expect(await open('alex'), isEmpty);
        expect(await open('bea'), {'damaged-ledger'});
        expect((await gateOf('bea')).gate, ImportGate.ambiguous);
      });

      test('a readable file is unchanged', () async {
        file.writeAsStringSync(
          jsonEncode({
            'account': 'zed',
            'signOutAttempts': [_entry('one', 'alex')],
          }),
        );

        expect(await open('alex'), {'one'});
        expect(await open('bea'), isEmpty);
        expect((await gateOf('alex')).attemptIds, {'one'});
      });
    },
  );

  group('two accounts that share a fence stay independent', () {
    // A fence is a fresh random id per attempt, so the app never writes one two accounts share;
    // a file edited by hand or damaged can.
    for (final fences in [
      {'alex': 'X', 'bea': 'X'},
      {'bea': 'X', 'alex': 'X'},
    ]) {
      final order = fences.keys.join(', ');

      void seed({List<Map<String, Object?>> entries = const []}) =>
          file.writeAsStringSync(
            jsonEncode({
              'account': 'zed',
              'signOutFences': fences,
              if (entries.isNotEmpty) 'signOutAttempts': entries,
            }),
          );

      Future<void> acknowledgeAll(String key) async {
        final store = reopen();
        await store.acknowledge(key, await store.openEntries(key));
      }

      test(
        '[$order] the order of the file decides which account keeps the id',
        () async {
          seed();

          final read = await reopen().load();
          expect(read.signOutFences['alex'], 'X');
          expect(read.signOutFences['bea'], 'fence-X-bea');
        },
      );

      test('[$order] both read their own history', () async {
        seed();

        for (final account in ['alex', 'bea']) {
          expect((await gateOf(account)).gate, ImportGate.ambiguous);
          expect(await open(account), hasLength(1), reason: account);
        }
        expect(await open('alex'), isNot(await open('bea')));
      });

      test('[$order] one account acknowledging settles only its own', () async {
        seed();
        await acknowledgeAll('alex');

        expect((await gateOf('alex')).gate, ImportGate.clean);
        expect((await gateOf('bea')).gate, ImportGate.ambiguous);
        expect(await open('bea'), hasLength(1));
        expect(
          (await gateOf('bea', data: false)).gate,
          ImportGate.settle,
          reason: 'bea still owes her history, even with no data',
        );

        await acknowledgeAll('bea');
        expect((await gateOf('bea')).gate, ImportGate.clean);
        expect((await gateOf('alex')).gate, ImportGate.clean);
      });

      test(
        '[$order] a later sign-out of one keeps the other, also read again',
        () async {
          seed();
          await acknowledgeAll('alex');
          final attempt = await begin('alex');
          await reopen().updateSignOutStatus(
            attempt,
            SignOutRecoveryStatus.completed,
            importCleaned: true,
            covered: {...await open('alex'), attempt.attemptId},
          );
          final again = await reopen().load();

          expect((await gateOf('alex')).gate, ImportGate.clean);
          expect((await gateOf('bea')).gate, ImportGate.ambiguous);
          expect(await open('bea'), hasLength(1));
          expect(
            again.signOutFences.values.toSet(),
            hasLength(again.signOutFences.length),
            reason: 'the fences it writes back are one per account',
          );

          // And bea's own later sign-out writes her history down once, and settles it.
          final mine = await begin('bea');
          expect(
            (await gateOf('bea')).gate,
            ImportGate.ambiguous,
            reason: 'the history is written down before the fence moves on',
          );
          await reopen().updateSignOutStatus(
            mine,
            SignOutRecoveryStatus.completed,
            importCleaned: true,
            covered: {...await open('bea'), mine.attemptId},
          );
          expect((await gateOf('bea')).gate, ImportGate.clean);
          expect((await gateOf('alex')).gate, ImportGate.clean);
        },
      );

      test(
        '[$order] an entry that exists under the shared id is not overwritten',
        () async {
          seed(entries: [_entry('X', 'bea')]);
          final before = (await ledger())['X'];
          expect(
            (await gateOf('alex')).gate,
            ImportGate.ambiguous,
            reason:
                'alex has a fence of her own, whoever has an entry of that id',
          );
          expect(await open('alex'), isNot(contains('X')));
          expect(await open('alex'), hasLength(1));

          await acknowledgeAll('alex');

          final after = await ledger();
          expect(after['X'], before, reason: 'bea\'s entry is hers, untouched');
          expect(after['X']?.accountKey, 'bea');
          expect((await gateOf('alex')).gate, ImportGate.clean);
          expect((await gateOf('bea')).gate, ImportGate.owedExplicit);
          expect(await open('bea'), {'X'});

          // The same from the other side: the entry is alex's, and bea has the bare fence.
          seed(entries: [_entry('X', 'alex')]);
          expect((await gateOf('bea')).gate, ImportGate.ambiguous);
          expect(await open('bea'), isNot(contains('X')));
          expect(await open('bea'), hasLength(1));
          await acknowledgeAll('bea');

          final other = await ledger();
          expect(other['X']?.accountKey, 'alex');
          expect(other['X']?.acknowledged, isFalse);
          expect((await gateOf('bea')).gate, ImportGate.clean);
          expect((await gateOf('alex')).gate, ImportGate.owedExplicit);
          expect(await open('alex'), {'X'});
        },
      );
    }

    test('the account whose recovery marker carries the id keeps it', () async {
      file.writeAsStringSync(
        jsonEncode({
          'account': 'zed',
          'signOutFences': {'alex': 'X', 'bea': 'X'},
          'signOutRecovery': {
            'accountKey': 'bea',
            'server': _origin,
            'status': 'pending',
            'attemptId': 'X',
          },
        }),
      );

      final fences = (await reopen().load()).signOutFences;
      expect(fences['bea'], 'X');
      expect(fences['alex'], isNot('X'));
      for (final account in ['alex', 'bea']) {
        expect((await gateOf(account)).gate, ImportGate.ambiguous);
        expect(await open(account), hasLength(1), reason: account);
      }
      expect(await open('alex'), isNot(await open('bea')));
    });

    test(
      'the id made up for one never takes an id the file already uses',
      () async {
        file.writeAsStringSync(
          jsonEncode({
            'account': 'zed',
            'signOutFences': {'alex': 'X', 'bea': 'X', 'dora': 'fence-X-bea#2'},
            'signOutAttempts': [_entry('fence-X-bea', 'carol')],
          }),
        );

        final read = await reopen().load();
        expect(read.signOutFences['alex'], 'X');
        expect(read.signOutFences['bea'], 'fence-X-bea#3');
        expect(read.signOutFences['dora'], 'fence-X-bea#2');
        expect(read.signOutAttempts['fence-X-bea']?.accountKey, 'carol');
        expect((await gateOf('carol')).gate, ImportGate.owedExplicit);
        expect((await gateOf('bea')).gate, ImportGate.ambiguous);
        expect(await open('bea'), {'fence-X-bea#3'});
      },
    );
  });
  // A fence is explained by an entry of the same account only (a wildcard entry speaks for every
  // account); an entry of that id that belongs to another account explains nothing for the holder.
  group('a fence is explained only by an entry of its own account', () {
    void write({
      required Map<String, String> fences,
      List<Map<String, Object?>> entries = const [],
    }) => file.writeAsStringSync(
      jsonEncode({
        'account': 'zed',
        'signOutFences': fences,
        if (entries.isNotEmpty) 'signOutAttempts': entries,
      }),
    );

    Future<void> acknowledgeAll(String key) async {
      final store = reopen();
      await store.acknowledge(key, await store.openEntries(key));
    }

    Future<void> signOutAndClean(String key) async {
      final attempt = await begin(key);
      await reopen().updateSignOutStatus(
        attempt,
        SignOutRecoveryStatus.completed,
        importCleaned: true,
        covered: {...await open(key), attempt.attemptId},
      );
    }

    Future<void> expectHistory(String key) async {
      expect((await gateOf(key)).gate, ImportGate.ambiguous, reason: key);
      expect(await open(key), hasLength(1), reason: key);
    }

    for (final fences in [
      {'alex': 'X', 'bea': 'X'},
      {'bea': 'X', 'alex': 'X'},
    ]) {
      final order = fences.keys.join(', ');

      test(
        '[$order] an unrelated account\'s entry explains neither holder',
        () async {
          write(fences: fences, entries: [_entry('X', 'carol')]);

          await expectHistory('alex');
          await expectHistory('bea');
          expect(await open('alex'), isNot(contains('X')));
          expect(await open('alex'), isNot(await open('bea')));
          expect(await open('carol'), {'X'});
          expect((await gateOf('carol')).gate, ImportGate.owedExplicit);
          final read = await reopen().load();
          expect(read.signOutFences['alex'], isNot('X'));
          expect(read.signOutFences['bea'], isNot('X'));
          expect(read.signOutAttempts['X']?.accountKey, 'carol');
        },
      );

      test(
        '[$order] settling one account never hides or settles another',
        () async {
          write(fences: fences, entries: [_entry('X', 'carol')]);

          await acknowledgeAll('carol');
          expect((await gateOf('carol')).gate, ImportGate.clean);
          await expectHistory('alex');
          await expectHistory('bea');

          await acknowledgeAll('alex');
          expect((await gateOf('alex')).gate, ImportGate.clean);
          await expectHistory('bea');
          expect((await gateOf('carol')).gate, ImportGate.clean);
        },
      );

      test(
        '[$order] a later sign-out of each holder settles its own, also read again',
        () async {
          write(fences: fences, entries: [_entry('X', 'carol')]);
          await expectHistory('alex');

          await signOutAndClean('alex');
          expect((await gateOf('alex')).gate, ImportGate.clean);
          await expectHistory('bea');
          expect((await gateOf('carol')).gate, ImportGate.owedExplicit);

          await signOutAndClean('bea');
          expect((await gateOf('bea')).gate, ImportGate.clean);
          expect((await gateOf('alex')).gate, ImportGate.clean);
          expect(await open('carol'), {'X'});
          expect((await ledger())['X']?.accountKey, 'carol');
        },
      );
    }

    for (final acknowledged in [false, true]) {
      final state = acknowledged ? 'acknowledged' : 'open';

      test(
        'a holder alone is not explained by an entry of an account that moved on ($state)',
        () async {
          write(
            fences: {'alex': 'Y', 'bea': 'X'},
            entries: [
              _entry('X', 'alex', acknowledged: acknowledged),
              _entry('Y', 'alex'),
            ],
          );

          await expectHistory('bea');
          expect(await open('bea'), isNot(contains('X')));
          expect((await ledger())['X']?.accountKey, 'alex');
          expect(await open('alex'), acknowledged ? {'Y'} : {'X', 'Y'});

          await acknowledgeAll('alex');
          expect((await gateOf('alex')).gate, ImportGate.clean);
          await expectHistory('bea');

          await signOutAndClean('bea');
          expect((await gateOf('bea')).gate, ImportGate.clean);
          expect((await gateOf('alex')).gate, ImportGate.clean);
        },
      );
    }

    test(
      'a wildcard entry still explains the fence of every account',
      () async {
        // A ledger of the wrong type reads as the wildcard `damaged-ledger` entry.
        file.writeAsStringSync(
          jsonEncode({
            'account': 'zed',
            'signOutFences': {
              'alex': 'damaged-ledger',
              'bea': 'damaged-ledger',
            },
            'signOutAttempts': 5,
          }),
        );

        final read = await reopen().load();
        expect(read.signOutFences, {
          'alex': 'damaged-ledger',
          'bea': 'damaged-ledger',
        });
        expect(await open('alex'), {'damaged-ledger'});
        expect(await open('bea'), {'damaged-ledger'});

        // One account settling it leaves it to the other, and adds no history of its own.
        await acknowledgeAll('alex');
        expect((await gateOf('alex')).gate, ImportGate.clean);
        expect(await open('alex'), isEmpty);
        expect(await open('bea'), {'damaged-ledger'});
        expect((await gateOf('bea')).gate, ImportGate.ambiguous);
      },
    );

    test('a fence with an entry of its own account is explained, and nothing is added', () async {
      write(
        fences: {'alex': 'X', 'bea': 'Z'},
        entries: [_entry('X', 'alex'), _entry('Z', 'bea', acknowledged: true)],
      );

      final read = await reopen().load();
      expect(read.signOutFences, {'alex': 'X', 'bea': 'Z'});
      expect(await open('alex'), {'X'});
      expect((await gateOf('bea')).gate, ImportGate.clean);
      expect(read.signOutAttempts.keys.toSet(), {'X', 'Z'});
    });

    test('the made-up name of a conflict entry still avoids a fence that is renamed', () async {
      write(
        fences: {'alex': 'X', 'bea': 'conflict-X-carol'},
        entries: [
          _entry('X', 'carol'),
          _entry('X', 'carol', outcome: 'begun'),
        ],
      );

      final read = await reopen().load();
      expect(read.signOutAttempts.containsKey('X'), isFalse);
      expect(read.signOutFences['bea'], 'conflict-X-carol');
      final made = read.signOutAttempts.values.where(
        (a) => a.accountKey == 'carol',
      );
      expect(made.single.attemptId, 'conflict-X-carol#2');
      await expectHistory('alex');
      await expectHistory('bea');
    });
  });
}
