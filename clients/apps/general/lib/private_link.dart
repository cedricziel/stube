import 'dart:convert';

/// The private-use link `dev.stube.general:/open?url=<percent-encoded web URL>` (mobile-apps
/// tasks 26.1c and 26.1d).
///
/// Other tools build this link, and on either platform any app may register or send the same
/// scheme and nothing names the sender, so the link is only a way to hand Hub a web URL. It is
/// never fetched or followed; the web URL goes through the checks a pasted link goes through,
/// which decide whether it names a Files folder or file on the server the person is signed in
/// to. This is the one reader of the wrapper: Android shows what it returns for review before
/// Open (`textToReview`), iOS opens what it returns after the same checks.
abstract final class PrivateLink {
  /// The scheme both platforms register.
  static const scheme = 'dev.stube.general';

  static const _prefix = '$scheme:';
  static const _head = '$scheme:/open?url=';

  /// The longest web URL the wrapper may carry, in characters after decoding.
  static const maxUrlLength = 2048;

  /// The longest wrapper read: the fixed head and a web URL of [maxUrlLength] characters every one
  /// of which is escaped as one three-byte `%XX` escape. The native sides drop a longer link.
  static const maxLength = 28 + maxUrlLength * 3;

  /// Wraps a canonical app address only when the receiving phone can read it.
  static String? shortcut(Uri address) {
    final web = address.toString();
    if (web.length > maxUrlLength) return null;
    final link = '$_head${Uri.encodeComponent(web)}';
    return webUrl(link) == web ? link : null;
  }

  /// Whether [text] starts the way a wrapper does, whatever follows.
  static bool startsLikeWrapper(String text) => text.startsWith(_prefix);

  /// The web URL that [text] carries, or null when [text] is anything but exactly
  /// `dev.stube.general:/open?url=<value>`: that scheme in lower case, no authority, the path
  /// `/open`, one `url` and nothing else (no fragment, no second parameter), the value written
  /// only with unreserved characters and `%XX` escapes (so no `+`, no stray `%`, no raw `/`),
  /// decoded once as UTF-8 into at most [maxUrlLength] characters with no space or control
  /// character. A link that is not exactly that is never shortened or repaired.
  ///
  /// Whether the web URL is acceptable is not decided here.
  static String? webUrl(String text) {
    if (!text.startsWith(_head)) return null;
    final encoded = text.substring(_head.length);
    if (encoded.isEmpty || encoded.length > maxUrlLength * 3) return null;
    if (!_encodedValue.hasMatch(encoded)) return null;
    final String url;
    try {
      url = utf8.decode(_percentBytes(encoded));
    } on FormatException {
      return null;
    }
    if (url.isEmpty || url.length > maxUrlLength || _unsafe.hasMatch(url)) {
      return null;
    }
    return url;
  }

  /// [webUrl] for a link the system delivered to the app. A URL scheme is not case sensitive
  /// (RFC 3986), and iOS routes `DEV.Stube.General:` to the app as it does the lower case, so the
  /// scheme is folded to lower case first; the rest of the link must still be exact.
  static String? webUrlFromSystem(String text) => webUrl(
    text.length >= _prefix.length &&
            text.substring(0, _prefix.length).toLowerCase() == _prefix
        ? '$_prefix${text.substring(_prefix.length)}'
        : text,
  );

  static final _encodedValue = RegExp(
    r'^(?:[A-Za-z0-9\-._~]|%[0-9A-Fa-f]{2})+$',
  );
  static final _unsafe = RegExp(r'[\u0000-\u0020\u007f-\u009f\u2028\u2029]');

  static List<int> _percentBytes(String encoded) {
    final bytes = <int>[];
    for (var i = 0; i < encoded.length; i++) {
      if (encoded[i] == '%') {
        bytes.add(int.parse(encoded.substring(i + 1, i + 3), radix: 16));
        i += 2;
      } else {
        bytes.add(encoded.codeUnitAt(i));
      }
    }
    return bytes;
  }
}

/// What the person reads when a private-use link is not one Hub can open. It never repeats the
/// link.
const privateLinkRefusedMessage =
    "That link isn't one Hub can open. Open it again from where you got it.";
