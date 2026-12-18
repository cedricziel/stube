import 'package:flutter/services.dart';

import 'oauth_client.dart';

/// Runs sign-in in an app's own iOS `ASWebAuthenticationSession` hop.
///
/// The app's Runner answers `authenticate` on [channel] (`dev.stube.<app>/auth`) and keeps one
/// callback coordinator for the session's own completion and the universal-link activity, so an
/// `https` callback reaches the app once. The shared plugin-backed `FlutterBrowserAuthenticator`
/// remains the Android path.
class SystemSessionBrowserAuthenticator implements BrowserAuthenticator {
  /// Creates the authenticator over the Runner's [channel].
  SystemSessionBrowserAuthenticator(this.channel);

  /// The Runner's authentication channel.
  final MethodChannel channel;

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
      final callback = await channel.invokeMethod<String>('authenticate', {
        'url': authorizationUrl.toString(),
        'callbackUrlScheme': redirect.scheme,
        'options': {
          'preferEphemeral': false,
          'httpsHost': redirect.host,
          'httpsPath': redirect.path,
        },
      });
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
