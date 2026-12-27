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

final _save = find.byKey(const ValueKey('photos-backup-settings-save'));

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
    Future<List<SharedPhoneAlbum>> Function()? sharedWith,
    bool off = false,
  }) async {
    tester.view.physicalSize = const Size(800, 2000);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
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
              sharedWith: sharedWith,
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

  VoidCallback? saveAction(WidgetTester tester) =>
      tester.widget<FilledButton>(_save).onPressed;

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
    await tester.tap(_save);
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
    await tester.tap(_save);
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
    await tester.tap(_save);
    await tester.pumpAndSettle();

    expect(
      find.textContaining('could not schedule automatic backup'),
      findsOneWidget,
    );
    expect(find.textContaining('may still finish'), findsNothing);
    expect(saveAction(tester), isNull);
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
    await tester.tap(_save);
    await tester.pumpAndSettle();

    expect(
      find.textContaining('could not cancel scheduled work'),
      findsOneWidget,
    );
    expect(
      find.textContaining('could not schedule automatic backup'),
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
    await tester.tap(_save);
    await tester.pumpAndSettle();
    expect(find.textContaining('may still finish'), findsOneWidget);

    fail = true;
    await tester.tap(phoneAlbumSwitch);
    await tester.pumpAndSettle();
    await tester.tap(_save);
    await tester.pumpAndSettle();
    expect(find.textContaining('could not be saved'), findsOneWidget);
    expect(saveAction(tester), isNotNull);
  });

  testWidgets('backup is turned off and on again', (tester) async {
    await show(tester);

    await tester.tap(find.text('Turn off backup'));
    await tester.pumpAndSettle();
    expect(find.textContaining('Backup is off'), findsOneWidget);
    expect(find.text('Albums in Stube'), findsNothing);
    // One sentence says it; a second about the save would repeat it.
    expect(find.textContaining('Saved'), findsNothing);

    await tester.tap(find.text('Turn backup on'));
    await tester.pumpAndSettle();
    expect(turned, ['off', 'on']);
    expect(find.text('Albums in Stube'), findsOneWidget);
  });

  testWidgets('turning backup on shows the saved values, not dropped edits', (
    tester,
  ) async {
    await show(tester);
    await tester.tap(find.text('Create my phone albums in Stube'));
    await tester.pump();

    await tester.tap(find.text('Turn off backup'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Turn backup on'));
    await tester.pumpAndSettle();

    expect(
      tester
          .widget<SwitchListTile>(
            find.widgetWithText(
              SwitchListTile,
              'Create my phone albums in Stube',
            ),
          )
          .value,
      isFalse,
    );
    expect(saveAction(tester), isNull);
  });
}
