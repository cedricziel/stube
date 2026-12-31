import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/backup/automatic_backup.dart';
import 'package:photos/backup/backup_policy.dart';
import 'package:photos/backup/library_source.dart' show LibraryAlbum;
import 'package:photos/photos_backup_album_choice.dart';
import 'package:photos/photos_backup_rules.dart';
import 'package:photos/photos_backup_settings_page.dart';
import 'package:photos/texts/backup_rules_words_en.dart';
import 'package:stube_ui/stube_ui.dart';

void main() {
  late PhotosBackupChoices stored;
  late List<PhotosBackupChoices> saved;
  late int changes;

  setUp(() {
    stored = const PhotosBackupChoices(albums: {'camera'});
    saved = [];
    changes = 0;
  });

  const camera = LibraryAlbum(id: 'camera', name: 'Camera', count: 12);
  const trips = LibraryAlbum(id: 'trips', name: 'Trips', count: 0);

  Future<void> show(
    WidgetTester tester, {
    String? folder = 'Phone',
    List<LibraryAlbum> albums = const [camera, trips],
    bool knowsEmpty = true,
    List<LibraryAlbum>? shared,
    Future<List<SharedPhoneAlbum>> Function()? sharedWith,
    Future<List<SharedPhoneAlbum>> Function(Set<String>?, Set<String>)?
    newlyShared,
    Future<PhotosBackupChoices> Function()? read,
    Future<bool> Function(PhotosBackupChoices)? save,
    ScheduleFailure? scheduleFailure,
    Future<void> Function()? openSettings,
  }) async {
    tester.view.physicalSize = const Size(400, 1000);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    Future<bool> keep(PhotosBackupChoices choices) async {
      saved.add(choices);
      stored = choices;
      return true;
    }

    final settings = PhotosBackupSettings(
      albums: BackupSetupAlbums(
        knowsEmpty: knowsEmpty,
        list: () async => albums,
        cover: (_) async => null,
        shared: shared == null ? null : () async => shared,
      ),
      scheduleFailure: () => scheduleFailure,
      openSettings: openSettings,
      sharedWith: sharedWith,
      newlyShared: newlyShared,
      saveAlbums: (albums, sharedAlbums) => (save ?? keep)(
        stored.copyWith(albums: () => albums, sharedAlbums: sharedAlbums),
      ),
      read: read ?? () async => stored,
      // The whole choice is not for this screen to write.
      save: (_) async => throw StateError('the albums would be written'),
      saveRules:
          ({
            required cellular,
            required onlyWhileCharging,
            required includeVideos,
          }) => (save ?? keep)(
            stored.copyWith(
              cellular: cellular,
              onlyWhileCharging: onlyWhileCharging,
              includeVideos: includeVideos,
            ),
          ),
      turnOff: () async => true,
      turnOn: () async {},
    );
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        home: Scaffold(
          body: SingleChildScrollView(
            child: PhotosBackupRules(
              settings: settings,
              folder: folder,
              onChanged: () => changes++,
            ),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
  }

  SwitchListTile toggle(WidgetTester tester, String title) =>
      tester.widget<SwitchListTile>(find.widgetWithText(SwitchListTile, title));

  testWidgets('says_where_it_was_set_up_to_save', (tester) async {
    await show(tester);

    expect(find.text('Saves to'), findsOneWidget);
    // The heading already says what this is.
    expect(find.text('Photos/Phone'), findsOneWidget);
  });

  testWidgets('an_album_choice_is_bold_and_its_explanation_is_not', (
    tester,
  ) async {
    // Only where there are shared albums does "All photos" say what it takes in.
    await show(tester, shared: const []);
    FontWeight weight(String text) => tester
        .renderObject<RenderParagraph>(find.text(text))
        .text
        .style!
        .fontWeight!;
    const words = EnglishBackupRulesWords();

    expect(
      weight(words.allPhotos).value,
      greaterThan(weight(words.allPhotosNote).value),
    );
  });

  testWidgets('no_folder_no_claim', (tester) async {
    await show(tester, folder: null);

    expect(find.text('Saves to'), findsNothing);
  });

  testWidgets('each_change_is_saved_at_once', (tester) async {
    await show(tester);

    await tester.tap(find.text('Only while charging'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Wi-Fi and mobile data for photos'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Include videos'));
    await tester.pumpAndSettle();

    expect(saved, hasLength(3));
    expect(saved.last.onlyWhileCharging, isTrue);
    expect(saved.last.cellular, CellularUse.photos);
    expect(saved.last.includeVideos, isFalse);
    // What is not on this screen stays.
    expect(saved.last.albums, {'camera'});
    expect(changes, 3);
  });

  testWidgets('says_that_backed_up_videos_stay', (tester) async {
    await show(tester);

    expect(toggle(tester, 'Include videos').value, isTrue);
    expect(
      find.text('Videos already backed up stay on Stube.'),
      findsOneWidget,
    );
  });

  testWidgets('nothing_can_be_changed_while_a_change_is_saved', (tester) async {
    final done = Completer<bool>();
    await show(tester, save: (_) => done.future);

    await tester.tap(find.text('Only while charging'));
    await tester.pump();

    expect(toggle(tester, 'Only while charging').value, isTrue);
    expect(toggle(tester, 'Only while charging').onChanged, isNull);
    expect(toggle(tester, 'Include videos').onChanged, isNull);

    done.complete(true);
    await tester.pumpAndSettle();
    expect(toggle(tester, 'Include videos').onChanged, isNotNull);
  });

  testWidgets('a_change_the_phone_cannot_schedule_leads_to_its_settings', (
    tester,
  ) async {
    var opened = 0;
    await show(
      tester,
      scheduleFailure: ScheduleFailure.refreshDenied,
      openSettings: () async => opened++,
    );

    await tester.tap(find.text('Only while charging'));
    await tester.pumpAndSettle();

    expect(
      find.textContaining('Background App Refresh is off'),
      findsOneWidget,
    );
    await tester.tap(find.text('Open Settings'));
    expect(opened, 1);
  });

  testWidgets('settings_that_do_not_open_leave_the_words_standing', (
    tester,
  ) async {
    await show(
      tester,
      scheduleFailure: ScheduleFailure.refreshDenied,
      openSettings: () async => throw StateError('no settings'),
    );
    await tester.tap(find.text('Only while charging'));
    await tester.pumpAndSettle();

    await tester.tap(find.text('Open Settings'));
    await tester.pumpAndSettle();

    expect(
      find.textContaining('Background App Refresh is off'),
      findsOneWidget,
    );
  });

  testWidgets('a_refused_change_goes_back_and_says_so', (tester) async {
    await show(tester, save: (_) async => throw StateError('no'));

    await tester.tap(find.text('Only while charging'));
    await tester.pumpAndSettle();

    expect(toggle(tester, 'Only while charging').value, isFalse);
    expect(find.text('That could not be saved. Try again.'), findsOneWidget);
  });

  testWidgets('a_failed_change_shows_what_is_really_saved', (tester) async {
    // Saved, and then something after it failed.
    await show(
      tester,
      save: (choices) async {
        stored = choices;
        throw StateError('no');
      },
    );

    await tester.tap(find.text('Only while charging'));
    await tester.pumpAndSettle();

    expect(toggle(tester, 'Only while charging').value, isTrue);
    expect(find.text('That could not be saved. Try again.'), findsOneWidget);
    expect(changes, 1);
  });

  testWidgets('a_failed_change_that_cannot_be_read_back_offers_nothing', (
    tester,
  ) async {
    var broken = false;
    await show(
      tester,
      read: () async => broken ? throw StateError('no') : stored,
      save: (_) async {
        broken = true;
        throw StateError('no');
      },
    );

    await tester.tap(find.text('Only while charging'));
    await tester.pumpAndSettle();

    expect(find.byType(SwitchListTile), findsNothing);
    expect(
      find.text('Your backup settings could not be read.'),
      findsOneWidget,
    );
  });

  testWidgets('an_upload_under_way_is_said', (tester) async {
    await show(tester, save: (_) async => false);

    await tester.tap(find.text('Only while charging'));
    await tester.pumpAndSettle();

    expect(
      find.text('Something already being sent may still finish.'),
      findsOneWidget,
    );
  });

  testWidgets('unread_settings_offer_nothing_to_change', (tester) async {
    var fail = true;
    await show(
      tester,
      read: () async => fail ? throw StateError('no') : stored,
    );

    expect(find.byType(SwitchListTile), findsNothing);
    expect(
      find.text('Your backup settings could not be read.'),
      findsOneWidget,
    );

    fail = false;
    await tester.tap(find.text('Try again'));
    await tester.pumpAndSettle();
    expect(find.byType(SwitchListTile), findsNWidgets(3));
  });

  group('folders', () {
    testWidgets('each_has_its_count_and_a_switch', (tester) async {
      await show(tester);

      expect(find.text('Folders on this phone'), findsOneWidget);
      expect(toggle(tester, 'Camera').value, isTrue);
      expect(find.text('12 items'), findsOneWidget);
      // Empty and not picked: not offered.
      expect(find.text('Trips'), findsNothing);
      expect(find.byType(CheckboxListTile), findsNothing);
    });

    testWidgets('an_iphone_calls_them_albums', (tester) async {
      debugDefaultTargetPlatformOverride = TargetPlatform.iOS;
      await show(tester);
      expect(find.text('Albums on this iPhone'), findsOneWidget);
      expect(find.text('Selected albums'), findsOneWidget);
      await tester.tap(find.text('Camera'));
      await tester.pumpAndSettle();
      expect(
        find.textContaining('until you switch on another album,'),
        findsOneWidget,
      );
      debugDefaultTargetPlatformOverride = null;
    });

    testWidgets('a_pick_is_saved_at_once', (tester) async {
      stored = const PhotosBackupChoices();
      await show(tester);

      await tester.tap(find.text('Selected folders'));
      await tester.pumpAndSettle();
      expect(saved, isEmpty, reason: 'nothing picked yet');
      expect(
        find.text(
          'Switch on at least one folder. Until then, backup stays as it was.',
        ),
        findsOneWidget,
      );

      await tester.tap(find.text('Camera'));
      await tester.pumpAndSettle();
      expect(saved.single.albums, {'camera'});
      expect(find.textContaining('Switch on at least one'), findsNothing);

      await tester.tap(find.text('All photos'));
      await tester.pumpAndSettle();
      expect(saved.last.albums, isNull);
    });

    testWidgets('the_last_one_switched_off_saves_nothing', (tester) async {
      await show(tester);

      await tester.tap(find.text('Camera'));
      await tester.pumpAndSettle();

      expect(saved, isEmpty);
      expect(toggle(tester, 'Camera').value, isFalse);
      // What still goes up is said, not only that nothing was changed.
      expect(
        find.text(
          'Backup still uses “Camera” until you switch on another folder, or '
          'turn backup off in Backup settings.',
        ),
        findsOneWidget,
      );
    });

    testWidgets('what_cannot_be_named_is_the_last_selection', (tester) async {
      stored = const PhotosBackupChoices(albums: {'gone'});
      await show(tester);

      await tester.tap(find.byType(SwitchListTile).last);
      await tester.pumpAndSettle();

      expect(saved, isEmpty);
      expect(
        find.textContaining('Backup still uses your last selection until'),
        findsOneWidget,
      );
    });

    testWidgets('an_item_count_is_written_as_the_locale_writes_numbers', (
      tester,
    ) async {
      await show(
        tester,
        albums: const [LibraryAlbum(id: 'camera', name: 'Camera', count: 1240)],
      );

      expect(find.text('1,240 items'), findsOneWidget);
    });

    testWidgets('a_shared_album_is_saved_beside_the_selected_ones', (
      tester,
    ) async {
      stored = const PhotosBackupChoices(albums: {'camera'});
      await show(
        tester,
        shared: const [LibraryAlbum(id: 'party', name: 'Party', count: 2)],
      );

      await tester.tap(find.text('Shared'));
      await tester.pumpAndSettle();
      await tester.ensureVisible(find.text('Party'));
      await tester.tap(find.text('Party'));
      await tester.pumpAndSettle();

      expect(saved.single.albums, {'camera'});
      expect(saved.single.sharedAlbums, {'party'});
    });

    testWidgets('a_gone_album_is_named_and_can_be_taken_out', (tester) async {
      stored = const PhotosBackupChoices(albums: {'camera', 'trips', 'old'});
      await show(tester);

      expect(find.text('Trips'), findsOneWidget);
      await tester.tap(find.text('An album no longer on this phone'));
      await tester.pumpAndSettle();

      expect(saved.single.albums, {'camera', 'trips'});
    });

    testWidgets('an_absent_Android_folder_is_not_called_gone', (tester) async {
      stored = const PhotosBackupChoices(albums: {'old'});
      await show(tester, albums: const [], knowsEmpty: false);

      expect(find.text('A folder with no photos now'), findsOneWidget);
      expect(find.textContaining('no longer'), findsNothing);
    });

    testWidgets('automatic_groups_have_a_segment_of_their_own', (tester) async {
      await show(
        tester,
        albums: const [
          LibraryAlbum(id: 'videos', name: 'Videos', count: 3, automatic: true),
          camera,
        ],
      );
      expect(find.text('Videos'), findsNothing);

      await tester.tap(find.text('Automatic'));
      await tester.pumpAndSettle();

      expect(toggle(tester, 'Videos').value, isFalse);
      expect(find.text('Camera'), findsNothing);
    });

    testWidgets('a_shared_Stube_album_is_said_where_albums_are_picked', (
      tester,
    ) async {
      await show(
        tester,
        sharedWith: () async => const [
          (title: 'Camera', people: 2, household: false),
        ],
      );

      expect(
        find.textContaining('“Camera” is shared with 2 people.'),
        findsOneWidget,
      );
    });
  });

  group('before a shared album is filled', () {
    const holiday = (title: 'Holiday', people: 2, household: false);
    const question =
        'Photos in “Holiday” will be shared with 2 people.\n'
        'New photos are shared automatically, with the location they carry.';

    Future<List<SharedPhoneAlbum>> fillsHoliday(
      Set<String>? albums,
      Set<String> _,
    ) async => albums == null || albums.contains('trips') ? [holiday] : [];

    const own = [
      LibraryAlbum(id: 'camera', name: 'Camera', count: 12),
      LibraryAlbum(id: 'trips', name: 'Trips', count: 3),
    ];

    testWidgets('a_folder_that_fills_one_asks_before_anything_is_saved', (
      tester,
    ) async {
      await show(tester, albums: own, newlyShared: fillsHoliday);

      await tester.tap(find.text('Trips'));
      await tester.pumpAndSettle();

      expect(find.text(question), findsOneWidget);
      expect(saved, isEmpty);

      await tester.tap(find.text('Turn on'));
      await tester.pumpAndSettle();

      expect(saved.single.albums, {'camera', 'trips'});
      expect(toggle(tester, 'Trips').value, isTrue);
    });

    testWidgets('cancel_saves_nothing', (tester) async {
      await show(tester, albums: own, newlyShared: fillsHoliday);

      await tester.tap(find.text('Trips'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Cancel'));
      await tester.pumpAndSettle();

      expect(saved, isEmpty);
      expect(changes, 0);
      expect(toggle(tester, 'Trips').value, isFalse);
      expect(toggle(tester, 'Trips').onChanged, isNotNull);
    });

    testWidgets('all_photos_asks_too', (tester) async {
      await show(tester, albums: own, newlyShared: fillsHoliday);

      await tester.tap(find.text('All photos'));
      await tester.pumpAndSettle();

      expect(find.text(question), findsOneWidget);
      expect(saved, isEmpty);
    });

    testWidgets('a_folder_that_fills_none_is_switched_on_without_a_question', (
      tester,
    ) async {
      await show(tester, albums: own, newlyShared: (_, _) async => []);

      await tester.tap(find.text('Trips'));
      await tester.pumpAndSettle();

      expect(find.byType(AlertDialog), findsNothing);
      expect(saved.single.albums, {'camera', 'trips'});
    });

    testWidgets('what_cannot_be_found_out_is_said_and_asked', (tester) async {
      await show(
        tester,
        albums: own,
        newlyShared: (_, _) async => throw StateError('offline'),
      );

      await tester.tap(find.text('Trips'));
      await tester.pumpAndSettle();

      expect(
        find.text(
          'Stube couldn’t check whether this fills a shared album. Your '
          'photos and videos may be shared with others.\n'
          'New ones in a shared album are shared automatically, with the '
          'location they carry.',
        ),
        findsOneWidget,
      );
      expect(saved, isEmpty);
      await tester.tap(find.text('Turn on'));
      await tester.pumpAndSettle();
      expect(saved.single.albums, {'camera', 'trips'});
    });
  });
}
