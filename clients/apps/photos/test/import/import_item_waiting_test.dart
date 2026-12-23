// A share that is paused but goes on by itself ("Trying again.") says Waiting on the files that
// were on their way, with the share's own words, not a percentage that does not move.

import 'package:flutter_test/flutter_test.dart';
import 'package:photos/import/foreground_import.dart';
import 'package:photos/import/import_item_words.dart';
import 'package:photos/import/import_queue.dart';

import 'planner_support.dart';
import 'support.dart';

void main() {
  late ImportQueue queue;
  setUp(() async => queue = await openQueue(newKey: countingKeys()));
  tearDown(() => queue.close());

  ImportProgress share({
    ImportPhase phase = ImportPhase.paused,
    bool byItself = true,
    String? pausedFor = 'folder_unknown',
  }) => ImportProgress(
    batchId: 'b1',
    phase: phase,
    total: 1,
    settled: 0,
    pausedFor: pausedFor,
    goesOnByItself: byItself,
  );

  test('only_a_pause_that_goes_on_by_itself_has_waiting_words', () {
    expect(ImportItemWords.whyWaiting(share()), contains('Trying again'));
    expect(ImportItemWords.whyWaiting(share(byItself: false)), isNull);
    expect(
      ImportItemWords.whyWaiting(share(phase: ImportPhase.sending)),
      isNull,
    );
    expect(ImportItemWords.whyWaiting(null), isNull);
  });

  test(
    'a_file_that_was_uploading_reads_as_waiting_under_such_a_pause',
    () async {
      await batch(queue);
      await queue.addItem(
        id: 'i1',
        batchId: 'b1',
        part: 'single',
        stagedName: 'i1.bin',
        displayName: 'a.jpg',
        mediaType: 'image/jpeg',
        size: 64,
      );
      await queue.database.customStatement(
        "UPDATE import_item SET state = 'uploading' WHERE id = 'i1'",
      );
      final words = ImportItemWords.whyWaiting(share());

      final plain = (await readImportItemLines(queue, 'b1')).single.reading;
      final waiting = (await readImportItemLines(
        queue,
        'b1',
        const {},
        null,
        false,
        words,
      )).single.reading;

      expect(plain.status, 'Uploading');
      expect(waiting.status, 'Waiting');
      expect(waiting.detail, words);
    },
  );
}
