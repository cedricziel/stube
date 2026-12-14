/// Flutter implementations of the platform pieces `stube_core` needs.
///
/// Only Flutter packages import this library; `package:stube_core/stube_core.dart`
/// stays pure Dart so its tests run with `dart test`.
library;

import 'dart:io';

import 'package:flutter/services.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_web_auth_2/flutter_web_auth_2.dart';
import 'package:path_provider/path_provider.dart';

import 'src/oauth_client.dart';
import 'src/secret_store.dart';

export 'src/oauth_client.dart' show BrowserAuthenticator;
export 'src/secret_store.dart' show SecretStore;

/// The platform keystore: the iOS Keychain and Android's Keystore-backed
/// encrypted storage.
///
/// Items are readable after the first unlock and never leave the device
/// (`kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly`), so background work
/// can read the refresh token while the phone is locked, and a backup restored
/// on another phone cannot decrypt it.
class FlutterSecretStore implements SecretStore {
  /// Creates the store over [storage], which tests may replace.
  FlutterSecretStore([FlutterSecureStorage? storage])
    : _storage =
          storage ??
          const FlutterSecureStorage(
            iOptions: IOSOptions(
              accessibility: KeychainAccessibility.first_unlock_this_device,
            ),
          );

  final FlutterSecureStorage _storage;

  @override
  Future<String?> read(String key) => _storage.read(key: key);

  @override
  Future<void> write(String key, String value) =>
      _storage.write(key: key, value: value);

  @override
  Future<void> delete(String key) => _storage.delete(key: key);
}

/// The per-app directory the account lock files live in.
Future<Directory> stubeAuthDirectory() async {
  final support = await getApplicationSupportDirectory();
  return Directory('${support.path}/auth').create(recursive: true);
}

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
    if (Platform.isIOS) {
      try {
        final callback = await const MethodChannel('dev.stube.photos/auth')
            .invokeMethod<String>('authenticate', {
              'url': authorizationUrl.toString(),
              'callbackUrlScheme': redirect.scheme,
              'options': {
                'preferEphemeral': false,
                'useWebview': false,
                'httpsHost': redirect.host,
                'httpsPath': redirect.path,
              },
            });
        return callback == null ? null : Uri.tryParse(callback);
      } on PlatformException catch (error) {
        final failure = BrowserAuthenticationFailure.fromDiagnosticCode(
          error.code,
        );
        if (failure != null) {
          throw BrowserAuthenticationException(failure);
        }
        rethrow;
      }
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
