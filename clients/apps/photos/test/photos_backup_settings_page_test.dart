// The settings of a set-up backup (mobile-apps 44.4): the album choice can be changed, and a
// picked album the phone no longer has is said to be so.

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/backup/library_source.dart' show LibraryAlbum;
import 'package:photos/photos_backup_album_choice.dart';
import 'package:photos/photos_backup_settings_page.dart';
import 'package:stube_ui/stube_ui.dart';

const _camera = LibraryAlbum(id: 'camera', name: 'Camera', count: 12);
const _trips = LibraryAlbum(id: 'trips', name: 'Trips', count: 0);

final _save = find.byKey(const ValueKey('photos-backup-settings-save'));

void main() {
  final saves = <Set<String>?>[];
  setUp(saves.clear);

  Future<void> show(
    WidgetTester tester, {
    Set<String>? saved,
    List<LibraryAlbum> albums = const [_camera, _trips],
    bool knowsEmpty = true,
    Future<bool> Function(Set<String>?)? save,
  }) async {
    tester.view.physicalSize = const Size(800, 2000);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        home: Scaffold(
          body: PhotosBackupSettingsPage(
            settings: PhotosBackupAlbumSettings(
              albums: BackupSetupAlbums(
                list: () async => albums,
                cover: (_) async => null,
                knowsEmpty: knowsEmpty,
              ),
              read: () async => saved,
              save:
                  save ??
                  (picked) async {
                    saves.add(picked);
                    return true;
                  },
            ),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
  }

  VoidCallback? saveAction(WidgetTester tester) =>
      tester.widget<FilledButton>(_save).onPressed;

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
}
