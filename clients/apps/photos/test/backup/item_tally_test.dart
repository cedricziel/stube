// A run's turns are counted by item: the parts of one photo or video end apart, and the item
// with the last of them, as its worst did (mobile-apps 18.1).

import 'package:flutter_test/flutter_test.dart';
import 'package:photos/backup/item_tally.dart';

void main() {
  test('a_run_counts_an_item_when_its_last_part_ends_as_its_worst_did', () {
    final tally = ItemTally()
      ..open('live', 'photo')
      ..open('live', 'paired_video')
      ..open('still', 'photo');
    expect((tally.left, tally.over), (2, 0));

    tally.close('live', 'paired_video', PartEnd.failed);
    expect((tally.left, tally.over, tally.ended(PartEnd.failed)), (2, 0, 0));
    tally.close('live', 'photo', PartEnd.uploaded);
    expect((tally.left, tally.over, tally.ended(PartEnd.failed)), (1, 1, 1));
    expect(tally.ended(PartEnd.uploaded), 0);

    // Sent again: the item has its turn once more, and counts once.
    tally.open('live', 'paired_video');
    expect((tally.left, tally.ended(PartEnd.failed)), (2, 0));
    tally.close('live', 'paired_video', PartEnd.uploaded);
    tally.close('still', 'photo', PartEnd.already);
    expect((tally.left, tally.over), (0, 2));
    expect(tally.ended(PartEnd.uploaded), 1);
    expect(tally.ended(PartEnd.already), 1);
  });

  test('a_part_that_stands_against_its_item_counts_without_a_turn', () {
    final tally = ItemTally()
      ..stands('live', 'paired_video', PartEnd.failed)
      ..open('live', 'photo');
    expect((tally.left, tally.over, tally.ended(PartEnd.failed)), (1, 0, 0));
    tally.close('live', 'photo', PartEnd.uploaded);
    expect((tally.over, tally.ended(PartEnd.failed)), (1, 1));
    expect(tally.ended(PartEnd.uploaded), 0);

    // Still to be sent is worse than too large, as on the Backup screen.
    tally
      ..stands('big', 'paired_video', PartEnd.skipped)
      ..open('big', 'photo')
      ..close('big', 'photo', PartEnd.left);
    expect(tally.ended(PartEnd.skipped), 0);
  });

  test('a_retry_makes_the_failed_open_again_and_nothing_else', () {
    final tally = ItemTally()
      ..open('over', 'photo')
      ..close('over', 'photo', PartEnd.failed)
      ..stands('half', 'paired_video', PartEnd.failed)
      ..open('half', 'photo')
      ..open('done', 'photo')
      ..close('done', 'photo', PartEnd.uploaded);

    tally.retried();

    expect((tally.left, tally.over, tally.ended(PartEnd.failed)), (1, 2, 0));
    // Its other half is still to be sent, so it is not done yet.
    tally.close('half', 'photo', PartEnd.uploaded);
    expect((tally.over, tally.ended(PartEnd.uploaded)), (3, 1));
  });
}
