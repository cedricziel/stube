// Every reason a share can pause or wait for has words, and a reason the engine retries by
// itself never says "Resume" or "Sign in" (photos-share-import 4.13, design A19). The reasons come
// from the engine, the uploader, the linker, the album step and the send gate: a new one that is
// not in `ImportReasons` fails here, so a row never falls back to "Resume to try again" for a
// pause that ends by itself.

import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:photos/backup/backup_policy.dart';
import 'package:photos/import/album_guard.dart' show AlbumVerdict;
import 'package:photos/import/import_progress_row.dart';
import 'package:photos/import/import_queue.dart' show ImportQueue;
import 'package:photos/import/import_reasons.dart';
import 'package:photos/import/send_gate.dart';
import 'package:photos/import/step_failure.dart';
import 'package:stube_core/upload.dart';

import 'support.dart';

UploadFailure _server(int status, {String? scope}) => UploadServerFailure(
  status: status,
  problemType: 'urn:stube:problem:x',
  scope: scope,
);

double _full() => 1;

/// The reasons the code gives, found by reading what it passes where a reason goes.
Set<String> _reasonsInTheSource() {
  final found = <String>{};
  final patterns = [
    RegExp(r"_hold\([^)]*?'([a-z_:]+)'\)"),
    RegExp(r"(?:StepHold|StepRetry|StepSkip)\(\s*'([a-z_:]+)'"),
    RegExp(r"reason:\s*'([a-z_:]+)'"),
    RegExp(r"pausedFor:\s*'([a-z_:]+)'"),
    RegExp(r"(?:_notApplied|_held|_pause)\(\s*'([a-z_:]+)'"),
  ];
  for (final file in Directory('lib/import').listSync().whereType<File>()) {
    final name = file.path.split('/').last;
    if (!name.endsWith('.dart') ||
        name.endsWith('.g.dart') ||
        name == 'import_reasons.dart') {
      continue;
    }
    final text = file.readAsStringSync();
    for (final p in patterns) {
      for (final m in p.allMatches(text)) {
        found.add(m.group(1)!);
      }
    }
  }
  return found;
}

void main() {
  group('the table', () {
    test('every_reason_has_words_a_person_can_read', () {
      for (final MapEntry(:key, :value) in ImportReasons.table.entries) {
        expect(value.words, isNotEmpty, reason: key);
        expect(value.words, isNot(contains('_')), reason: key);
        expect(value.words, isNot(contains('/')), reason: key);
        expect(
          value.words,
          isNot(contains('Resume to try again')),
          reason: key,
        );
        expect(
          value.words.endsWith('.') || value.words.endsWith('?'),
          isTrue,
          reason: '$key says a sentence',
        );
      }
    });

    test(
      'a_reason_the_engine_retries_by_itself_never_asks_the_person_to_act',
      () {
        for (final MapEntry(:key, :value) in ImportReasons.table.entries) {
          if (!value.byItself) continue;
          expect(value.words, isNot(contains('Resume')), reason: key);
          expect(value.words, isNot(contains('Sign in')), reason: key);
          expect(value.words, isNot(contains('Choose')), reason: key);
          expect(value.words, isNot(contains('Free some')), reason: key);
        }
      },
    );

    test('the_words_are_the_ones_the_rows_already_used', () {
      expect(ImportRowWords.pause('offline'), 'Waiting for a connection.');
      expect(ImportRowWords.pause('network'), 'Waiting for a connection.');
      expect(ImportRowWords.pause('waiting_for_wifi'), 'Waiting for Wi-Fi.');
      expect(ImportRowWords.pause('access'), 'Sign in again to continue.');
      expect(
        ImportRowWords.pause('household_mismatch'),
        'Waiting for the account this was shared for.',
      );
    });

    test('a_reason_nobody_knows_is_not_guessed_at', () {
      expect(ImportRowWords.pause('something_new'), 'Resume to try again.');
      expect(
        ImportRowWords.pause('something_new', byItself: true),
        'Waiting to try again.',
        reason: 'the engine says it goes on, so the words do not say Resume',
      );
      expect(ImportRowWords.pause(null), 'Resume to try again.');
    });

    test('a_storage_reason_with_its_scope_says_which_storage_is_full', () {
      for (final (scope, said) in [
        ('account', 'Your Stube storage is full. Free up space, then retry.'),
        (
          'household',
          'Your household’s Stube storage is full. Ask the people in your '
              'household to free up space, then retry.',
        ),
        (
          'instance',
          'The Stube server is full. Ask the person who runs your Stube to '
              'make space, then retry.',
        ),
      ]) {
        expect(ImportReasons.words('insufficient_storage:$scope'), said);
      }
      expect(
        ImportReasons.of('insufficient_storage:quota'),
        same(ImportReasons.table['insufficient_storage']),
      );
    });
  });

  group('every reason the code can give', () {
    test('the_source_gives_no_reason_the_table_does_not_know', () {
      final read = _reasonsInTheSource();
      expect(
        read,
        containsAll([
          'name_conflict',
          'folder_unknown',
          'access',
          'waiting_asset',
        ]),
        reason: 'the scan reads the sources',
      );
      final missing = read.where((r) => ImportReasons.of(r) == null);

      expect(
        missing,
        isEmpty,
        reason: 'add words for each to ImportReasons (import_reasons.dart)',
      );
    });

    test('the_reasons_the_queue_and_the_album_guard_name_have_words', () {
      // Taken from the code that gives them, not from a list kept here: a new verdict or a new
      // hold of the queue fails this until it has words.
      final named = <String>{
        ...ImportQueue.albumReasons,
        ...ImportQueue.audienceReasons,
        ...ImportQueue.landingFolderHolds,
        for (final verdict in AlbumVerdict.values)
          if (verdict.reason != null) verdict.reason!,
      };
      expect(
        named,
        containsAll(['album_changed', 'audience_changed', 'folder_shared']),
        reason: 'the sets are read from the code',
      );

      final missing = named.where((r) => ImportReasons.of(r) == null);

      expect(missing, isEmpty, reason: 'add words for each to ImportReasons');
      for (final r in named) {
        expect(
          ImportReasons.of(r)!.byItself,
          r == 'unavailable' || r == 'folder_unknown',
          reason: '$r waits for the person unless the engine tries it again',
        );
      }
    });

    test('every_failure_of_an_upload_maps_to_a_known_reason', () {
      final failures = <String, UploadFailure>{
        for (final kind in UploadFailureKind.values)
          if (kind != UploadFailureKind.server) kind.name: UploadFailed(kind),
        for (final status in [
          400,
          401,
          403,
          404,
          408,
          409,
          413,
          429,
          500,
          502,
          503,
          504,
        ])
          'status $status': _server(status),
        for (final scope in ['household', 'account', 'instance'])
          'storage $scope': _server(507, scope: scope),
        'storage': _server(507),
      };
      for (final MapEntry(:key, :value) in failures.entries) {
        final action = actionFor(value, attempts: 1, jitter: _full);
        final reason = switch (action) {
          StepRetry(:final reason) => reason,
          StepHold(:final reason) => reason,
          StepSkip(:final reason) => reason,
          StepWaitForSignIn() => ImportQueue.signInWait,
        };
        final known = ImportReasons.of(reason);
        expect(known, isNotNull, reason: '$key gave "$reason"');
        if (action is StepRetry &&
            reason != 'cancelled' &&
            !reason.startsWith('insufficient_storage')) {
          expect(
            known!.byItself,
            isTrue,
            reason:
                '$key is retried after a wait, so "$reason" goes on by itself',
          );
        }
        if (action is StepHold || action is StepWaitForSignIn) {
          expect(
            known!.byItself,
            isFalse,
            reason: '$key is held for the person, so "$reason" does not',
          );
        }
      }
    });

    test('every_block_of_the_send_gate_is_a_known_reason', () {
      final blocks = <String?>{
        for (final link in NetworkLink.values)
          for (final cellular in [false, true])
            sendBlock(
              scope: ada,
              householdId: 'h1',
              cellularOk: cellular,
              now: SendConditions(
                network: NetworkState(link: link),
                session: ada,
                household: 'h1',
              ),
            ),
        sendBlock(
          scope: ada,
          householdId: 'h1',
          cellularOk: false,
          now: SendConditions(
            network: const NetworkState(link: NetworkLink.wifi),
            session: ada,
            household: 'h2',
          ),
        ),
        // The queue's own words for the rest of the gate.
        'no_conditions',
        'conditions_unavailable',
        'cancelled',
        'batch_unknown',
        'account_mismatch',
      }..remove(null);

      for (final block in blocks) {
        expect(ImportReasons.of(block), isNotNull, reason: '$block');
      }
    });
  });
}
