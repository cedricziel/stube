// What the sign-out attempt ledger must not lose or invent (photos-share-import, sign-out attempt
// ledger): history an older file only hints at, a late write of an attempt the ledger has already
// settled, and the release a genuine sign-in owes to the authentication failures it followed.
//
// Real selection file in a temp folder. The attempt ids are made to sort OPPOSITE to their
// creation order (the file lists them by id), the file is read again from disk between steps, and
// nothing here sleeps or waits on a clock.

import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:photos/account_selection.dart';
import 'package:photos/sign_out_ledger.dart';

const _origin = 'https://home.example.org';

void main() {
  late Directory dir;
  late File file;
  late int made;
  late bool failWrites;

  String descending() => String.fromCharCode(0x7a - made++); // z, y, x, ...

  // A store that has just read the file: a restart between two steps.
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
    dir = Directory.systemTemp.createTempSync('ledger-history');
    file = File('${dir.path}/selection.json');
    made = 0;
    failWrites = false;
  });

  tearDown(() => dir.deleteSync(recursive: true));

  Map<String, Object?> stored() =>
      jsonDecode(file.readAsStringSync()) as Map<String, Object?>;

  Future<ImportGate> gate(String key, {bool data = true}) async =>
      (await reopen().read(key, hasData: data)).gate;

  Future<Set<String>> open(String key) => reopen().openEntries(key);

  Future<Map<String, SignOutAttempt>> ledger() async =>
      (await reopen().load()).signOutAttempts;

  Future<SignOutRecoveryAttempt> begin(
    String key, {
    SignOutCause cause = SignOutCause.explicit,
  }) => reopen().beginSignOut(key, _origin, cause: cause);

  Future<SignOutRecoveryAttempt> explicit(String key) async {
    final a = await begin(key);
    await reopen().updateSignOutStatus(a, SignOutRecoveryStatus.completed);
    return a;
  }

  Future<SignOutRecoveryAttempt> authFailure(String key) async {
    final a = await begin(key, cause: SignOutCause.authFailure);
    await reopen().updateSignOutStatus(a, SignOutRecoveryStatus.completed);
    return a;
  }

  // A file of an older build: a fence for alex, and no ledger entry behind it.
  void legacyFence() => file.writeAsStringSync(
    jsonEncode({
      'account': 'alex',
      'signOutFences': {'alex': 'old-attempt'},
    }),
  );

  group('history an older file only hints at survives a new attempt', () {
    test(
      'a rolled-back attempt leaves the unknown history: ambiguous with data',
      () async {
        legacyFence();
        expect(await gate('alex'), ImportGate.ambiguous);

        final later = await begin('alex');
        expect(await gate('alex'), ImportGate.ambiguous);
        expect(await reopen().rollbackSignOut(later), isTrue);

        expect(
          await gate('alex'),
          ImportGate.ambiguous,
          reason: 'the older fence was overwritten by the new attempt: its evidence must be kept',
        );
      },
    );

    test(
      'an authentication failure released by a genuine sign-in leaves it too',
      () async {
        legacyFence();

        await authFailure('alex');
        expect(await gate('alex'), ImportGate.ambiguous);
        await reopen().selectAfterSignIn('alex');

        expect(await gate('alex'), ImportGate.ambiguous);
        expect(await open('alex'), contains('old-attempt'));
      },
    );

    test('reloading from disk changes nothing, and the new attempt itself is still there', () async {
      legacyFence();
      final later = await begin('alex');

      expect(await open('alex'), {'old-attempt', later.attemptId});
      expect(await gate('alex'), ImportGate.ambiguous);
      final entry = (await ledger())['old-attempt'];
      expect(entry, isNotNull, reason: 'written down in the ledger');
      expect(entry!.cause, isNull, reason: 'it is history of unknown cause');
      expect(entry.accountKey, 'alex');
      expect(entry.resolvedFor('alex'), isFalse);
    });

    test('with no import data the same history is settled and nobody is locked out', () async {
      legacyFence();
      final later = await begin('alex');
      expect(await reopen().rollbackSignOut(later), isTrue);

      final read = await reopen().read('alex', hasData: false);
      expect(read.gate, ImportGate.settle);
      await reopen().acknowledge('alex', read.attemptIds);

      expect(await gate('alex', data: false), ImportGate.clean);
      expect(await gate('alex', data: true), ImportGate.clean);
    });

    test('an attempt of another account does not take it', () async {
      legacyFence();
      final other = await begin('bea');
      expect(await reopen().rollbackSignOut(other), isTrue);

      expect(await gate('alex'), ImportGate.ambiguous);
      expect(await gate('bea'), ImportGate.clean);
    });

    test('it stays one entry however many attempts follow', () async {
      legacyFence();
      for (var i = 0; i < 4; i++) {
        final later = await begin('alex');
        expect(await reopen().rollbackSignOut(later), isTrue);
      }

      expect(await gate('alex'), ImportGate.ambiguous);
      expect(
        (stored()['signOutAttempts']! as List).length,
        lessThanOrEqualTo(2),
        reason: 'the older history and the latest attempt, nothing else',
      );
      expect(await open('alex'), {'old-attempt'});
    });

    test(
      'an explicit cleanup that finishes clean settles it with everything else',
      () async {
        legacyFence();
        final later = await begin('alex');
        final reader = reopen();
        final covered = await reader.openEntries('alex');
        await reader.updateSignOutStatus(
          later,
          SignOutRecoveryStatus.completed,
          importCleaned: true,
          covered: covered,
        );

        expect(await gate('alex'), ImportGate.clean);
      },
    );
  });

  group('a late write of a settled attempt changes nothing', () {
    // A is settled and no longer in the ledger once a newer attempt B of the account exists.
    Future<(SignOutRecoveryAttempt, SignOutRecoveryAttempt)> settledThenNewer({
      required bool byCleanup,
    }) async {
      final a = await begin('alex');
      if (byCleanup) {
        final reader = reopen();
        await reader.updateSignOutStatus(
          a,
          SignOutRecoveryStatus.completed,
          importCleaned: true,
          covered: await reader.openEntries('alex'),
        );
      } else {
        await reopen().updateSignOutStatus(a, SignOutRecoveryStatus.completed);
        await reopen().acknowledge('alex', {a.attemptId});
      }
      final b = await begin('alex');
      expect((await ledger()).containsKey(a.attemptId), isFalse);
      return (a, b);
    }

    for (final byCleanup in [true, false]) {
      final how = byCleanup
          ? 'acknowledged by its cleanup'
          : 'acknowledged by the gate';

      test('a late status of an attempt $how does not bring it back', () async {
        final (a, b) = await settledThenNewer(byCleanup: byCleanup);
        final before = stored();

        final updated = await reopen().updateSignOutStatus(
          a,
          SignOutRecoveryStatus.completed,
        );

        expect(updated, isFalse, reason: 'B owns the marker');
        expect((await ledger()).containsKey(a.attemptId), isFalse);
        expect(await open('alex'), {b.attemptId});
        expect(
          await gate('alex'),
          ImportGate.ambiguous,
          reason: 'only B is open, and it has not ended',
        );
        expect(stored(), before, reason: 'nothing at all was written');
      });

      test(
        'a late rollback of an attempt $how does not bring it back',
        () async {
          final (a, b) = await settledThenNewer(byCleanup: byCleanup);
          final before = stored();

          final restored = await reopen().rollbackSignOut(a);

          expect(restored, isFalse);
          expect((await ledger()).containsKey(a.attemptId), isFalse);
          expect(await open('alex'), {b.attemptId});
          expect(stored(), before);
        },
      );
    }

    test(
      'a late status that carries a cleanup resolves nothing either',
      () async {
        final (a, b) = await settledThenNewer(byCleanup: true);

        await reopen().updateSignOutStatus(
          a,
          SignOutRecoveryStatus.completed,
          importCleaned: true,
          covered: {b.attemptId},
        );

        expect(await open('alex'), {
          b.attemptId,
        }, reason: 'B was not covered by anything that ran');
        expect((await ledger()).containsKey(a.attemptId), isFalse);
      },
    );

    test(
      'an outstanding entry is still updated, whoever began after it',
      () async {
        final a = await begin('alex');
        final b = await begin('alex');

        expect(
          await reopen().updateSignOutStatus(
            a,
            SignOutRecoveryStatus.completed,
          ),
          isFalse,
          reason: 'B owns the marker',
        );

        final entry = (await ledger())[a.attemptId];
        expect(entry?.outcome, SignOutAttemptOutcome.completed);
        expect(await gate('alex'), ImportGate.owedExplicit);
        expect(
          (await ledger())[b.attemptId]?.outcome,
          SignOutAttemptOutcome.begun,
        );
      },
    );

    test('a rollback of an outstanding entry still rolls it back, whoever began after it', () async {
      final a = await begin('alex');
      final b = await begin('alex');
      expect(await open('alex'), {a.attemptId, b.attemptId});

      await reopen().rollbackSignOut(a);

      expect(await open('alex'), {
        b.attemptId,
      }, reason: 'nothing is owed for A any more');
      expect(
        (await ledger())[b.attemptId]?.outcome,
        SignOutAttemptOutcome.begun,
      );
    });

    test('an attempt an older file kept no entry for is still updated while the fence points at it', () async {
      final a = await begin('alex');
      // The file as an older build left it: the fence and the marker, and no ledger.
      final text = stored()..remove('signOutAttempts');
      file.writeAsStringSync(jsonEncode(text));
      expect(await open('alex'), {
        a.attemptId,
      }, reason: 'history, of unknown cause');

      expect(
        await reopen().updateSignOutStatus(a, SignOutRecoveryStatus.completed),
        isTrue,
      );

      final entry = (await ledger())[a.attemptId];
      expect(entry?.outcome, SignOutAttemptOutcome.completed);
      expect(await gate('alex'), ImportGate.owedExplicit);
    });

    test('the latest attempt is updated and rolled back as before', () async {
      final a = await begin('alex');
      expect(
        await reopen().updateSignOutStatus(a, SignOutRecoveryStatus.completed),
        isTrue,
      );
      expect(
        (await ledger())[a.attemptId]?.outcome,
        SignOutAttemptOutcome.completed,
      );

      final b = await begin('alex');
      expect(await reopen().rollbackSignOut(b), isTrue);
      expect(await gate('alex'), ImportGate.owedExplicit);
    });
  });

  group('a release that could not be saved carries the failures it observed', () {
    // The sign-in that follows `failure` could not be written. Every later save of the file takes
    // the release over, once.
    Future<AccountSelection> failedSignIn() async {
      final recovering = reopen(failing: true);
      await recovering.load();
      failWrites = true;
      await expectLater(
        recovering.selectAfterSignIn('alex'),
        throwsA(isA<SelectionWriteException>()),
      );
      failWrites = false;
      return recovering;
    }

    test('a failed save is retried by the next save, and the failure is released on disk', () async {
      final failure = await authFailure('alex');
      expect(await gate('alex'), ImportGate.waitForSignIn);

      final recovering = await failedSignIn();
      expect(
        await gate('alex'),
        ImportGate.waitForSignIn,
        reason: 'nothing was written',
      );
      await recovering.select('bea');

      expect(await gate('alex'), ImportGate.clean);
      expect(await open('alex'), isNot(contains(failure.attemptId)));
      expect((await reopen().load()).authenticatedAccounts, {'alex'});
    });

    test('explicit debt stays owed', () async {
      final debt = await explicit('alex');
      final failure = await authFailure('alex');

      final recovering = await failedSignIn();
      await recovering.select('bea');

      expect(await open('alex'), {debt.attemptId});
      expect(await open('alex'), isNot(contains(failure.attemptId)));
      expect(await gate('alex'), ImportGate.owedExplicit);
    });

    test(
      'a failure of the account that appeared after the observation stays',
      () async {
        final observed = await authFailure('alex');
        final debt = await explicit('alex');
        final recovering = await failedSignIn();

        // A newer authentication failure, written by someone else after the observation.
        final text = stored();
        final entries = [...(text['signOutAttempts']! as List)];
        entries.add({
          'attemptId': 'newer-failure',
          'accountKey': 'alex',
          'server': _origin,
          'cause': 'authFailure',
          'outcome': 'completed',
        });
        text['signOutAttempts'] = entries;
        text['signOutFences'] = {'alex': 'newer-failure'};
        file.writeAsStringSync(jsonEncode(text));

        await recovering.select('bea');

        expect(await open('alex'), {debt.attemptId, 'newer-failure'});
        expect(await open('alex'), isNot(contains(observed.attemptId)));
      },
    );

    test('another account is untouched', () async {
      await authFailure('alex');
      final other = await authFailure('bea');

      final recovering = await failedSignIn();
      await recovering.select('cora');

      expect(await open('bea'), {other.attemptId});
      expect(await gate('bea'), ImportGate.waitForSignIn);
      expect(await gate('alex'), ImportGate.clean);
    });

    test('a read that failed is retried the same way', () async {
      await authFailure('alex');
      var failReads = false;
      final recovering = AccountSelection(
        file,
        log: (_) {},
        newAttemptId: descending,
        readFile: (f) async {
          if (failReads) {
            throw const FileSystemException('temporary read failure');
          }
          return f.readAsString();
        },
      );
      await recovering.load();
      failReads = true;
      await expectLater(
        recovering.selectAfterSignIn('alex'),
        throwsA(isA<SelectionUnavailable>()),
      );
      failReads = false;

      await recovering.select('bea');

      expect(await gate('alex'), ImportGate.clean);
    });

    // Every path that takes the release over writes the ledger the release produced, not the
    // ledger it read before.
    final paths =
        <
          String,
          Future<void> Function(AccountSelection, SignOutRecoveryAttempt)
        >{
          'a rollback': (store, other) async {
            await store.rollbackSignOut(other);
          },
          'a status update': (store, other) async {
            await store.updateSignOutStatus(
              other,
              SignOutRecoveryStatus.completed,
            );
          },
          'a recorded revocation': (store, other) async {
            await store.recordRevokedSignOut(other);
          },
          'a new attempt of another account': (store, _) async {
            await store.beginSignOut('cora', _origin);
          },
        };
    for (final MapEntry(key: name, value: run) in paths.entries) {
      test('$name takes it over and keeps the effective ledger', () async {
        final failure = await authFailure('alex');
        final other = await begin('bea');
        final recovering = await failedSignIn();

        await run(recovering, other);

        expect(
          await open('alex'),
          isNot(contains(failure.attemptId)),
          reason: 'released, and not written back from the ledger read before',
        );
        expect(await gate('alex'), ImportGate.clean);
        expect((await ledger()).containsKey(other.attemptId), isTrue);
      });
    }

    // A new attempt of the SAME account takes the release over too. It releases the failures the
    // sign-in observed, by their ids and no others, and it still blocks: it does not adopt the
    // account, nor lift its suppression, whatever the sign-in did.
    for (final cause in SignOutCause.values) {
      group('a new ${cause.name} attempt of the same account', () {
        Future<void> injectNewerFailure() async {
          final text = stored();
          text['signOutAttempts'] = [
            ...(text['signOutAttempts']! as List),
            {
              'attemptId': 'newer-failure',
              'accountKey': 'alex',
              'server': _origin,
              'cause': 'authFailure',
              'outcome': 'completed',
            },
          ];
          file.writeAsStringSync(jsonEncode(text));
        }

        test(
          'releases the observed failure and keeps what it did not observe',
          () async {
            final observed = await authFailure('alex');
            final debt = await explicit('alex');
            final other = await authFailure('bea');
            final recovering = await failedSignIn();
            await injectNewerFailure();

            final later = await recovering.beginSignOut(
              'alex',
              _origin,
              cause: cause,
            );

            expect(await open('alex'), {
              debt.attemptId,
              'newer-failure',
              later.attemptId,
            }, reason: 'only the observed failure was released');
            expect(await open('alex'), isNot(contains(observed.attemptId)));
            expect(await open('bea'), {
              other.attemptId,
            }, reason: 'another account is untouched');
          },
        );

        test(
          'the release is not lost when the new attempt is the only thing left',
          () async {
            final observed = await authFailure('alex');
            final recovering = await failedSignIn();

            final later = await recovering.beginSignOut(
              'alex',
              _origin,
              cause: cause,
            );

            expect(await open('alex'), {later.attemptId});
            expect(await open('alex'), isNot(contains(observed.attemptId)));
            expect(
              await gate('alex'),
              isNot(ImportGate.clean),
              reason: 'the new attempt blocks',
            );
          },
        );

        test('does not adopt the account or lift its suppression', () async {
          final observed = await authFailure('alex');
          await reopen().recordRevokedSignOut(observed);
          final before = await reopen().load();
          expect(before.suppressedAccounts, {'alex'});
          final recovering = await failedSignIn();

          await recovering.beginSignOut('alex', _origin, cause: cause);

          final after = await reopen().load();
          expect(after.suppressedAccounts, {'alex'});
          expect(after.authenticatedAccounts, isNot(contains('alex')));
          expect(after.revokedAccounts, before.revokedAccounts);
          expect(await open('alex'), isNot(contains(observed.attemptId)));
        });

        for (final debt in [
          'no other debt',
          'explicit debt',
          'a newer failure',
        ]) {
          test('rolled back after a reload: $debt', () async {
            final observed = await authFailure('alex');
            late final SignOutRecoveryAttempt owed;
            if (debt == 'explicit debt') owed = await explicit('alex');
            final recovering = await failedSignIn();
            if (debt == 'a newer failure') await injectNewerFailure();
            final later = await recovering.beginSignOut(
              'alex',
              _origin,
              cause: cause,
            );

            expect(await reopen().rollbackSignOut(later), isTrue);

            final expected = switch (debt) {
              'explicit debt' => ImportGate.owedExplicit,
              'a newer failure' => ImportGate.waitForSignIn,
              _ => ImportGate.clean,
            };
            expect(await gate('alex'), expected);
            expect(await open('alex'), isNot(contains(observed.attemptId)));
            expect(await open('alex'), switch (debt) {
              'explicit debt' => {owed.attemptId},
              'a newer failure' => {'newer-failure'},
              _ => <String>{},
            });
          });
        }
      });
    }
  });
}
