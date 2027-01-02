import 'package:flutter_test/flutter_test.dart';
import 'package:photos/import/import_item_words.dart';
import 'package:photos/import/import_reasons.dart';

ImportItemReading read(
  String state, {
  String? reason,
  bool hasFile = false,
  bool hasAsset = false,
  bool albumAdded = false,
  int size = 1000,
  int sent = 0,
  String? notRunning,
  String? waiting,
}) => ImportItemWords.of(
  state: state,
  reason: reason,
  hasFile: hasFile,
  hasAsset: hasAsset,
  notRunning: notRunning,
  waiting: waiting,
  albumAdded: albumAdded,
  size: size,
  sent: sent,
);

void main() {
  group('a file that is on its way', () {
    test('staged_is_waiting_to_be_added', () {
      final r = read('staged');
      expect(r.status, 'Waiting');
      expect(r.detail, 'Ready to be added.');
      expect(r.needsPerson, isFalse);
      expect(r.waits, isTrue);
    });

    test('hashing_says_it_checks_the_library', () {
      final r = read('hashing');
      expect(r.status, 'Checking');
      expect(r.detail, 'Checking if it is in your library already.');
    });

    test('uploading_shows_the_percentage_of_the_bytes_the_engine_holds', () {
      expect(read('uploading', sent: 250).detail, '25%');
      expect(read('uploading').detail, '0%');
      expect(read('uploading', sent: 416).detail, '42%', reason: 'rounds');
      expect(read('uploading', sent: 5000).detail, '100%');
      expect(read('uploading', size: 0).detail, isNull);
      expect(read('uploading', sent: 250).status, 'Uploading');
    });

    test('linking_says_it_is_being_added', () {
      final r = read('linking');
      expect(r.status, 'Adding');
      expect(r.detail, 'Adding it to your library.');
    });

    test('the_album_step_is_not_the_library', () {
      for (final s in ['waiting_asset', 'adding_to_album']) {
        final r = read(s, hasFile: true);
        expect(r.status, 'Added, preparing');
        expect(r.detail, 'Uploaded. It goes into the album when it is ready.');
        expect(r.waits, isTrue);
      }
    });

    test('a_wait_with_a_reason_says_the_reason_under_waiting', () {
      for (final s in ['staged', 'hashing', 'waiting_network', 'uploading']) {
        final r = read(s, reason: 'network');
        expect(r.status, 'Waiting', reason: s);
        expect(r.detail, 'Waiting for a connection.', reason: s);
        expect(r.needsPerson, isFalse, reason: s);
      }
    });

    test('a_wait_with_a_reason_the_app_does_not_know_still_has_words', () {
      final r = read('uploading', reason: 'zzz_new');
      expect(r.status, 'Waiting');
      expect(r.detail, 'Waiting to try again.');
    });
  });

  group('a file that is over', () {
    test('a_new_file_is_in_the_library_and_the_album_is_a_second_fact', () {
      expect(read('done', hasFile: true).status, 'Added');
      expect(read('done', hasFile: true).detail, 'In your library.');
      expect(
        read('done', hasFile: true, albumAdded: true).detail,
        'In your library and in the album.',
      );
    });

    test('added_to_the_library_but_not_to_the_album_says_so', () {
      final r = read('done', reason: 'not_added_to_album', hasFile: true);
      expect(r.status, 'Added to your library');
      expect(r.detail, 'Not added to the album.');
      expect(r.needsPerson, isFalse);
    });

    test('a_file_the_library_already_had_is_left_out', () {
      final r = read('done', reason: 'in_library', hasAsset: true);
      expect(r.status, 'Already in your library');
      expect(r.detail, 'Left out; nothing was uploaded.');
    });

    test('a_file_the_library_had_never_says_it_was_uploaded_or_added_new', () {
      // The album step of a share with an album: the reason is `in_library`, then none, then
      // `not_added_to_album`; the item never has a Files entry, only its asset.
      final waiting = read(
        'adding_to_album',
        reason: 'in_library',
        hasAsset: true,
      );
      expect(waiting.status, 'Already in your library');
      expect(waiting.detail, 'It goes into the album when it is ready.');
      expect(waiting.waits, isTrue);
      final added = read('done', hasAsset: true, albumAdded: true);
      expect(added.status, 'Already in your library');
      expect(
        added.detail,
        'Left out; nothing was uploaded. It is in the album.',
      );
      final left = read('done', reason: 'not_added_to_album', hasAsset: true);
      expect(left.status, 'Already in your library');
      expect(
        left.detail,
        'Left out; nothing was uploaded. Not added to the album.',
      );
    });

    test('a_twin_in_the_same_share_is_left_out', () {
      final r = read('skipped', reason: 'duplicate');
      expect(r.status, 'Left out');
      expect(r.detail, 'The same file was in this share twice.');
    });

    test('a_file_that_is_too_large_does_not_name_a_limit_it_does_not_know', () {
      final r = read('skipped', reason: 'too_large');
      expect(r.status, 'Too large');
      expect(r.detail, 'Stube does not take files this big.');
      expect(r.detail, isNot(contains(RegExp(r'\d'))));
    });

    test('a_left_out_file_with_another_reason_says_what_the_table_says', () {
      final r = read('skipped', reason: 'superseded');
      expect(r.status, 'Left out');
      expect(r.detail, ImportReasons.table['superseded']!.words);
    });

    test('cancelled_says_adding_it_was_stopped', () {
      final r = read('cancelled');
      expect(r.status, 'Cancelled');
      expect(r.detail, 'Adding it was stopped.');
      expect(r.waits, isFalse);
      expect(r.needsPerson, isFalse);
    });
  });

  group('a file that needs the person', () {
    test('every_reason_of_the_table_has_a_line_that_needs_you', () {
      for (final e in ImportReasons.table.entries) {
        for (final s in ['held', 'failed']) {
          final r = read(s, reason: e.key);
          expect(r.status, 'Needs you', reason: '$s ${e.key}');
          expect(r.detail, e.value.words, reason: '$s ${e.key}');
          expect(r.needsPerson, isTrue);
          expect(r.waits, isFalse);
        }
      }
    });

    test('a_storage_reason_with_a_scope_reads_as_the_storage_reason', () {
      final r = read('held', reason: 'insufficient_storage:household');
      expect(
        r.detail,
        'Your household’s Stube storage is full. Ask the people in your '
        'household to free up space, then retry.',
      );
    });

    test('a_reason_the_app_does_not_know_never_shows_its_code', () {
      final r = read('held', reason: 'zzz_new');
      expect(r.detail, 'This file could not be added.');
      expect(read('failed').detail, 'This file could not be added.');
    });

    test('the_words_do_not_promise_a_decision_screen_that_is_not_there', () {
      for (final reason in ['unconfirmed', 'folder_shared']) {
        final r = read('held', reason: reason);
        expect(r.detail, isNot(contains('Shared photos')));
        expect(r.detail, isNot(contains('Check')));
      }
      expect(
        read('held', reason: 'unconfirmed').detail,
        'Stube did not confirm the result.',
      );
    });
  });

  group('a reason only the person can mend is not a wait', () {
    const states = [
      'staged',
      'hashing',
      'waiting_network',
      'uploading',
      'linking',
      'waiting_asset',
      'adding_to_album',
    ];

    test('the_table_says_which_reasons_go_on_by_themselves', () {
      for (final reason in [
        'sign_in_required',
        'access',
        'insufficient_storage',
        'insufficient_storage:household',
        'album_refused',
      ]) {
        for (final s in states) {
          final r = read(s, reason: reason, hasAsset: true);
          expect(r.status, 'Needs you', reason: '$s $reason');
          expect(r.needsPerson, isTrue, reason: '$s $reason');
          expect(r.waits, isFalse, reason: '$s $reason');
          expect(r.detail, ImportReasons.of(reason)!.words);
        }
      }
    });

    test('a_lost_blob_that_is_sent_again_is_a_wait_until_it_is_held', () {
      for (final s in ['uploading', 'linking']) {
        final r = read(s, reason: 'blob_missing');
        expect(r.status, 'Waiting', reason: s);
        expect(r.detail, 'Stube lost an upload. Sending it again.');
        expect(r.needsPerson, isFalse, reason: s);
        expect(r.waits, isTrue, reason: s);
      }
      final held = read('held', reason: 'blob_missing');
      expect(held.status, 'Needs you');
      expect(held.detail, 'Stube lost an upload. Retry to send it again.');
    });

    test('a_wait_the_engine_ends_by_itself_stays_a_wait', () {
      for (final reason in ['network', 'server_busy', 'timed_out']) {
        final r = read('uploading', reason: reason);
        expect(r.status, 'Waiting', reason: reason);
        expect(r.waits, isTrue, reason: reason);
      }
    });
  });

  group('a share that does not run', () {
    test(
      'a_file_on_its_way_waits_with_the_share_s_words_and_no_percentage',
      () {
        for (final s in [
          'staged',
          'hashing',
          'uploading',
          'linking',
          'waiting_asset',
          'adding_to_album',
        ]) {
          final r = read(
            s,
            sent: 250,
            hasFile: true,
            notRunning: 'Not running right now.',
          );
          expect(r.status, 'Waiting', reason: s);
          expect(r.detail, 'Not running right now.', reason: s);
          expect(r.waits, isFalse, reason: '$s: nothing goes on by itself');
          expect(r.needsPerson, isFalse, reason: s);
        }
      },
    );

    test(
      'a_file_in_a_share_that_goes_on_by_itself_waits_with_the_share_s_words',
      () {
        const words =
            'The folder for shares could not be checked yet. Trying again.';
        for (final s in ['hashing', 'uploading', 'linking']) {
          final r = read(s, sent: 250, waiting: words);
          expect(r.status, 'Waiting', reason: s);
          expect(r.detail, words, reason: '$s: no percentage');
          expect(r.waits, isTrue, reason: '$s: it goes on by itself');
          expect(r.needsPerson, isFalse, reason: s);
        }
      },
    );

    test('a_wait_of_the_file_s_own_is_kept_under_a_share_that_waits', () {
      final r = read(
        'uploading',
        reason: 'waiting_for_wifi',
        waiting:
            'The folder for shares could not be checked yet. Trying again.',
      );
      expect(r.status, 'Waiting');
      expect(r.detail, ImportReasons.of('waiting_for_wifi')!.words);
    });

    test('what_is_over_is_still_over_under_a_share_that_waits', () {
      const words = 'Trying again.';
      expect(read('done', hasFile: true, waiting: words).status, 'Added');
      expect(
        read('held', reason: 'unreadable', waiting: words).status,
        'Needs you',
      );
    });

    test('what is over is still over', () {
      const why = 'Sign in again to continue.';
      expect(read('done', hasFile: true, notRunning: why).status, 'Added');
      expect(read('cancelled', notRunning: why).status, 'Cancelled');
      expect(
        read('held', reason: 'unreadable', notRunning: why).status,
        'Needs you',
      );
      expect(
        read('skipped', reason: 'duplicate', notRunning: why).status,
        'Left out',
      );
    });
  });

  group('the name of a line', () {
    ImportItemLine line({
      String name = 'IMG_1.jpg',
      String type = 'image/jpeg',
    }) => ImportItemLine(
      id: 'i1',
      name: name,
      mediaType: type,
      position: 2,
      total: 5,
      reading: read('staged'),
    );

    test('a_file_with_a_name_shows_the_name', () {
      expect(line().label, 'IMG_1.jpg');
    });

    test('a_file_without_a_name_is_its_place_in_the_share', () {
      expect(line(name: '  ').label, 'Photo 2 of 5');
      expect(line(name: '', type: 'video/mp4').label, 'Video 2 of 5');
    });
  });

  group('a file that did not finish in a week', () {
    test('says_so_and_asks_what_to_do', () {
      final r = read('held', reason: 'unfinished');

      expect(r.detail, "This didn't finish. Retry or discard?");
      expect(r.needsPerson, isTrue);
      expect(ImportReasons.of('unfinished')?.byItself, isFalse);
    });

    test('can_be_retried_and_discarded', () {
      expect(ImportReasons.canRetry('held', 'unfinished'), isTrue);
      expect(ImportReasons.canDiscard('held', 'unfinished'), isTrue);
    });
  });
}
