// The entries that stand for a conflict (see `sign_out_ledger_conflict_test.dart`) are made up by
// the reader, so their ids must never be one the file already uses, nor one another made-up entry
// uses, and must not depend on the order of the file: every id the file names is reserved (the
// removed conflicting ones too), the conflicts are numbered in a fixed order, and a taken id gets
// the next free variant.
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
  String outcome = 'completed',
}) => {
  'attemptId': id,
  'accountKey': account,
  'server': _origin,
  'cause': 'explicit',
  'outcome': outcome,
};

// Two entries of one id that disagree, for one account.
List<Map<String, Object?>> _conflict(String id, String account) => [
  _entry(id, account),
  _entry(id, account, outcome: 'begun'),
];

void main() {
  late Directory dir;
  late File file;

  setUp(() {
    dir = Directory.systemTemp.createTempSync('ledger-conflict-ids');
    file = File('${dir.path}/selection.json');
  });

  tearDown(() => dir.deleteSync(recursive: true));

  AccountSelection reopen() => AccountSelection(file, log: (_) {});

  void seed(
    List<Map<String, Object?>> entries, {
    Map<String, Object?> extra = const {},
  }) => file.writeAsStringSync(
    jsonEncode({'account': 'zed', 'signOutAttempts': entries, ...extra}),
  );

  Future<Map<String, SignOutAttempt>> ledger() async =>
      (await reopen().load()).signOutAttempts;

  Future<ImportGate> gate(String key) async =>
      (await reopen().read(key, hasData: true)).gate;

  Future<Set<String>> open(String key) => reopen().openEntries(key);

  // The entries made up for [account], by id.
  Future<Map<String, SignOutAttempt>> madeUp(String account) async => {
    for (final e in (await ledger()).entries)
      if (e.value.accountKey == account && e.value.cause == null)
        e.key: e.value,
  };

  // The ledger the file reads as, in both orders of its entries: it is the same.
  Future<Map<String, SignOutAttempt>> bothOrders(
    List<Map<String, Object?>> entries, {
    Map<String, Object?> extra = const {},
  }) async {
    seed(entries, extra: extra);
    final forwards = await ledger();
    seed(entries.reversed.toList(), extra: extra);
    final backwards = await ledger();
    expect(
      backwards,
      forwards,
      reason: 'the order of the file decides nothing',
    );
    return forwards;
  }

  group('a made-up id never overwrites an entry of the file', () {
    final bea = _entry('conflict-X-alex', 'bea');

    test('a real entry already named like the conflict survives, and so does the conflict', () async {
      final decoded = await bothOrders([..._conflict('X', 'alex'), bea]);

      expect(decoded['conflict-X-alex']?.accountKey, 'bea');
      expect(
        decoded['conflict-X-alex']?.outcome,
        SignOutAttemptOutcome.completed,
      );
      expect(decoded['conflict-X-alex']?.cause, SignOutCause.explicit);
      final alex = await madeUp('alex');
      expect(alex.length, 1);
      expect(alex.keys.single, isNot('conflict-X-alex'));
      expect(await gate('bea'), ImportGate.owedExplicit);
      expect(await gate('alex'), ImportGate.ambiguous);
      expect(await open('alex'), alex.keys.toSet());
    });

    test('the variant is the next free one, whichever are taken', () async {
      final decoded = await bothOrders([
        ..._conflict('X', 'alex'),
        bea,
        _entry('conflict-X-alex#2', 'cora'),
      ]);

      expect(decoded['conflict-X-alex']?.accountKey, 'bea');
      expect(decoded['conflict-X-alex#2']?.accountKey, 'cora');
      expect((await madeUp('alex')).keys, ['conflict-X-alex#3']);
    });

    test('a removed conflicting id is reserved too', () async {
      // The conflict of X for alex, and a conflict of `conflict-X-alex` for bea: the second one's
      // entries are removed, and what stands for the first must not take their id either.
      final decoded = await bothOrders([
        ..._conflict('X', 'alex'),
        ..._conflict('conflict-X-alex', 'bea'),
      ]);

      expect((await madeUp('alex')).length, 1);
      expect((await madeUp('bea')).length, 1);
      expect(decoded.length, 2, reason: 'one made-up entry for each conflict');
      expect(await gate('alex'), ImportGate.ambiguous);
      expect(await gate('bea'), ImportGate.ambiguous);
    });
  });

  group('the order of the ids is the same whatever the file says', () {
    test(
      'a removed conflicting id that sorts first is still reserved',
      () async {
        // `z` for account `a` would be named `conflict-z-a`, which is the id the file gave to
        // another conflict (account bea), and which that conflict is removed from.
        final decoded = await bothOrders([
          ..._conflict('conflict-z-a', 'bea'),
          ..._conflict('z', 'a'),
        ]);

        expect(decoded.length, 2);
        expect(decoded.containsKey('conflict-z-a'), isFalse);
        expect((await madeUp('a')).length, 1);
        expect((await madeUp('bea')).length, 1);
      },
    );

    test('variants chosen for the accounts of one id do not depend on which is read first', () async {
      // A taken name makes `q` take the variant that `q#2` would have started with.
      final decoded = await bothOrders([
        _entry('p', 'q'),
        _entry('p', 'q#2'),
        _entry('conflict-p-q', 'x'),
      ]);

      expect(decoded['conflict-p-q']?.accountKey, 'x');
      expect(decoded['conflict-p-q#2']?.accountKey, 'q');
      expect(decoded['conflict-p-q#2#2']?.accountKey, 'q#2');
      expect(decoded.length, 3);
    });
  });

  group('ids that join the same way are still different entries', () {
    final entries = [..._conflict('a-b', 'c'), ..._conflict('a', 'b-c')];

    test('both are kept, with fixed ids', () async {
      final decoded = await bothOrders(entries);

      expect(decoded.length, 2);
      expect(decoded.keys.toSet(), {'conflict-a-b-c', 'conflict-a-b-c#2'});
      expect(
        decoded['conflict-a-b-c']?.accountKey,
        'b-c',
        reason: 'conflicts are numbered by id, then account, whatever the file says',
      );
      expect(decoded['conflict-a-b-c#2']?.accountKey, 'c');
      expect(await gate('c'), ImportGate.ambiguous);
      expect(await gate('b-c'), ImportGate.ambiguous);
      expect(await open('c'), {'conflict-a-b-c#2'});
      expect(await open('b-c'), {'conflict-a-b-c'});
    });

    test(
      'one id naming two accounts, and another id that joins to the same',
      () async {
        final decoded = await bothOrders([
          _entry('p', 'q-r'),
          _entry('p', 'q'),
          _entry('p-q', 'r'),
          _entry('p-q', 'r', outcome: 'begun'),
        ]);

        expect(decoded.length, 3);
        expect(decoded.values.map((a) => a.accountKey).toSet(), {
          'q-r',
          'q',
          'r',
        });
        expect(decoded.values.every((a) => a.cause == null), isTrue);
        expect(decoded.keys.toSet().length, 3);
      },
    );

    test('more than two that join the same way', () async {
      final decoded = await bothOrders([
        ..._conflict('a-b-c', 'd'),
        ..._conflict('a-b', 'c-d'),
        ..._conflict('a', 'b-c-d'),
      ]);

      expect(decoded.length, 3);
      expect(decoded.keys.toSet(), {
        'conflict-a-b-c-d',
        'conflict-a-b-c-d#2',
        'conflict-a-b-c-d#3',
      });
      expect(decoded['conflict-a-b-c-d']?.accountKey, 'b-c-d');
      expect(decoded['conflict-a-b-c-d#2']?.accountKey, 'c-d');
      expect(decoded['conflict-a-b-c-d#3']?.accountKey, 'd');
    });
  });

  // A fence is an attempt id too: the file names it, and an entry of that name would stand for it.
  // Bea's fence says `conflict-X-alex` (history no entry explains); Alex has a conflict on X.
  group('an id a fence names is taken too', () {
    final alex = _conflict('X', 'alex');
    final fenceOfBea = {
      'signOutFences': {'bea': 'conflict-X-alex'},
    };
    // The same fence, from the recovery marker only.
    final markerOfBea = {
      'signOutRecovery': {
        'accountKey': 'bea',
        'server': _origin,
        'status': 'pending',
        'attemptId': 'conflict-X-alex',
      },
    };

    for (final MapEntry(key: where, value: extra) in {
      'a stored fence': fenceOfBea,
      'the fence the recovery marker gives': markerOfBea,
    }.entries) {
      test('$where: both are kept and bea is not read as clean', () async {
        final decoded = await bothOrders(alex, extra: extra);

        expect(decoded.containsKey('conflict-X-alex'), isFalse);
        final made = await madeUp('alex');
        expect(made.length, 1);
        expect(made.keys.single, 'conflict-X-alex#2');
        expect(await gate('alex'), ImportGate.ambiguous);
        expect(await gate('bea'), ImportGate.ambiguous);
        expect(await open('bea'), {'conflict-X-alex'});
        expect(await open('alex'), {'conflict-X-alex#2'});
        final settled = await reopen().read('bea', hasData: false);
        expect(settled.gate, ImportGate.settle);
      });
    }

    test(
      'a fence named like the candidate and every variant is skipped',
      () async {
        final decoded = await bothOrders(
          alex,
          extra: {
            'signOutFences': {
              'bea': 'conflict-X-alex',
              'dora': 'conflict-X-alex#3',
            },
            'signOutRecovery': {
              'accountKey': 'cora',
              'server': _origin,
              'status': 'pending',
              'attemptId': 'conflict-X-alex#2',
            },
          },
        );

        expect((await madeUp('alex')).keys, ['conflict-X-alex#4']);
        expect(decoded.length, 1);
        for (final key in ['bea', 'cora', 'dora']) {
          expect(await gate(key), ImportGate.ambiguous, reason: key);
        }
      },
    );

    test('the id of a recovery marker is taken although its account has another fence', () async {
      final decoded = await bothOrders(
        alex,
        extra: {
          'signOutFences': {'bea': 'newer'},
          ...markerOfBea,
        },
      );

      expect(decoded.keys, ['conflict-X-alex#2']);
      expect(decoded['conflict-X-alex#2']?.accountKey, 'alex');
      expect(await open('bea'), {'newer'});
      expect(await open('alex'), {'conflict-X-alex#2'});
    });

    test('written back and read again, the history stays, and a cleanup resolves only the made-up entry', () async {
      seed(alex, extra: fenceOfBea);
      expect(await gate('bea'), ImportGate.ambiguous);

      await reopen().select('zed');
      await reopen().select('yan');

      expect(await gate('bea'), ImportGate.ambiguous);
      expect((await madeUp('alex')).keys, ['conflict-X-alex#2']);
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
      expect(await madeUp('alex'), isEmpty);
      expect(await gate('bea'), ImportGate.ambiguous);
      expect(await open('bea'), {'conflict-X-alex'});
    });

    test('a fence that collides with nothing leaves the plain name', () async {
      final decoded = await bothOrders(
        alex,
        extra: {
          'signOutFences': {'bea': 'unrelated-attempt'},
        },
      );

      expect(decoded.keys, ['conflict-X-alex']);
      expect(decoded['conflict-X-alex']?.accountKey, 'alex');
    });
  });

  group('written down and settled', () {
    test('written back and read again, nothing changes', () async {
      seed([..._conflict('X', 'alex'), _entry('conflict-X-alex', 'bea')]);
      final first = await ledger();

      await reopen().select('bea');
      await reopen().select('zed');

      expect(await ledger(), first);
      expect(await gate('bea'), ImportGate.owedExplicit);
      expect(await gate('alex'), ImportGate.ambiguous);
    });

    test(
      'a clean cleanup that lists the made-up entry resolves exactly that one',
      () async {
        seed([..._conflict('X', 'alex'), _entry('conflict-X-alex', 'bea')]);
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
        expect(await madeUp('alex'), isEmpty);
        final bea = (await ledger())['conflict-X-alex'];
        expect(
          bea?.accountKey,
          'bea',
          reason: 'her entry is not the one resolved',
        );
        expect(bea?.resolvedFor('bea'), isFalse);
        expect(await gate('bea'), ImportGate.owedExplicit);
      },
    );

    test('an acknowledgement of the made-up id leaves the real entry named like the conflict', () async {
      seed([..._conflict('X', 'alex'), _entry('conflict-X-alex', 'bea')]);
      final read = await reopen().read('alex', hasData: false);

      await reopen().acknowledge('alex', read.attemptIds);

      expect(await gate('alex'), ImportGate.clean);
      expect(await gate('bea'), ImportGate.owedExplicit);
    });
  });

  group('what stays as it was', () {
    test(
      'identical duplicates are one entry, whatever else the file says',
      () async {
        final decoded = await bothOrders([
          _entry('conflict-X-alex', 'bea'),
          _entry('conflict-X-alex', 'bea'),
          ..._conflict('X', 'alex'),
        ]);

        expect(decoded['conflict-X-alex']?.accountKey, 'bea');
        expect(decoded.length, 2);
      },
    );

    test('unrelated valid entries are decoded as they are', () async {
      final decoded = await bothOrders([
        _entry('A', 'cora', outcome: 'begun'),
        ..._conflict('X', 'alex'),
        _entry('B', 'dora'),
      ]);

      expect(decoded['A']?.outcome, SignOutAttemptOutcome.begun);
      expect(decoded['B']?.outcome, SignOutAttemptOutcome.completed);
      expect(await gate('dora'), ImportGate.owedExplicit);
      expect(await gate('cora'), ImportGate.ambiguous);
      expect(await gate('alex'), ImportGate.ambiguous);
    });
  });
}
