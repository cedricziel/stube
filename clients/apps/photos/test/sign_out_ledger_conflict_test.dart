// Two entries of the selection file with the SAME attempt id (photos-share-import, sign-out
// attempt ledger). When they say the same thing they are one entry. When they say different
// things no entry is the right one: the file's order must not pick a winner, and neither may the
// reader pick the entry that owes the least. The conflict is unresolved history of unknown cause
// for the accounts it names (the way the ledger already keeps history it cannot explain), it
// is written down as such, and it is settled by the rules that settle that history.
//
// Raw JSON in a real selection file in a temp folder; nothing here sleeps.

import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:photos/account_selection.dart';
import 'package:photos/sign_out_ledger.dart';

const _origin = 'https://home.example.org';

Map<String, Object?> _entry(
  String id,
  String account, {
  String cause = 'explicit',
  String outcome = 'completed',
  String server = _origin,
  bool acknowledged = false,
}) => {
  'attemptId': id,
  'accountKey': account,
  'server': server,
  'cause': cause,
  'outcome': outcome,
  if (acknowledged) 'acknowledged': true,
};

void main() {
  late Directory dir;
  late File file;

  setUp(() {
    dir = Directory.systemTemp.createTempSync('ledger-conflict');
    file = File('${dir.path}/selection.json');
  });

  tearDown(() => dir.deleteSync(recursive: true));

  AccountSelection reopen() => AccountSelection(file, log: (_) {});

  void seed(List<Map<String, Object?>> entries, {String account = 'zed'}) =>
      file.writeAsStringSync(
        jsonEncode({'account': account, 'signOutAttempts': entries}),
      );

  Future<ImportGate> gate(String key, {bool data = true}) async =>
      (await reopen().read(key, hasData: data)).gate;

  Future<Set<String>> open(String key) => reopen().openEntries(key);

  Future<Map<String, SignOutAttempt>> ledger() async =>
      (await reopen().load()).signOutAttempts;

  Map<String, Object?> stored() =>
      jsonDecode(file.readAsStringSync()) as Map<String, Object?>;

  final owed = _entry('X', 'alex');
  final begun = _entry('X', 'alex', outcome: 'begun');

  group('the same id with different content has no winner', () {
    test(
      'the gate is the same in both orders, and ambiguous with data',
      () async {
        for (final order in [
          [owed, begun],
          [begun, owed],
        ]) {
          seed(order);

          expect(await gate('alex'), ImportGate.ambiguous);
          expect(await gate('alex', data: false), ImportGate.settle);
        }
      },
    );

    test('the entries it leaves are the same in both orders', () async {
      seed([owed, begun]);
      final forwards = await open('alex');
      final decoded = await ledger();
      seed([begun, owed]);

      expect(await open('alex'), forwards);
      expect(await ledger(), decoded);
    });

    test(
      'an entry that claims to be acknowledged does not win either',
      () async {
        final acknowledged = _entry('X', 'alex', acknowledged: true);
        for (final order in [
          [acknowledged, owed],
          [owed, acknowledged],
        ]) {
          seed(order);

          expect(await gate('alex'), ImportGate.ambiguous);
        }
      },
    );

    test(
      'an owed explicit cleanup that conflicts is never run as one',
      () async {
        seed([owed, _entry('X', 'alex', cause: 'authFailure')]);

        expect(await gate('alex'), isNot(ImportGate.owedExplicit));
        expect(await gate('alex'), isNot(ImportGate.clean));
      },
    );

    test(
      'a conflict that only differs in the server is still a conflict',
      () async {
        seed([owed, _entry('X', 'alex', server: 'https://other.example.org')]);

        expect(await gate('alex'), ImportGate.ambiguous);
      },
    );

    test(
      'three entries: the odd one out makes it a conflict wherever it stands',
      () async {
        for (final order in [
          [owed, owed, begun],
          [owed, begun, owed],
          [begun, owed, owed],
        ]) {
          seed(order);

          expect(await gate('alex'), ImportGate.ambiguous);
        }
      },
    );
  });

  group('the conflict is about the accounts it names', () {
    test('the other account of a valid entry is untouched', () async {
      final cora = _entry('Y', 'cora');
      seed([_entry('X', 'alex'), cora, _entry('X', 'bea')]);

      expect(await gate('alex'), ImportGate.ambiguous);
      expect(await gate('bea'), ImportGate.ambiguous);
      expect(
        await gate('cora'),
        ImportGate.owedExplicit,
        reason: 'her own entry is valid and says what it says',
      );
      expect(await gate('dora'), ImportGate.clean);
      expect(await open('cora'), {'Y'});
    });

    test('the same in the other order', () async {
      seed([_entry('X', 'bea'), _entry('Y', 'cora'), _entry('X', 'alex')]);

      expect(await gate('alex'), ImportGate.ambiguous);
      expect(await gate('bea'), ImportGate.ambiguous);
      expect(await gate('cora'), ImportGate.owedExplicit);
      expect(await gate('dora'), ImportGate.clean);
    });

    test('an entry whose account cannot be read makes the conflict one for every account', () async {
      seed([
        _entry('X', 'alex'),
        {'attemptId': 'X', 'server': _origin, 'outcome': 'completed'},
      ]);

      expect(await gate('alex'), ImportGate.ambiguous);
      expect(await gate('bea'), ImportGate.ambiguous);
    });
  });

  group(
    'the conflict is written down and settled like other unknown history',
    () {
      test('a later write of the file keeps it, reloaded', () async {
        seed([owed, begun, _entry('Y', 'cora')]);
        expect(await gate('alex'), ImportGate.ambiguous);

        await reopen().select('bea');
        await reopen().select('zed');

        expect(await gate('alex'), ImportGate.ambiguous);
        expect(await gate('cora'), ImportGate.owedExplicit);
        expect(
          [
            for (final e in stored()['signOutAttempts']! as List)
              (e as Map)['attemptId'],
          ],
          isNot(contains('X')),
          reason:
              'neither of the conflicting entries is written back as it was',
        );
      });

      test(
        'settled with no import data, then it is clean and stays clean',
        () async {
          seed([owed, begun]);
          final read = await reopen().read('alex', hasData: false);
          expect(read.gate, ImportGate.settle);

          await reopen().acknowledge('alex', read.attemptIds);

          expect(await gate('alex'), ImportGate.clean);
          await reopen().select('bea');
          expect(await gate('alex'), ImportGate.clean);
          expect(await gate('alex', data: false), ImportGate.clean);
        },
      );

      test('settled by a clean explicit cleanup that listed it', () async {
        seed([owed, begun]);
        final store = reopen();
        final covered = await store.openEntries('alex');
        final later = await store.beginSignOut('alex', _origin);
        await store.updateSignOutStatus(
          later,
          SignOutRecoveryStatus.completed,
          importCleaned: true,
          covered: {...covered, later.attemptId},
        );

        expect(await gate('alex'), ImportGate.clean);
      });

      test('a rolled-back attempt of the account does not settle it', () async {
        seed([owed, begun]);
        final later = await reopen().beginSignOut('alex', _origin);
        expect(await reopen().rollbackSignOut(later), isTrue);

        expect(await gate('alex'), ImportGate.ambiguous);
      });

      test(
        'an acknowledgement of one account leaves the conflict of another',
        () async {
          seed([_entry('X', 'alex'), _entry('X', 'bea')]);
          final read = await reopen().read('alex', hasData: false);

          await reopen().acknowledge('alex', read.attemptIds);

          expect(await gate('alex'), ImportGate.clean);
          expect(await gate('bea'), ImportGate.ambiguous);
        },
      );
    },
  );

  group('what is not a conflict', () {
    test('identical duplicates are one entry and stay what they say', () async {
      seed([owed, owed]);

      expect(await gate('alex'), ImportGate.owedExplicit);
      final decoded = await ledger();
      expect(decoded.keys, ['X']);
      expect(decoded['X']?.accountKey, 'alex');
    });

    test('identical duplicates are written back as one', () async {
      seed([owed, owed]);

      await reopen().select('bea');

      expect(
        [
          for (final e in stored()['signOutAttempts']! as List)
            (e as Map)['attemptId'],
        ],
        ['X'],
      );
    });

    test('a conflict next to unrelated valid entries leaves those decoded as they are', () async {
      final valid = [
        _entry('A', 'cora', cause: 'authFailure'),
        _entry('B', 'dora', outcome: 'begun'),
        _entry('C', 'eve', acknowledged: true),
      ];
      seed([valid[0], owed, valid[1], begun, valid[2]]);

      final decoded = await ledger();

      for (final v in valid) {
        final entry = decoded[v['attemptId']];
        expect(entry, isNotNull);
        expect(entry!.accountKey, v['accountKey']);
        expect(entry.cause?.name, v['cause']);
        expect(entry.outcome.name, v['outcome']);
        expect(entry.acknowledged, v['acknowledged'] == true);
      }
      expect(await gate('cora'), ImportGate.waitForSignIn);
      expect(await gate('dora'), ImportGate.ambiguous);
      expect(await gate('eve'), ImportGate.clean);
    });
  });
}
