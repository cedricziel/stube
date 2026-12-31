// The settings of a set-up backup (mobile-apps 44.4): the album choice can be changed, and a
// picked album the phone no longer has is said to be so.

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/backup/automatic_backup.dart';
import 'package:photos/backup/library_source.dart' show LibraryAlbum;
import 'package:photos/photos_backup_album_choice.dart';
import 'package:photos/photos_backup_settings_page.dart';
import 'package:stube_ui/stube_ui.dart';

const _camera = LibraryAlbum(id: 'camera', name: 'Camera', count: 12);
const _trips = LibraryAlbum(id: 'trips', name: 'Trips', count: 0);

void main() {
  final saves = <Set<String>?>[];
  final choices = <PhotosBackupChoices>[];
  final turned = <String>[];
  setUp(() {
    saves.clear();
    choices.clear();
    turned.clear();
  });

  Future<void> show(
    WidgetTester tester, {
    Set<String>? saved,
    List<LibraryAlbum> albums = const [_camera, _trips],
    bool knowsEmpty = true,
    List<LibraryAlbum>? shared,
    Future<bool> Function(PhotosBackupChoices)? save,
    bool? phoneAlbums,
    ScheduleFailure? scheduleFailure,
    Future<void> Function()? openSettings,
    Future<List<SharedPhoneAlbum>> Function()? sharedWith,
    bool off = false,
    Future<List<SharedPhoneAlbum>> Function()? wouldShare,
    StubeLanguage language = StubeLanguage.english,
  }) async {
    tester.view.physicalSize = const Size(800, 2000);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        builder: (_, child) =>
            StubeLanguageScope(language: language, child: child!),
        home: Scaffold(
          body: PhotosBackupSettingsPage(
            settings: PhotosBackupSettings(
              albums: BackupSetupAlbums(
                list: () async => albums,
                cover: (_) async => null,
                knowsEmpty: knowsEmpty,
                shared: shared == null ? null : () async => shared,
              ),
              read: () async => PhotosBackupChoices(
                albums: saved,
                phoneAlbums: phoneAlbums,
                off: off,
              ),
              save:
                  save ??
                  (picked) async {
                    choices.add(picked);
                    saves.add(picked.albums);
                    return true;
                  },
              scheduleFailure: () => scheduleFailure,
              openSettings: openSettings,
              sharedWith: sharedWith,
              sharedWithPhoneAlbums: wouldShare,
              saveRules: ({
                required cellular,
                required onlyWhileCharging,
                required includeVideos,
              }) async => throw StateError('not on this page'),
              saveAlbums: (_, _) async => throw StateError('not on this page'),
              turnOff: () async {
                turned.add('off');
                return true;
              },
              turnOn: () async => turned.add('on'),
            ),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
  }

  final phoneAlbumSwitch = find.widgetWithText(
    SwitchListTile,
    'Create my phone albums in Stube',
  );
  bool switchedOn(WidgetTester tester) =>
      tester.widget<SwitchListTile>(phoneAlbumSwitch).value;

  testWidgets('shared phone albums are named with who sees them', (
    tester,
  ) async {
    await show(
      tester,
      saved: {'camera'},
      sharedWith: () async => const [
        (title: 'Camera', people: 0, household: true),
        (title: 'Trips', people: 2, household: false),
        (title: 'Pets', people: 1, household: false),
      ],
    );
    final notice = find.text(
      '“Camera” is shared with your household.\n'
      '“Trips” is shared with 2 people.\n'
      '“Pets” is shared with 1 person.\n'
      'New photos from these albums are shared automatically, with the '
      'location they carry.',
    );
    expect(notice, findsOneWidget);

    await tester.tap(phoneAlbumSwitch);
    await tester.pumpAndSettle();
    expect(notice, findsNothing);
  });

  testWidgets('asks again who sees the albums after saving', (tester) async {
    await show(
      tester,
      phoneAlbums: false,
      sharedWith: () async => [
        if (saves.isNotEmpty) (title: 'Trips', people: 1, household: false),
      ],
    );
    expect(find.textContaining('“Trips” is shared'), findsNothing);

    await tester.tap(phoneAlbumSwitch);
    await tester.pumpAndSettle();
    expect(find.textContaining('“Trips” is shared'), findsOneWidget);
  });

  testWidgets('asks again who sees the albums after turning backup on', (
    tester,
  ) async {
    await show(
      tester,
      saved: {'camera'},
      off: true,
      sharedWith: () async => [
        if (turned.isNotEmpty) (title: 'Camera', people: 1, household: false),
      ],
    );
    await tester.tap(find.text('Turn backup on'));
    await tester.pumpAndSettle();
    expect(find.textContaining('“Camera” is shared'), findsOneWidget);
  });

  testWidgets('says when it could not check who sees the albums', (
    tester,
  ) async {
    await show(
      tester,
      saved: {'camera'},
      sharedWith: () async => throw StateError('offline'),
    );
    expect(
      find.text('Stube couldn’t check whether these albums are shared.'),
      findsOneWidget,
    );
  });

  testWidgets('albums are picked on the Backup screen, not here', (
    tester,
  ) async {
    await show(tester, saved: {'camera'});

    expect(find.byType(PhotosBackupAlbumChoice), findsNothing);
  });

  testWidgets('the phone albums switch is saved as chosen', (tester) async {
    await show(tester, saved: {'camera'});
    await tester.tap(phoneAlbumSwitch);
    await tester.pumpAndSettle();

    expect(choices.single.phoneAlbums, isFalse);
    expect(switchedOn(tester), isFalse);
  });

  testWidgets('settings_name_a_refused_schedule', (tester) async {
    await show(
      tester,
      saved: {'camera'},
      scheduleFailure: ScheduleFailure.schedule,
    );
    await tester.tap(phoneAlbumSwitch);
    await tester.pumpAndSettle();

    expect(
      find.textContaining('couldn’t schedule automatic backup'),
      findsOneWidget,
    );
    expect(find.textContaining('may still finish'), findsNothing);
  });

  testWidgets('settings_lead_to_background_app_refresh', (tester) async {
    var opened = 0;
    await show(
      tester,
      saved: {'camera'},
      scheduleFailure: ScheduleFailure.refreshDenied,
      openSettings: () async => opened++,
    );
    await tester.tap(phoneAlbumSwitch);
    await tester.pumpAndSettle();

    expect(
      find.textContaining('Background App Refresh is off'),
      findsOneWidget,
    );
    await tester.tap(find.text('Open Settings'));
    expect(opened, 1);
  });

  testWidgets('settings_name_a_refused_cancel_with_backup_still_on', (
    tester,
  ) async {
    await show(
      tester,
      saved: {'camera'},
      scheduleFailure: ScheduleFailure.cancel,
    );
    await tester.tap(phoneAlbumSwitch);
    await tester.pumpAndSettle();

    expect(
      find.textContaining('couldn’t cancel scheduled work'),
      findsOneWidget,
    );
    expect(
      find.textContaining('couldn’t schedule automatic backup'),
      findsNothing,
    );
    expect(find.text('Turn off backup'), findsOneWidget);
  });

  testWidgets('a save that leaves work under way, or fails, says so', (
    tester,
  ) async {
    var fail = false;
    await show(
      tester,
      saved: {'camera'},
      save: (_) async => fail ? throw StateError('no') : false,
    );

    await tester.tap(phoneAlbumSwitch);
    await tester.pumpAndSettle();
    expect(find.textContaining('may still finish'), findsOneWidget);

    fail = true;
    await tester.tap(phoneAlbumSwitch);
    await tester.pumpAndSettle();
    expect(find.textContaining('could not be saved'), findsOneWidget);
    // The switch goes back to what is stored.
    expect(switchedOn(tester), isFalse);
  });

  testWidgets('backup is turned off and on again', (tester) async {
    await show(tester);

    await turnOff(tester);
    expect(find.textContaining('Backup is off'), findsOneWidget);
    expect(find.text('Albums in Stube'), findsNothing);
    // One sentence says it; a second about the save would repeat it.
    expect(find.textContaining('Saved'), findsNothing);

    await tester.tap(find.text('Turn backup on'));
    await tester.pumpAndSettle();
    expect(turned, ['off', 'on']);
    expect(find.text('Albums in Stube'), findsOneWidget);
  });

  testWidgets('turning_off_asks_and_cancel_keeps_backup_on', (tester) async {
    await show(tester);

    await tester.tap(find.text('Turn off backup'));
    await tester.pumpAndSettle();
    expect(find.text('Turn off backup?'), findsOneWidget);
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();

    expect(turned, isEmpty);
    expect(find.text('Albums in Stube'), findsOneWidget);
  });

  testWidgets('turning_phone_albums_on_asks_before_a_shared_album_is_filled', (
    tester,
  ) async {
    await show(
      tester,
      phoneAlbums: false,
      wouldShare: () async => const [
        (title: 'Holiday', people: 0, household: true),
      ],
    );
    await tester.tap(phoneAlbumSwitch);
    await tester.pumpAndSettle();
    expect(find.text('Share new photos too?'), findsOneWidget);
    expect(find.textContaining('“Holiday” is shared'), findsOneWidget);
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();
    expect(switchedOn(tester), isFalse);
    expect(choices, isEmpty);

    await tester.tap(phoneAlbumSwitch);
    await tester.pumpAndSettle();
    await tester.tap(find.text('Turn on'));
    await tester.pumpAndSettle();
    expect(choices.single.phoneAlbums, isTrue);
    expect(switchedOn(tester), isTrue);
  });

  testWidgets('phone_albums_on_that_cannot_be_checked_asks', (tester) async {
    await show(
      tester,
      phoneAlbums: false,
      wouldShare: () async => throw StateError('offline'),
    );
    await tester.tap(phoneAlbumSwitch);
    await tester.pumpAndSettle();

    expect(find.textContaining('couldn’t check'), findsOneWidget);
    expect(choices, isEmpty);
  });

  testWidgets('the_settings_and_their_questions_are_in_german', (tester) async {
    await show(
      tester,
      phoneAlbums: false,
      language: StubeLanguage.german,
      wouldShare: () async => const [
        (title: 'Holiday', people: 0, household: true),
      ],
    );
    for (final words in [
      'Alben in Stube',
      'Meine Telefonalben in Stube anlegen',
      'Sicherung ausschalten',
      'Was schon gesichert ist, bleibt',
    ]) {
      expect(find.text(words), findsOneWidget, reason: words);
    }

    await tester.tap(find.byType(SwitchListTile));
    await tester.pumpAndSettle();
    expect(find.text('Auch neue Fotos teilen?'), findsOneWidget);
    expect(
      find.textContaining('„Holiday“ ist mit deinem Haushalt geteilt.'),
      findsOneWidget,
    );
    await tester.tap(find.text('Abbrechen'));
    await tester.pumpAndSettle();

    await tester.tap(find.text('Sicherung ausschalten'));
    await tester.pumpAndSettle();
    expect(find.text('Sicherung ausschalten?'), findsOneWidget);
    await tester.tap(find.text('Ausschalten'));
    await tester.pumpAndSettle();
    expect(find.textContaining('Die Sicherung ist aus.'), findsOneWidget);
    expect(find.text('Sicherung einschalten'), findsOneWidget);
  });
}

/// Chooses the row and answers its question with yes.
Future<void> turnOff(WidgetTester tester) async {
  await tester.tap(find.text('Turn off backup'));
  await tester.pumpAndSettle();
  await tester.tap(find.text('Turn off'));
  await tester.pumpAndSettle();
}
