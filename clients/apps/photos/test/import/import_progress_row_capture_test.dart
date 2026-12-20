// Opt-in host captures of the foreground progress row (task 4.3h): real widgets
// over a scripted source, synthetic counts, Day and Evening. Nothing runs
// unless PHOTOS_SCREEN_EXPORT_DIR is set; see test/README.md.
//
//   PHOTOS_SCREEN_EXPORT_DIR=/tmp/photos-import-row "${FLUTTER_BIN:-flutter}" \
//     test test/import/import_progress_row_capture_test.dart
import 'dart:async';
import 'dart:io';
import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/import/foreground_import.dart';
import 'package:photos/import/import_progress_row.dart';
import 'package:stube_ui/stube_ui.dart';

final class _Rows implements ImportRowSource {
  final readings = <String, ImportProgress>{};
  final owed = <String>{};
  final changes = StreamController<ImportProgress>.broadcast();
  final held = Completer<void>();

  @override
  Stream<ImportProgress> get progress => changes.stream;
  @override
  ImportProgress? current(String batchId) => readings[batchId];
  @override
  bool cleanupOwed(String batchId) => owed.contains(batchId);
  @override
  bool canCancel(String batchId) => true;
  @override
  bool canResume(String batchId) => true;
  @override
  Future<void> cancel(String batchId) async {
    if (batchId == 'cancelling') return held.future;
    throw StateError('synthetic failure');
  }

  Future<void> close() => changes.close();

  @override
  Future<void> resume(String batchId) async {}
  @override
  Future<void> retryCleanup(String batchId) async {}
}

ImportProgress _at(
  String id,
  ImportPhase phase,
  int settled, {
  int leftOut = 0,
  String? pausedFor,
}) => ImportProgress(
  batchId: id,
  phase: phase,
  total: 5,
  settled: settled,
  leftOut: leftOut,
  pausedFor: pausedFor,
);

void main() {
  final output = Platform.environment['PHOTOS_SCREEN_EXPORT_DIR'];
  final skip = output == null ? 'set PHOTOS_SCREEN_EXPORT_DIR' : null;
  final font =
      Platform.environment['PHOTOS_SCREEN_EXPORT_FONT'] ??
      '/System/Library/Fonts/Supplemental/Arial.ttf';

  setUpAll(() async {
    if (skip != null) return;
    TestWidgetsFlutterBinding.ensureInitialized();
    final bytes = ByteData.sublistView(await File(font).readAsBytes());
    for (final family in ['Atkinson Hyperlegible Next', 'Roboto']) {
      await (FontLoader(family)..addFont(Future.value(bytes))).load();
    }
    final icons = File(
      '${Platform.environment['FLUTTER_ROOT']}/bin/cache/artifacts/'
      'material_fonts/MaterialIcons-Regular.otf',
    );
    await (FontLoader(
          'MaterialIcons',
        )..addFont(Future.value(ByteData.sublistView(icons.readAsBytesSync()))))
        .load();
  });

  for (final theme in {
    'day': StubeTheme.light(),
    'evening': StubeTheme.dark(),
  }.entries) {
    testWidgets('captures the row in every state, ${theme.key}', (
      tester,
    ) async {
      final source = _Rows();
      addTearDown(source.close);
      source.readings.addAll({
        'preparing': _at('preparing', ImportPhase.preparing, 0),
        'uploading': _at('uploading', ImportPhase.sending, 2),
        'paused': _at('paused', ImportPhase.paused, 2, pausedFor: 'offline'),
        'cancelling': _at('cancelling', ImportPhase.sending, 2),
        'cancel-failed': _at('cancel-failed', ImportPhase.sending, 2),
        'done': _at('done', ImportPhase.done, 5),
        'done-left-out': _at('done-left-out', ImportPhase.done, 5, leftOut: 2),
        'cancelled': _at('cancelled', ImportPhase.cancelled, 2),
        'owed': _at('owed', ImportPhase.done, 5),
      });
      source.owed.add('owed');
      tester.view
        ..physicalSize = const Size(393, 1500)
        ..devicePixelRatio = 1;
      addTearDown(tester.view.reset);
      await tester.pumpWidget(
        MaterialApp(
          debugShowCheckedModeBanner: false,
          theme: theme.value,
          home: Scaffold(
            body: RepaintBoundary(
              key: const ValueKey('capture'),
              child: ColoredBox(
                color: theme.value.colorScheme.surface,
                child: ListView(
                  children: [
                    for (final id in source.readings.keys)
                      ImportProgressRow(
                        key: ValueKey(id),
                        source: source,
                        batchId: id,
                      ),
                  ],
                ),
              ),
            ),
          ),
        ),
      );
      for (final id in ['cancelling', 'cancel-failed']) {
        await tester.tap(
          find.descendant(
            of: find.byKey(ValueKey(id)),
            matching: find.byKey(const ValueKey('import-cancel')),
          ),
        );
        await tester.pump();
      }
      expect(tester.takeException(), isA<StateError>());
      await tester.pump(const Duration(milliseconds: 100));

      final boundary = tester.renderObject<RenderRepaintBoundary>(
        find.byKey(const ValueKey('capture')),
      );
      final image = await boundary.toImage(pixelRatio: 2);
      final data = await tester.runAsync(
        () => image.toByteData(format: ui.ImageByteFormat.png),
      );
      await tester.runAsync(() async {
        await Directory(output!).create(recursive: true);
        await File('$output/import-progress-row-${theme.key}.png')
            .writeAsBytes(data!.buffer.asUint8List());
      });
      image.dispose();
      source.held.complete();
      await tester.pump();
    }, skip: skip != null);
  }
}
