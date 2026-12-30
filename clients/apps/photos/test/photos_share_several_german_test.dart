// The sheet that shares several photos in German, with "du" and with "Sie": the question, the
// progress and every answer. None of it is left in English, on a small phone too.

import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_photos/src/photos_share_several_panel.dart';
import 'package:stube_photos/stube_photos.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/german_screen.dart';

/// A share that a test answers.
class _Service extends Fake implements PhotosSendCopyService {
  late Completer<PhotosSendSeveralResult> answer;
  late void Function(int done, int total) progress;
  late Future<bool> Function(int ready, int total) partial;

  @override
  Future<PhotosSendSeveralResult> sendSeveral({
    required OwnerAlbumContentsClient client,
    required List<PhotosSendItem> items,
    required ThumbnailTransfer transfer,
    required bool Function() isCurrent,
    Rect? origin,
    bool removeMetadata = false,
    bool preview = false,
    void Function(int done, int total)? onProgress,
    Future<bool> Function(int ready, int total)? onPartial,
  }) {
    progress = onProgress!;
    partial = onPartial!;
    return (answer = Completer()).future;
  }
}

class _Client extends Fake implements OwnerAlbumContentsClient {}

void main() {
  for (final (language, scale) in [
    (StubeLanguage.german, 1.0),
    (StubeLanguage.germanFormal, 2.0),
  ]) {
    final formal = language == StubeLanguage.germanFormal;

    testWidgets('the_sheet_for_several_photos_is_in_${language.name}', (
      tester,
    ) async {
      tester.view.physicalSize = const Size(320, 640);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.reset);
      tester.platformDispatcher.textScaleFactorTestValue = scale;
      addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
      final service = _Service();

      void check() {
        expectGerman(tester, formal: formal);
        const left = {'Preview', 'Cancel', 'Remove metadata (JPEG only)'};
        expect(textsOnScreen(tester).where(left.contains), isEmpty);
      }

      Future<void> open({bool video = false, int count = 3}) async {
        await tester.pumpWidget(
          MaterialApp(
            key: UniqueKey(),
            theme: StubeTheme.light(),
            builder: (_, child) =>
                StubeLanguageScope(language: language, child: child!),
            // As in Hub, whose Photos pages are still in English.
            home: StubeUntranslated(
              child: Scaffold(
                body: PhotosShareSeveralPanel(
                  items: [
                    for (var i = 0; i < count; i++)
                      PhotosSendItem(assetId: 'a$i', video: video && i == 0),
                  ],
                  service: service,
                  client: _Client(),
                  isCurrent: () => true,
                  close: (_) {},
                ),
              ),
            ),
          ),
        );
        await tester.pump();
        check();
      }

      Future<void> tap(Finder button) async {
        await tester.ensureVisible(button);
        await tester.tap(button);
        await tester.pump(const Duration(milliseconds: 300));
        check();
      }

      await open(count: 1);
      expect(find.text('1 Foto teilen'), findsOneWidget);
      await open();
      expect(find.text('3 Fotos teilen'), findsOneWidget);
      await tap(find.byType(Switch));
      await tap(find.text('Vorschau'));
      await open(video: true);
      expect(find.text('3 Objekte teilen'), findsOneWidget);
      await tap(find.text('Vorschau'));

      await tap(find.byType(FilledButton));
      expect(find.text('1 von 3 wird vorbereitet'), findsOneWidget);
      service.progress(3, 3);
      await tester.pump();
      check();
      for (final ready in [1, 2]) {
        final shared = service.partial(ready, 3);
        await tester.pump();
        check();
        await tap(find.text('$ready teilen'));
        expect(await shared, isTrue);
      }
      service.answer.complete(
        const PhotosSendSeveralResult(PhotosSendCopyStatus.unavailable),
      );
      await tester.pump();
      check();

      for (final preview in [false, true]) {
        for (final (status, failed) in [
          (PhotosSendCopyStatus.shared, ['a0']),
          (PhotosSendCopyStatus.shared, ['a0', 'a1']),
          (PhotosSendCopyStatus.tooLarge, <String>[]),
          (PhotosSendCopyStatus.metadataNotRemoved, ['a0']),
          (PhotosSendCopyStatus.unconfirmed, <String>[]),
          (PhotosSendCopyStatus.signInRequired, <String>[]),
          (PhotosSendCopyStatus.failed, <String>[]),
        ]) {
          await open(video: true);
          if (preview) await tap(find.text('Vorschau'));
          await tap(find.byType(FilledButton));
          service.answer.complete(
            PhotosSendSeveralResult(status, failed: failed),
          );
          await tester.pump();
          check();
          expect(find.text('Zurück'), findsOneWidget);
        }
      }
    });
  }
}
