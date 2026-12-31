import 'dart:io';

import 'package:flutter/foundation.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/backup/account_scope.dart';
import 'package:photos/backup/library_source.dart' show LibraryAccess;
import 'package:photos/backup_pill.dart';
import 'package:photos/photos_backup_mobile_data.dart';
import 'package:photos/photos_backup_onboarding.dart';
import 'package:photos/photos_backup_status.dart';
import 'package:photos/photos_backup_status_screen.dart';
import 'package:photos/photos_library_navigation.dart';
import 'package:photos/texts/photos_texts.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_photos/stube_photos.dart';
import 'package:stube_ui/stube_ui.dart';

import '../../../packages/stube_ui/test/support/large_text.dart';
import 'support/bundled_font.dart';
import 'support/onboarding_ports.dart';
import 'support/send_copy_fixture.dart';

/// Every page of the app at 320 wide and 200% text.
void main() {
  setUpAll(loadBundledFont);

  testWidgets('the photo access page', (tester) async {
    useLargeTextPhone(tester);
    final ports = FakePorts();
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        home: Scaffold(
          body: PhotosBackupOnboarding(
            scope: const AccountScope(
              server: 'https://home.example.org',
              account: 'alex',
            ),
            ports: ports.ports,
            onFinished: (_) {},
          ),
        ),
      ),
    );
    ports.reads.single.complete(access(LibraryAccess.notDetermined));
    await tester.pumpAndSettle();

    expectReadable(tester);
    // A heading like the other pages before and after signing in.
    final title = find.text('Back up your photos and videos');
    expect(
      tester.widget<Text>(title).style,
      Theme.of(tester.element(title)).textTheme.titleLarge,
    );
    // The buttons follow the explanation instead of covering it.
    final explanation = find.textContaining('Stube Photos reads');
    expect(
      tester.getRect(find.text('Allow access')).top,
      greaterThan(tester.getRect(explanation).bottom),
    );
  });

  for (final language in StubeLanguage.values) {
    testWidgets(
      'access_rows_are_whole_on_a_narrow_phone, ${language.name}',
      (tester) async {
        useLargeTextPhone(tester);
        final ports = FakePorts();
        await tester.pumpWidget(
          MaterialApp(
            theme: StubeTheme.light(),
            builder: (_, child) =>
                StubeLanguageScope(language: language, child: child!),
            home: StubeTranslated(
              child: Scaffold(
                body: PhotosBackupOnboarding(
                  scope: const AccountScope(
                    server: 'https://home.example.org',
                    account: 'alex',
                  ),
                  ports: ports.ports,
                  onFinished: (_) {},
                ),
              ),
            ),
          ),
        );
        ports.reads.single.complete(access(LibraryAccess.notDetermined));
        await tester.pumpAndSettle();

        expectReadable(tester);
        final words = PhotosTexts.inLanguage(language).backupWords.setup;
        final last = find.text(
          defaultTargetPlatform == TargetPlatform.android
              ? words.locationExplanation
              : words.dontAllowMeans,
        );
        await tester.ensureVisible(last);
        await tester.pump();
        expect(last.hitTestable(), findsOneWidget);
      },
      variant: const TargetPlatformVariant({
        TargetPlatform.android,
        TargetPlatform.iOS,
      }),
    );
  }

  for (final language in StubeLanguage.values) {
    testWidgets('the_running_card_is_whole, ${language.name}', (tester) async {
      useLargeTextPhone(tester);
      await tester.pumpWidget(
        MaterialApp(
          theme: StubeTheme.light(),
          builder: (_, child) =>
              StubeLanguageScope(language: language, child: child!),
          home: StubeTranslated(
            child: PhotosBackupStatusScreen(
              status: ValueNotifier(
                PhotosBackupStatus(
                  phase: PhotosBackupPhase.backingUp,
                  progress: PhotosBackupProgress(
                    doneItems: 286,
                    totalItems: 1327,
                    currentName: 'IMG_2041.HEIC',
                    currentBytesSent: 2000000,
                    currentBytesTotal: 3400000,
                    doneBytes: 1200000000,
                    totalBytes: 5400000000,
                    startedAt: DateTime(2026, 12, 19, 17, 45),
                    currentId: 'now',
                    nextIds: const ['b', 'c', 'd'],
                    savedIds: const ['x', 'y', 'z'],
                  ),
                ),
              ),
              onRetryFailed: () {},
              destination: PhotosTexts.inLanguage(language)
                  .backupWords
                  .page
                  .onMobileData,
            ),
          ),
        ),
      );
      await tester.pump();

      expectReadable(tester);
    });
  }

  for (final language in StubeLanguage.values) {
    testWidgets('the_paused_card_is_whole, ${language.name}', (tester) async {
      useLargeTextPhone(tester);
      await tester.pumpWidget(
        MaterialApp(
          theme: StubeTheme.light(),
          builder: (_, child) =>
              StubeLanguageScope(language: language, child: child!),
          home: StubeTranslated(
            child: PhotosBackupStatusScreen(
              status: ValueNotifier(
                PhotosBackupStatus(
                  phase: PhotosBackupPhase.waiting,
                  hold: PhotosBackupHold.waitingForWifi,
                  heldSince: DateTime(2026, 12, 19, 17, 58),
                  savedCount: 412,
                  waitingCount: 915,
                ),
              ),
              notRecorded: 0,
              onRetryFailed: () {},
              onUseMobileData: (_, _) {},
            ),
          ),
        ),
      );
      await tester.pump();

      expectReadable(tester);
    });
  }

  for (final language in StubeLanguage.values) {
    testWidgets('the_mobile_data_question_is_whole, ${language.name}', (
      tester,
    ) async {
      useLargeTextPhone(tester);
      await tester.pumpWidget(
        MaterialApp(
          theme: StubeTheme.light(),
          builder: (_, child) =>
              StubeLanguageScope(language: language, child: child!),
          home: Builder(
            builder: (context) => TextButton(
              onPressed: () => askForMobileData(
                context,
                words: PhotosTexts.inLanguage(language).backupWords,
                items: 915,
                photos: 900,
              ),
              child: const Text('ask'),
            ),
          ),
        ),
      );
      await tester.tap(find.text('ask'));
      await tester.pumpAndSettle();

      expectReadable(tester);
      final allow = find.widgetWithText(
        FilledButton,
        PhotosTexts.inLanguage(language).backupWords.headline.allowMobileData,
      );
      await tester.ensureVisible(allow);
      await tester.pumpAndSettle();
      expect(allow.hitTestable(), findsOneWidget);
    });
  }

  for (final language in StubeLanguage.values) {
    testWidgets('the Library header, ${language.name}', (tester) async {
      useLargeTextPhone(tester);
      await tester.pumpWidget(
        MaterialApp(
          theme: StubeTheme.light(),
          builder: (_, child) =>
              StubeLanguageScope(language: language, child: child!),
          home: PhotosLibraryNavigation(
            library: const SizedBox.expand(),
            albums: const SizedBox.expand(),
            accountName: 'Alex',
            onAccount: () {},
            backupPill: BackupPill(
              read: () async => const BackupSummary(BackupPillKind.needsYou),
              running: () => false,
              onOpen: () {},
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();

      expectReadable(tester);
      // The backup says its words, on a line of its own.
      final says = PhotosTexts.inLanguage(language);
      final words = find.text(says.backupNeedsYou);
      expect(
        tester.getRect(words).top,
        greaterThanOrEqualTo(tester.getRect(find.byType(AppBar)).bottom),
      );
      // It starts where the title starts.
      final pill = find.ancestor(
        of: words,
        matching: find.byType(DecoratedBox),
      );
      final title = find.descendant(
        of: find.byType(AppBar),
        matching: find.text(says.library),
      );
      expect(tester.getRect(pill.first).left, tester.getRect(title).left);
      await tester.pumpWidget(const SizedBox.shrink());
    });
  }

  for (final language in StubeLanguage.values) {
    testWidgets('a video that cannot be played, ${language.name}', (
      tester,
    ) async {
      useLargeTextPhone(tester);
      // A small phone with its system bars, where the message is taller than its
      // room.
      tester.view.physicalSize = const Size(320, 568);
      tester.view.padding = const FakeViewPadding(top: 47, bottom: 34);
      addTearDown(tester.view.reset);
      final locks = (await tester.runAsync(
        () => Directory.systemTemp.createTemp('photos-large-text'),
      ))!;
      addTearDown(() => locks.deleteSync(recursive: true));
      final session = (await tester.runAsync(() => sendCopySession(locks)))!;
      await tester.pumpWidget(
        MaterialApp(
          theme: StubeTheme.light(),
          builder: (_, child) =>
              StubeLanguageScope(language: language, child: child!),
          home: PhotosVideoPage(
            assetId: 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-000000000001',
            session: session,
            isCurrent: () => true,
            createClient: ({required session, required isCurrent}) =>
                OwnerAlbumContentsClient(
                  session: session,
                  httpClient: MockClient((_) async => http.Response('', 200)),
                  isCurrent: isCurrent,
                  onAuthenticationFailure: (_) async {},
                  endSessionOnAuthenticationFailure: false,
                ),
            onReauthenticationRequired: () {},
          ),
        ),
      );
      // No player in a test, so opening it fails.
      for (var i = 0; i < 40; i++) {
        await tester.runAsync(
          () => Future<void>.delayed(const Duration(milliseconds: 5)),
        );
        await tester.pump(const Duration(milliseconds: 50));
      }

      expect(find.byType(StubeProblemView), findsOneWidget);
      expect(
        find.text("Can't play this video"),
        language == StubeLanguage.english ? findsOneWidget : findsNothing,
      );
      expectReadable(tester);
      final retry = find.byType(FilledButton);
      await tester.ensureVisible(retry);
      await tester.pump();
      expect(retry.hitTestable(), findsOneWidget);
    });
  }

  for (final language in StubeLanguage.values) {
    testWidgets('the motion player, ${language.name}', (tester) async {
      useLargeTextPhone(tester);
      // A small phone with its system bars, where the message is taller than its
      // room.
      tester.view.physicalSize = const Size(320, 568);
      tester.view.padding = const FakeViewPadding(top: 47, bottom: 34);
      addTearDown(tester.view.reset);
      final locks = (await tester.runAsync(
        () => Directory.systemTemp.createTemp('photos-large-text'),
      ))!;
      addTearDown(() => locks.deleteSync(recursive: true));
      final session = (await tester.runAsync(() => sendCopySession(locks)))!;
      await tester.pumpWidget(
        MaterialApp(
          theme: StubeTheme.light(),
          builder: (_, child) =>
              StubeLanguageScope(language: language, child: child!),
          home: PhotosVideoPage(
            assetId: 'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-000000000001',
            session: session,
            isCurrent: () => true,
            motion: true,
            createClient: ({required session, required isCurrent}) =>
                OwnerAlbumContentsClient(
                  session: session,
                  httpClient: MockClient((_) async => http.Response('', 200)),
                  isCurrent: isCurrent,
                  onAuthenticationFailure: (_) async {},
                  endSessionOnAuthenticationFailure: false,
                ),
            onReauthenticationRequired: () {},
          ),
        ),
      );
      // No player in a test, so opening it fails.
      for (var i = 0; i < 40; i++) {
        await tester.runAsync(
          () => Future<void>.delayed(const Duration(milliseconds: 5)),
        );
        await tester.pump(const Duration(milliseconds: 50));
      }

      // The whole title, on a line of its own.
      final title = find.text(
        language == StubeLanguage.english
            ? 'Motion photo'
            : 'Foto mit Bewegung',
      );
      expect(
        tester.getRect(title).top,
        greaterThanOrEqualTo(tester.getRect(find.byType(AppBar)).bottom),
      );
      // On one line, so it takes no more of the player's height than it has to.
      final drawn = tester.renderObject<RenderParagraph>(title);
      final lines = drawn
          .getBoxesForSelection(
            TextSelection(
              baseOffset: 0,
              extentOffset: drawn.text.toPlainText().length,
            ),
          )
          .map((box) => box.top.round())
          .toSet();
      expect(lines, hasLength(1));
      expectReadable(tester);
      final retry = find.byType(FilledButton);
      await tester.ensureVisible(retry);
      await tester.pump();
      expect(retry.hitTestable(), findsOneWidget);
    });

    testWidgets(
      'the motion title keeps clear of a side cutout, ${language.name}',
      (tester) async {
        useLargeTextPhone(tester);
        // On its side, with the camera cut into the left edge.
        tester.view.physicalSize = const Size(600, 390);
        tester.view.padding = const FakeViewPadding(left: 44);
        final locks = (await tester.runAsync(
          () => Directory.systemTemp.createTemp('photos-large-text'),
        ))!;
        addTearDown(() => locks.deleteSync(recursive: true));
        final session = (await tester.runAsync(() => sendCopySession(locks)))!;
        await tester.pumpWidget(
          MaterialApp(
            theme: StubeTheme.light(),
            builder: (_, child) =>
                StubeLanguageScope(language: language, child: child!),
            home: PhotosVideoPage(
              assetId:
                  'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-000000000001',
              session: session,
              isCurrent: () => true,
              motion: true,
              createClient: ({required session, required isCurrent}) =>
                  OwnerAlbumContentsClient(
                    session: session,
                    httpClient: MockClient((_) async => http.Response('', 200)),
                    isCurrent: isCurrent,
                    onAuthenticationFailure: (_) async {},
                    endSessionOnAuthenticationFailure: false,
                  ),
              onReauthenticationRequired: () {},
            ),
          ),
        );
        for (var i = 0; i < 10; i++) {
          await tester.runAsync(
            () => Future<void>.delayed(const Duration(milliseconds: 5)),
          );
          await tester.pump(const Duration(milliseconds: 50));
        }

        final title = find.text(
          language == StubeLanguage.english
              ? 'Motion photo'
              : 'Foto mit Bewegung',
        );
        expect(tester.getRect(title).left, greaterThanOrEqualTo(44));
      },
    );
  }
}
