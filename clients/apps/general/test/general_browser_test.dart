import 'package:flutter/foundation.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:general/general_browser.dart';
import 'package:stube_core/flutter.dart';

void main() {
  test('macos_uses_shared_browser_authenticator', () {
    expect(
      defaultGeneralBrowserAuthenticator(platform: TargetPlatform.macOS),
      isA<FlutterBrowserAuthenticator>(),
    );
  });

  test('ios_uses_runner_authentication_session', () {
    expect(
      defaultGeneralBrowserAuthenticator(platform: TargetPlatform.iOS),
      isA<SystemSessionBrowserAuthenticator>(),
    );
  });
}
