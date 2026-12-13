/// The canonical form of a server's origin: lowercase scheme and host, no
/// userinfo, the port only when it is not the scheme's default, and no path,
/// query, fragment or trailing slash.
///
/// Two spellings of one origin (`HTTPS://Example.org:443/` and
/// `https://example.org`) canonicalise to the same [Uri], so an account key
/// built from it does not depend on how the person typed the address. Dart's
/// [Uri] already lowercases the scheme and host and drops a default port;
/// this keeps only those parts.
Uri canonicalOrigin(Uri url) => Uri(
  scheme: url.scheme,
  host: url.host,
  port: url.hasPort ? url.port : null,
);
