/// The invitation in [text] when it is a whole `<origin>/invite/<token>` link to an origin the
/// app may talk to ([allowsOrigin]); null otherwise.
Uri? invitationLink(String text, bool Function(Uri origin) allowsOrigin) {
  final url = Uri.tryParse(text.trim());
  if (url == null ||
      url.host.isEmpty ||
      url.userInfo.isNotEmpty ||
      url.hasQuery ||
      url.hasFragment ||
      !(url.isScheme('https') || url.isScheme('http')) ||
      !allowsOrigin(url)) {
    return null;
  }
  // The path as written: decoding it can throw, and a server's token is base64url.
  return _invitationPath.hasMatch(url.path) ? url : null;
}

final _invitationPath = RegExp(r'^/invite/[A-Za-z0-9_-]+$');
