// An empty Library leads to the Backup screen where this phone can back up.

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/photos_backup_onboarding.dart';
import 'package:photos/photos_backup_page.dart';
import 'package:stube_photos/stube_photos.dart';

import 'support/app_fixture.dart';
import 'support/library_capture_fixture.dart';

void main() {
  late Phone phone;

  setUp(() async => phone = await Phone.create());
  tearDown(() => phone.dispose());

  final backUp = find.widgetWithText(FilledButton, 'Back up your photos');

  Future<LibraryCaptureFixture> open(WidgetTester tester) async {
    tester.view.physicalSize = LibraryCapture.empty.size;
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    final fixture = LibraryCaptureFixture(LibraryCapture.empty);
    addTearDown(fixture.client.close);
    await real(tester, phone.seed);
    await tester.pumpWidget(fixture.app(phone));
    await fixture.settleScreen(tester);
    return fixture;
  }

  testWidgets('empty_timeline_offers_backup_setup', (tester) async {
    ExclusionRunner()
      ..install()
      ..answer = true;
    final fixture = await open(tester);
    int reads() =>
        fixture.paths.where((path) => path.endsWith('/buckets')).length;
    final before = reads();

    await tester.tap(backUp);
    await settle(
      tester,
      done: () => find.byType(PhotosBackupPage).evaluate().isNotEmpty,
    );
    expect(find.byType(PhotosBackupPage), findsOneWidget);

    await tester.pageBack();
    await settle(
      tester,
      done: () =>
          reads() > before && find.byType(PhotosBackupPage).evaluate().isEmpty,
    );
    expect(find.byType(PhotosBackupPage), findsNothing);
    expect(reads(), before + 1, reason: 'a backup may have filled the Library');
  });

  testWidgets('empty_timeline_offers_backup_setup_on_android', (tester) async {
    ExclusionRunner()
      ..install()
      ..answer = true;
    // After install, which switches to iOS.
    platform(TargetPlatform.android);
    await open(tester);

    await tester.tap(backUp);
    await settle(
      tester,
      done: () => find.text('Set up backup').evaluate().isNotEmpty,
    );
    final setUpBackup = find.byKey(const ValueKey('photos-backup-set-up'));
    expect(setUpBackup, findsOneWidget);

    await tester.tap(setUpBackup);
    await settle(
      tester,
      done: () => find
          .byKey(const ValueKey('photos-backup-onboarding-skip'))
          .evaluate()
          .isNotEmpty,
    );
    expect(find.byType(PhotosBackupOnboarding), findsOneWidget);
  });

  // The app itself opens on an iPhone and on Android only, which both back up, so a place
  // without backup is shown to the empty state directly.
  testWidgets('empty_timeline_offers_no_backup_where_none_can_start', (
    tester,
  ) async {
    await tester.pumpWidget(
      const MaterialApp(
        home: Scaffold(
          body: PhotosLibraryStatusView(status: PhotosLibraryEmpty()),
        ),
      ),
    );

    expect(find.text('No photos yet'), findsOneWidget);
    expect(find.byType(FilledButton), findsNothing);
  });
}
