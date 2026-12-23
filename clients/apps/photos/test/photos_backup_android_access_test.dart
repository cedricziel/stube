// The setup flow on Android over the real library source and permission requester, with
// photo_manager's channel answering as the plugin does on a phone: it has no "never asked"
// there and reports denied for it.

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/backup/account_scope.dart';
import 'package:photos/backup/backup_access_request.dart';
import 'package:photos/backup/foreground_backup.dart';
import 'package:photos/photos_backup_onboarding.dart';
import 'package:photos/photos_backup_onboarding_library.dart';
import 'package:stube_ui/stube_ui.dart';

const _plugin = MethodChannel('com.fluttercandies/photo_manager');
const _mediaStore = MethodChannel('dev.stube.photos/media_store');
const _alex = AccountScope(server: 'https://home.example', account: 'alex');

// photo_manager's PermissionState, by index.
const _denied = 2;
const _authorized = 3;

final _allow = find.byKey(const ValueKey('photos-backup-onboarding-allow'));
final _settings = find.byKey(
  const ValueKey('photos-backup-onboarding-settings'),
);
final _submit = find.byKey(const ValueKey('photos-backup-setup-submit'));

final class _Location implements MediaLocationReader {
  @override
  Future<bool> granted() async => true;
}

void main() {
  late int state;
  late int answer;
  late int asked;

  setUp(() {
    state = _denied;
    asked = 0;
  });

  Future<void> show(WidgetTester tester) async {
    tester.view.physicalSize = const Size(800, 2400);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    final messenger = tester.binding.defaultBinaryMessenger;
    messenger.setMockMethodCallHandler(_plugin, (call) async {
      switch (call.method) {
        case 'getPermissionState':
          return state;
        case 'requestPermissionExtend':
          asked++;
          return state = answer;
      }
      return null;
    });
    messenger.setMockMethodCallHandler(
      _mediaStore,
      (call) async => call.method == 'volumes' ? <Object>[] : null,
    );
    addTearDown(() {
      messenger.setMockMethodCallHandler(_plugin, null);
      messenger.setMockMethodCallHandler(_mediaStore, null);
    });
    final source = deviceLibrarySource();
    final library = PhotosBackupOnboardingLibrary(
      access: BackupAccessFlow(
        source: source,
        location: _Location(),
        requester: const PhotoManagerBackupAccessRequester(),
      ),
      source: source,
      settings: const PhotoManagerAppSettingsOpener(),
      currentScope: () => _alex,
    );
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        home: Scaffold(
          body: PhotosBackupOnboarding(
            scope: _alex,
            ports: library.ports(
              suggestedDeviceName: (_) => 'Pixel',
              registerDevice: (_) async {},
              startFirstRun: (_) async {},
            ),
            onFinished: (_) {},
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
  }

  final android = TargetPlatformVariant.only(TargetPlatform.android);

  testWidgets('a phone never asked is asked, not sent to the settings', (
    tester,
  ) async {
    answer = _authorized;
    await show(tester);

    expect(_settings, findsNothing);
    await tester.tap(_allow);
    await tester.pumpAndSettle();

    expect(asked, 1);
    expect(_submit, findsOneWidget);
  }, variant: android);

  testWidgets('a request that comes back denied leads to the settings', (
    tester,
  ) async {
    answer = _denied;
    await show(tester);

    await tester.tap(_allow);
    await tester.pumpAndSettle();

    expect(asked, 1);
    expect(_settings, findsOneWidget);
    expect(_allow, findsNothing);
  }, variant: android);
}
