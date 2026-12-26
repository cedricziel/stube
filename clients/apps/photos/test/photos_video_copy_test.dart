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
                  return http.Response.bytes(video, 200);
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
    for (var i = 0; i < 40; i++) {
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

  testWidgets('a motion clip offers neither', (tester) async {
    await open(tester, motion: true);

    expect(find.byTooltip('Save to device'), findsNothing);
    expect(find.byTooltip('Send copy'), findsNothing);
  });
}
