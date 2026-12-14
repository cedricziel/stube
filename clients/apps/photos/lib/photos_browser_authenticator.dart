import 'dart:io';

import 'package:flutter/services.dart';
import 'package:stube_core/flutter.dart';
import 'package:stube_core/stube_core.dart';

const _authenticationChannel = MethodChannel('dev.stube.photos/auth');

/// Chooses Photos' iOS auth hop without changing shared or Android defaults.
BrowserAuthenticator photosBrowserAuthenticatorForPlatform({
  required bool isIOS,
}) =>
    isIOS ? PhotosBrowserAuthenticator() : const FlutterBrowserAuthenticator();

/// Photos' iOS session adapter. The shared `FlutterBrowserAuthenticator` remains
/// plugin-backed and handles Android's Auth Tab/Custom Tabs flow.
class PhotosBrowserAuthenticator implements BrowserAuthenticator {
  /// Creates the Photos iOS authenticator.
  PhotosBrowserAuthenticator();

  @override
  Future<Uri?> authenticate(Uri authorizationUrl) async {
    final redirect = Uri.parse(
      authorizationUrl.queryParameters['redirect_uri'] ?? '',
    );
    final stateValues =
        authorizationUrl.queryParametersAll['state'] ?? const [];
    if (redirect.scheme != 'https' ||
        redirect.host.isEmpty ||
        stateValues.length != 1 ||
        stateValues.single.isEmpty) {
      throw ArgumentError.value(
        null,
        'authorizationUrl',
        'carries no claimed HTTPS callback and state',
      );
    }

    try {
      final callback = await _authenticationChannel.invokeMethod<String>(
        'authenticate',
        {
          'url': authorizationUrl.toString(),
          'callbackUrlScheme': redirect.scheme,
          'options': {
            'preferEphemeral': false,
            'httpsHost': redirect.host,
            'httpsPath': redirect.path,
          },
        },
      );
      return callback == null ? null : Uri.tryParse(callback);
    } on PlatformException catch (error) {
      final failure = switch (error.code) {
        'AUTH_PRESENTATION_ANCHOR_MISSING' =>
          BrowserAuthenticationFailure.presentationAnchorMissing,
        'AUTH_SESSION_START_REJECTED' =>
          BrowserAuthenticationFailure.sessionStartRejected,
        'AUTH_SESSION_CANCELLED' =>
          BrowserAuthenticationFailure.sessionCancelled,
        'AUTH_CALLBACK_INVALID' => BrowserAuthenticationFailure.invalidCallback,
        _ => BrowserAuthenticationFailure.sessionFailed,
      };
      throw BrowserAuthenticationException(failure);
    }
  }
}

/// The Photos composition-root default; an explicit `StubeApp.browser` wins.
BrowserAuthenticator defaultPhotosBrowserAuthenticator() =>
    photosBrowserAuthenticatorForPlatform(isIOS: Platform.isIOS);
