import 'dart:async';
import 'dart:convert';

import 'package:flutter/foundation.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/backup/backup_start.dart';
import 'package:photos/backup/icloud_download.dart';
import 'package:photos/backup/item_picture.dart';
import 'package:photos/backup/restore_check.dart';
import 'package:photos/byte_size.dart';
import 'package:photos/device_word.dart';
import 'package:photos/photos_backup_status.dart';
import 'package:photos/photos_backup_status_screen.dart';
import 'package:photos/texts/backup_headline_words_de.dart';
import 'package:stube_ui/stube_ui.dart';

final _now = DateTime(2026, 4, 20, 14, 30);

void main() {
  late ValueNotifier<PhotosBackupStatus?> status;
  late int retries;

  setUp(() {
    status = ValueNotifier(null);
    retries = 0;
  });

  tearDown(() => status.dispose());

  Future<void> show(
    WidgetTester tester,
    PhotosBackupStatus? first, {
    int? notRecorded = 0,
  }) async {
    status.value = first;
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        home: PhotosBackupStatusScreen(
          status: status,
          onRetryFailed: () => retries++,
          now: () => _now,
          notRecorded: notRecorded,
        ),
      ),
    );
  }

  PhotosBackupStatus held({DateTime? since, int? saved = 412}) =>
      PhotosBackupStatus(
        phase: PhotosBackupPhase.waiting,
        hold: PhotosBackupHold.waitingForWifi,
        heldSince: since,
        savedCount: saved,
        waitingCount: 915,
      );

  testWidgets(
    'a_paused_backup_says_since_when_and_what_is_only_on_this_phone',
    (tester) async {
      await show(tester, held(since: DateTime(2026, 4, 20, 17, 58)));

      // "Wi-Fi" does not break at its hyphen at large text.
      expect(find.text('Waiting for Wi-\u2060Fi'), findsOneWidget);
      expect(find.text('Paused at 5:58 PM'), findsOneWidget);
      expect(find.text('Goes on by itself on Wi-Fi'), findsOneWidget);
      expect(
        find.text(
          '412 of 1,327 items are saved on Stube. 915 are only on this phone '
          'for now, so keep them until backup finishes.',
        ),
        findsOneWidget,
      );
      expect(find.text('412 saved'), findsOneWidget);
      expect(find.text('915 waiting'), findsOneWidget);
      final mark = find.byWidgetPredicate(
        (w) => w is StubeIcon && w.name == 'cloud-off',
      );
      expect(mark, findsOneWidget);
      // The mark stands above the words, at their left edge.
      final title = tester.getTopLeft(find.text('Waiting for Wi-\u2060Fi'));
      expect(tester.getBottomLeft(mark).dy, lessThan(title.dy));
    },
  );

  testWidgets('what_is_not_saved_yet_stays_strong', (tester) async {
    await show(tester, held(since: DateTime(2026, 4, 20, 17, 58)));

    FontWeight? weight(Finder words) =>
        tester.widget<Text>(words).style!.fontWeight;
    final theme = StubeTheme.light().textTheme;
    expect(
      weight(find.textContaining('keep them until backup finishes')),
      theme.bodyStrong.fontWeight,
    );
    expect(
      weight(find.text('Paused at 5:58 PM')),
      theme.bodyMedium!.fontWeight,
    );
    expect(theme.bodyStrong.fontWeight, isNot(theme.bodyMedium!.fontWeight));
  });

  testWidgets('a_held_backup_calls_them_objekte_in_german', (tester) async {
    status.value = held();
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        home: StubeLanguageScope(
          language: StubeLanguage.german,
          child: PhotosBackupStatusScreen(
            status: status,
            onRetryFailed: () {},
            notRecorded: 0,
          ),
        ),
      ),
    );

    expect(
      find.textContaining('412 von 1.327 Objekten sind bei Stube gesichert.'),
      findsOneWidget,
    );
    expect(find.textContaining('Element'), findsNothing);
  });

  testWidgets('a_pause_the_app_did_not_see_begin_names_no_time', (
    tester,
  ) async {
    await show(tester, held());

    expect(find.textContaining('Paused at'), findsNothing);
  });

  testWidgets('a_library_that_is_not_counted_gets_no_library_numbers', (
    tester,
  ) async {
    await show(tester, held(), notRecorded: null);

    expect(find.textContaining('saved on Stube'), findsNothing);
    expect(find.textContaining('915 items aren’t'), findsOneWidget);
  });

  testWidgets('mobile_data_is_offered_with_photos_counted_only_when_known', (
    tester,
  ) async {
    final asked = <(int, int?)>[];
    Future<void> offer(
      PhotosBackupStatus shown, {
      required int? notRecorded,
    }) async {
      await tester.pumpWidget(
        MaterialApp(
          theme: StubeTheme.light(),
          home: PhotosBackupStatusScreen(
            status: ValueNotifier(shown),
            onRetryFailed: () {},
            onUseMobileData: (items, photos) => asked.add((items, photos)),
            notRecorded: notRecorded,
          ),
        ),
      );
    }

    final use = find.byKey(const ValueKey('photos-backup-use-mobile-data'));
    PhotosBackupStatus waitingFor(
      PhotosBackupHold hold, {
      bool ended = false,
      int waiting = 915,
      int photos = 900,
    }) => PhotosBackupStatus(
      phase: PhotosBackupPhase.waiting,
      hold: hold,
      holdEnded: ended,
      waitingCount: waiting,
      waitingPhotoCount: photos,
    );

    await offer(waitingFor(PhotosBackupHold.waitingForWifi), notRecorded: 0);
    await tester.tap(use);
    await offer(waitingFor(PhotosBackupHold.waitingForWifi), notRecorded: 5);
    await tester.tap(use);
    expect(asked, [(915, 900), (920, null)]);

    // Also where nothing goes on by itself: a press on mobile data does not wait.
    await offer(
      waitingFor(PhotosBackupHold.waitingForWifi, ended: true),
      notRecorded: 0,
    );
    expect(use, findsOneWidget);
    await offer(waitingFor(PhotosBackupHold.offline), notRecorded: 0);
    expect(use, findsNothing);
  });

  testWidgets('mobile_data_is_not_offered_when_only_videos_wait', (
    tester,
  ) async {
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        home: PhotosBackupStatusScreen(
          status: ValueNotifier(
            PhotosBackupStatus(
              phase: PhotosBackupPhase.waiting,
              hold: PhotosBackupHold.waitingForWifi,
              waitingCount: 3,
              waitingPhotoCount: 0,
            ),
          ),
          onRetryFailed: () {},
          onUseMobileData: (_, _) {},
          notRecorded: 0,
        ),
      ),
    );

    expect(
      find.byKey(const ValueKey('photos-backup-use-mobile-data')),
      findsNothing,
    );
  });

  test('the_mobile_data_question_says_objekte_in_german', () {
    for (final formal in [false, true]) {
      final words = GermanBackupHeadlineWords(formal: formal);
      expect(
        words.mobileDataQuestion(items: 3, photos: null, setting: 'Netz'),
        startsWith('3 Objekte warten.'),
      );
      expect(
        words.mobileDataQuestion(items: 1, photos: null, setting: 'Netz'),
        startsWith('1 Objekt wartet.'),
      );
    }
  });

  testWidgets('an_item_without_its_edit_is_named_beside_backed_up', (
    tester,
  ) async {
    await show(
      tester,
      PhotosBackupStatus(
        phase: PhotosBackupPhase.idle,
        withoutEditCount: 1,
        withoutEdit: const [(id: 'a|video', name: 'Video · 3 June 2026')],
      ),
      notRecorded: 0,
    );

    expect(find.text('1 item is backed up without your edit'), findsOneWidget);
    expect(
      find.textContaining('Edits or slow motion made on this'),
      findsOneWidget,
    );
    expect(find.text('Video · 3 June 2026'), findsOneWidget);
    expect(find.textContaining('not backed up'), findsNothing);
    expect(find.textContaining('All photos'), findsNothing);
    expect(find.text('Backed up'), findsOneWidget);
  });

  Future<void> openItem(
    WidgetTester tester,
    _Pictures pictures, {
    String id = 'A/L0/001|video',
  }) async {
    status.value = PhotosBackupStatus(
      phase: PhotosBackupPhase.idle,
      waitingCount: 1,
      waiting: [
        PhotosBackupWaitingItem(
          id: id,
          name: 'Row name',
          hold: PhotosBackupHold.originalCloud,
          detail: 'Error code: CloudPhotoLibraryErrorDomain.82',
        ),
      ],
    );
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        builder: (context, child) => MediaQuery(
          data: MediaQuery.of(context).copyWith(alwaysUse24HourFormat: true),
          child: child!,
        ),
        home: PhotosBackupStatusScreen(
          status: status,
          onRetryFailed: () {},
          now: () => _now,
          pictures: pictures,
        ),
      ),
    );
    await tester.pump();
    await tester.tap(find.text('Row name'));
    await tester.pumpAndSettle();
  }

  Finder inView(Finder finder) =>
      find.descendant(of: find.byType(Dialog), matching: finder);

  Uint8List shown(WidgetTester tester) =>
      (tester.widget<Image>(inView(find.byType(Image))).image as MemoryImage)
          .bytes;

  testWidgets('a_row_shows_its_picture_and_opens_it_large', (tester) async {
    final large = Uint8List.fromList(_pixel);
    final pictures = _Pictures(Future.value(large));
    await openItem(tester, pictures);

    expect(pictures.asked.toSet(), {'A/L0/001'});
    expect(identical(shown(tester), large), isTrue);
    expect(inView(find.text('Video')), findsOneWidget);
    expect(inView(find.text('Row name')), findsNothing);
    expect(
      inView(
        find.text(
          '3 Jun 2026, 14:32 · 1:05 · ${byteSize(2500000).replaceAll(' ', '\u00a0')}',
        ),
      ),
      findsOneWidget,
    );
    expect(
      inView(
        find.text(
          // Nothing in the large view can be pressed to try, so it names no button.
          PhotosBackupHold.originalCloud.messageOn(
            defaultTargetPlatform,
            button: PhotosBackupButton.none,
          ),
        ),
      ),
      findsOneWidget,
    );
    expect(
      inView(find.text('Error code: CloudPhotoLibraryErrorDomain.82')),
      findsOneWidget,
    );

    await tester.tap(find.byType(CloseButton));
    await tester.pumpAndSettle();
    expect(find.byType(CloseButton), findsNothing);
  });

  testWidgets('a_large_picture_that_never_comes_leaves_the_small_one', (
    tester,
  ) async {
    await openItem(
      tester,
      _Pictures(Completer<Uint8List?>().future),
      id: 'A/L0/001|photo',
    );

    expect(inView(find.text('Photo')), findsOneWidget);
    expect(identical(shown(tester), _pixel), isTrue);
    expect(inView(find.textContaining('3 Jun 2026, 14:32')), findsOneWidget);
    await tester.pump(const Duration(seconds: 11));
    expect(identical(shown(tester), _pixel), isTrue);
    expect(find.byType(CircularProgressIndicator), findsNothing);
  });

  testWidgets('the_top_card_speaks_the_apps_language', (tester) async {
    status.value = PhotosBackupStatus(
      phase: PhotosBackupPhase.paused,
      hold: PhotosBackupHold.storageFullAccount,
    );
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        home: StubeLanguageScope(
          language: StubeLanguage.germanFormal,
          child: PhotosBackupStatusScreen(
            status: status,
            onRetryFailed: () {},
            now: () => _now,
          ),
        ),
      ),
    );
    await tester.pump();

    expect(find.text('Sicherung'), findsOneWidget);
    expect(find.text('Ihr Speicher in Stube ist voll'), findsOneWidget);
    expect(find.textContaining('Geben Sie Speicher frei'), findsOneWidget);
  });

  testWidgets('german_progress_writes_sizes_with_a_comma', (tester) async {
    status.value = PhotosBackupStatus(
      phase: PhotosBackupPhase.backingUp,
      progress: const PhotosBackupProgress(
        doneItems: 12,
        totalItems: 40,
        currentName: 'IMG_0412.MOV',
        currentBytesSent: 3200000,
        currentBytesTotal: 18000000,
      ),
    );
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        home: StubeLanguageScope(
          language: StubeLanguage.german,
          child: PhotosBackupStatusScreen(
            status: status,
            onRetryFailed: () {},
            now: () => _now,
          ),
        ),
      ),
    );
    await tester.pump();

    expect(find.text('IMG_0412.MOV · 18,0 MB'), findsOneWidget);
    expect(find.text('12 von 40 in dieser Sicherung'), findsOneWidget);
  });

  testWidgets('the_lists_and_the_large_view_speak_the_apps_language', (
    tester,
  ) async {
    status.value = PhotosBackupStatus(
      phase: PhotosBackupPhase.idle,
      waitingCount: 1,
      waiting: const [
        PhotosBackupWaitingItem(
          id: 'A/L0/001|video',
          name: 'Row name',
          hold: PhotosBackupHold.originalCloud,
        ),
      ],
      tooLargeCount: 1,
    );
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        // Around the screen only, as where one signed-in page words itself.
        home: StubeLanguageScope(
          language: StubeLanguage.german,
          child: PhotosBackupStatusScreen(
            status: status,
            onRetryFailed: () {},
            now: () => _now,
            pictures: _Pictures(Future.value()),
          ),
        ),
      ),
    );
    await tester.pump();
    expect(find.text('Zu groß für Stube · 1'), findsOneWidget);
    expect(find.text('Ausstehend · 1'), findsOneWidget);

    await tester.tap(find.text('Row name'));
    await tester.pumpAndSettle();
    Finder inDialog(Finder finder) =>
        find.descendant(of: find.byType(Dialog), matching: finder);
    expect(inDialog(find.textContaining('3. Juni 2026')), findsOneWidget);
    expect(inDialog(find.textContaining('2,5\u00a0MB')), findsOneWidget);
    expect(
      inDialog(find.textContaining('iCloud hat es nicht')),
      findsOneWidget,
    );
  });

  testWidgets('a_stuck_row_offers_a_way_past_and_left_out_can_return', (
    tester,
  ) async {
    final pressed = <String>[];
    status.value = PhotosBackupStatus(
      phase: PhotosBackupPhase.idle,
      waitingCount: 2,
      waiting: const [
        PhotosBackupWaitingItem(
          id: 'a|photo',
          name: 'Stuck',
          hold: PhotosBackupHold.originalEdit,
          canLeaveOut: true,
          canUseOriginal: true,
        ),
      ],
      leftOutCount: 1,
      leftOut: const [
        PhotosBackupWaitingItem(
          id: 'b|photo',
          name: 'Skipped',
          hold: PhotosBackupHold.leftOut,
        ),
      ],
    );
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        home: PhotosBackupStatusScreen(
          status: status,
          onRetryFailed: () {},
          onLeaveOut: (id) => pressed.add('leave $id'),
          onTakeBack: (id) => pressed.add('back $id'),
          onUseOriginal: (id) => pressed.add('original $id'),
          now: () => _now,
        ),
      ),
    );
    await tester.pump();

    expect(find.text('Left out · 1'), findsOneWidget);
    expect(find.textContaining('backed up'), findsWidgets);
    expect(find.text('All photos and videos backed up'), findsNothing);
    // The buttons start where the text above them does.
    expect(
      tester.getTopLeft(find.text('Back up the original')).dx,
      tester.getTopLeft(find.text('Stuck')).dx,
    );
    await tester.tap(find.text('Back up the original'));
    await tester.tap(find.text('Leave out'));
    await tester.ensureVisible(find.text('Include again'));
    await tester.tap(find.text('Include again'));
    expect(pressed, ['original a|photo', 'leave a|photo', 'back b|photo']);
  });

  testWidgets('only_left_out_items_leave_the_backup_done', (tester) async {
    status.value = PhotosBackupStatus(
      phase: PhotosBackupPhase.idle,
      waitingCount: 1,
      leftOutCount: 1,
    );
    for (final (language, headline) in [
      (StubeLanguage.english, 'Backed up, 1 item left out'),
      (StubeLanguage.german, 'Gesichert, 1 Objekt ausgelassen'),
    ]) {
      await tester.pumpWidget(
        MaterialApp(
          theme: StubeTheme.light(),
          home: StubeLanguageScope(
            language: language,
            child: PhotosBackupStatusScreen(
              status: status,
              onRetryFailed: () {},
              now: () => _now,
            ),
          ),
        ),
      );
      await tester.pump();
      expect(find.text(headline), findsOneWidget);
    }
  });

  testWidgets('a_waiting_row_can_be_tried_again_and_shows_the_download', (
    tester,
  ) async {
    final pressed = <String>[];
    final download = ValueNotifier<ICloudDownload?>(null);
    addTearDown(download.dispose);
    status.value = PhotosBackupStatus(
      phase: PhotosBackupPhase.idle,
      waitingCount: 1,
      waiting: const [
        PhotosBackupWaitingItem(
          id: 'a|photo',
          name: 'Far away',
          hold: PhotosBackupHold.originalCloud,
        ),
      ],
    );
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        home: PhotosBackupStatusScreen(
          status: status,
          onRetryFailed: () {},
          onTryAgain: pressed.add,
          downloading: download,
          now: () => _now,
        ),
      ),
    );
    await tester.pump();

    expect(find.textContaining('Loading from iCloud'), findsNothing);
    // The reason names the button under it.
    expect(find.textContaining('press “Try again”'), findsOneWidget);
    expect(find.textContaining('Back up now'), findsNothing);
    await tester.tap(find.text('Try again'));
    expect(pressed, ['a|photo']);

    download.value = (localId: 'a', fraction: 0.4);
    await tester.pump();
    expect(find.text('Loading from iCloud: 40%'), findsOneWidget);
    expect(find.text('Try again'), findsNothing);
    expect(find.textContaining('iCloud did not deliver it'), findsNothing);

    // While a run goes there is no button to name.
    download.value = null;
    status.value = PhotosBackupStatus(
      phase: PhotosBackupPhase.backingUp,
      progress: const PhotosBackupProgress(doneItems: 0, totalItems: 1),
      waitingCount: 1,
      waiting: status.value!.waiting,
    );
    await tester.pump();
    expect(find.textContaining('iCloud did not deliver it'), findsOneWidget);
    expect(find.textContaining('press'), findsNothing);
  });

  CircularProgressIndicator ring(WidgetTester tester) =>
      tester.widget<CircularProgressIndicator>(
        find.byType(CircularProgressIndicator),
      );

  final retry = find.byKey(const ValueKey('photos-backup-retry-failed'));

  List<PhotosBackupWaitingItem> waiting(int n, PhotosBackupHold hold) => [
    for (var i = 0; i < n; i++)
      PhotosBackupWaitingItem(
        id: 'w$i',
        name: 'IMG_${1000 + i}.HEIC',
        hold: hold,
      ),
  ];

  group('after Stube was restored', () {
    Future<void> restored(
      WidgetTester tester,
      RestoreStatus restore, {
      bool checking = false,
      List<String?> heldUp = const [],
      PhotosBackupSelection? selection,
      bool off = false,
      VoidCallback? onDismiss,
      PhotosBackupStatus? shown,
    }) async {
      status.value = shown ?? PhotosBackupStatus(phase: PhotosBackupPhase.idle);
      await tester.pumpWidget(
        MaterialApp(
          theme: StubeTheme.light(),
          home: PhotosBackupStatusScreen(
            status: status,
            onRetryFailed: () => retries++,
            now: () => _now,
            start: const BackupStartsAllTime(),
            selection: selection,
            restore: RestoreNotice(
              status: restore,
              checking: checking,
              heldUp: heldUp,
              off: off,
              onDismiss: onDismiss ?? () {},
            ),
          ),
        ),
      );
    }

    RestoreStatus of({
      bool pending = false,
      int resent = 0,
      int notOnPhone = 0,
      int notCovered = 0,
      bool report = false,
      bool unanswered = false,
    }) => RestoreStatus(
      pending: pending,
      restored: true,
      resent: resent,
      notOnPhone: notOnPhone,
      notCovered: notCovered,
      report: report,
      unanswered: unanswered,
    );

    final dismiss = find.byKey(const ValueKey('photos-backup-restore-dismiss'));

    testWidgets('a_pending_check_claims_nothing', (tester) async {
      await restored(tester, of(pending: true), checking: true);

      expect(
        find.text(
          'Stube was restored from an older backup. Checking that your '
          'photos are still there…',
        ),
        findsOneWidget,
      );
      expect(find.text('All photos and videos backed up'), findsNothing);
      expect(find.textContaining('backed up'), findsNothing);
      expect(dismiss, findsNothing);
    });

    testWidgets('a_check_the_server_did_not_answer_says_so', (tester) async {
      await restored(tester, of(pending: true, unanswered: true));

      expect(
        find.textContaining(
          'Stube didn’t answer for some items. It checks again later.',
        ),
        findsOneWidget,
      );
      expect(find.text('All photos and videos backed up'), findsNothing);
    });

    testWidgets('the_shared_album_that_holds_it_up_is_named', (tester) async {
      await restored(tester, of(pending: true), heldUp: ['Trip']);

      expect(
        find.textContaining(
          'Stube can’t read the shared album “Trip”, so the check stays open. '
          'To finish without it, choose only selected ones and switch it off '
          'under “Folders on this phone”.',
        ),
        findsOneWidget,
      );
    });

    testWidgets('an_album_without_a_name_is_still_said', (tester) async {
      await restored(tester, of(pending: true), heldUp: [null]);

      expect(
        find.textContaining(
          'Stube can’t read a shared album, so the check stays open. '
          'To finish without it, choose only selected ones and switch it off '
          'under “Folders on this phone”.',
        ),
        findsOneWidget,
      );
    });

    testWidgets('what_is_sent_again_is_counted', (tester) async {
      await restored(tester, of(report: true, resent: 12));

      expect(
        find.text(
          'Stube was restored. 12 items were missing and will be sent '
          'again.',
        ),
        findsOneWidget,
      );
    });

    testWidgets('with_backup_off_nothing_is_said_to_be_on_its_way', (
      tester,
    ) async {
      await restored(tester, of(report: true, resent: 1), off: true);

      expect(
        find.text(
          'Stube was restored. 1 item was missing and will be sent again '
          'once backup is on.',
        ),
        findsOneWidget,
      );
    });

    testWidgets('nothing_lost_is_said_and_can_be_put_away', (tester) async {
      var dismissed = 0;
      await restored(tester, of(report: true), onDismiss: () => dismissed++);

      expect(
        find.text(
          'Stube was restored. Everything this phone sent since then is '
          'still there.',
        ),
        findsOneWidget,
      );
      await tester.tap(dismiss);
      expect(dismissed, 1);
    });

    testWidgets('what_is_gone_is_counted', (tester) async {
      await restored(tester, of(report: true, notOnPhone: 3, notCovered: 1));

      expect(find.text('Stube was restored.'), findsOneWidget);
      expect(
        find.text(
          '3 items are gone from Stube and couldn’t be found on this phone.',
        ),
        findsOneWidget,
      );
      expect(
        find.text(
          '1 item is gone from Stube and is not part of what is backed '
          'up now.',
        ),
        findsOneWidget,
      );
      expect(find.textContaining('still there'), findsNothing);
    });

    testWidgets('limited_access_does_not_say_they_are_not_there', (
      tester,
    ) async {
      await restored(
        tester,
        of(report: true, notOnPhone: 3),
        selection: const PhotosBackupSelection(5),
      );

      expect(
        find.text(
          '3 items are gone from Stube. Stube can’t see all your photos, '
          'so it can’t send them again.',
        ),
        findsOneWidget,
      );
      expect(find.textContaining('couldn’t be found'), findsNothing);
    });

    testWidgets('a_dismissed_check_says_nothing', (tester) async {
      await restored(tester, of());

      expect(find.textContaining('restored'), findsNothing);
      expect(dismiss, findsNothing);
      expect(find.text('All photos and videos backed up'), findsOneWidget);
    });
  });

  testWidgets('an_unread_shared_item_is_named', (tester) async {
    await show(
      tester,
      PhotosBackupStatus(
        phase: PhotosBackupPhase.idle,
        waitingCount: 2,
        unreadSharedCount: 2,
      ),
    );

    expect(
      find.text(
        '2 items couldn’t be read from iCloud. Stube tries again later.',
      ),
      findsOneWidget,
    );
    expect(find.text('All photos and videos backed up'), findsNothing);
  });

  testWidgets('what_the_phone_mixed_up_is_one_message', (tester) async {
    await show(
      tester,
      PhotosBackupStatus(
        phase: PhotosBackupPhase.idle,
        waitingCount: 22,
        unreadSharedCount: 22,
        mixedUpCount: 22,
      ),
    );

    expect(find.text('Backed up, except 22 items'), findsOneWidget);
    expect(find.textContaining('Wrong picture on this'), findsOneWidget);
    expect(
      find.textContaining('different photos or videos for 22 items'),
      findsOneWidget,
    );
    expect(find.textContaining('Waiting ·'), findsNothing);
    expect(find.textContaining('couldn’t be read from iCloud'), findsNothing);
    expect(find.text('Leave out'), findsNothing);
  });

  group('a run that ended because the system took all it takes', () {
    testWidgets('says more photos go out with the next backup, no last time', (
      tester,
    ) async {
      await show(
        tester,
        PhotosBackupStatus(
          phase: PhotosBackupPhase.waiting,
          hold: PhotosBackupHold.systemFull,
          holdEnded: true,
          lastRun: DateTime(2026, 4, 19, 9),
          waitingCount: 40,
          sentCount: 12,
        ),
      );

      expect(
        find.text(
          'More items go with the next backup. '
          'Press “Back up now” to carry on.',
        ),
        findsOneWidget,
      );
      expect(find.textContaining('Up to date'), findsNothing);
      expect(
        find.textContaining('All photos and videos backed up'),
        findsNothing,
      );
      expect(find.textContaining('Last backup'), findsNothing);
    });
  });

  group('items sent and not confirmed yet', () {
    final line = find.byKey(const ValueKey('photos-backup-sent-confirming'));

    testWidgets('are counted apart, and are not backed up', (tester) async {
      await show(
        tester,
        PhotosBackupStatus(
          phase: PhotosBackupPhase.idle,
          waitingCount: 3,
          sentCount: 2,
        ),
      );

      expect(find.text('Sent, confirming: 2 items'), findsOneWidget);
      expect(find.text('3 items not backed up'), findsOneWidget);
    });

    testWidgets('one item reads in the singular', (tester) async {
      await show(
        tester,
        PhotosBackupStatus(
          phase: PhotosBackupPhase.idle,
          waitingCount: 2,
          sentCount: 1,
        ),
      );

      expect(find.text('Sent, confirming: 1 item'), findsOneWidget);
    });

    testWidgets('none says nothing', (tester) async {
      await show(
        tester,
        PhotosBackupStatus(phase: PhotosBackupPhase.idle, waitingCount: 3),
      );

      expect(line, findsNothing);
    });
  });

  group('with automatic backup on', () {
    Future<void> showOn(
      WidgetTester tester,
      PhotosBackupStatus shown, {
      bool automatic = true,
      int? notRecorded = 0,
    }) async {
      status.value = shown;
      await tester.pumpWidget(
        MaterialApp(
          theme: StubeTheme.light(),
          home: PhotosBackupStatusScreen(
            status: status,
            onRetryFailed: () => retries++,
            now: () => _now,
            notRecorded: notRecorded,
            automatic: automatic,
          ),
        ),
      );
    }

    PhotosBackupStatus left(
      PhotosBackupHold row, {
      PhotosBackupPhase phase = PhotosBackupPhase.idle,
      PhotosBackupHold? hold,
      bool ended = false,
    }) => PhotosBackupStatus(
      phase: phase,
      hold: hold,
      holdEnded: ended,
      waitingCount: 2,
      waiting: waiting(2, row),
    );

    final press = find.textContaining('Back up now');
    final goesWithNext = find.text('Goes with the next automatic backup');
    final carriesOn = find.text('The next automatic backup carries on.');

    testWidgets('a row and the headline say what happens by itself', (
      tester,
    ) async {
      await showOn(tester, left(PhotosBackupHold.notStarted));
      expect(find.text('2 items not backed up'), findsOneWidget);
      expect(carriesOn, findsOneWidget);
      expect(goesWithNext, findsNWidgets(2));
      expect(press, findsNothing);

      await showOn(tester, left(PhotosBackupHold.notStarted), automatic: false);
      expect(press, findsNWidgets(2));
      expect(carriesOn, findsNothing);
      expect(goesWithNext, findsNothing);
    });

    testWidgets('a wait that ended goes on by itself', (tester) async {
      await showOn(
        tester,
        left(
          PhotosBackupHold.notStarted,
          phase: PhotosBackupPhase.waiting,
          hold: PhotosBackupHold.waitingForWifi,
          ended: true,
        ),
      );
      expect(find.text('Waiting for Wi-\u2060Fi'), findsOneWidget);
      expect(find.text('Goes on by itself on Wi-Fi'), findsOneWidget);
      expect(press, findsNothing);
    });

    testWidgets('a busy server and unread items are tried again', (
      tester,
    ) async {
      for (final hold in [
        PhotosBackupHold.serverStillBusy,
        PhotosBackupHold.waitingForOriginal,
      ]) {
        await showOn(
          tester,
          left(
            PhotosBackupHold.stillWaiting,
            phase: PhotosBackupPhase.paused,
            hold: hold,
          ),
        );
        expect(
          find.textContaining('The next automatic backup tries again.'),
          findsWidgets,
        );
        expect(press, findsNothing);
      }
    });

    testWidgets('new items go with the next one', (tester) async {
      await showOn(
        tester,
        PhotosBackupStatus(phase: PhotosBackupPhase.idle),
        notRecorded: 3,
      );
      expect(
        find.text(
          '3 items are not backed up yet. The next automatic backup carries on.',
        ),
        findsOneWidget,
      );
    });

    testWidgets('what needs the person promises nothing by itself', (
      tester,
    ) async {
      for (final hold in [
        PhotosBackupHold.signInRequired,
        PhotosBackupHold.accessRequired,
        PhotosBackupHold.storageFullAccount,
      ]) {
        await showOn(
          tester,
          left(
            PhotosBackupHold.notStarted,
            phase: PhotosBackupPhase.paused,
            hold: hold,
          ),
          notRecorded: 3,
        );
        expect(find.textContaining('automatic backup'), findsNothing);
        expect(press, findsWidgets);
      }
      await showOn(tester, left(PhotosBackupHold.tooLarge));
      expect(find.textContaining('automatic backup'), findsNothing);
    });
  });

  group('items no run has looked at', () {
    Future<void> showClean(
      WidgetTester tester,
      int? notRecorded, {
      PhotosBackupStatus? shown,
      PhotosBackupSelection? selection,
    }) async {
      status.value = shown ?? PhotosBackupStatus(phase: PhotosBackupPhase.idle);
      await tester.pumpWidget(
        MaterialApp(
          theme: StubeTheme.light(),
          home: PhotosBackupStatusScreen(
            status: status,
            onRetryFailed: () => retries++,
            now: () => _now,
            selection: selection,
            notRecorded: notRecorded,
          ),
        ),
      );
    }

    testWidgets('are named with their number, never up to date', (
      tester,
    ) async {
      for (final (count, words) in [
        (53, '53 items are not backed up yet. Press “Back up now”.'),
        (1, '1 item is not backed up yet. Press “Back up now”.'),
      ]) {
        await showClean(tester, count);

        expect(find.text(words), findsOneWidget);
        expect(find.textContaining('up to date'), findsNothing);
      }
    });

    testWidgets('are named beside a selection too', (tester) async {
      await showClean(tester, 2, selection: const PhotosBackupSelection(5));

      expect(
        find.text('2 items are not backed up yet. Press “Back up now”.'),
        findsOneWidget,
      );
      expect(find.textContaining('you selected are backed up'), findsNothing);
    });

    testWidgets('are named below what else is not backed up', (tester) async {
      await showClean(
        tester,
        3,
        shown: PhotosBackupStatus(
          phase: PhotosBackupPhase.idle,
          waitingCount: 2,
        ),
      );

      expect(
        find.text('3 items are not backed up yet. Press “Back up now”.'),
        findsOneWidget,
      );
    });

    testWidgets('while they are counted, says it is still looking', (
      tester,
    ) async {
      status.value = PhotosBackupStatus(phase: PhotosBackupPhase.idle);
      await tester.pumpWidget(
        MaterialApp(
          theme: StubeTheme.light(),
          home: PhotosBackupStatusScreen(
            status: status,
            onRetryFailed: () => retries++,
            now: () => _now,
            notRecorded: null,
            counting: true,
          ),
        ),
      );

      expect(
        find.text('Checking for photos that aren’t backed up yet…'),
        findsOneWidget,
      );
      await showClean(tester, null);
      expect(
        find.text('Checking for photos that aren’t backed up yet…'),
        findsNothing,
      );
    });

    testWidgets('uncounted, nothing is said of the last backup', (
      tester,
    ) async {
      await showClean(tester, null);

      expect(find.text('Nothing waiting to back up'), findsOneWidget);
      expect(find.textContaining('at the last backup'), findsNothing);
      expect(find.textContaining('up to date'), findsNothing);
    });
  });

  group('only some photos may be read', () {
    Future<void> showSelection(
      WidgetTester tester,
      int? selected, {
      BackupStart start = const BackupStartsAllTime(),
      PhotosBackupStatus? shown,
    }) async {
      status.value = shown ?? PhotosBackupStatus(phase: PhotosBackupPhase.idle);
      await tester.pumpWidget(
        MaterialApp(
          theme: StubeTheme.light(),
          home: PhotosBackupStatusScreen(
            status: status,
            onRetryFailed: () {},
            start: start,
            selection: PhotosBackupSelection(selected),
            now: () => _now,
          ),
        ),
      );
    }

    testWidgets('never says the backup is up to date', (tester) async {
      await showSelection(tester, 3);

      expect(
        find.text('The 3 items you selected are backed up'),
        findsOneWidget,
      );
      expect(find.text('Your other photos are not backed up.'), findsOneWidget);
      expect(find.text('All photos and videos backed up'), findsNothing);
    });

    testWidgets('one item and an unknown number are worded', (tester) async {
      await showSelection(tester, 1);
      expect(find.text('The item you selected is backed up'), findsOneWidget);

      await showSelection(tester, null);
      expect(
        find.text('The photos and videos you selected are backed up'),
        findsOneWidget,
      );
    });

    testWidgets('access that cannot be told claims nothing', (tester) async {
      status.value = PhotosBackupStatus(phase: PhotosBackupPhase.idle);
      await tester.pumpWidget(
        MaterialApp(
          theme: StubeTheme.light(),
          home: PhotosBackupStatusScreen(
            status: status,
            onRetryFailed: () {},
            selection: const PhotosBackupSelection.unknown(),
            now: () => _now,
          ),
        ),
      );

      expect(find.text('Nothing waiting to back up'), findsOneWidget);
      expect(find.text('All photos and videos backed up'), findsNothing);
      expect(find.textContaining('other photos'), findsNothing);
    });

    testWidgets('a start day is named', (tester) async {
      await showSelection(
        tester,
        3,
        start: BackupStartsOn(DateTime(2026, 1, 2)),
      );

      expect(
        find.text('The 3 items you selected from 2 Jan 2026 on are backed up'),
        findsOneWidget,
      );
    });

    testWidgets('what is left is still said, with the line below', (
      tester,
    ) async {
      await showSelection(
        tester,
        3,
        shown: PhotosBackupStatus(
          phase: PhotosBackupPhase.idle,
          waitingCount: 1,
          waiting: waiting(1, PhotosBackupHold.waitingForLocation),
        ),
      );

      expect(find.text('1 item not backed up'), findsOneWidget);
      expect(find.text('Your other photos are not backed up.'), findsOneWidget);
    });
  });

  group('why an item was not read', () {
    PhotosBackupStatus held(PhotosBackupHold hold) => PhotosBackupStatus(
      phase: PhotosBackupPhase.idle,
      waitingCount: 1,
      waiting: waiting(1, hold),
    );

    testWidgets('the location it may not read', (tester) async {
      await show(tester, held(PhotosBackupHold.waitingForLocation));

      expect(
        find.text('Waits until you allow access to its location'),
        findsOneWidget,
      );
      expect(find.text('All photos and videos backed up'), findsNothing);
    });

    testWidgets(
      'a phone or iCloud that did not hand it out',
      (tester) async {
        await show(tester, held(PhotosBackupHold.unreadableOriginal));

        expect(
          find.text(
            defaultTargetPlatform == TargetPlatform.android
                ? 'Could not be read from this phone. Check that it opens on '
                      'your phone, then press “Back up now”.'
                : 'Could not be read from this iPhone or iCloud. Open it '
                      'once in Photos, then press “Back up now”.',
          ),
          findsOneWidget,
        );
      },
      variant: const TargetPlatformVariant({
        TargetPlatform.android,
        TargetPlatform.iOS,
      }),
    );

    testWidgets('a run that waits only for the location says what to do', (
      tester,
    ) async {
      await show(
        tester,
        PhotosBackupStatus(
          phase: PhotosBackupPhase.paused,
          hold: PhotosBackupHold.fromCode('waiting-for-location'),
        ),
      );

      expect(
        find.text(
          'Your photos wait until you allow access to their location: open '
          'Settings and allow Stube Photos to use your photos and their '
          'location. Then press “Back up now”.',
        ),
        findsOneWidget,
      );
    });

    testWidgets('Android names no iCloud in the headline', (tester) async {
      await show(
        tester,
        PhotosBackupStatus(
          phase: PhotosBackupPhase.paused,
          hold: PhotosBackupHold.waitingForOriginal,
        ),
      );

      expect(find.textContaining('iCloud'), findsNothing);
      expect(
        find.textContaining('could not be read from this phone, so'),
        findsOneWidget,
      );
    }, variant: TargetPlatformVariant.only(TargetPlatform.android));
  });

  group('state', () {
    testWidgets('loading says what is awaited and shows nothing else', (
      tester,
    ) async {
      await show(tester, null);

      expect(find.byType(StubeLoading), findsOneWidget);
      expect(find.text('Reading the backup state'), findsOneWidget);
      expect(retry, findsNothing);
    });

    testWidgets('uploading_shows_12_of_40', (tester) async {
      await show(
        tester,
        PhotosBackupStatus(
          phase: PhotosBackupPhase.backingUp,
          progress: const PhotosBackupProgress(
            doneItems: 12,
            totalItems: 40,
            currentName: 'IMG_0412.MOV',
            currentBytesSent: 3200000,
            currentBytesTotal: 18000000,
          ),
          lastRun: _now.subtract(const Duration(days: 1, hours: 2)),
        ),
      );

      expect(find.text('Backing up'), findsOneWidget);
      expect(find.text('12 of 40 in this backup'), findsOneWidget);
      expect(find.text('28 to go'), findsOneWidget);
      expect(find.text('IMG_0412.MOV · 18.0 MB'), findsOneWidget);
      expect(
        tester
            .widget<LinearProgressIndicator>(
              find.byType(LinearProgressIndicator),
            )
            .value,
        closeTo(3.2 / 18, 0.001),
        reason: 'the file has its own bar',
      );
      expect(find.text('Last backup: yesterday at 12:30 PM'), findsOneWidget);
      expect(ring(tester).value, 0.3);
      expect(find.text('30%'), findsOneWidget);
      expect(retry, findsNothing);
      expect(find.byType(StubeMessageBlock), findsNothing);
    });

    testWidgets('progress updates in place when the state changes', (
      tester,
    ) async {
      PhotosBackupStatus at(int done) => PhotosBackupStatus(
        phase: PhotosBackupPhase.backingUp,
        progress: PhotosBackupProgress(doneItems: done, totalItems: 40),
      );
      await show(tester, at(12));

      status.value = at(13);
      await tester.pump();

      expect(find.text('27 to go'), findsOneWidget);
      expect(find.text('28 to go'), findsNothing);
      // No bytes known: no byte line, and the ring stays.
      expect(find.textContaining(' of 18'), findsNothing);
    });

    testWidgets('where_a_run_sends_is_said_while_it_goes', (tester) async {
      status.value = PhotosBackupStatus(
        phase: PhotosBackupPhase.backingUp,
        progress: const PhotosBackupProgress(doneItems: 0, totalItems: 1),
      );
      await tester.pumpWidget(
        MaterialApp(
          theme: StubeTheme.light(),
          home: PhotosBackupStatusScreen(
            status: status,
            onRetryFailed: () {},
            destination: 'On Wi-Fi',
            now: () => _now,
          ),
        ),
      );

      expect(find.text('Backing up'), findsOneWidget);
      expect(find.text('On Wi-Fi'), findsOneWidget);

      status.value = PhotosBackupStatus(phase: PhotosBackupPhase.idle);
      await tester.pump();

      expect(find.textContaining('On Wi-Fi'), findsNothing);
    });

    testWidgets('the_running_card_says_since_when_and_puts_the_ring_on_top', (
      tester,
    ) async {
      tester.platformDispatcher.textScaleFactorTestValue = 2;
      addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
      await show(
        tester,
        PhotosBackupStatus(
          phase: PhotosBackupPhase.backingUp,
          progress: PhotosBackupProgress(
            doneItems: 286,
            totalItems: 1327,
            startedAt: DateTime(2026, 12, 19, 17, 45),
          ),
        ),
      );

      final since = find.text('started 5:45 PM');
      expect(since, findsOneWidget);
      expect(
        tester.getRect(find.byType(CircularProgressIndicator)).bottom,
        lessThanOrEqualTo(tester.getRect(find.text('Backing up')).top),
      );
      // Nothing is promised about when it ends.
      expect(find.textContaining('remaining'), findsNothing);
      // No bytes known: no bar for a file.
      expect(find.byType(LinearProgressIndicator), findsNothing);
    });

    testWidgets('up_next_and_just_saved_show_the_phones_pictures', (
      tester,
    ) async {
      final handle = tester.ensureSemantics();
      await show(
        tester,
        PhotosBackupStatus(
          phase: PhotosBackupPhase.backingUp,
          progress: const PhotosBackupProgress(
            doneItems: 286,
            totalItems: 1327,
            currentId: 'now',
            nextIds: ['b', 'c', 'd', 'e'],
            savedIds: ['x', 'y'],
          ),
        ),
      );

      expect(find.text('Up next'), findsOneWidget);
      expect(find.text('1,041 to go'), findsOneWidget);
      expect(find.text('Just saved'), findsOneWidget);
      // The one being sent and three that wait; no pictures are given here, so plain tiles.
      expect(find.bySemanticsLabel('Being backed up'), findsOneWidget);
      expect(find.bySemanticsLabel('Waiting for backup'), findsNWidgets(3));
      expect(find.bySemanticsLabel('Backed up'), findsNWidgets(2));
      handle.dispose();
    });

    testWidgets('the_start_time_follows_the_phones_clock_setting', (
      tester,
    ) async {
      status.value = PhotosBackupStatus(
        phase: PhotosBackupPhase.backingUp,
        progress: PhotosBackupProgress(
          doneItems: 286,
          totalItems: 1327,
          startedAt: DateTime(2026, 12, 19, 17, 45),
        ),
      );
      await tester.pumpWidget(
        MaterialApp(
          theme: StubeTheme.light(),
          builder: (context, child) => MediaQuery(
            data: MediaQuery.of(context).copyWith(alwaysUse24HourFormat: true),
            child: child!,
          ),
          home: PhotosBackupStatusScreen(status: status, onRetryFailed: () {}),
        ),
      );

      expect(find.text('started 17:45'), findsOneWidget);
    });

    testWidgets('while_the_library_is_read_nothing_is_counted', (tester) async {
      await show(
        tester,
        PhotosBackupStatus(
          phase: PhotosBackupPhase.backingUp,
          progress: const PhotosBackupProgress(doneItems: 0, totalItems: null),
        ),
      );

      expect(find.text('Looking through your photos'), findsOneWidget);
      expect(ring(tester).value, isNull);
      expect(find.textContaining('to go'), findsNothing);
      expect(find.textContaining('%'), findsNothing);
    });

    testWidgets('failed_and_skipped_items_are_not_left', (tester) async {
      await show(
        tester,
        PhotosBackupStatus(
          phase: PhotosBackupPhase.backingUp,
          progress: const PhotosBackupProgress(
            doneItems: 37,
            totalItems: 40,
            endedItems: 2,
          ),
        ),
      );

      // Rounded down: never 100% while something is left.
      expect(find.text('92%'), findsOneWidget);
      expect(find.text('1 to go'), findsOneWidget);
    });

    group('the check mark is only for everything', () {
      final mark = find.byIcon(Icons.check_circle_outline);

      Future<void> idle(
        WidgetTester tester, {
        int unread = 0,
        int sent = 0,
        int waiting = 0,
        int? notRecorded = 0,
        bool counting = false,
        PhotosBackupRange? range = const PhotosBackupRange(),
        BackupStart start = const BackupStartsAllTime(),
        PhotosBackupSelection? selection,
      }) async {
        status.value = PhotosBackupStatus(
          phase: PhotosBackupPhase.idle,
          unreadSharedCount: unread,
          sentCount: sent,
          waitingCount: waiting,
        );
        await tester.pumpWidget(
          MaterialApp(
            theme: StubeTheme.light(),
            home: PhotosBackupStatusScreen(
              status: status,
              onRetryFailed: () {},
              notRecorded: notRecorded,
              counting: counting,
              range: range,
              start: start,
              selection: selection,
              now: () => _now,
            ),
          ),
        );
      }

      testWidgets('unread_items_are_the_exception_it_names', (tester) async {
        await idle(tester, unread: 3, waiting: 3);

        expect(find.text('Backed up, except 3 items'), findsOneWidget);
        expect(find.text('All photos and videos backed up'), findsNothing);
        expect(mark, findsNothing);
      });

      testWidgets('unconfirmed_items_are_only_sent', (tester) async {
        await idle(tester, sent: 2);

        expect(find.text('Sent, waiting for confirmation'), findsOneWidget);
        expect(find.text('All photos and videos backed up'), findsNothing);
        expect(mark, findsNothing);
      });

      testWidgets('selected_albums_are_not_the_phone', (tester) async {
        await idle(
          tester,
          range: const PhotosBackupRange(selectedAlbums: true),
        );

        expect(find.text('Your selected albums are backed up'), findsOneWidget);
        expect(find.text('Other photos aren’t included.'), findsOneWidget);
        expect(find.text('All photos and videos backed up'), findsNothing);
        expect(mark, findsNothing);
      });

      testWidgets('videos_left_out_are_said', (tester) async {
        await idle(tester, range: const PhotosBackupRange(videosLeftOut: true));

        expect(find.text('All photos backed up'), findsOneWidget);
        expect(
          find.text('Videos aren’t included. Keep them on this phone.'),
          findsOneWidget,
        );
        expect(mark, findsNothing);
      });

      const onIos =
          'Videos aren’t included, and neither is the video part of Live '
          'Photos. Keep them on this ';
      for (final (name, range, start, headline) in [
        (
          'all time',
          const PhotosBackupRange(videosLeftOut: true),
          const BackupStartsAllTime() as BackupStart,
          'All photos backed up',
        ),
        (
          'selected albums',
          const PhotosBackupRange(selectedAlbums: true, videosLeftOut: true),
          const BackupStartsAllTime(),
          'Photos in your selected albums are backed up',
        ),
        (
          'a start date',
          const PhotosBackupRange(videosLeftOut: true),
          BackupStartsOn(DateTime(2026, 3, 1)),
          'Up to date from ${photosBackupDay(DateTime(2026, 3, 1))}',
        ),
      ]) {
        testWidgets('videos left out are said on an iPad: $name', (
          tester,
        ) async {
          final before = debugTablet;
          debugDefaultTargetPlatformOverride = TargetPlatform.iOS;
          debugTablet = true;
          try {
            await idle(tester, range: range, start: start);

            expect(find.text(headline), findsOneWidget);
            expect(find.text('${onIos}iPad.'), findsOneWidget);
          } finally {
            debugDefaultTargetPlatformOverride = null;
            debugTablet = before;
          }
        });
      }

      testWidgets('a selection with videos left out names no videos', (
        tester,
      ) async {
        await idle(
          tester,
          range: const PhotosBackupRange(videosLeftOut: true),
          selection: const PhotosBackupSelection(null),
        );

        expect(
          find.text('The photos you selected are backed up'),
          findsOneWidget,
        );
        expect(
          find.text('Videos aren’t included. Keep them on this phone.'),
          findsOneWidget,
        );
      });

      for (final (name, range) in const [
        ('everything', PhotosBackupRange()),
        ('selected albums', PhotosBackupRange(selectedAlbums: true)),
        ('videos left out', PhotosBackupRange(videosLeftOut: true)),
        (
          'selected albums without videos',
          PhotosBackupRange(selectedAlbums: true, videosLeftOut: true),
        ),
      ]) {
        testWidgets('nothing_is_claimed_while_counting: $name', (tester) async {
          await idle(tester, counting: true, range: range);

          expect(
            find.text('Checking for photos that aren’t backed up yet…'),
            findsOneWidget,
          );
          expect(find.textContaining('at the last backup'), findsNothing);
          // Said once, not a second time below.
          expect(find.textContaining('Checking for'), findsOneWidget);
          expect(mark, findsNothing);
        });
      }

      testWidgets('an_unknown_range_claims_nothing', (tester) async {
        await idle(tester, range: null);

        expect(find.text('Nothing waiting to back up'), findsOneWidget);
        expect(mark, findsNothing);
      });

      testWidgets('unread_and_unconfirmed_together', (tester) async {
        await idle(
          tester,
          unread: 1,
          sent: 2,
          range: const PhotosBackupRange(selectedAlbums: true),
        );

        expect(find.text('3 items not backed up'), findsOneWidget);
        expect(find.textContaining('are backed up'), findsNothing);
        expect(mark, findsNothing);
      });
    });

    testWidgets('a_run_whose_rest_failed_says_failed_not_zero_left', (
      tester,
    ) async {
      await show(
        tester,
        PhotosBackupStatus(
          phase: PhotosBackupPhase.backingUp,
          progress: const PhotosBackupProgress(
            doneItems: 33,
            totalItems: 40,
            endedItems: 7,
            failedItems: 7,
          ),
        ),
      );

      expect(find.text('7 failed'), findsOneWidget);
      expect(find.text('0 to go'), findsNothing);
    });

    testWidgets('success is one quiet line', (tester) async {
      await show(
        tester,
        PhotosBackupStatus(
          phase: PhotosBackupPhase.idle,
          lastRun: _now.subtract(const Duration(minutes: 5)),
        ),
      );

      expect(find.text('All photos and videos backed up'), findsOneWidget);
      expect(find.byIcon(Icons.check_circle_outline), findsOneWidget);
      expect(find.text('Last backup: 5 min ago'), findsOneWidget);
      expect(retry, findsNothing);
      expect(find.byType(StubeMessageBlock), findsNothing);
      expect(find.byType(LinearProgressIndicator), findsNothing);
      expect(find.textContaining('Failed'), findsNothing);
      expect(find.textContaining('Not backed up'), findsNothing);
      expect(find.textContaining('server'), findsNothing);
      expect(find.byType(TextButton), findsNothing);
      expect(find.byType(FilledButton), findsNothing);
    });

    testWidgets('a backup that never ran says no time', (tester) async {
      await show(tester, PhotosBackupStatus(phase: PhotosBackupPhase.idle));

      expect(find.textContaining('Last backup'), findsNothing);
    });
  });

  group('what was left behind, by what helps', () {
    List<PhotosBackupFailedItem> failed(int n) => [
      for (var i = 0; i < n; i++)
        PhotosBackupFailedItem(
          id: 'f$i',
          name: 'IMG_$i.HEIC',
          reason: 'Your phone couldn’t read this photo. Check that it opens on your phone, then retry.',
        ),
    ];

    PhotosBackupStatus left({
      int failedCount = 0,
      int waitingCount = 0,
      int tooLargeCount = 0,
      int sentCount = 0,
      PhotosBackupPhase phase = PhotosBackupPhase.idle,
      PhotosBackupHold? hold,
    }) => PhotosBackupStatus(
      phase: phase,
      hold: hold,
      failedCount: failedCount,
      failed: failed(failedCount),
      waitingCount: waitingCount,
      tooLargeCount: tooLargeCount,
      sentCount: sentCount,
      tooLarge: waiting(tooLargeCount, PhotosBackupHold.tooLarge),
      waiting: [
        for (var i = tooLargeCount; i < waitingCount; i++)
          PhotosBackupWaitingItem(
            id: 'q$i',
            name: 'IMG_${2000 + i}.HEIC',
            hold: PhotosBackupHold.queued,
          ),
      ],
    );

    testWidgets('retry counts only what a retry can fix', (tester) async {
      await show(
        tester,
        left(failedCount: 2, waitingCount: 1, tooLargeCount: 1),
      );

      expect(find.text('2 items couldn’t be backed up'), findsOneWidget);
      expect(find.text('Couldn’t back up · 2'), findsOneWidget);
      expect(
        find.widgetWithText(FilledButton, 'Retry 2 items'),
        findsOneWidget,
      );
      expect(find.text('Too large for Stube · 1'), findsOneWidget);
      expect(
        find.text(
          'Stube can’t take files this large, so don’t delete it from this '
          'phone.',
        ),
        findsOneWidget,
      );
      // Only what will be backed up is counted "until it is".
      expect(find.textContaining('2 items aren’t backed up'), findsOneWidget);
      // Listed once, under what is true of it.
      expect(find.textContaining('Waiting ·'), findsNothing);
      await tester.tap(retry);
      expect(retries, 1);
    });

    testWidgets('one failed item is retried as one item', (tester) async {
      await show(tester, left(failedCount: 1));

      expect(find.text('1 item couldn’t be backed up'), findsOneWidget);
      expect(find.widgetWithText(FilledButton, 'Retry 1 item'), findsOneWidget);
    });

    testWidgets('too large offers nothing to press', (tester) async {
      await show(tester, left(waitingCount: 2, tooLargeCount: 2));

      expect(find.text('Too large for Stube · 2'), findsOneWidget);
      expect(
        find.text(
          'Stube can’t take files this large, so don’t delete them from this '
          'phone.',
        ),
        findsOneWidget,
      );
      expect(find.text('2 items not backed up'), findsOneWidget);
      expect(
        find.textContaining('All photos and videos backed up'),
        findsNothing,
      );
      expect(find.textContaining('until'), findsNothing);
      expect(find.byType(FilledButton), findsNothing);
      expect(retry, findsNothing);
    });

    testWidgets('what waits for another reason is counted apart', (
      tester,
    ) async {
      await show(tester, left(waitingCount: 3, tooLargeCount: 1));

      expect(find.text('Too large for Stube · 1'), findsOneWidget);
      expect(find.text('Waiting · 2'), findsOneWidget);
    });

    testWidgets('failed, waiting and too large are all to be kept', (
      tester,
    ) async {
      await show(tester, left(failedCount: 2, waitingCount: 1));

      expect(
        find.text(
          '3 items aren’t backed up yet, so keep them on this phone until they are.',
        ),
        findsOneWidget,
      );
    });

    testWidgets('a pause counts only what will be backed up', (tester) async {
      await show(
        tester,
        left(
          waitingCount: 3,
          tooLargeCount: 1,
          phase: PhotosBackupPhase.paused,
          hold: PhotosBackupHold.accessRequired,
        ),
      );

      expect(find.textContaining('2 items aren’t backed up'), findsOneWidget);

      status.value = left(
        waitingCount: 1,
        tooLargeCount: 1,
        phase: PhotosBackupPhase.paused,
        hold: PhotosBackupHold.accessRequired,
      );
      await tester.pump();
      expect(find.textContaining('until'), findsNothing);
    });

    testWidgets(
      'too large does not hide that confirmation is all that is left',
      (tester) async {
        await show(
          tester,
          left(waitingCount: 3, tooLargeCount: 1, sentCount: 2),
        );

        expect(find.text('Sent, waiting for confirmation'), findsOneWidget);
        expect(find.textContaining('Keep these 2 items'), findsOneWidget);
        expect(find.text('Not confirmed yet · 2'), findsOneWidget);
      },
    );

    testWidgets('nothing left says none of it', (tester) async {
      await show(tester, left());

      expect(find.textContaining('Couldn’t back up'), findsNothing);
      expect(find.textContaining('Too large'), findsNothing);
      expect(find.textContaining('keep'), findsNothing);
      expect(retry, findsNothing);
    });

    testWidgets('only unconfirmed items left are numbered, once', (
      tester,
    ) async {
      await show(tester, left(waitingCount: 12, sentCount: 12));

      expect(find.text('Sent, waiting for confirmation'), findsOneWidget);
      expect(
        find.text(
          'Keep these 12 items on this phone until Stube has confirmed them.',
        ),
        findsOneWidget,
      );
      expect(find.textContaining('Sent, confirming'), findsNothing);
      // Every listed one is sent: no row asks for it to be sent.
      expect(find.text('Not confirmed yet · 12'), findsOneWidget);
      expect(find.textContaining('Waiting ·'), findsNothing);
      expect(
        find.text(
          PhotosBackupHold.queued.itemLabelOn(
            defaultTargetPlatform,
            automatic: false,
          ),
        ),
        findsNothing,
      );

      status.value = left(waitingCount: 1, sentCount: 1);
      await tester.pump();
      expect(
        find.text('Keep this item on this phone until Stube has confirmed it.'),
        findsOneWidget,
      );
    });

    testWidgets('while items wait, unconfirmed ones are only the side line', (
      tester,
    ) async {
      await show(tester, left(waitingCount: 5, sentCount: 2));

      expect(find.text('Sent, waiting for confirmation'), findsNothing);
      expect(find.text('5 items not backed up'), findsOneWidget);
      expect(find.text('Sent, confirming: 2 items'), findsOneWidget);
      expect(find.textContaining('Keep these'), findsNothing);
    });

    testWidgets('failed wins over unconfirmed, and both are to be kept', (
      tester,
    ) async {
      await show(tester, left(failedCount: 2, waitingCount: 3, sentCount: 3));

      expect(find.text('2 items couldn’t be backed up'), findsOneWidget);
      expect(find.text('Sent, confirming: 3 items'), findsOneWidget);
      expect(find.textContaining('5 items aren’t backed up'), findsOneWidget);
    });

    testWidgets('beside a pause, retry is the quiet button', (tester) async {
      await show(
        tester,
        left(
          failedCount: 2,
          phase: PhotosBackupPhase.paused,
          hold: PhotosBackupHold.storageFullAccount,
        ),
      );

      expect(find.widgetWithText(TextButton, 'Retry 2 items'), findsOneWidget);
      expect(find.byType(FilledButton), findsNothing);
    });

    for (final (hold, headline, help) in [
      (
        PhotosBackupHold.storageFullAccount,
        'Your Stube storage is full',
        'Free up space, then try again.',
      ),
      (
        PhotosBackupHold.storageFullHousehold,
        'Your household’s Stube storage is full',
        'Ask the people in your household to free up space.',
      ),
      (
        PhotosBackupHold.storageFullInstance,
        'The Stube server is full',
        'Ask the person who runs your Stube to make space.',
      ),
      (
        PhotosBackupHold.storageFull,
        'Stube’s storage is full',
        'Backup goes on once there is space again.',
      ),
    ]) {
      testWidgets('a full storage says whose: ${hold.name}', (tester) async {
        await show(
          tester,
          left(waitingCount: 2, phase: PhotosBackupPhase.paused, hold: hold),
        );

        expect(find.text(headline), findsOneWidget);
        expect(find.text(help), findsOneWidget);
        expect(find.textContaining('quota'), findsNothing);
        // The rows are listed without words that contradict the headline.
        expect(find.text('Waiting · 2'), findsOneWidget);
        for (final row in tester.widgetList<ListTile>(find.byType(ListTile))) {
          expect(row.subtitle, isNull);
        }
      });
    }

    test('the bar has no main button beside retry or what no press ends', () {
      PhotosBackupMainAction action(PhotosBackupStatus s) =>
          s.mainAction(automatic: false);

      expect(
        action(left(failedCount: 1, waitingCount: 3)),
        PhotosBackupMainAction.none,
      );
      expect(
        action(left(waitingCount: 2, tooLargeCount: 2)),
        PhotosBackupMainAction.none,
      );
      expect(
        action(left(waitingCount: 3, tooLargeCount: 2)),
        PhotosBackupMainAction.backUp,
      );
      expect(action(left()), PhotosBackupMainAction.backUp);
    });
  });

  group('idle states are truthful', () {
    final failed1 = [
      const PhotosBackupFailedItem(
        id: 'f1',
        name: 'IMG_0001.HEIC',
        reason: 'The photo could not be read',
      ),
    ];

    Finder success() => find.textContaining('up to date');

    testWidgets('failed only: no success, says what failed, offers retry', (
      tester,
    ) async {
      final handle = tester.ensureSemantics();
      await show(
        tester,
        PhotosBackupStatus(phase: PhotosBackupPhase.idle, failed: failed1),
      );

      expect(find.text('1 item couldn’t be backed up'), findsOneWidget);
      expect(success(), findsNothing);
      expect(retry, findsOneWidget);
      expect(find.bySemanticsLabel(RegExp('up to date')), findsNothing);
      expect(
        tester.getSemantics(find.text('1 item couldn’t be backed up')),
        matchesSemantics(
          label:
              '1 item couldn’t be backed up\n'
              '1 item isn’t backed up yet, so keep it on this phone until it '
              'is.',
          isLiveRegion: true,
        ),
      );
      handle.dispose();
    });

    testWidgets('queued only: not backed up, no success, no retry', (
      tester,
    ) async {
      final handle = tester.ensureSemantics();
      await show(
        tester,
        PhotosBackupStatus(
          phase: PhotosBackupPhase.idle,
          waitingCount: 4,
          waiting: waiting(2, PhotosBackupHold.offline),
        ),
      );

      expect(find.text('4 items not backed up'), findsOneWidget);
      expect(success(), findsNothing);
      expect(retry, findsNothing);
      expect(find.text('Waiting · 4'), findsOneWidget);
      expect(find.bySemanticsLabel(RegExp('up to date')), findsNothing);
      expect(
        tester.getSemantics(find.text('4 items not backed up')),
        matchesSemantics(label: '4 items not backed up', isLiveRegion: true),
      );
      handle.dispose();
    });

    testWidgets('queued only without a listed item still says so', (
      tester,
    ) async {
      await show(
        tester,
        PhotosBackupStatus(phase: PhotosBackupPhase.idle, waitingCount: 1),
      );

      expect(find.text('1 item not backed up'), findsOneWidget);
      expect(success(), findsNothing);
    });

    testWidgets('mixed: both counts, no success, retry for the failed', (
      tester,
    ) async {
      final handle = tester.ensureSemantics();
      await show(
        tester,
        PhotosBackupStatus(
          phase: PhotosBackupPhase.idle,
          failed: failed1,
          waitingCount: 3,
          waiting: waiting(3, PhotosBackupHold.waitingForWifi),
        ),
      );

      expect(find.text('1 item couldn’t be backed up'), findsOneWidget);
      expect(success(), findsNothing);
      expect(retry, findsOneWidget);
      expect(find.bySemanticsLabel(RegExp('up to date')), findsNothing);
      handle.dispose();
    });

    testWidgets('a backup from a day on says from when it is up to date', (
      tester,
    ) async {
      status.value = PhotosBackupStatus(phase: PhotosBackupPhase.idle);
      await tester.pumpWidget(
        MaterialApp(
          theme: StubeTheme.light(),
          home: PhotosBackupStatusScreen(
            status: status,
            start: BackupStartsOn(DateTime(2026, 4, 19)),
            onRetryFailed: () {},
            now: () => _now,
          ),
        ),
      );

      expect(find.text('Up to date from 19 Apr 2026'), findsOneWidget);
      expect(
        find.text('Older photos and videos on this phone aren’t included.'),
        findsOneWidget,
      );
      expect(find.text('All photos and videos backed up'), findsNothing);
    });

    testWidgets('an unknown start day claims nothing about completeness', (
      tester,
    ) async {
      status.value = PhotosBackupStatus(phase: PhotosBackupPhase.idle);
      await tester.pumpWidget(
        MaterialApp(
          theme: StubeTheme.light(),
          home: PhotosBackupStatusScreen(
            status: status,
            start: const BackupStartUnknown(),
            onRetryFailed: () {},
            now: () => _now,
          ),
        ),
      );

      expect(find.text('Nothing waiting to back up'), findsOneWidget);
      expect(find.textContaining('p to date'), findsNothing);
      expect(find.textContaining('Older photos'), findsNothing);
    });

    testWidgets('only a clean backup says up to date', (tester) async {
      await show(tester, PhotosBackupStatus(phase: PhotosBackupPhase.idle));
      expect(find.text('All photos and videos backed up'), findsOneWidget);

      status.value = PhotosBackupStatus(
        phase: PhotosBackupPhase.idle,
        failed: failed1,
      );
      await tester.pump();
      expect(find.text('All photos and videos backed up'), findsNothing);

      status.value = PhotosBackupStatus(
        phase: PhotosBackupPhase.idle,
        waitingCount: 1,
      );
      await tester.pump();
      expect(find.text('All photos and videos backed up'), findsNothing);

      status.value = PhotosBackupStatus(phase: PhotosBackupPhase.idle);
      await tester.pump();
      expect(find.text('All photos and videos backed up'), findsOneWidget);
    });

    test('isClean holds in release, with no assert involved', () {
      expect(PhotosBackupStatus(phase: PhotosBackupPhase.idle).isClean, isTrue);
      expect(
        PhotosBackupStatus(
          phase: PhotosBackupPhase.idle,
          failed: failed1,
        ).isClean,
        isFalse,
      );
      expect(
        PhotosBackupStatus(
          phase: PhotosBackupPhase.idle,
          waitingCount: 1,
        ).isClean,
        isFalse,
      );
      expect(
        PhotosBackupStatus(
          phase: PhotosBackupPhase.waiting,
          hold: PhotosBackupHold.offline,
        ).isClean,
        isFalse,
      );
    });
  });

  group('folder and server holds', () {
    Future<void> showHold(
      WidgetTester tester,
      PhotosBackupHold hold, {
      DateTime? retryNotBefore,
    }) => show(
      tester,
      PhotosBackupStatus(
        phase: PhotosBackupPhase.paused,
        hold: hold,
        retryNotBefore: retryNotBefore,
        waitingCount: 2,
        waiting: waiting(2, hold),
      ),
    );

    for (final hold in [
      PhotosBackupHold.folderShared,
      PhotosBackupHold.folderUnverified,
      PhotosBackupHold.folderNameTaken,
    ]) {
      testWidgets('${hold.code} needs the person and claims no privacy', (
        tester,
      ) async {
        await showHold(tester, hold);

        expect(hold.needsPerson, isTrue);
        expect(find.text('Backup paused'), findsOneWidget);
        expect(find.text(hold.reasonOn(defaultTargetPlatform)), findsOneWidget);
        expect(find.text(hold.itemLabel), findsNWidgets(2));
        expect(hold.itemLabel.length, lessThan(hold.message.length));
        final words = hold.message.toLowerCase();
        for (final claim in ['private', 'safe', 'secure', 'protected']) {
          expect(words, isNot(contains(claim)));
        }
        expect(find.textContaining('2 items aren’t backed up'), findsOneWidget);
      });
    }

    test('each reason is actionable and says what the app did', () {
      expect(
        PhotosBackupHold.folderShared.message,
        contains('Remove the share'),
      );
      expect(
        PhotosBackupHold.folderShared.message,
        contains('Nothing is sent'),
      );
      expect(
        PhotosBackupHold.folderUnverified.message,
        contains('could not check'),
      );
      expect(
        PhotosBackupHold.folderUnverified.message,
        contains('nothing is sent'),
      );
      expect(
        PhotosBackupHold.folderNameTaken.message,
        contains('already exists'),
      );
      expect(
        PhotosBackupHold.folderNameTaken.message,
        contains('Rename or move'),
      );
    });

    test('a run stop reason finds its hold', () {
      expect(
        PhotosBackupHold.fromCode('backup-folder-shared'),
        PhotosBackupHold.folderShared,
      );
      expect(
        PhotosBackupHold.fromCode('backup-folder-unverified'),
        PhotosBackupHold.folderUnverified,
      );
      expect(
        PhotosBackupHold.fromCode('folder-name-taken'),
        PhotosBackupHold.folderNameTaken,
      );
      expect(
        PhotosBackupHold.fromCode('waiting-for-wifi'),
        PhotosBackupHold.waitingForWifi,
      );
      expect(
        PhotosBackupHold.fromCode('storage-full'),
        PhotosBackupHold.storageFull,
      );
      expect(
        PhotosBackupHold.fromCode('waiting-for-original'),
        PhotosBackupHold.waitingForOriginal,
      );
      expect(
        PhotosBackupHold.fromCode('waiting-for-space'),
        PhotosBackupHold.waitingForSpace,
      );
      expect(PhotosBackupHold.waitingForSpace.needsPerson, isTrue);
      expect(
        PhotosBackupHold.waitingForSpace.message,
        contains('Free up space'),
      );
      expect(PhotosBackupHold.fromCode('nonsense'), isNull);
      final codes = PhotosBackupHold.values.map((h) => h.code);
      expect(codes.toSet().length, codes.length);
    });

    testWidgets('a server wait passes by itself and says when it ends', (
      tester,
    ) async {
      await showHold(
        tester,
        PhotosBackupHold.serverBusy,
        retryNotBefore: _now.add(const Duration(minutes: 20)),
      );

      expect(PhotosBackupHold.serverBusy.needsPerson, isFalse);
      expect(find.text('Backup is waiting'), findsOneWidget);
      expect(
        find.text(PhotosBackupHold.serverBusy.reasonOn(defaultTargetPlatform)),
        findsOneWidget,
      );
      expect(
        find.text(PhotosBackupHold.serverBusy.itemLabel),
        findsNWidgets(2),
      );
      expect(find.text('Next try: today at 2:50 PM'), findsOneWidget);
    });

    testWidgets('the next try follows the phone 24-hour setting', (
      tester,
    ) async {
      final retryAt = _now.add(const Duration(minutes: 20));
      await tester.pumpWidget(
        MaterialApp(
          theme: StubeTheme.light(),
          builder: (context, child) => MediaQuery(
            data: MediaQuery.of(context).copyWith(alwaysUse24HourFormat: true),
            child: child!,
          ),
          home: PhotosBackupStatusScreen(
            status: ValueNotifier(
              PhotosBackupStatus(
                phase: PhotosBackupPhase.waiting,
                hold: PhotosBackupHold.serverBusy,
                retryNotBefore: retryAt,
                waitingCount: 1,
                waiting: [
                  PhotosBackupWaitingItem(
                    id: 'a',
                    name: 'Row name',
                    hold: PhotosBackupHold.serverBusy,
                    retryAt: retryAt,
                  ),
                ],
              ),
            ),
            onRetryFailed: () {},
            now: () => _now,
          ),
        ),
      );

      expect(find.text('Next try: today at 14:50'), findsOneWidget);
      // The row says it too, after why it waits.
      expect(find.textContaining('· Next try: today at 14:50'), findsOneWidget);
    });

    testWidgets('a server wait with no known time shows no time', (
      tester,
    ) async {
      await showHold(tester, PhotosBackupHold.serverBusy);

      expect(find.textContaining('Next try'), findsNothing);
    });

    testWidgets('the next try is shown only for a server wait', (tester) async {
      await show(
        tester,
        PhotosBackupStatus(
          phase: PhotosBackupPhase.waiting,
          hold: PhotosBackupHold.offline,
          retryNotBefore: _now.add(const Duration(minutes: 20)),
        ),
      );

      expect(find.textContaining('Next try'), findsNothing);
    });
  });

  group('unknown, unreadable and bounded failures', () {
    testWidgets('unknown never reads as up to date', (tester) async {
      await show(tester, PhotosBackupStatus(phase: PhotosBackupPhase.unknown));

      expect(
        find.text('Still looking through the photos on this phone'),
        findsOneWidget,
      );
      expect(find.textContaining('up to date'), findsNothing);
      expect(retry, findsNothing);
    });

    testWidgets('unreadable is an error, with a way to read again', (
      tester,
    ) async {
      var reloads = 0;
      status.value = PhotosBackupStatus(phase: PhotosBackupPhase.unreadable);
      await tester.pumpWidget(
        MaterialApp(
          theme: StubeTheme.light(),
          home: PhotosBackupStatusScreen(
            status: status,
            onRetryFailed: () {},
            onReload: () => reloads++,
            now: () => _now,
          ),
        ),
      );

      expect(find.byType(StubeMessageBlock), findsOneWidget);
      expect(
        find.text('Couldn’t read how your backup is doing.'),
        findsOneWidget,
      );
      await tester.tap(find.byKey(const ValueKey('photos-backup-reload')));
      expect(reloads, 1);
      expect(find.textContaining('up to date'), findsNothing);
    });

    testWidgets('no reload button when it was read', (tester) async {
      await show(tester, PhotosBackupStatus(phase: PhotosBackupPhase.idle));

      expect(find.byKey(const ValueKey('photos-backup-reload')), findsNothing);
    });

    testWidgets('a long failed list is cut and the count stays exact', (
      tester,
    ) async {
      await show(
        tester,
        PhotosBackupStatus(
          phase: PhotosBackupPhase.idle,
          failedCount: 120,
          failed: [
            for (var i = 0; i < 60; i++)
              PhotosBackupFailedItem(
                id: 'f$i',
                name: 'Photo $i',
                reason: 'Your phone couldn’t read this photo. Check that it opens on your phone, then retry.',
              ),
          ],
        ),
      );

      expect(find.text('120 items couldn’t be backed up'), findsOneWidget);
      expect(find.text('Couldn’t back up · 120'), findsOneWidget);
      await tester.scrollUntilVisible(
        find.byKey(const ValueKey('photos-backup-failed-more')),
        400,
        scrollable: find.byType(Scrollable).first,
      );
      expect(find.text('and 70 items more'), findsOneWidget);
      expect(
        find.byKey(const ValueKey('photos-backup-failed-f50')),
        findsNothing,
      );
    });

    testWidgets('a retry error is shown with the failures', (tester) async {
      await show(
        tester,
        PhotosBackupStatus(
          phase: PhotosBackupPhase.idle,
          failed: const [
            PhotosBackupFailedItem(id: 'f', name: 'x', reason: 'y'),
          ],
          retryError: true,
        ),
      );

      expect(
        find.text('Couldn’t retry those items. Try again.'),
        findsOneWidget,
      );
      expect(retry, findsOneWidget);
    });

    test('the listed failures are part of the failed ones', () {
      expect(
        () => PhotosBackupStatus(
          phase: PhotosBackupPhase.idle,
          failedCount: 1,
          failed: const [
            PhotosBackupFailedItem(id: 'a', name: 'a', reason: 'r'),
            PhotosBackupFailedItem(id: 'b', name: 'b', reason: 'r'),
          ],
        ),
        throwsA(isA<AssertionError>()),
      );
    });

    test('unknown and unreadable are never clean', () {
      expect(
        PhotosBackupStatus(phase: PhotosBackupPhase.unknown).isClean,
        isFalse,
      );
      expect(
        PhotosBackupStatus(phase: PhotosBackupPhase.unreadable).isClean,
        isFalse,
      );
    });
  });

  group('the one main action', () {
    PhotosBackupMainAction action(
      PhotosBackupHold? hold, {
      bool automatic = false,
    }) => PhotosBackupStatus(
      phase: hold == null
          ? PhotosBackupPhase.idle
          : hold.needsPerson
          ? PhotosBackupPhase.paused
          : PhotosBackupPhase.waiting,
      hold: hold,
    ).mainAction(automatic: automatic);

    test('is Back up now unless something else fits', () {
      expect(action(null), PhotosBackupMainAction.backUp);
      expect(
        action(PhotosBackupHold.waitingForWifi),
        PhotosBackupMainAction.backUp,
        reason: 'nothing goes on by itself without automatic backup',
      );
    });

    test('is none while the app carries on by itself', () {
      expect(
        action(PhotosBackupHold.waitingForWifi, automatic: true),
        PhotosBackupMainAction.none,
      );
    });

    test('is Sign in where the sign-in was refused', () {
      expect(
        action(PhotosBackupHold.signInRequired),
        PhotosBackupMainAction.signIn,
      );
    });

    test('is none for a pause a press cannot end', () {
      for (final hold in [
        PhotosBackupHold.storageFull,
        PhotosBackupHold.storageFullAccount,
        PhotosBackupHold.storageFullHousehold,
        PhotosBackupHold.storageFullInstance,
        PhotosBackupHold.folderMissing,
        PhotosBackupHold.folderShared,
        PhotosBackupHold.folderNameTaken,
      ]) {
        for (final automatic in [false, true]) {
          expect(
            action(hold, automatic: automatic),
            PhotosBackupMainAction.none,
            reason: '$hold, automatic $automatic',
          );
        }
      }
      for (final hold in [
        PhotosBackupHold.waitingForSpace,
        PhotosBackupHold.waitingForOriginal,
        PhotosBackupHold.serverStillBusy,
        PhotosBackupHold.stillWaiting,
      ]) {
        expect(action(hold), PhotosBackupMainAction.backUp, reason: '$hold');
      }
    });

    test('is Settings for what only Settings can allow', () {
      for (final hold in [
        PhotosBackupHold.accessRequired,
        PhotosBackupHold.waitingForLocation,
      ]) {
        expect(
          action(hold, automatic: true),
          PhotosBackupMainAction.allowInSettings,
          reason: '$hold',
        );
      }
    });
  });

  group('waiting and paused', () {
    testWidgets('failed items are among those to keep on the phone', (
      tester,
    ) async {
      for (final (waitingCount, failedCount, total) in [
        (18, 3, 21),
        (0, 3, 3),
      ]) {
        await show(
          tester,
          PhotosBackupStatus(
            phase: PhotosBackupPhase.paused,
            hold: PhotosBackupHold.signInRequired,
            waitingCount: waitingCount,
            failedCount: failedCount,
          ),
        );

        expect(
          find.text(
            '$total items aren’t backed up yet, so keep them on this phone '
            'until they are.',
          ),
          findsOneWidget,
        );
      }
    });

    testWidgets('the two numbers under the bar share one total', (
      tester,
    ) async {
      await show(
        tester,
        PhotosBackupStatus(
          phase: PhotosBackupPhase.waiting,
          hold: PhotosBackupHold.batterySaver,
          progress: const PhotosBackupProgress(doneItems: 23, totalItems: 41),
          sentCount: 23,
          waitingCount: 41,
        ),
      );

      expect(find.text('23 sent'), findsOneWidget);
      expect(find.text('18 waiting'), findsOneWidget);
    });

    testWidgets('a waiting reason is the headline and is said once', (
      tester,
    ) async {
      for (final (ended, next) in [
        (false, 'Goes on by itself on Wi-Fi'),
        (true, 'Press “Back up now” to carry on'),
      ]) {
        await show(
          tester,
          PhotosBackupStatus(
            phase: PhotosBackupPhase.waiting,
            hold: PhotosBackupHold.waitingForWifi,
            holdEnded: ended,
            waitingCount: 2,
            waiting: waiting(2, PhotosBackupHold.waitingForWifi),
          ),
        );

        expect(find.text('Waiting for Wi-\u2060Fi'), findsOneWidget);
        expect(find.text('Backup is waiting'), findsNothing);
        expect(find.text(next), findsOneWidget);
        expect(find.text('IMG_1000.HEIC'), findsOneWidget);
      }
    });

    testWidgets('waiting_for_wifi_shows_reason', (tester) async {
      await show(
        tester,
        PhotosBackupStatus(
          phase: PhotosBackupPhase.waiting,
          hold: PhotosBackupHold.waitingForWifi,
          waitingCount: 5,
          waiting: waiting(5, PhotosBackupHold.waitingForWifi),
        ),
      );

      expect(find.text('Waiting for Wi-\u2060Fi'), findsOneWidget);
      expect(
        find.text(
          '5 items aren’t backed up yet, so keep them on this phone until '
          'they are.',
        ),
        findsOneWidget,
      );
      expect(
        find.text('Photos already on Stube are skipped when backup continues.'),
        findsOneWidget,
      );
      expect(
        find.byType(LinearProgressIndicator),
        findsNothing,
        reason: 'without a total nothing says how far it got',
      );
      expect(retry, findsNothing);
    });

    testWidgets('a_hold_in_a_run_says_how_many_are_saved_and_waiting', (
      tester,
    ) async {
      await show(
        tester,
        PhotosBackupStatus(
          phase: PhotosBackupPhase.waiting,
          hold: PhotosBackupHold.batterySaver,
          progress: const PhotosBackupProgress(doneItems: 23, totalItems: 41),
          waitingCount: 18,
        ),
      );

      expect(find.text('Battery Saver is on'), findsOneWidget);
      expect(find.text('23 sent'), findsOneWidget);
      expect(find.text('18 waiting'), findsOneWidget);
      expect(
        tester
            .widget<LinearProgressIndicator>(
              find.byType(LinearProgressIndicator),
            )
            .value,
        closeTo(23 / 41, 0.001),
      );
    });

    testWidgets('a pause only the person can end is an error with its words', (
      tester,
    ) async {
      // A full storage has words of its own, tested by whose it is.
      for (final hold in PhotosBackupHold.values.where(
        (h) => h.needsPerson && !h.name.startsWith('storageFull'),
      )) {
        await show(
          tester,
          PhotosBackupStatus(phase: PhotosBackupPhase.paused, hold: hold),
        );
        expect(find.text('Backup paused'), findsOneWidget, reason: '$hold');
        expect(
          find.text(hold.reasonOn(defaultTargetPlatform)),
          findsOneWidget,
          reason: '$hold',
        );
      }
      expect(
        PhotosBackupHold.signInRequired.message,
        'Sign in to continue backup',
      );
    });

    testWidgets('every self-clearing hold is a plain sentence, not an error', (
      tester,
    ) async {
      for (final hold in PhotosBackupHold.values.where((h) => !h.needsPerson)) {
        await show(
          tester,
          PhotosBackupStatus(phase: PhotosBackupPhase.waiting, hold: hold),
        );
        final reason = hold.reasonOn(defaultTargetPlatform);
        expect(
          find.text('Backup is waiting'),
          reason.startsWith('Waiting for') ? findsNothing : findsOneWidget,
          reason: '$hold',
        );
        expect(
          // The headline keeps "Wi-Fi" on one line.
          find.text(
            hold
                .reasonOn(defaultTargetPlatform)
                .replaceAll('Wi-Fi', 'Wi-\u2060Fi'),
          ),
          findsOneWidget,
          reason: '$hold',
        );
        expect(find.byType(StubeMessageBlock), findsNothing, reason: '$hold');
      }
    });

    testWidgets('not_backed_up_lists_waiting_items', (tester) async {
      tester.view.physicalSize = const Size(800, 1400);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.reset);
      await show(
        tester,
        PhotosBackupStatus(
          phase: PhotosBackupPhase.waiting,
          hold: PhotosBackupHold.waitingForWifi,
          waiting: waiting(5, PhotosBackupHold.waitingForWifi),
        ),
      );

      expect(find.text('Waiting · 5'), findsOneWidget);
      for (var i = 0; i < 5; i++) {
        expect(
          find.descendant(
            of: find.byKey(ValueKey('photos-backup-waiting-w$i')),
            matching: find.text('Waiting for Wi-Fi'),
          ),
          findsNothing,
          reason: 'the headline says it for all of them',
        );
        expect(find.text('IMG_${1000 + i}.HEIC'), findsOneWidget);
      }
      expect(
        find.byKey(const ValueKey('photos-backup-waiting-more')),
        findsNothing,
      );
    });

    testWidgets('a long waiting list is cut and says how many more', (
      tester,
    ) async {
      await show(
        tester,
        PhotosBackupStatus(
          phase: PhotosBackupPhase.waiting,
          hold: PhotosBackupHold.offline,
          waitingCount: 4000,
          waiting: waiting(
            photosBackupListLimit + 10,
            PhotosBackupHold.offline,
          ),
        ),
      );

      expect(find.text('Waiting · 4,000'), findsOneWidget);
      await tester.scrollUntilVisible(
        find.byKey(const ValueKey('photos-backup-waiting-more')),
        500,
        scrollable: find.byType(Scrollable).first,
      );
      expect(find.text('and 3,950 items more'), findsOneWidget);
    });

    testWidgets('items that wait for different reasons each say theirs', (
      tester,
    ) async {
      await show(
        tester,
        PhotosBackupStatus(
          phase: PhotosBackupPhase.waiting,
          hold: PhotosBackupHold.batterySaver,
          waiting: [
            const PhotosBackupWaitingItem(
              id: 'a',
              name: 'A.jpg',
              hold: PhotosBackupHold.batterySaver,
            ),
            const PhotosBackupWaitingItem(
              id: 'b',
              name: 'B.mov',
              hold: PhotosBackupHold.waitingForCharger,
            ),
          ],
        ),
      );

      expect(
        find.descendant(
          of: find.byKey(const ValueKey('photos-backup-waiting-b')),
          matching: find.text('Waiting for the charger'),
        ),
        findsOneWidget,
      );
    });
  });

  group('failed items', () {
    final failed = [
      const PhotosBackupFailedItem(
        id: 'f1',
        name: 'IMG_0001.HEIC',
        reason: 'The photo could not be read',
      ),
      const PhotosBackupFailedItem(
        id: 'f2',
        name: 'IMG_0002.HEIC',
        reason: 'The photo could not be read',
      ),
      const PhotosBackupFailedItem(
        id: 'f3',
        name: 'IMG_0003.MOV',
        reason: 'The file is too large for the server',
      ),
    ];

    testWidgets('failed_items_list_reason_and_retry_requeues', (tester) async {
      await show(
        tester,
        PhotosBackupStatus(phase: PhotosBackupPhase.idle, failed: failed),
      );

      expect(find.text('Couldn’t back up · 3'), findsOneWidget);
      for (final item in failed) {
        final row = find.byKey(ValueKey('photos-backup-failed-${item.id}'));
        expect(
          find.descendant(of: row, matching: find.text(item.name)),
          findsOneWidget,
        );
        expect(
          find.descendant(of: row, matching: find.text(item.reason)),
          findsOneWidget,
        );
      }
      expect(retries, 0);

      await tester.tap(retry);
      await tester.pump();

      expect(retries, 1);
    });

    testWidgets('while retrying the action cannot be asked again', (
      tester,
    ) async {
      await show(
        tester,
        PhotosBackupStatus(
          phase: PhotosBackupPhase.backingUp,
          progress: const PhotosBackupProgress(doneItems: 0, totalItems: 3),
          failed: failed,
          retryingFailed: true,
        ),
      );

      expect(find.text('Retrying…'), findsOneWidget);
      expect(tester.widget<TextButton>(retry).onPressed, isNull);
      await tester.tap(retry, warnIfMissed: false);
      expect(retries, 0);
    });

    testWidgets('the failures go away when the state no longer has them', (
      tester,
    ) async {
      await show(
        tester,
        PhotosBackupStatus(phase: PhotosBackupPhase.idle, failed: failed),
      );

      status.value = PhotosBackupStatus(phase: PhotosBackupPhase.idle);
      await tester.pump();

      expect(find.textContaining('Failed'), findsNothing);
      expect(retry, findsNothing);
    });
  });

  group('layout and semantics', () {
    testWidgets(
      'a small screen at a large text size scrolls without overflow',
      (tester) async {
        tester.view.physicalSize = const Size(320, 480);
        tester.view.devicePixelRatio = 1;
        tester.platformDispatcher.textScaleFactorTestValue = 2;
        addTearDown(tester.view.reset);
        addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
        await show(
          tester,
          PhotosBackupStatus(
            phase: PhotosBackupPhase.paused,
            hold: PhotosBackupHold.accessRequired,
            lastRun: _now.subtract(const Duration(days: 9)),
            waiting: waiting(4, PhotosBackupHold.accessRequired),
            failed: const [
              PhotosBackupFailedItem(
                id: 'f1',
                name: 'A_very_long_file_name_for_a_photo.HEIC',
                reason: 'The photo could not be read',
              ),
            ],
          ),
        );

        // Everything on the page is reachable, in order: the retry button, then the list.
        for (final target in [
          find.byKey(const ValueKey('photos-backup-retry-failed')),
          find.text('Waiting · 4'),
        ]) {
          await tester.scrollUntilVisible(
            target,
            200,
            scrollable: find.byType(Scrollable).first,
          );
          expect(tester.takeException(), isNull);
        }
      },
    );

    testWidgets('the progress is one labelled node with its percentage', (
      tester,
    ) async {
      final handle = tester.ensureSemantics();
      await show(
        tester,
        PhotosBackupStatus(
          phase: PhotosBackupPhase.backingUp,
          progress: const PhotosBackupProgress(doneItems: 12, totalItems: 40),
        ),
      );

      expect(
        tester.getSemantics(find.byType(CircularProgressIndicator)),
        isSemantics(label: 'Backup progress, 28 left', value: '30%'),
      );
      handle.dispose();
    });
  });

  group('the status value', () {
    test('a run in progress has progress and a wait names its reason', () {
      expect(
        () => PhotosBackupStatus(phase: PhotosBackupPhase.backingUp),
        throwsA(isA<AssertionError>()),
      );
      expect(
        () => PhotosBackupStatus(phase: PhotosBackupPhase.waiting),
        throwsA(isA<AssertionError>()),
      );
      expect(
        () => PhotosBackupStatus(phase: PhotosBackupPhase.paused),
        throwsA(isA<AssertionError>()),
      );
    });

    test('the listed items are part of the waiting ones', () {
      expect(
        () => PhotosBackupStatus(
          phase: PhotosBackupPhase.idle,
          waitingCount: 1,
          waiting: waiting(2, PhotosBackupHold.offline),
        ),
        throwsA(isA<AssertionError>()),
      );
      expect(
        PhotosBackupStatus(
          phase: PhotosBackupPhase.idle,
          waiting: waiting(2, PhotosBackupHold.offline),
        ).waitingCount,
        2,
      );
    });
  });
}

// A one-pixel PNG.
final _pixel = base64Decode(
  'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA'
  '60e6kgAAAABJRU5ErkJggg==',
);

final class _Pictures implements BackupItemPictures {
  @override
  Future<String?> name(String localId) async => null;

  _Pictures(this._large);

  final Future<Uint8List?> _large;
  final asked = <String>[];

  @override
  Future<Uint8List?> thumbnail(String localId) async {
    asked.add(localId);
    return _pixel;
  }

  @override
  Future<BackupItemDetails?> details(String localId) async {
    asked.add(localId);
    return (
      taken: DateTime(2026, 6, 3, 14, 32),
      length: const Duration(seconds: 65),
      bytes: 2500000,
    );
  }

  @override
  Future<Uint8List?> large(String localId) {
    asked.add(localId);
    return _large;
  }
}
