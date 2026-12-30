// What the phone's own card of a run says (mobile-apps 16.2d): what is left, or what it waits for.

import 'package:flutter/foundation.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/backup/run_card.dart';
import 'package:photos/backup/run_keeper.dart';
import 'package:photos/backup/run_progress.dart';
import 'package:photos/photos_backup_status.dart';
import 'package:photos/texts/backup_words_de.dart';

final class _Keeper implements RunKeeper {
  final said = <String?>[];
  final bars = <int?>[];

  @override
  Future<bool> hold() async => true;

  @override
  Future<void> show({
    required int done,
    required int? total,
    int bytes = 0,
    int? bytesTotal,
    String? words,
    int? bar,
  }) async {
    said.add(words);
    bars.add(bar);
  }

  @override
  Future<void> release() async {}

  @override
  set onLost(VoidCallback? callback) {}
}

RunProgress _at(
  int? left, {
  int over = 0,
  int run = 1,
  double share = 0,
  String? holding,
}) => RunProgress(
  runId: run,
  phase: RunPhase.discovering,
  itemsFound: 0,
  itemsTotal: null,
  itemsDone: over,
  itemsSkipped: 0,
  itemsFailed: 0,
  itemsWaiting: 0,
  itemsActive: 0,
  alreadyBackedUp: null,
  bytesDone: 0,
  bytesTotal: null,
  stopReason: null,
  holding: holding,
  itemsLeft: left,
  itemsOver: over,
  activeShare: share,
);

void main() {
  test('a_run_sleeps_though_an_item_is_over_without_being_done_or_failed', () {
    const p = RunProgress(
      runId: 1,
      phase: RunPhase.transferring,
      itemsFound: 2,
      itemsTotal: 2,
      itemsDone: 0,
      itemsSkipped: 0,
      itemsFailed: 0,
      itemsWaiting: 1,
      itemsActive: 0,
      itemsLeft: 1,
      itemsOver: 1,
      activeShare: 0,
      alreadyBackedUp: 0,
      bytesDone: 0,
      bytesTotal: null,
      stopReason: null,
    );
    expect(p.asleep, isTrue);
  });

  late _Keeper keeper;
  late RunCard card;
  setUp(() => card = RunCard(keeper = _Keeper()));

  test('each_state_has_its_words', () {
    expect(runCardWords(_at(null)), 'Looking through your photos');
    expect(runCardWords(_at(0)), 'Looking through your photos');
    expect(runCardWords(_at(288, over: 12)), '288 left');
    expect(runCardWords(_at(0, over: 300)), 'Finishing');
    for (final (code, words) in [
      ('waiting-for-wifi', 'Waiting for Wi-Fi'),
      ('offline', 'Waiting for a connection'),
      ('roaming', 'Paused while your phone is roaming'),
      ('server-unreachable', 'Waiting for Stube'),
      ('server-busy', 'Waiting for Stube'),
    ]) {
      expect(runCardWords(_at(288, over: 12, holding: code)), words);
    }
  });

  test('the_card_follows_the_language', () {
    const du = GermanBackupWords();
    const sie = GermanBackupWords(formal: true);
    expect(runCardWords(_at(null), du), 'Deine Fotos werden durchgesehen');
    expect(runCardWords(_at(null), sie), 'Ihre Fotos werden durchgesehen');
    expect(runCardWords(_at(288, over: 12), du), 'Noch 288');
    expect(runCardWords(_at(0, over: 300), du), 'Wird abgeschlossen');
    expect(
      runCardWords(_at(288, over: 12, holding: 'server-busy'), du),
      'Wartet auf Stube',
    );
    RunCard(keeper, words: () => du).waitFor(PhotosBackupHold.waitingForWifi);
    expect(keeper.said, ['Wartet auf WLAN']);
  });

  testWidgets('many_reports_become_one_update_a_second_and_the_newest_counts', (
    tester,
  ) async {
    for (var over = 0; over <= 200; over++) {
      card.show(_at(300 - over, over: over));
    }
    expect(keeper.said, ['300 left']);

    await tester.pump(const Duration(seconds: 1));
    expect(keeper.said, ['300 left', '100 left']);

    await tester.pump(const Duration(seconds: 5));
    expect(keeper.said, hasLength(2), reason: 'nothing new, nothing said');

    card.show(_at(99, over: 201));
    expect(keeper.said.last, '99 left', reason: 'after a rest it is at once');
    card.clear();
  });

  testWidgets('the_bar_moves_inside_an_item_and_never_goes_back', (
    tester,
  ) async {
    Future<void> at(RunProgress progress) async {
      card.show(progress);
      await tester.pump(const Duration(seconds: 1));
    }

    await at(_at(3, over: 1));
    await at(_at(3, over: 1, share: 0.5));
    // Sent again from its start, and one more photo.
    await at(_at(4, over: 1));
    await at(_at(3, over: 2, share: 0.5));

    expect(keeper.bars, [250000, 375000, 375000, 500000]);
    await at(_at(3, over: 1, run: 2));
    expect(keeper.bars.last, 250000, reason: 'the next run has its own bar');
    card.clear();
  });

  testWidgets('a_run_that_is_let_go_says_nothing_more', (tester) async {
    card
      ..show(_at(2))
      ..show(_at(1, over: 1))
      ..clear();
    await tester.pump(const Duration(seconds: 2));

    expect(keeper.said, ['2 left']);
  });

  testWidgets('a_wait_before_the_run_is_named', (tester) async {
    card.waitFor(PhotosBackupHold.serverUnreachable);

    expect(
      (keeper.said.single, keeper.bars.single),
      ('Waiting for Stube', null),
    );
    card.clear();
  });
}
