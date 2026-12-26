// Save to device and Send a copy on the video page.

import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_photos/stube_photos.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/send_copy_fixture.dart';

const _assetId = 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-000000000001';

void main() {
  late Directory work;
  late AccountSession session;
  late FakeSharer sharer;
  late FakeSaver saver;
  late PhotosSendCopyService copies;
  final video = [0, 0, 0, 24, ...ascii.encode('ftypisom'), 1, 2, 3, 4, 5, 6];

  Future<void> open(
    WidgetTester tester, {
    PhotosSendCopyService? service,
    bool motion = false,
    List<int>? original,
    int Function()? originalStatus,
  }) async {
    await tester.runAsync(() async {
      work = await Directory.systemTemp.createTemp('photos-video-copy');
      session = await sendCopySession(
        Directory('${work.path}/locks')..createSync(),
      );
    });
    addTearDown(() => work.deleteSync(recursive: true));
    sharer = FakeSharer();
    saver = FakeSaver();
    copies =
        service ??
        PhotosSendCopyService(
          sharer: sharer,
          saver: saver,
          tempRoot: () async => work,
          sweepsShareCache: false,
        );
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        home: PhotosVideoPage(
          assetId: _assetId,
          motion: motion,
          session: session,
          isCurrent: () => true,
          createClient: ({required session, required isCurrent}) =>
              OwnerAlbumContentsClient(
                session: session,
                httpClient: MockClient((request) async {
                  final status = originalStatus?.call() ?? 200;
                  if (!request.url.path.endsWith('/original') ||
                      status == 200) {
                    return http.Response.bytes(original ?? video, 200);
                  }
                  return http.Response(
                    '{"type":"urn:stube:problem:forbidden","title":"Forbidden",'
                    '"status":$status}',
                    status,
                    headers: {'content-type': 'application/problem+json'},
                  );
                }),
                isCurrent: isCurrent,
                onAuthenticationFailure: (_) async {},
                endSessionOnAuthenticationFailure: false,
              ),
          onReauthenticationRequired: () {},
          copies: copies,
        ),
      ),
    );
    await tester.pump();
  }

  Future<void> run(WidgetTester tester) async {
    // Ends as soon as a copy arrived; a loaded machine needs the rest.
    for (var i = 0; i < 200; i++) {
      final arrived = saver.saved.isNotEmpty || sharer.shared.isNotEmpty;
      if (i >= 40 && arrived) {
        break;
      }
      await tester.runAsync(
        () => Future<void>.delayed(const Duration(milliseconds: 10)),
      );
      await tester.pump(const Duration(milliseconds: 10));
    }
  }

  test('a video over the limit says where to get it instead', () {
    for (final (action, what) in [
      (PhotosCopyAction.save, 'save'),
      (PhotosCopyAction.send, 'send'),
    ]) {
      expect(
        photosSendCopyFailureMessage(
          PhotosSendCopyStatus.tooLarge,
          action: action,
          video: true,
        ),
        'This video is too large to $what here. Open Stube in a browser to '
        'download it.',
      );
    }
  });

  testWidgets('a video is saved after the person agrees', (tester) async {
    await open(tester);

    await tester.tap(find.byTooltip('Save to device'));
    await tester.pump();
    expect(find.textContaining('the video was taken'), findsOneWidget);
    expect(find.textContaining('photo was taken'), findsNothing);
    await tester.tap(find.byKey(const ValueKey('photos-send-copy-confirm')));
    await run(tester);

    expect(saver.saved.single.file.mimeType, 'video/mp4');
    expect(find.text(photosSavedMessage), findsOneWidget);
  });

  testWidgets('a video is sent as the original alone', (tester) async {
    await open(tester);

    await tester.tap(find.byTooltip('Send copy'));
    await tester.pump();
    expect(find.text('Preview'), findsNothing);
    expect(find.textContaining('Remove metadata'), findsNothing);
    await tester.tap(find.byKey(const ValueKey('photos-send-copy-confirm')));
    await run(tester);

    expect(sharer.shared.single.file.name, 'Video.mp4');
  });

  for (final brand in ['dash', '3gp6', '3g2a', 'hvc1', 'msf1']) {
    testWidgets('a video of the MP4 kind $brand is still a video', (
      tester,
    ) async {
      await open(
        tester,
        original: [0, 0, 0, 24, ...ascii.encode('ftyp$brand'), 1, 2, 3, 4],
      );

      await tester.tap(find.byTooltip('Save to device'));
      await tester.pump();
      await tester.tap(find.byKey(const ValueKey('photos-send-copy-confirm')));
      await run(tester);

      expect(saver.saved.single.file.mimeType, 'video/mp4');
    });
  }

  testWidgets('an old QuickTime movie without a brand is a video', (
    tester,
  ) async {
    await open(
      tester,
      original: [0, 0, 0, 24, ...ascii.encode('moov'), 0, 0, 0, 0, 1, 2],
    );

    await tester.tap(find.byTooltip('Save to device'));
    await tester.pump();
    await tester.tap(find.byKey(const ValueKey('photos-send-copy-confirm')));
    await run(tester);

    expect(saver.saved.single.file.mimeType, 'video/quicktime');
  });

  testWidgets('a video of a type the app cannot name points to the browser', (
    tester,
  ) async {
    // The start of a WebM file.
    await open(
      tester,
      original: [0x1A, 0x45, 0xDF, 0xA3, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10],
    );

    await tester.tap(find.byTooltip('Save to device'));
    await tester.pump();
    await tester.tap(find.byKey(const ValueKey('photos-send-copy-confirm')));
    await run(tester);

    expect(saver.saved, isEmpty);
    expect(
      find.text(
        'This video cannot be saved here. Open Stube in a browser to '
        'download it.',
      ),
      findsOneWidget,
    );
  });

  testWidgets('a refused copy takes the actions away', (tester) async {
    var status = 200;
    await open(tester, originalStatus: () => status);
    // Access ends while the video is open.
    status = 403;

    await tester.tap(find.byTooltip('Save to device'));
    await tester.pump();
    await tester.tap(find.byKey(const ValueKey('photos-send-copy-confirm')));
    await run(tester);

    expect(saver.saved, isEmpty);
    expect(find.byTooltip('Save to device'), findsNothing);
    expect(find.byTooltip('Send copy'), findsNothing);
  });

  testWidgets('a motion clip offers neither', (tester) async {
    await open(tester, motion: true);

    expect(find.byTooltip('Save to device'), findsNothing);
    expect(find.byTooltip('Send copy'), findsNothing);
  });
}
