/// What the host does with one navigation the webview asks about.
enum ModuleNavigationVerdict {
  /// The webview loads it.
  allow,

  /// The webview stays where it is and the platform browser opens it.
  openInBrowser,

  /// The webview stays where it is and nothing else happens.
  refuse,
}

/// Decides which navigations a module's webview may follow (mobile-apps design
/// D9.5): same-origin pages of the server only.
///
/// Another origin and the server's sign-in and account pages go to the
/// platform browser, but only when the main frame asks: a subframe never
/// launches an app, so its other-origin and sign-in requests are refused
/// quietly. The handoff endpoint is never opened anywhere, since a link
/// cannot carry the code and the browser must not see the handoff. Anything
/// that is not `http` or `https`, or that carries credentials in the URL, is
/// refused: a navigation does not say whether a person asked for it, so calls
/// and mails go through the bridge ([reachesOnePerson]).
final class ModuleNavigationPolicy {
  /// Creates the policy for the server at [origin].
  ModuleNavigationPolicy({required Uri origin})
    : _scheme = origin.scheme.toLowerCase(),
      _host = origin.host.toLowerCase(),
      _port = origin.port;

  final String _scheme;
  final String _host;
  final int _port;

  /// What to do with a request for [url] from the main frame or, when
  /// [isMainFrame] is false, from a subframe.
  ModuleNavigationVerdict decide(String url, {required bool isMainFrame}) {
    final uri = Uri.tryParse(url);
    if (uri == null) return ModuleNavigationVerdict.refuse;
    if (uri.scheme.toLowerCase() == 'about') {
      return url == 'about:blank' || (!isMainFrame && url == 'about:srcdoc')
          ? ModuleNavigationVerdict.allow
          : ModuleNavigationVerdict.refuse;
    }
    if (!_isWeb(uri) || uri.host.isEmpty || uri.userInfo.isNotEmpty) {
      return ModuleNavigationVerdict.refuse;
    }
    final segments = _segments(uri);
    if (segments == null) return ModuleNavigationVerdict.refuse;
    final toBrowser = isMainFrame
        ? ModuleNavigationVerdict.openInBrowser
        : ModuleNavigationVerdict.refuse;
    if (_isHandoff(segments)) return ModuleNavigationVerdict.refuse;
    if (!isSameOrigin(uri)) return toBrowser;
    if (_isSignIn(segments)) return toBrowser;
    return ModuleNavigationVerdict.allow;
  }

  /// Whether [url] is a number to call or one address to write to. A mail link
  /// could also name other recipients and a text, so it is not taken with a
  /// query.
  static bool reachesOnePerson(String url) => _reaches.hasMatch(url);

  static final _reaches = RegExp(
    '^(?:tel:(?:[0-9+*-]|%2B|%23|%2A)+|mailto:[^/?#;,&@]+@[^/?#;,&@]+)\$',
    caseSensitive: false,
  );

  /// Whether [uri] is on the server's origin.
  bool isSameOrigin(Uri uri) =>
      _isWeb(uri) &&
      uri.scheme.toLowerCase() == _scheme &&
      uri.host.toLowerCase() == _host &&
      uri.port == _port;

  static bool _isWeb(Uri uri) {
    final scheme = uri.scheme.toLowerCase();
    return scheme == 'http' || scheme == 'https';
  }

  /// The path as a server would route it: percent-decoded, `\` read as `/`,
  /// empty and `.` segments dropped, `..` resolved, lower-cased. Null when
  /// the path does not decode.
  static List<String>? _segments(Uri uri) {
    final List<String> raw;
    try {
      raw = uri.pathSegments;
    } on FormatException {
      return null;
    }
    final resolved = <String>[];
    for (final part in raw.expand((s) => s.replaceAll(r'\', '/').split('/'))) {
      if (part.isEmpty || part == '.') continue;
      if (part == '..') {
        if (resolved.isNotEmpty) resolved.removeLast();
        continue;
      }
      resolved.add(part.toLowerCase());
    }
    return resolved;
  }

  static bool _isHandoff(List<String> s) =>
      s.length >= 2 && s[0] == 'bff' && s[1] == 'handoff';

  static bool _isSignIn(List<String> s) {
    if (s.isEmpty) return false;
    if (s[0] == 'login' || s[0] == 'oauth' || s[0] == 'account') return true;
    return s.length >= 2 && s[0] == 'bff' && s[1] == 'login';
  }
}
