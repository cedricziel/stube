import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:photos/account_selection.dart';
import 'package:photos/sign_out_ledger.dart';

const _origin = 'https://new.example.org';
const _sentinel = 'SENTINEL /data/user/0/secret.json';

void main() {
  late Directory dir;
  late File file;
  late List<String> logged;
  late AccountSelection store;

  setUp(() async {
    dir = await Directory.systemTemp.createTemp('stube-selection');
    file = File('${dir.path}/selection.json');
    logged = [];
    store = AccountSelection(file, log: logged.add);
  });
  tearDown(() => dir.delete(recursive: true));

  Map<String, Object?> stored() =>
      jsonDecode(file.readAsStringSync()) as Map<String, Object?>;

  void seed({Object? account, Object? pending}) => file.writeAsStringSync(
    jsonEncode({'account': account, 'pendingServer': pending}),
  );

  List<String> temps() => [
    for (final e in dir.listSync(recursive: true))
      if (e.path.endsWith('.tmp')) e.path,
  ];

  group('reading', () {
    test('a_missing_file_is_nothing_chosen_and_says_nothing', () async {
      expect(await store.load(), Selection.none);
      expect(logged, isEmpty);
      expect(file.existsSync(), isFalse, reason: 'reading never creates it');
    });

    test('a_valid_file_is_read_as_it_is', () async {
      seed(account: 'k', pending: _origin);

      expect(
        await store.load(),
        const Selection(account: 'k', pendingServer: _origin),
      );
      expect(logged, isEmpty);
    });

    test(
      'a_blank_account_reads_as_none_and_keeps_the_pending_server',
      () async {
        for (final blank in ['', '  ']) {
          seed(account: blank, pending: _origin);
          expect(
            await store.load(),
            const Selection(pendingServer: _origin),
            reason: 'blank "$blank"',
          );
        }
        expect(logged, ['selection_account_invalid']);
      },
    );

    test(
      'a_pending_server_that_is_not_a_canonical_origin_reads_as_none',
      () async {
        for (final bad in <Object>[
          '',
          'nonsense',
          'ftp://new.example.org',
          'https://new.example.org/',
          'https://new.example.org/path',
          'https://new.example.org?q=1',
          'https://new.example.org#x',
          'HTTPS://New.example.org',
          'https://new.example.org:443',
          3,
        ]) {
          seed(account: 'k', pending: bad);
          expect(
            await store.load(),
            const Selection(account: 'k'),
            reason: 'pending $bad',
          );
        }
        expect(logged, ['selection_pending_invalid']);
      },
    );

    test(
      'a_file_that_is_not_an_object_reads_as_nothing_and_is_logged_once',
      () async {
        for (final body in ['not json', 'null', '[]', '"text"', '3']) {
          file.writeAsStringSync(body);
          expect(await store.load(), Selection.none, reason: body);
        }
        expect(logged, ['selection_invalid']);
        expect(file.readAsStringSync(), '3', reason: 'reading never rewrites');
      },
    );

    test('a_wrongly_typed_account_reads_as_none_for_that_field', () async {
      seed(account: 3, pending: _origin);

      expect(await store.load(), const Selection(pendingServer: _origin));
      expect(logged, ['selection_account_invalid']);
    });

    test(
      'a_mixed_suppression_list_keeps_valid_keys_and_logs_invalid_items',
      () async {
        file.writeAsStringSync(
          jsonEncode({
            'account': 'current',
            'pendingServer': null,
            'suppressedAccounts': ['alex', '', 7, null, 'bea'],
          }),
        );

        final selection = await store.load();
        await store.load();

        expect(selection.suppressedAccounts, {'alex', 'bea'});
        expect(logged, ['selection_suppressed_invalid']);
      },
    );

    test(
      'a_missing_or_unknown_recovery_status_keeps_an_interrupted_chooser',
      () async {
        for (final status in [null, 'newFutureStatus']) {
          file.writeAsStringSync(
            jsonEncode({
              'account': 'alex',
              'pendingServer': _origin,
              'signOutRecovery': {
                'accountKey': 'alex',
                'server': 'https://home.example.org',
                ...?(status == null ? null : {'status': status}),
              },
            }),
          );

          final selection = await store.load();

          expect(selection.signOutRecovery, isNotNull);
          expect(selection.signOutRecovery!.accountKey, 'alex');
          expect(selection.signOutRecovery!.server, 'https://home.example.org');
          expect(
            selection.signOutRecovery!.status,
            SignOutRecoveryStatus.interrupted,
          );
        }
        expect(logged, ['selection_sign_out_status_invalid']);
      },
    );

    test(
      'an_unreadable_file_reads_as_nothing_with_a_code_and_no_path',
      () async {
        Directory('${file.path}/inner').createSync(recursive: true);

        expect(await store.load(), Selection.none);
        expect(logged, ['selection_unreadable']);
        expect(logged.join(), isNot(contains(dir.path)));
      },
    );

    test('an_unusable_selection_is_logged_once_per_code', () {
      store
        ..noteUnusable('selection_account_unknown')
        ..noteUnusable('selection_account_unknown')
        ..noteUnusable('selection_pending_unknown');

      expect(logged, [
        'selection_account_unknown',
        'selection_pending_unknown',
      ]);
    });
  });

  group('changing', () {
    test('select_writes_the_account_and_no_pending_server', () async {
      await store.select('key-1');

      expect(stored(), {'account': 'key-1', 'pendingServer': null});
      expect(store.current, const Selection(account: 'key-1'));
      expect(temps(), isEmpty);
      expect(
        await AccountSelection(file, log: logged.add).load(),
        const Selection(account: 'key-1'),
      );
    });

    test('select_ends_a_pending_server', () async {
      seed(account: 'old', pending: _origin);

      await store.select('key-2');

      expect(stored(), {'account': 'key-2', 'pendingServer': null});
    });

    test(
      'sign_out_recovery_round_trips_without_changing_old_selection_files',
      () async {
        seed(account: 'current', pending: _origin);

        await store.beginSignOut('current', 'https://home.example.org');

        final recovery = store.current.signOutRecovery!;
        expect(recovery.accountKey, 'current');
        expect(recovery.server, 'https://home.example.org');
        expect(recovery.status, SignOutRecoveryStatus.pending);
        expect(stored()['account'], 'current');
        expect(stored()['pendingServer'], _origin);
        final reopened = await AccountSelection(file, log: logged.add).load();
        expect(reopened, store.current);
        expect(logged, isEmpty);
      },
    );

    test('explicit_select_consumes_sign_out_recovery', () async {
      final attempt = await store.beginSignOut(
        'current',
        'https://home.example.org',
      );
      await store.updateSignOutStatus(attempt, SignOutRecoveryStatus.completed);

      await store.select('chosen');

      expect(
        store.current,
        Selection(
          account: 'chosen',
          signOutFences: {'current': attempt.marker.attemptId!},
          signOutAttempts: _ledger(attempt, SignOutAttemptOutcome.completed),
        ),
      );
      expect(stored(), {
        'account': 'chosen',
        'pendingServer': null,
        'signOutFences': {'current': attempt.marker.attemptId},
        'signOutAttempts': [
          _ledger(
            attempt,
            SignOutAttemptOutcome.completed,
          ).values.single.toJson(),
        ],
      });
    });

    test('same_key_replacement_intent_supersedes_stale_rollback', () async {
      final oldStore = AccountSelection(file, log: logged.add);
      final oldAttempt = await oldStore.beginSignOut(
        'same-account',
        'https://home.example.org',
      );
      final replacement = AccountSelection(file, log: logged.add);
      final newAttempt = await replacement.beginSignOut(
        'same-account',
        'https://home.example.org',
      );

      expect(newAttempt.marker.attemptId, isNot(oldAttempt.marker.attemptId));
      expect(await oldStore.rollbackSignOut(oldAttempt), isFalse);
      expect(
        (await AccountSelection(file, log: logged.add).load()).signOutRecovery,
        newAttempt.marker,
      );
    });

    test(
      'rollback_does_not_restore_a_prior_marker_released_by_reauthentication',
      () async {
        seed(account: 'alex');
        final prior = await store.beginSignOut(
          'alex',
          'https://home.example.org',
        );
        await store.recordRevokedSignOut(prior);

        final beaStore = AccountSelection(file, log: logged.add);
        await beaStore.load();
        var failWrites = true;
        final alexSignIn = AccountSelection(
          file,
          log: logged.add,
          writeFile: (target, contents) async {
            if (failWrites) throw const SelectionWriteException();
            await target.writeAsString(contents);
          },
        );
        await alexSignIn.load();
        await expectLater(
          alexSignIn.selectAfterSignIn('alex'),
          throwsA(isA<SelectionWriteException>()),
        );
        await expectLater(
          alexSignIn.select('bea'),
          throwsA(isA<SelectionWriteException>()),
        );
        expect(
          (await AccountSelection(file, log: logged.add).load()).account,
          'alex',
        );

        failWrites = false;
        final beaAttempt = await beaStore.beginSignOut(
          'bea',
          'https://bea.example.org',
        );
        expect(await beaStore.rollbackSignOut(beaAttempt), isTrue);
        final relaunched = await AccountSelection(file, log: logged.add).load();
        expect(relaunched.signOutRecovery, isNull);
        expect(relaunched.suppressedAccounts, isEmpty);
        expect(relaunched.revokedAccounts, isEmpty);
        expect(relaunched.authenticatedAccounts, {'alex'});
      },
    );

    test(
      'same_store_sign_in_after_safe_rollback_uses_the_restored_marker',
      () async {
        seed(account: 'alex');
        final initial = await store.beginSignOut(
          'alex',
          'https://home.example.org',
        );
        await store.recordRevokedSignOut(initial);

        final sameStore = AccountSelection(file, log: logged.add);
        await sameStore.load();
        final retry = await sameStore.beginSignOut(
          'alex',
          'https://home.example.org',
        );
        expect(await sameStore.rollbackSignOut(retry), isTrue);
        // No load here: rollback's completed write must refresh this store's read authority.
        await sameStore.selectAfterSignIn('alex');

        final relaunched = await AccountSelection(file, log: logged.add).load();
        expect(relaunched.account, 'alex');
        expect(relaunched.signOutRecovery, isNull);
        expect(relaunched.suppressedAccounts, isEmpty);
        expect(relaunched.revokedAccounts, isEmpty);
        expect(relaunched.authenticatedAccounts, {'alex'});
      },
    );

    test('only_a_sign_in_selection_releases_a_revoked_account', () async {
      final attempt = await store.beginSignOut(
        'revoked',
        'https://home.example.org',
      );
      expect(await store.recordRevokedSignOut(attempt), isTrue);

      await store.select('another');

      expect(stored()['account'], 'another');
      expect(stored()['signOutRecovery'], isNull);
      expect(stored()['suppressedAccounts'], ['revoked']);
      expect(
        await AccountSelection(file, log: logged.add).load(),
        Selection(
          account: 'another',
          suppressedAccounts: {'revoked'},
          revokedAccounts: {'revoked'},
          signOutFences: {'revoked': attempt.marker.attemptId!},
          signOutAttempts: _ledger(attempt, SignOutAttemptOutcome.partial),
        ),
      );

      await store.selectAfterSignIn('revoked');

      expect(stored()['account'], 'revoked');
      expect(stored().containsKey('suppressedAccounts'), isFalse);
      expect(stored()['authenticatedAccounts'], ['revoked']);
      expect(stored().containsKey('revokedAccounts'), isFalse);
      expect(
        await AccountSelection(file, log: logged.add).load(),
        Selection(
          account: 'revoked',
          authenticatedAccounts: {'revoked'},
          signOutFences: {'revoked': attempt.marker.attemptId!},
          signOutAttempts: _ledger(attempt, SignOutAttemptOutcome.partial),
        ),
      );
    });

    test('late_revocation_preserves_newer_attempt_and_rollback_restores_truthful_prior_marker', () async {
      seed(account: 'bea', pending: _origin);
      final oldStore = AccountSelection(file, log: logged.add);
      final beaAttempt = await oldStore.beginSignOut(
        'bea',
        'https://home.example.org',
      );
      final replacement = AccountSelection(file, log: logged.add);
      final alexAttempt = await replacement.beginSignOut(
        'alex',
        'https://other.example.org',
      );

      expect(await oldStore.recordRevokedSignOut(beaAttempt), isTrue);
      final inFlight = await AccountSelection(file, log: logged.add).load();
      expect(inFlight.account, 'bea');
      expect(inFlight.pendingServer, _origin);
      expect(inFlight.signOutRecovery, alexAttempt.marker);
      expect(inFlight.suppressedAccounts, {'bea'});
      expect(inFlight.revokedAccounts, {'bea'});

      expect(await replacement.rollbackSignOut(alexAttempt), isTrue);
      final relaunched = await AccountSelection(file, log: logged.add).load();
      expect(relaunched.account, 'bea');
      expect(relaunched.pendingServer, _origin);
      expect(relaunched.signOutRecovery!.accountKey, 'bea');
      expect(
        relaunched.signOutRecovery!.status,
        SignOutRecoveryStatus.revokedSecret,
      );
      expect(
        relaunched.signOutRecovery!.attemptId,
        beaAttempt.marker.attemptId,
      );
      expect(relaunched.suppressedAccounts, {'bea'});
      expect(relaunched.revokedAccounts, {'bea'});
    });

    test(
      'two_successful_sign_ins_keep_the_exemption_for_a_late_revocation',
      () async {
        seed(account: 'bea');
        final oldStore = AccountSelection(file, log: logged.add);
        final beaAttempt = await oldStore.beginSignOut(
          'bea',
          'https://home.example.org',
        );
        final replacement = AccountSelection(file, log: logged.add);
        await replacement.load();
        await replacement.selectAfterSignIn('bea');
        await replacement.selectAfterSignIn('bea');

        expect(await oldStore.recordRevokedSignOut(beaAttempt), isFalse);
        final current = await AccountSelection(file, log: logged.add).load();
        expect(current.account, 'bea');
        expect(current.signOutRecovery, isNull);
        expect(current.suppressedAccounts, isEmpty);
        expect(current.revokedAccounts, isEmpty);
        expect(current.authenticatedAccounts, {'bea'});

        final newerAttempt = await replacement.beginSignOut(
          'bea',
          'https://home.example.org',
        );
        expect(
          newerAttempt.marker.attemptId,
          isNot(beaAttempt.marker.attemptId),
        );
        expect(await replacement.recordRevokedSignOut(newerAttempt), isTrue);
        final signedOut = await AccountSelection(file, log: logged.add).load();
        expect(
          signedOut.signOutRecovery?.attemptId,
          newerAttempt.marker.attemptId,
        );
        expect(signedOut.suppressedAccounts, {'bea'});
        expect(signedOut.authenticatedAccounts, isEmpty);
      },
    );

    test('a_repeated_revocation_reports_existing_suppression', () async {
      final attempt = await store.beginSignOut(
        'alex',
        'https://home.example.org',
      );
      expect(await store.recordRevokedSignOut(attempt), isTrue);
      await store.select('bea');

      expect(await store.recordRevokedSignOut(attempt), isTrue);
      final current = await AccountSelection(file, log: logged.add).load();
      expect(current.account, 'bea');
      expect(current.suppressedAccounts, {'alex'});
      expect(current.signOutRecovery, isNull);
    });

    test(
      'a_failed_authentication_write_releases_suppression_on_the_next_save',
      () async {
        final attempt = await store.beginSignOut(
          'alex',
          'https://home.example.org',
        );
        await store.recordRevokedSignOut(attempt);
        var failWrites = true;
        final recovering = AccountSelection(
          file,
          log: logged.add,
          writeFile: (target, contents) async {
            if (failWrites) throw const SelectionWriteException();
            await target.writeAsString(contents);
          },
        );
        await recovering.load();

        await expectLater(
          recovering.selectAfterSignIn('alex'),
          throwsA(isA<SelectionWriteException>()),
        );
        failWrites = false;
        await recovering.select('bea');

        final selected = await AccountSelection(file, log: logged.add).load();
        expect(selected.account, 'bea');
        expect(selected.suppressedAccounts, isEmpty);
        expect(selected.authenticatedAccounts, {'alex'});
        expect(selected.revokedAccounts, isEmpty);

        final nextAttempt = await recovering.beginSignOut(
          'alex',
          'https://home.example.org',
        );
        expect(stored().containsKey('authenticatedAccounts'), isFalse);
        await recovering.recordRevokedSignOut(nextAttempt);
        final signedOut = await AccountSelection(file, log: logged.add).load();
        expect(signedOut.suppressedAccounts, {'alex'});
        expect(signedOut.authenticatedAccounts, isEmpty);
      },
    );

    test('a_sign_in_after_transient_read_failure_releases_only_the_last_read_attempt', () async {
      final attempt = await store.beginSignOut(
        'alex',
        'https://home.example.org',
      );
      var failReads = false;
      final alexSignIn = AccountSelection(
        file,
        log: logged.add,
        readFile: (target) async {
          if (failReads) {
            throw const FileSystemException('temporary read failure');
          }
          return target.readAsString();
        },
      );
      await alexSignIn.load();
      final beforeReadFailure = file.readAsStringSync();
      failReads = true;
      await expectLater(
        alexSignIn.selectAfterSignIn('alex'),
        throwsA(isA<SelectionUnavailable>()),
      );
      expect(file.readAsStringSync(), beforeReadFailure);

      failReads = false;
      expect(await store.recordRevokedSignOut(attempt), isFalse);
      final relaunched = await AccountSelection(file, log: logged.add).load();
      expect(relaunched.signOutRecovery, isNull);
      expect(relaunched.suppressedAccounts, isEmpty);
      expect(relaunched.revokedAccounts, isEmpty);
      expect(relaunched.authenticatedAccounts, {'alex'});
    });

    test('a_new_same_key_sign_out_supersedes_adoption_after_transient_read_failure', () async {
      final oldAttempt = await store.beginSignOut(
        'alex',
        'https://home.example.org',
      );
      var failReads = false;
      final alexSignIn = AccountSelection(
        file,
        log: logged.add,
        readFile: (target) async {
          if (failReads) {
            throw const FileSystemException('temporary read failure');
          }
          return target.readAsString();
        },
      );
      await alexSignIn.load();
      failReads = true;
      await expectLater(
        alexSignIn.selectAfterSignIn('alex'),
        throwsA(isA<SelectionUnavailable>()),
      );

      failReads = false;
      final replacement = AccountSelection(file, log: logged.add);
      final newerAttempt = await replacement.beginSignOut(
        'alex',
        'https://home.example.org',
      );
      expect(newerAttempt.marker.attemptId, isNot(oldAttempt.marker.attemptId));
      final relaunched = await AccountSelection(file, log: logged.add).load();
      expect(relaunched.signOutRecovery, newerAttempt.marker);
      expect(relaunched.authenticatedAccounts, isEmpty);
    });

    test(
      'a_stale_release_cannot_clear_a_restored_chooser_with_newer_fence',
      () async {
        seed(account: 'alex');
        final initial = await store.beginSignOut(
          'alex',
          'https://home.example.org',
        );
        await store.recordRevokedSignOut(initial);

        var failReads = false;
        final afterWriteStarted = Completer<void>();
        final releaseAfterWrite = Completer<void>();
        final adoptingRoot = AccountSelection(
          file,
          log: logged.add,
          afterWrite: (_, _) async {
            afterWriteStarted.complete();
            await releaseAfterWrite.future;
          },
          readFile: (target) async {
            if (failReads) {
              throw const FileSystemException('temporary read failure');
            }
            return target.readAsString();
          },
        );
        await adoptingRoot.load(); // This root observed Alex's older chooser.
        final heldWrite = adoptingRoot.followPending(_origin);
        await afterWriteStarted.future;
        // The successful SDK adoption happens now. AppRoot queues its selection save behind
        // this root's post-write observer, before another root commits a newer Alex intent.
        final adoptionSave = adoptingRoot.selectAfterSignIn('alex');

        final alexRoot = AccountSelection(file, log: logged.add);
        final newerAlex = await alexRoot.beginSignOut(
          'alex',
          'https://home.example.org',
        );

        failReads = true;
        releaseAfterWrite.complete();
        await heldWrite;
        await expectLater(adoptionSave, throwsA(isA<SelectionUnavailable>()));
        failReads = false;

        // Rollback is the first successful writer after the unreadable adoption callback.
        expect(await alexRoot.rollbackSignOut(newerAlex), isTrue);
        expect(await alexRoot.recordRevokedSignOut(newerAlex), isTrue);
        final relaunched = await AccountSelection(file, log: logged.add).load();
        expect(relaunched.signOutRecovery?.accountKey, 'alex');
        expect(relaunched.signOutRecovery?.attemptId, initial.marker.attemptId);
        expect(relaunched.suppressedAccounts, {'alex'});
        expect(relaunched.revokedAccounts, {'alex'});
        expect(relaunched.authenticatedAccounts, isEmpty);
        expect(relaunched.signOutFences['alex'], newerAlex.marker.attemptId);

        final coldSignIn = AccountSelection(file, log: logged.add);
        await coldSignIn.load();
        expect(
          coldSignIn.current.signOutRecovery?.attemptId,
          initial.marker.attemptId,
        );
        expect(
          coldSignIn.current.signOutFences['alex'],
          newerAlex.marker.attemptId,
        );
        await coldSignIn.selectAfterSignIn('alex');
        final afterFreshAuthentication = await AccountSelection(
          file,
          log: logged.add,
        ).load();
        expect(afterFreshAuthentication.signOutRecovery, isNull);
        expect(afterFreshAuthentication.suppressedAccounts, isEmpty);
        expect(afterFreshAuthentication.authenticatedAccounts, {'alex'});
        expect(
          afterFreshAuthentication.signOutFences['alex'],
          newerAlex.marker.attemptId,
        );
      },
    );

    test(
      'a_stale_release_candidate_does_not_replace_a_valid_newer_candidate',
      () async {
        seed(account: 'alex');
        final initial = await store.beginSignOut(
          'alex',
          'https://home.example.org',
        );
        await store.recordRevokedSignOut(initial);

        var failStaleReads = false;
        final staleWriteStarted = Completer<void>();
        final releaseStaleWrite = Completer<void>();
        final staleRoot = AccountSelection(
          file,
          log: logged.add,
          afterWrite: (_, _) async {
            if (!staleWriteStarted.isCompleted) {
              staleWriteStarted.complete();
              await releaseStaleWrite.future;
            }
          },
          readFile: (target) async {
            if (failStaleReads) {
              throw const FileSystemException('temporary read failure');
            }
            return target.readAsString();
          },
        );
        await staleRoot.load();
        final heldWrite = staleRoot.followPending(_origin);
        await staleWriteStarted.future;
        final staleAdoptionSave = staleRoot.selectAfterSignIn('alex');

        final alexRoot = AccountSelection(file, log: logged.add);
        final newerAlex = await alexRoot.beginSignOut(
          'alex',
          'https://home.example.org',
        );
        final beaRoot = AccountSelection(file, log: logged.add);
        final beaAttempt = await beaRoot.beginSignOut(
          'bea',
          'https://bea.example.org',
        );
        expect(await beaRoot.rollbackSignOut(beaAttempt), isTrue);

        final freshBRoot = AccountSelection(
          file,
          log: logged.add,
          writeFile: (_, _) async => throw const SelectionWriteException(),
        );
        await freshBRoot.load();
        await expectLater(
          freshBRoot.selectAfterSignIn('alex'),
          throwsA(isA<SelectionWriteException>()),
        );

        failStaleReads = true;
        releaseStaleWrite.complete();
        await heldWrite;
        await expectLater(
          staleAdoptionSave,
          throwsA(isA<SelectionUnavailable>()),
        );
        failStaleReads = false;

        final choice = AccountSelection(file, log: logged.add);
        await choice.select('bea');
        final relaunched = await AccountSelection(file, log: logged.add).load();
        expect(relaunched.account, 'bea');
        expect(relaunched.signOutRecovery, isNull);
        expect(relaunched.suppressedAccounts, isEmpty);
        expect(relaunched.revokedAccounts, isEmpty);
        expect(relaunched.authenticatedAccounts, {'alex'});
        expect(relaunched.signOutFences['alex'], newerAlex.marker.attemptId);
      },
    );

    test('a_displaced_newer_sign_out_fence_blocks_a_release_queued_after_read_failure', () async {
      seed(account: 'alex');
      final initial = await store.beginSignOut(
        'alex',
        'https://home.example.org',
      );
      await store.recordRevokedSignOut(initial);

      var failReads = false;
      final afterWriteStarted = Completer<void>();
      final releaseAfterWrite = Completer<void>();
      final readableWriteStarted = Completer<void>();
      final releaseReadableWrite = Completer<void>();
      final adoptingRoot = AccountSelection(
        file,
        log: logged.add,
        afterWrite: (_, _) async {
          afterWriteStarted.complete();
          await releaseAfterWrite.future;
        },
        readFile: (target) async {
          if (failReads) {
            throw const FileSystemException('temporary read failure');
          }
          return target.readAsString();
        },
      );
      await adoptingRoot.load(); // This root observed Alex's older chooser.
      final heldWrite = adoptingRoot.followPending(_origin);
      await afterWriteStarted.future;
      // AppRoot queues this successful adoption's selection save behind the post-write
      // observer, before another root commits a newer Alex intent.
      final adoptionSave = adoptingRoot.selectAfterSignIn('alex');
      final readableRoot = AccountSelection(
        file,
        log: logged.add,
        afterWrite: (_, _) async {
          if (!readableWriteStarted.isCompleted) {
            readableWriteStarted.complete();
            await releaseReadableWrite.future;
          }
        },
      );
      await readableRoot.load();
      final heldReadableWrite = readableRoot.followPending(_origin);
      await readableWriteStarted.future;
      final readableAdoptionSave = readableRoot.selectAfterSignIn('alex');

      final alexRoot = AccountSelection(file, log: logged.add);
      final newerAlex = await alexRoot.beginSignOut(
        'alex',
        'https://home.example.org',
      );
      final beaRoot = AccountSelection(file, log: logged.add);
      final beaAttempt = await beaRoot.beginSignOut(
        'bea',
        'https://bea.example.org',
      );
      expect(beaAttempt.previous, newerAlex.marker);
      final displaced = await AccountSelection(file, log: logged.add).load();
      expect(displaced.signOutRecovery?.accountKey, 'bea');
      expect(displaced.signOutFences['alex'], newerAlex.marker.attemptId);

      failReads = true;
      releaseAfterWrite.complete();
      releaseReadableWrite.complete();
      await heldWrite;
      await heldReadableWrite;
      await expectLater(adoptionSave, throwsA(isA<SelectionUnavailable>()));
      await readableAdoptionSave;
      failReads = false;

      final afterQueuedSave = await AccountSelection(
        file,
        log: logged.add,
      ).load();
      expect(afterQueuedSave.signOutRecovery?.accountKey, 'bea');
      expect(afterQueuedSave.suppressedAccounts, {'alex'});
      expect(afterQueuedSave.authenticatedAccounts, isEmpty);

      expect(await beaRoot.rollbackSignOut(beaAttempt), isTrue);
      expect(await alexRoot.recordRevokedSignOut(newerAlex), isTrue);
      final relaunched = await AccountSelection(file, log: logged.add).load();
      expect(relaunched.signOutRecovery?.accountKey, 'alex');
      expect(relaunched.signOutRecovery?.attemptId, newerAlex.marker.attemptId);
      expect(relaunched.suppressedAccounts, {'alex'});
      expect(relaunched.revokedAccounts, {'alex'});
      expect(relaunched.authenticatedAccounts, isEmpty);
      expect(relaunched.signOutFences['alex'], newerAlex.marker.attemptId);
    });

    test(
      'bea_rollback_is_first_writer_after_a_displaced_stale_alex_release',
      () async {
        seed(account: 'alex');
        final initial = await store.beginSignOut(
          'alex',
          'https://home.example.org',
        );
        await store.recordRevokedSignOut(initial);

        var failReads = false;
        final afterWriteStarted = Completer<void>();
        final releaseAfterWrite = Completer<void>();
        final adoptingRoot = AccountSelection(
          file,
          log: logged.add,
          afterWrite: (_, _) async {
            afterWriteStarted.complete();
            await releaseAfterWrite.future;
          },
          readFile: (target) async {
            if (failReads) {
              throw const FileSystemException('temporary read failure');
            }
            return target.readAsString();
          },
        );
        await adoptingRoot.load();
        final heldWrite = adoptingRoot.followPending(_origin);
        await afterWriteStarted.future;
        final staleAdoptionSave = adoptingRoot.selectAfterSignIn('alex');

        final alexRoot = AccountSelection(file, log: logged.add);
        final newerAlex = await alexRoot.beginSignOut(
          'alex',
          'https://home.example.org',
        );
        final beaRoot = AccountSelection(file, log: logged.add);
        final beaAttempt = await beaRoot.beginSignOut(
          'bea',
          'https://bea.example.org',
        );
        expect(beaAttempt.previous, newerAlex.marker);

        failReads = true;
        releaseAfterWrite.complete();
        await heldWrite;
        await expectLater(
          staleAdoptionSave,
          throwsA(isA<SelectionUnavailable>()),
        );
        failReads = false;

        // This is the first successful durable write after the stale release failed to read.
        expect(await beaRoot.rollbackSignOut(beaAttempt), isTrue);
        expect(await alexRoot.recordRevokedSignOut(newerAlex), isTrue);
        final relaunched = await AccountSelection(file, log: logged.add).load();
        expect(relaunched.signOutRecovery?.accountKey, 'alex');
        expect(
          relaunched.signOutRecovery?.attemptId,
          newerAlex.marker.attemptId,
        );
        expect(relaunched.suppressedAccounts, {'alex'});
        expect(relaunched.revokedAccounts, {'alex'});
        expect(relaunched.authenticatedAccounts, isEmpty);
        expect(relaunched.signOutFences['alex'], newerAlex.marker.attemptId);
      },
    );

    test('a_failed_reauthentication_release_is_applied_by_a_late_outcome_across_stores', () async {
      seed(account: 'alex');
      final oldStore = AccountSelection(file, log: logged.add);
      final attempt = await oldStore.beginSignOut(
        'alex',
        'https://home.example.org',
      );
      final reauthentication = AccountSelection(
        file,
        log: logged.add,
        writeFile: (_, _) async => throw const SelectionWriteException(),
      );
      await reauthentication.load();
      await expectLater(
        reauthentication.selectAfterSignIn('alex'),
        throwsA(isA<SelectionWriteException>()),
      );

      expect(await oldStore.recordRevokedSignOut(attempt), isFalse);
      final outcome = await AccountSelection(file, log: logged.add).load();
      expect(outcome.account, 'alex');
      expect(outcome.signOutRecovery, isNull);
      expect(outcome.suppressedAccounts, isEmpty);
      expect(outcome.revokedAccounts, isEmpty);
      expect(outcome.authenticatedAccounts, {'alex'});

      final choice = AccountSelection(file, log: logged.add);
      await choice.select('bea');
      final relaunched = await AccountSelection(file, log: logged.add).load();
      expect(relaunched.account, 'bea');
      expect(relaunched.suppressedAccounts, isEmpty);
      expect(relaunched.authenticatedAccounts, {'alex'});
    });

    test('a_failed_late_outcome_keeps_the_reauthentication_release_for_the_next_save', () async {
      seed(account: 'alex');
      final oldStore = AccountSelection(file, log: logged.add);
      final attempt = await oldStore.beginSignOut(
        'alex',
        'https://home.example.org',
      );
      final reauthentication = AccountSelection(
        file,
        log: logged.add,
        writeFile: (_, _) async => throw const SelectionWriteException(),
      );
      await reauthentication.load();
      await expectLater(
        reauthentication.selectAfterSignIn('alex'),
        throwsA(isA<SelectionWriteException>()),
      );
      var failOutcome = true;
      final outcomeStore = AccountSelection(
        file,
        log: logged.add,
        writeFile: (target, contents) async {
          if (failOutcome) throw const SelectionWriteException();
          await target.writeAsString(contents);
        },
      );
      await outcomeStore.load();
      await expectLater(
        outcomeStore.recordRevokedSignOut(attempt),
        throwsA(isA<SelectionWriteException>()),
      );

      failOutcome = false;
      final choice = AccountSelection(file, log: logged.add);
      await choice.select('bea');
      final relaunched = await AccountSelection(file, log: logged.add).load();
      expect(relaunched.account, 'bea');
      expect(relaunched.signOutRecovery, isNull);
      expect(relaunched.suppressedAccounts, isEmpty);
      expect(relaunched.revokedAccounts, isEmpty);
      expect(relaunched.authenticatedAccounts, {'alex'});
    });

    test(
      'a_newer_sign_out_marker_wins_over_a_failed_authentication_release',
      () async {
        final oldAttempt = await store.beginSignOut(
          'alex',
          'https://home.example.org',
        );
        await store.recordRevokedSignOut(oldAttempt);
        var failWrites = true;
        final recovering = AccountSelection(
          file,
          log: logged.add,
          writeFile: (target, contents) async {
            if (failWrites) throw const SelectionWriteException();
            await target.writeAsString(contents);
          },
        );
        await recovering.load();
        await expectLater(
          recovering.selectAfterSignIn('alex'),
          throwsA(isA<SelectionWriteException>()),
        );

        failWrites = false;
        final replacement = AccountSelection(file, log: logged.add);
        final newerAttempt = await replacement.beginSignOut(
          'alex',
          'https://home.example.org',
        );
        expect(
          newerAttempt.marker.attemptId,
          isNot(oldAttempt.marker.attemptId),
        );
        await recovering.select('bea');

        final selection = await AccountSelection(file, log: logged.add).load();
        expect(selection.account, 'bea');
        expect(selection.suppressedAccounts, {'alex'});
        expect(selection.authenticatedAccounts, isEmpty);
      },
    );

    test('a_late_outcome_cannot_release_an_account_after_a_newer_same_key_sign_out', () async {
      seed(account: 'alex');
      final oldStore = AccountSelection(file, log: logged.add);
      final oldAttempt = await oldStore.beginSignOut(
        'alex',
        'https://home.example.org',
      );
      final reauthentication = AccountSelection(
        file,
        log: logged.add,
        writeFile: (_, _) async => throw const SelectionWriteException(),
      );
      await reauthentication.load();
      await expectLater(
        reauthentication.selectAfterSignIn('alex'),
        throwsA(isA<SelectionWriteException>()),
      );

      final replacement = AccountSelection(file, log: logged.add);
      final newerAttempt = await replacement.beginSignOut(
        'alex',
        'https://home.example.org',
      );
      expect(await oldStore.recordRevokedSignOut(oldAttempt), isTrue);

      final afterOldOutcome = await AccountSelection(
        file,
        log: logged.add,
      ).load();
      expect(afterOldOutcome.signOutRecovery, newerAttempt.marker);
      expect(afterOldOutcome.suppressedAccounts, {'alex'});
      expect(afterOldOutcome.authenticatedAccounts, isEmpty);
      expect(afterOldOutcome.revokedAccounts, {'alex'});

      await replacement.select('bea');
      final relaunched = await AccountSelection(file, log: logged.add).load();
      expect(relaunched.account, 'bea');
      expect(relaunched.signOutRecovery, isNull);
      expect(relaunched.suppressedAccounts, {'alex'});
      expect(relaunched.authenticatedAccounts, isEmpty);
    });

    test(
      'a_new_sign_out_preserves_uncertain_prior_choice_after_failed_writes',
      () async {
        seed(account: 'alex', pending: _origin);
        var failWrites = false;
        final flaky = AccountSelection(
          file,
          log: logged.add,
          writeFile: (target, contents) async {
            if (failWrites) throw const SelectionWriteException();
            await target.writeAsString(contents);
          },
        );
        final attempt = await flaky.beginSignOut(
          'alex',
          'https://home.example.org',
        );
        failWrites = true;
        await expectLater(
          flaky.updateSignOutStatus(
            attempt,
            SignOutRecoveryStatus.revokedSecret,
          ),
          throwsA(isA<SelectionWriteException>()),
        );
        await expectLater(
          flaky.select('bea'),
          throwsA(isA<SelectionWriteException>()),
        );
        expect((stored()['signOutRecovery'] as Map)['accountKey'], 'alex');
        expect(stored().containsKey('suppressedAccounts'), isFalse);
        failWrites = false;

        await flaky.beginSignOut('bea', 'https://other.example.org');

        expect(stored()['account'], 'alex');
        expect(stored()['pendingServer'], _origin);
        expect(stored()['suppressedAccounts'], ['alex']);
        expect((stored()['signOutRecovery'] as Map)['accountKey'], 'bea');
        expect(flaky.current.suppressedAccounts, {'alex'});
      },
    );

    test('rollback_restores_the_prior_recovery_and_preserves_later_selection_fields', () async {
      seed(account: 'alex', pending: _origin);
      final alexAttempt = await store.beginSignOut(
        'alex',
        'https://home.example.org',
      );
      await store.updateSignOutStatus(
        alexAttempt,
        SignOutRecoveryStatus.completed,
      );
      await store.recordRevokedSignOut(alexAttempt);
      final revokedAttempt = await store.beginSignOut(
        'already-suppressed',
        'https://home.example.org',
      );
      await store.recordRevokedSignOut(revokedAttempt);
      final priorRecovery = stored()['signOutRecovery'];
      final attempt = await store.beginSignOut(
        'bea',
        'https://other.example.org',
      );
      await store.followPending('https://next.example.org');

      expect(await store.rollbackSignOut(attempt), isTrue);

      expect(stored()['account'], 'alex');
      expect(stored()['pendingServer'], 'https://next.example.org');
      expect(stored()['suppressedAccounts'], ['alex', 'already-suppressed']);
      expect(stored()['signOutRecovery'], priorRecovery);
    });

    test(
      'rollback_does_not_replace_a_newer_recovery_or_its_suppression',
      () async {
        seed(account: 'alex');
        await store.beginSignOut('alex', 'https://home.example.org');
        final attempt = await store.beginSignOut(
          'bea',
          'https://other.example.org',
        );
        await store.recordRevokedSignOut(attempt);
        final before = file.readAsStringSync();

        expect(await store.rollbackSignOut(attempt), isFalse);

        expect(file.readAsStringSync(), before);
        expect(stored()['suppressedAccounts'], ['alex', 'bea']);
        expect((stored()['signOutRecovery'] as Map)['accountKey'], 'bea');
        expect((stored()['signOutRecovery'] as Map)['status'], 'revokedSecret');
      },
    );

    test('rollback_rejects_an_identical_but_newer_attempt', () async {
      seed(account: 'alex');
      final older = await store.beginSignOut(
        'bea',
        'https://other.example.org',
      );
      final newer = await store.beginSignOut(
        'bea',
        'https://other.example.org',
      );

      expect(await store.rollbackSignOut(older), isFalse);
      expect((stored()['signOutRecovery'] as Map)['accountKey'], 'bea');
      expect((stored()['signOutRecovery'] as Map)['status'], 'pending');
      expect(await store.rollbackSignOut(newer), isTrue);
      expect((stored()['signOutRecovery'] as Map)['accountKey'], 'bea');
      expect((stored()['signOutRecovery'] as Map)['status'], 'pending');
    });

    test('a_failed_sign_out_rollback_keeps_the_new_durable_marker', () async {
      seed(account: 'alex');
      final alexAttempt = await store.beginSignOut(
        'alex',
        'https://home.example.org',
      );
      await store.updateSignOutStatus(
        alexAttempt,
        SignOutRecoveryStatus.completed,
      );
      var failWrites = false;
      final flaky = AccountSelection(
        file,
        writeFile: (target, contents) async {
          if (failWrites) throw const SelectionWriteException();
          await target.writeAsString(contents);
        },
      );
      await flaky.load();
      final attempt = await flaky.beginSignOut(
        'bea',
        'https://other.example.org',
      );
      failWrites = true;

      await expectLater(
        flaky.rollbackSignOut(attempt),
        throwsA(isA<SelectionWriteException>()),
      );

      expect((stored()['signOutRecovery'] as Map)['accountKey'], 'bea');
      expect((stored()['signOutRecovery'] as Map)['status'], 'pending');
    });

    test('follow_pending_sets_the_server_and_keeps_the_account', () async {
      seed(account: 'old');

      await store.followPending(_origin);

      expect(stored(), {'account': 'old', 'pendingServer': _origin});
      expect(
        store.current,
        const Selection(account: 'old', pendingServer: _origin),
      );
    });

    test('drop_pending_keeps_the_account', () async {
      seed(account: 'old', pending: _origin);

      await store.dropPending();

      expect(stored(), {'account': 'old', 'pendingServer': null});
    });

    test(
      'select_then_drop_pending_without_waiting_keeps_the_new_account',
      () async {
        seed(account: 'old', pending: _origin);

        final select = store.select('k');
        final drop = store.dropPending();
        await Future.wait([select, drop]);

        expect(stored(), {'account': 'k', 'pendingServer': null});
        expect(store.current, const Selection(account: 'k'));
      },
    );

    test('drop_pending_before_load_keeps_the_stored_account', () async {
      seed(account: 'k', pending: _origin);

      await store.dropPending();

      expect(stored(), {'account': 'k', 'pendingServer': null});
      expect(store.current, const Selection(account: 'k'));
    });

    test('two_selects_without_waiting_end_in_the_last_one', () async {
      final writes = [for (var i = 0; i < 6; i++) store.select('key-$i')];
      await Future.wait(writes);

      expect(stored()['account'], 'key-5');
      expect(store.current.account, 'key-5');
    });

    test(
      'a_load_during_a_write_sees_the_write_and_current_never_goes_back',
      () async {
        final gate = Completer<void>();
        final slow = AccountSelection(
          file,
          log: logged.add,
          writeFile: (f, contents) async {
            await gate.future;
            await writeSelectionFile(f, contents);
          },
        );
        seed(account: 'old');

        final write = slow.select('new');
        final read = slow.load();
        gate.complete();

        expect(await read, const Selection(account: 'new'));
        await write;
        expect(slow.current, const Selection(account: 'new'));
      },
    );

    test(
      'inputs_that_are_not_valid_are_refused_and_nothing_is_written',
      () async {
        seed(account: 'k', pending: _origin);
        await store.load();
        final before = file.readAsStringSync();

        for (final call in <Future<void> Function()>[
          () => store.select(''),
          () => store.select('  '),
          () => store.followPending(''),
          () => store.followPending('https://x.org/'),
          () => store.followPending('https://x.org/path'),
          () => store.followPending('https://x.org?q=1'),
          () => store.followPending('HTTPS://X.org'),
          () => store.followPending('https://x.org:443'),
          () => store.followPending('ftp://x.org'),
        ]) {
          await expectLater(call(), throwsArgumentError);
        }

        expect(file.readAsStringSync(), before);
        expect(
          store.current,
          const Selection(account: 'k', pendingServer: _origin),
        );
      },
    );
  });

  group('a failed write', () {
    test('leaves_the_bytes_the_state_and_the_folder_as_they_were_and_the_next_write_works', () async {
      var fail = true;
      final flaky = AccountSelection(
        file,
        log: logged.add,
        writeFile: (f, contents) async {
          if (fail) {
            throw FileSystemException(_sentinel, f.path);
          }
          await writeSelectionFile(f, contents);
        },
      );
      seed(account: 'old', pending: _origin);
      await flaky.load();
      final before = file.readAsStringSync();

      final failure = await flaky
          .select('new')
          .then<Object?>((_) => null, onError: (Object e) => e);

      expect(failure, isA<SelectionWriteException>());
      expect('$failure', isNot(contains(_sentinel)));
      expect('$failure', isNot(contains(dir.path)));
      expect(file.readAsStringSync(), before);
      expect(
        flaky.current,
        const Selection(account: 'old', pendingServer: _origin),
      );
      expect(temps(), isEmpty);
      expect(
        logged,
        isEmpty,
        reason: 'a write failure is the caller\'s to tell',
      );

      fail = false;
      await flaky.select('next');

      expect(stored(), {'account': 'next', 'pendingServer': null});
      expect(flaky.current, const Selection(account: 'next'));
    });

    test('a_rename_that_fails_removes_its_temporary_file', () async {
      Directory('${file.path}/inner').createSync(recursive: true);

      await expectLater(
        writeSelectionFile(file, '{}'),
        throwsA(isA<FileSystemException>()),
      );

      expect(temps(), isEmpty);
      expect(Directory('${file.path}/inner').existsSync(), isTrue);
    });

    test(
      'a_store_over_a_path_that_cannot_be_read_refuses_without_the_path',
      () async {
        Directory('${file.path}/inner').createSync(recursive: true);

        final failure = await store
            .select('k')
            .then<Object?>((_) => null, onError: (Object e) => e);

        expect(failure, isA<SelectionUnavailable>());
        expect('$failure', isNot(contains(dir.path)));
        expect(temps(), isEmpty);
        expect(store.current, Selection.none);
      },
    );
  });

  group('the temporary file', () {
    test(
      'two_writers_of_one_file_never_collide_and_leave_nothing_behind',
      () async {
        for (var i = 0; i < 20; i++) {
          await Future.wait([
            writeSelectionFile(file, jsonEncode({'account': 'a$i'})),
            writeSelectionFile(file, jsonEncode({'account': 'b$i'})),
          ]);
          expect(stored()['account'], anyOf('a$i', 'b$i'));
        }
        expect(temps(), isEmpty);
      },
    );

    test('two_stores_over_one_file_both_finish', () async {
      final other = AccountSelection(file, log: logged.add);

      await Future.wait([store.select('a'), other.select('b')]);

      expect(stored()['account'], anyOf('a', 'b'));
      expect(temps(), isEmpty);
    });
  });

  group('a file that cannot be read', () {
    late bool failReads;
    late AccountSelection flaky;

    setUp(() {
      failReads = false;
      flaky = AccountSelection(
        file,
        log: logged.add,
        readFile: (f) async {
          if (failReads) {
            throw FileSystemException(_sentinel, f.path);
          }
          return f.readAsString();
        },
      );
    });

    test('a_transient_failure_does_not_cost_the_saved_account', () async {
      seed(account: 'k', pending: _origin);
      failReads = true;
      expect(await flaky.load(), Selection.none);
      failReads = false;

      await flaky.dropPending();

      expect(stored(), {'account': 'k', 'pendingServer': null});
      expect(flaky.current, const Selection(account: 'k'));
      expect(logged, ['selection_unreadable'], reason: 'said once, no path');
    });

    test(
      'a_persistent_failure_refuses_every_change_and_recovers_later',
      () async {
        seed(account: 'k');
        final before = file.readAsStringSync();
        failReads = true;

        for (final call in <Future<void> Function()>[
          () => flaky.select('x'),
          () => flaky.followPending(_origin),
          () => flaky.dropPending(),
        ]) {
          final failure = await call().then<Object?>(
            (_) => null,
            onError: (Object e) => e,
          );
          expect(failure, isA<SelectionUnavailable>());
          expect('$failure', isNot(contains(_sentinel)));
        }

        expect(file.readAsStringSync(), before);
        expect(flaky.current, Selection.none);
        expect(logged.join(), isNot(contains(_sentinel)));

        failReads = false;
        await flaky.followPending(_origin);

        expect(stored(), {'account': 'k', 'pendingServer': _origin});
      },
    );

    test('a_missing_or_invalid_file_stays_writable', () async {
      await flaky.select('first');
      expect(stored()['account'], 'first');

      file.writeAsStringSync('null');
      final again = AccountSelection(file, log: logged.add);
      await again.select('second');

      // A file that could not be read as a whole leaves its ledger unknown: that is written down
      // (an unresolved entry for every account), never forgotten by the write.
      expect(stored(), {
        'account': 'second',
        'pendingServer': null,
        'signOutAttempts': [
          {
            'attemptId': 'damaged-ledger',
            'accountKey': '',
            'server': '',
            'outcome': 'begun',
          },
        ],
      });
    });
  });
}

Map<String, SignOutAttempt> _ledger(
  SignOutRecoveryAttempt attempt,
  SignOutAttemptOutcome outcome,
) => {
  attempt.attemptId: SignOutAttempt(
    attemptId: attempt.attemptId,
    accountKey: attempt.marker.accountKey,
    server: attempt.marker.server,
    cause: attempt.cause,
    outcome: outcome,
  ),
};
