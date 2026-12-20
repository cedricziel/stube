// Opt-in host captures of the import queue screen (task 4.4): real widgets over a
// scripted source, synthetic counts, Day and Evening. Nothing runs unless
// PHOTOS_SCREEN_EXPORT_DIR is set; see test/README.md.
//
//   PHOTOS_SCREEN_EXPORT_DIR=/tmp/photos-import-queue "${FLUTTER_BIN:-flutter}" \
//     test test/import/import_queue_screen_capture_test.dart
import 'dart:io';
import 'dart:ui' as ui;

import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/import/foreground_import.dart';
import 'package:photos/import/import_queue_screen.dart';
import 'package:stube_ui/stube_ui.dart';

import 'row_source_support.dart';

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

  ImportProgress at(
    String id,
    ImportPhase phase,
    int settled, {
    int total = 5,
    int leftOut = 0,
    String? pausedFor,
  }) => ImportProgress(
    batchId: id,
    phase: phase,
    total: total,
    settled: settled,
    leftOut: leftOut,
    pausedFor: pausedFor,
  );

  final screens = <String, ScriptedQueue Function()?>{
    'queue': () {
      final q = ScriptedQueue(
        'c',
        ['b1', 'b2', 'b3', 'b4'],
        {
          'b1': at('b1', ImportPhase.sending, 2),
          'b2': at('b2', ImportPhase.paused, 1, pausedFor: 'waiting_for_wifi'),
          'b3': at('b3', ImportPhase.done, 1, total: 1, leftOut: 1),
          'b4': at('b4', ImportPhase.done, 5),
        },
      );
      q.rows.owedBatches.add('b4');
      return q;
    },
    'empty': () => ScriptedQueue('c', []),
    'unavailable': () => ScriptedQueue('c', null),
    'no-account': null,
  };

  for (final theme in {
    'day': StubeTheme.light(),
    'evening': StubeTheme.dark(),
  }.entries) {
    for (final screen in screens.entries) {
      testWidgets('captures ${screen.key}, ${theme.key}', (tester) async {
        final q = screen.value?.call();
        addTearDown(() async => q?.close());
        tester.view
          ..physicalSize = const Size(393, 852)
          ..devicePixelRatio = 1;
        addTearDown(tester.view.reset);
        await tester.pumpWidget(
          MaterialApp(
            debugShowCheckedModeBanner: false,
            theme: theme.value,
            home: RepaintBoundary(
              key: const ValueKey('capture'),
              child: ImportQueueScreen(source: q),
            ),
          ),
        );
        if (screen.key == 'unavailable') {
          q!.lists.addError(StateError('synthetic'));
        }
        await tester.pump(const Duration(milliseconds: 100));

        final boundary = tester.renderObject<RenderRepaintBoundary>(
          find.byKey(const ValueKey('capture')),
        );
        await tester.runAsync(() async {
          final image = await boundary.toImage(pixelRatio: 2);
          final data = await image.toByteData(format: ui.ImageByteFormat.png);
          await Directory(output!).create(recursive: true);
          await File('$output/import-${screen.key}-${theme.key}.png')
              .writeAsBytes(data!.buffer.asUint8List());
          image.dispose();
        });
      }, skip: skip != null);
    }
  }
}
