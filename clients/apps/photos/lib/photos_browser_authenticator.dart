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
class PhotosBrowserAuthenticator extends SystemSessionBrowserAuthenticator {
  /// Creates the Photos iOS authenticator.
  PhotosBrowserAuthenticator() : super(_authenticationChannel);
}

/// The Photos composition-root default; an explicit `StubeApp.browser` wins.
BrowserAuthenticator defaultPhotosBrowserAuthenticator() =>
    photosBrowserAuthenticatorForPlatform(isIOS: Platform.isIOS);
