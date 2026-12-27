import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/backup/backup_policy.dart';
import 'package:photos/photos_backup_album_choice.dart';
import 'package:photos/photos_backup_rules.dart';
import 'package:photos/photos_backup_settings_page.dart';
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

  Future<void> show(
    WidgetTester tester, {
    String? folder = 'Phone',
    Future<PhotosBackupChoices> Function()? read,
    Future<bool> Function(PhotosBackupChoices)? save,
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
        knowsEmpty: true,
        list: () async => const [],
        cover: (_) async => null,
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
    // What was set up, not a claim about where the folder is now.
    expect(find.text('Set up to save to Photos/Phone'), findsOneWidget);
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
      find.text('Videos already backed up stay on your server.'),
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
      find.text('An upload that was already under way may still finish.'),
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
    expect(find.byType(SwitchListTile), findsNWidgets(2));
  });
}
