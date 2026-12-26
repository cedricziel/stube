// The settings of a set-up backup (mobile-apps 44.4): the album choice can be changed, and a
// picked album the phone no longer has is said to be so.

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/backup/automatic_backup.dart';
import 'package:photos/backup/backup_policy.dart';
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

  testWidgets('setting_is_on_for_selected_and_off_for_all', (tester) async {
    await show(tester);
    expect(switchedOn(tester), isFalse);

    await tester.tap(find.text('Selected albums'));
    await tester.pumpAndSettle();
    expect(switchedOn(tester), isTrue);
  });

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
      phoneAlbums: true,
      sharedWith: () async => [
        if (saves.isNotEmpty) (title: 'Trips', people: 1, household: false),
      ],
    );
    expect(find.textContaining('“Trips” is shared'), findsNothing);

    await tester.tap(find.text('Selected albums'));
    await tester.pumpAndSettle();
    await tester.tap(find.text(_camera.name));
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

  testWidgets('the phone albums switch is saved as chosen', (tester) async {
    await show(tester, saved: {'camera'});
    await tester.tap(phoneAlbumSwitch);
    await tester.pumpAndSettle();
    await tester.tap(_save);
    await tester.pumpAndSettle();

    expect(choices.single.phoneAlbums, isFalse);
    expect(switchedOn(tester), isFalse);
  });

  testWidgets('automatic groups have a segment of their own', (tester) async {
    await show(
      tester,
      saved: {'camera'},
      albums: const [
        LibraryAlbum(id: 'videos', name: 'Videos', count: 3, automatic: true),
        _camera,
      ],
    );
    expect(find.text('Videos'), findsNothing);

    await tester.tap(find.text('Automatic'));
    await tester.pumpAndSettle();

    expect(find.text('Videos'), findsOneWidget);
    expect(find.text('Camera'), findsNothing);
  });

  testWidgets('without automatic groups there is no heading for them', (
    tester,
  ) async {
    await show(tester, saved: {'camera'});

    expect(find.text('Automatic groups'), findsNothing);
  });

  testWidgets('a ticked shared album is saved beside all photos', (
    tester,
  ) async {
    await show(
      tester,
      shared: const [LibraryAlbum(id: 'party', name: 'Party', count: 2)],
    );
    expect(saveAction(tester), isNull, reason: 'never ticked for the person');

    await tester.tap(find.text('Party'));
    await tester.pump();
    await tester.tap(_save);
    await tester.pumpAndSettle();

    expect(choices.single.albums, isNull);
    expect(choices.single.sharedAlbums, {'party'});
  });

  testWidgets('settings_change_the_selection', (tester) async {
    await show(tester);
    expect(saveAction(tester), isNull, reason: 'nothing changed');

    await tester.tap(find.text('Selected albums'));
    await tester.pumpAndSettle();
    expect(saveAction(tester), isNull, reason: 'no album picked');
    expect(find.text('Trips'), findsNothing, reason: 'empty and not picked');

    await tester.tap(find.text('Camera'));
    await tester.pump();
    await tester.tap(_save);
    await tester.pumpAndSettle();

    expect(saves.single, {'camera'});
    expect(find.text('Saved. Nothing was deleted.'), findsOneWidget);
    expect(saveAction(tester), isNull);

    await tester.tap(find.text('All photos'));
    await tester.pump();
    await tester.tap(_save);
    await tester.pumpAndSettle();
    expect(saves.last, isNull);
  });

  testWidgets('a_gone_album_is_named_as_gone', (tester) async {
    await show(tester, saved: {'camera', 'trips', 'old'});

    expect(find.text('An album no longer on this phone'), findsOneWidget);
    // An album that is only empty now is there under its name.
    expect(find.text('Trips'), findsOneWidget);
    expect(find.text('0 items'), findsOneWidget);

    await tester.tap(find.text('An album no longer on this phone'));
    await tester.pump();
    await tester.tap(_save);
    await tester.pumpAndSettle();
    expect(saves.single, {'camera', 'trips'});
  });

  testWidgets('an absent Android folder is not called gone', (tester) async {
    await show(tester, saved: {'old'}, albums: const [], knowsEmpty: false);

    expect(find.text('A folder with no photos now'), findsOneWidget);
    expect(find.textContaining('no longer'), findsNothing);
  });

  testWidgets('settings_name_a_refused_schedule', (tester) async {
    await show(
      tester,
      saved: {'camera'},
      scheduleFailure: ScheduleFailure.schedule,
    );
    await tester.tap(find.text('All photos'));
    await tester.pump();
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
    await tester.tap(find.text('All photos'));
    await tester.pump();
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

    await tester.tap(find.text('All photos'));
    await tester.pump();
    await tester.tap(_save);
    await tester.pumpAndSettle();
    expect(find.textContaining('may still finish'), findsOneWidget);

    fail = true;
    await tester.tap(find.text('Selected albums'));
    await tester.pumpAndSettle();
    await tester.tap(_save);
    await tester.pumpAndSettle();
    expect(find.textContaining('could not be saved'), findsOneWidget);
    expect(saveAction(tester), isNotNull);
  });

  testWidgets('network and charger rules are saved', (tester) async {
    await show(tester);

    await tester.tap(find.text('Wi-Fi and mobile data for photos'));
    await tester.tap(find.text('Only while charging'));
    await tester.pump();
    await tester.tap(_save);
    await tester.pumpAndSettle();

    expect(choices.single.cellular, CellularUse.photos);
    expect(choices.single.onlyWhileCharging, isTrue);
    expect(choices.single.albums, isNull);
  });

  testWidgets('backup is turned off and on again', (tester) async {
    await show(tester);

    await tester.tap(find.text('Turn off backup'));
    await tester.pumpAndSettle();
    expect(find.textContaining('Backup is off'), findsOneWidget);
    expect(find.text('What to back up'), findsNothing);
    // One sentence says it; a second about the save would repeat it.
    expect(find.textContaining('Saved'), findsNothing);

    await tester.tap(find.text('Turn backup on'));
    await tester.pumpAndSettle();
    expect(turned, ['off', 'on']);
    expect(find.text('What to back up'), findsOneWidget);
  });

  testWidgets('turning backup on shows the saved values, not dropped edits', (
    tester,
  ) async {
    await show(tester);
    await tester.tap(find.text('Only while charging'));
    await tester.pump();

    await tester.tap(find.text('Turn off backup'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Turn backup on'));
    await tester.pumpAndSettle();

    expect(
      tester
          .widget<SwitchListTile>(
            find.widgetWithText(SwitchListTile, 'Only while charging'),
          )
          .value,
      isFalse,
    );
    expect(saveAction(tester), isNull);
  });

  testWidgets('what a save said is in view under a long album list', (
    tester,
  ) async {
    var fail = false;
    await show(
      tester,
      saved: {'a0'},
      albums: [
        for (var i = 0; i < 40; i++)
          LibraryAlbum(id: 'a$i', name: 'Album $i', count: 1),
      ],
      save: (_) async => fail ? throw StateError('no') : true,
    );
    tester.view.physicalSize = const Size(360, 640);
    await tester.pumpAndSettle();

    await tester.tap(find.text('Album 0'));
    await tester.pumpAndSettle();
    expect(find.text('Pick at least one album.').hitTestable(), findsOneWidget);

    await tester.tap(find.text('Album 1'));
    await tester.pumpAndSettle();
    await tester.tap(_save);
    await tester.pumpAndSettle();
    expect(find.textContaining('Saved.').hitTestable(), findsOneWidget);

    fail = true;
    await tester.tap(find.text('Album 2'));
    await tester.pumpAndSettle();
    await tester.tap(_save);
    await tester.pumpAndSettle();
    expect(
      find.textContaining('could not be saved').hitTestable(),
      findsOneWidget,
    );
  });
}
