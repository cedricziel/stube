import 'dart:io';

import 'package:flutter/services.dart';
import 'package:stube_core/flutter.dart';

const _authenticationChannel = MethodChannel('dev.stube.general/auth');

/// General's sign-in browser: its own iOS authentication session, and the shared plugin-backed
/// Auth Tab / Custom Tabs flow elsewhere.
BrowserAuthenticator defaultGeneralBrowserAuthenticator() => Platform.isIOS
    ? SystemSessionBrowserAuthenticator(_authenticationChannel)
    : const FlutterBrowserAuthenticator();
