// The Version row when the app cannot read its own version. Its own file: package_info_plus
// keeps the first answer for the rest of the run.
import 'dart:io';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/photos_settings_page.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/app_fixture.dart';

void main() {
  testWidgets('a_version_that_cannot_be_read_leaves_no_row_and_no_line', (
    tester,
  ) async {
    const channel = MethodChannel('dev.fluttercommunity.plus/package_info');
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
      channel,
      (_) async => throw PlatformException(code: 'gone'),
    );
    final locks = Directory.systemTemp.createTempSync('photos-version');
    addTearDown(() => locks.deleteSync(recursive: true));
    final server = serverAt(home, name: 'Family server');
    final session = AccountSession(
      record: AccountRecord(
        server: Uri.parse(home),
        accountId: 'stube:identity:account:ada',
        name: 'Ada',
      ),
      server: server,
      tokens: TokenManager.forAccount(
        server: Uri.parse(home),
        accountId: 'stube:identity:account:ada',
        secrets: FakeSecrets(),
        tokenEndpoint: server.metadata!.tokenEndpoint,
        clientId: 'stube-app-photos',
        lockDirectory: locks,
      ),
    );

    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        home: PhotosSettingsPage(
          name: 'Ada',
          serverName: 'Family server',
          serverAddress: home,
          serverVersion: '0.1.0',
          now: DateTime.now,
          backupSummary: null,
          onBackup: null,
          imports: null,
          onImports: null,
          recovery: null,
          recoveryFor: session,
          onRecover: null,
          accounts: const [],
          signOutOffered: false,
          onSignOut: null,
        ),
      ),
    );
    await tester.pumpAndSettle();

    final about = tester.widget<StubeSettingsGroup>(
      find.widgetWithText(StubeSettingsGroup, 'About'),
    );
    expect(about.children, hasLength(2));
    expect(find.text('Version'), findsNothing);
  });
}
