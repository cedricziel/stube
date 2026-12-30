import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/backup/account_scope.dart';
import 'package:photos/backup/library_source.dart' show LibraryAccess;
import 'package:photos/photos_backup_onboarding.dart';
import 'package:stube_ui/stube_ui.dart';

import '../../../packages/stube_ui/test/support/large_text.dart';
import 'support/bundled_font.dart';
import 'support/onboarding_ports.dart';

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
}
