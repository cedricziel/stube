// An empty Library leads to the Backup screen where this phone can back up.

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/photos_backup_page.dart';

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

  testWidgets('empty_timeline_offers_no_backup_where_none_can_start', (
    tester,
  ) async {
    platform(TargetPlatform.android);
    await open(tester);
    expect(find.text('No photos yet'), findsOneWidget);
    expect(backUp, findsNothing);
  });
}
