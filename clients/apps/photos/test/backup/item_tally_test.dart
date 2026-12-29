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
}
