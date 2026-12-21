import 'files_link.dart';

/// The HTTPS link the system hands to the app when a person taps a `/app/…` link on a domain the
/// app is associated with (mobile-apps task 26.1f).
///
/// iOS names the domain, not the sender, and a link can carry anything, so it is only a web URL
/// to decide about: it is never fetched or followed. Hub selects an enabled tab for its exact app address. It opens a canonical
/// Files link when the signed-in server confirms access. An unsupported
/// `/app/…` link goes to the platform browser, unchanged, so the page still opens.
abstract final class UniversalLink {
  /// Longer than any link Hub handles; the native side drops a longer one as well.
  static const maxLength = 4096;

  /// Whether [text] is shaped like a link from the system's universal-link delivery rather than
  /// the private-use scheme. Only the scheme is read; [parse] decides whether it is acceptable.
  static bool looksLike(String text) =>
      text.length >= 6 && text.substring(0, 6).toLowerCase() == 'https:';

  /// The web URL of [text], or null when [text] is not a plain `https://<host>/app/…` link: no
  /// sign-in in it, no other port, no control characters or whitespace, not over-long.
  static Uri? parse(String text) {
    if (text.isEmpty ||
        text.length > maxLength ||
        text.contains(RegExp(r'[\s\x00-\x1f\x7f\\]'))) {
      return null;
    }
    final Uri url;
    try {
      url = Uri.parse(text);
    } on FormatException {
      return null;
    }
    if (url.scheme != 'https' ||
        !url.hasAuthority ||
        url.host.isEmpty ||
        url.userInfo.isNotEmpty ||
        (url.hasPort && url.port != 443) ||
        !(url.path == '/app' || url.path.startsWith('/app/'))) {
      return null;
    }
    return url;
  }
}

/// What to do with a universal link whose Files check ended in [refusal].
enum UniversalLinkFallback {
  /// Hub cannot show this link; the browser can.
  browser,

  /// Hub could show it but the person's account or the server says no; the person is told.
  notice,
}

/// Where a link that Hub could not open in Files goes next.
///
/// Links Hub does not handle at all (another server, another module, a route the server's Files
/// does not declare) are the web's: the browser opens them. A refusal that is about this person's
/// own access or the server's state is never hidden by sending it somewhere else; a notice says
/// it.
UniversalLinkFallback fallbackFor(FilesLinkRefusal refusal) =>
    switch (refusal) {
      FilesLinkRefusal.otherServer ||
      FilesLinkRefusal.notFiles ||
      FilesLinkRefusal.notCanonical ||
      FilesLinkRefusal.filesUnsupported => UniversalLinkFallback.browser,
      FilesLinkRefusal.empty ||
      FilesLinkRefusal.notALink ||
      FilesLinkRefusal.unsafe ||
      FilesLinkRefusal.filesOff ||
      FilesLinkRefusal.denied ||
      FilesLinkRefusal.notFound ||
      FilesLinkRefusal.unavailable ||
      FilesLinkRefusal.signInAgain => UniversalLinkFallback.notice,
    };
