import 'package:flutter/foundation.dart' show kDebugMode;
import 'package:http/http.dart' as http;
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'server_connect_screen.dart';

/// The Stube Photos app (mobile-apps design D1): backups from the device library and the household's photos.
void main() {
  runApp(const StubeApp());
}

/// The app's root, which owns the theme, the server registry and the first screen.
class StubeApp extends StatefulWidget {
  /// Creates the app; a test passes an [httpClient] that serves `/.well-known/stube`.
  const StubeApp({this.httpClient, super.key});

  /// The client every server request goes through; the app makes its own when null.
  final http.Client? httpClient;

  @override
  State<StubeApp> createState() => _StubeAppState();
}

class _StubeAppState extends State<StubeApp> {
  late final http.Client _http = widget.httpClient ?? http.Client();

  /// Servers are kept in memory until the sign-in group stores them with the account.
  late final ServerRegistry _registry = kDebugMode
      ? ServerRegistry.debug(httpClient: _http)
      : ServerRegistry.release(httpClient: _http);

  @override
  Widget build(BuildContext context) {
    return MaterialApp(
      title: 'Photos',
      theme: StubeTheme.light(),
      darkTheme: StubeTheme.dark(),
      home: ServerConnectScreen(registry: _registry),
    );
  }
}
