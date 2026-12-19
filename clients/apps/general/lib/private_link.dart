/// The private-use link `dev.stube.general:/open?url=<percent-encoded web URL>` (mobile-apps task
/// 26.1b).
///
/// Other tools build this link, and on iOS any app may claim the same scheme and nothing names
/// the sender, so the link is only a way to hand Hub a web URL. It is never fetched or followed;
/// the web URL goes through the checks a pasted link goes through, which decide whether it names
/// a Files folder or file on the server the person is signed in to.
abstract final class PrivateLink {
  /// The scheme the iOS Runner registers.
  static const scheme = 'dev.stube.general';

  /// Longer than any link Hub opens; the native side drops a longer one as well.
  static const maxLength = 4096;

  /// The web URL that [text] carries, or null when [text] is anything but exactly
  /// `dev.stube.general:/open?url=<web URL>`: no host, no other path, one `url` and nothing else,
  /// no fragment.
  ///
  /// Whether that web URL is acceptable is not decided here.
  static String? webUrl(String text) {
    if (text.isEmpty ||
        text.length > maxLength ||
        // `Uri.parse` re-encodes a stray `%`, so a broken escape is only visible in the text.
        text.contains(RegExp(r'[\s\x00-\x1f\x7f]|%(?![0-9A-Fa-f]{2})'))) {
      return null;
    }
    try {
      final link = Uri.parse(text);
      if (link.scheme != scheme ||
          link.hasAuthority ||
          link.path != '/open' ||
          link.hasFragment ||
          !link.hasQuery) {
        return null;
      }
      final parameters = link.queryParametersAll;
      final urls = parameters['url'];
      if (parameters.length != 1 || urls == null || urls.length != 1) {
        return null;
      }
      return urls.single.isEmpty ? null : urls.single;
    } on FormatException {
      return null;
    }
  }
}

/// What the person reads when a private-use link is not one Hub can open. It never repeats the
/// link.
const privateLinkRefusedMessage =
    "That link isn't one Hub can open. Open it again from where you got it.";
