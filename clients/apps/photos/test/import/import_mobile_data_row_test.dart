// What the row of a share that waits for Wi-Fi offers: one button to use mobile data for that
// share, with what is left to send next to it when the engine knows it. Nothing for any other
// reason to wait, and one call per tap.

import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/import/foreground_import.dart';
import 'package:photos/import/import_mobile_data.dart';
import 'package:photos/import/import_progress_row.dart';
import 'package:stube_ui/stube_ui.dart';

import 'row_source_support.dart';

final class CellularSource extends ScriptedSource
    implements ImportMobileDataSource {
  CellularSource(super.reading);

  bool allowed = true;
  Completer<void>? gate;

  @override
  bool canUseMobileData(String batchId) => allowed;

  @override
  Future<void> useMobileData(String batchId) async {
    calls.add('useMobileData');
    await gate?.future;
  }
}

Widget host(ImportRowSource source) => MaterialApp(
  theme: StubeTheme.light(),
  home: Scaffold(
    body: SingleChildScrollView(
      child: ImportProgressRow(source: source, batchId: 'b1'),
    ),
  ),
);

final mobileData = find.byKey(const ValueKey('import-mobile-data'));

Future<void> open(WidgetTester tester, ImportRowSource source) async {
  await tester.pumpWidget(host(source));
  await tester.pump();
}

void main() {
  testWidgets('a_share_waiting_for_wifi_offers_mobile_data', (tester) async {
    final source = CellularSource(
      at(ImportPhase.paused, pausedFor: 'waiting_for_wifi'),
    );
    addTearDown(source.close);
    await open(tester, source);

    expect(mobileData, findsOneWidget);
    expect(find.text('Use mobile data for this share'), findsOneWidget);
  });

  testWidgets('the_size_left_is_said_when_it_is_known', (tester) async {
    final source = CellularSource(
      at(
        ImportPhase.paused,
        pausedFor: 'waiting_for_wifi',
        bytesDone: 1000000,
        bytesTotal: 13200000,
      ),
    );
    addTearDown(source.close);
    await open(tester, source);

    expect(
      find.text('Use mobile data for this share (12.2 MB)'),
      findsOneWidget,
    );
  });

  for (final reason in ['offline', 'user', null]) {
    testWidgets('a_share_paused_for_${reason ?? 'nothing'}_offers_none', (
      tester,
    ) async {
      final source = CellularSource(at(ImportPhase.paused, pausedFor: reason));
      addTearDown(source.close);
      await open(tester, source);

      expect(mobileData, findsNothing);
    });
  }

  testWidgets('a_source_that_says_no_offers_none', (tester) async {
    final source = CellularSource(
      at(ImportPhase.paused, pausedFor: 'waiting_for_wifi'),
    )..allowed = false;
    addTearDown(source.close);
    await open(tester, source);

    expect(mobileData, findsNothing);
  });

  testWidgets('a_source_without_the_door_offers_none', (tester) async {
    final source = ScriptedSource(
      at(ImportPhase.paused, pausedFor: 'waiting_for_wifi'),
    );
    addTearDown(source.close);
    await open(tester, source);

    expect(mobileData, findsNothing);
  });

  testWidgets('a_share_that_is_sending_offers_none', (tester) async {
    final source = CellularSource(at(ImportPhase.sending));
    addTearDown(source.close);
    await open(tester, source);

    expect(mobileData, findsNothing);
  });

  testWidgets('a_tap_asks_once_even_when_tapped_twice', (tester) async {
    final source = CellularSource(
      at(ImportPhase.paused, pausedFor: 'waiting_for_wifi'),
    )..gate = Completer<void>();
    addTearDown(source.close);
    await open(tester, source);

    await tester.tap(mobileData);
    await tester.pump();
    await tester.tap(mobileData, warnIfMissed: false);
    await tester.pump();

    expect(source.calls.where((c) => c == 'useMobileData'), hasLength(1));
    source.gate!.complete();
    await tester.pump();
  });

  group('the_size_words', () {
    test('say_decimal_units', () {
      expect(MobileDataWords.size(512), '512 B');
      expect(MobileDataWords.size(3200), '3.2 kB');
      expect(MobileDataWords.size(3200000), '3.2 MB');
      expect(MobileDataWords.size(120000000), '120 MB');
      expect(MobileDataWords.size(2500000000), '2.5 GB');
    });
  });
}
