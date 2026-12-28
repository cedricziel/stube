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
  return switch (url.pathSegments) {
    ['invite', final token] when token.isNotEmpty => url,
    _ => null,
  };
}
