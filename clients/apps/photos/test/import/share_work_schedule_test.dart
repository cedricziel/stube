// What the app asks Android for while a share is unfinished (photos-share-import 7.4): one piece of
// work of its own, over Wi-Fi unless a share was allowed to use mobile data.

import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:photos/import/foreground_import.dart';
import 'package:photos/import/share_work_schedule.dart';

ImportProgress at(
  ImportPhase phase, {
  String batch = 'b1',
  bool goesOnByItself = false,
}) => ImportProgress(
  batchId: batch,
  phase: phase,
  total: 1,
  settled: 0,
  leftOut: 0,
  bytesDone: 0,
  bytesTotal: 0,
  goesOnByItself: goesOnByItself,
);

void main() {
  late StreamController<ImportProgress> events;
  late Map<String, ImportProgress> now;
  late List<bool> asked;
  final mobile = <String>{};

  setUp(() {
    events = StreamController<ImportProgress>.broadcast(sync: true);
    now = {};
    asked = [];
    mobile.clear();
  });
  tearDown(() => events.close());

  ShareWorkSchedule follow() => ShareWorkSchedule(
    progress: events.stream,
    readings: () => [...now.values],
    usesMobileData: (batches) async => batches.any(mobile.contains),
    ask: ({required anyNetwork}) async => asked.add(anyNetwork),
  );

  Future<void> tell(ImportProgress p) async {
    now[p.batchId] = p;
    events.add(p);
    await pumpEventQueue();
  }

  test('an unfinished share asks once, over Wi-Fi', () async {
    follow();
    await tell(at(ImportPhase.sending));
    await tell(at(ImportPhase.sending));
    await tell(at(ImportPhase.paused, goesOnByItself: true));

    expect(asked, [false]);
  });

  test('allowing mobile data asks again', () async {
    follow();
    await tell(at(ImportPhase.paused, goesOnByItself: true));
    mobile.add('b1');
    await tell(at(ImportPhase.sending));

    expect(asked, [false, true]);
  });

  test(
    'a share that waits for the person, or is over, asks for nothing',
    () async {
      follow();
      await tell(at(ImportPhase.paused));
      await tell(at(ImportPhase.done, batch: 'b2'));

      expect(asked, isEmpty);
    },
  );

  test('a share after the last one was over asks again', () async {
    follow();
    await tell(at(ImportPhase.sending));
    await tell(at(ImportPhase.done));
    await tell(at(ImportPhase.sending, batch: 'b2'));

    expect(asked, [false, false]);
  });

  test('a share already unfinished is asked for at once', () async {
    now['b1'] = at(ImportPhase.paused, goesOnByItself: true);
    follow();
    await pumpEventQueue();

    expect(asked, [false]);
  });

  test('says whether anything is unfinished', () async {
    final schedule = follow();
    expect(schedule.unfinished, isFalse);
    await tell(at(ImportPhase.sending));
    expect(schedule.unfinished, isTrue);
    await tell(at(ImportPhase.paused));
    expect(schedule.unfinished, isFalse);
  });
}
