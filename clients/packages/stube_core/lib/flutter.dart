/// Flutter implementations of the platform pieces `stube_core` needs.
///
/// Only Flutter packages import this library; `package:stube_core/stube_core.dart`
/// stays pure Dart so its tests run with `dart test`.
library;

import 'package:flutter/services.dart';
import 'package:flutter_web_auth_2/flutter_web_auth_2.dart';

import 'src/oauth_client.dart';

export 'src/oauth_client.dart' show BrowserAuthenticator;

/// Runs sign-in in the platform's authentication browser.
///
/// `ASWebAuthenticationSession` on iOS 17.4 and newer (not ephemeral, so the
/// server session and saved passkeys are reused) and the Android Auth Tab,
/// with Custom Tabs as the fallback. The claimed `https` callback comes back to
/// this app only, because the server's association files name it for its own
/// path; no webview and no private-use scheme are involved.
class FlutterBrowserAuthenticator implements BrowserAuthenticator {
  /// Creates the authenticator.
  const FlutterBrowserAuthenticator();

  @override
  Future<Uri?> authenticate(Uri authorizationUrl) async {
    final redirect = Uri.parse(
      authorizationUrl.queryParameters['redirect_uri'] ?? '',
    );
    if (redirect.host.isEmpty) {
      throw ArgumentError.value(
        authorizationUrl,
        'authorizationUrl',
        'carries no https redirect_uri',
      );
    }
    try {
      final callback = await FlutterWebAuth2.authenticate(
        url: authorizationUrl.toString(),
        callbackUrlScheme: redirect.scheme,
        options: FlutterWebAuth2Options(
          // Keep the server's session and passkeys: a person who signed in on
          // the server's own pages is not asked twice.
          preferEphemeral: false,
          // Never an embedded webview (RFC 8252 §8.12).
          useWebview: false,
          httpsHost: redirect.host,
          httpsPath: redirect.path,
        ),
      );
      return Uri.tryParse(callback);
    } on PlatformException catch (error) {
      // Closing the sheet is not an error.
      if (error.code == 'CANCELED') {
        return null;
      }
      rethrow;
    }
  }
}
