/// The OpenID configuration a Stube server links from its discovery document.
library;

/// Raised when a server's OpenID configuration cannot be trusted.
///
/// A hostile origin can name someone else's `public_url`; accepting its
/// endpoints would hand it a authorization code and its `code_verifier`.
class InvalidSignInConfiguration implements Exception {
  /// Creates the error with a [reason] for logs and tests.
  const InvalidSignInConfiguration(this.reason);

  /// Why the configuration was refused.
  final String reason;

  @override
  String toString() => 'InvalidSignInConfiguration: $reason';
}

/// The OpenID provider metadata used for sign-in, from
/// `/.well-known/openid-configuration`.
class OpenIdMetadata {
  /// Creates metadata from already-validated values.
  const OpenIdMetadata({
    required this.issuer,
    required this.authorizationEndpoint,
    required this.tokenEndpoint,
    required this.jwksUri,
    this.revocationEndpoint,
  });

  /// Parses persisted metadata without validating it again.
  ///
  /// Only used for documents this app validated before storing; fetched
  /// documents go through [OpenIdMetadata.validated].
  factory OpenIdMetadata.fromJson(Map<String, dynamic> json) => OpenIdMetadata(
    issuer: _url(json, 'issuer'),
    authorizationEndpoint: _url(json, 'authorization_endpoint'),
    tokenEndpoint: _url(json, 'token_endpoint'),
    jwksUri: _url(json, 'jwks_uri'),
    revocationEndpoint: _optionalUrl(json, 'revocation_endpoint'),
  );

  /// Parses [json] and accepts it only when it belongs to [expectedIssuer].
  ///
  /// The `issuer` must be [expectedIssuer], and `authorization_endpoint`,
  /// `token_endpoint` and `jwks_uri` must be same-origin with it, so a server
  /// reached at one origin can never direct sign-in to another.
  factory OpenIdMetadata.validated(
    Map<String, dynamic> json, {
    required Uri expectedIssuer,
  }) {
    final metadata = OpenIdMetadata.fromJson(json);
    metadata.checkBelongs(expectedIssuer);
    return metadata;
  }

  /// The issuer identifier, which must equal the server's origin.
  final Uri issuer;

  /// Where the browser is sent to start sign-in.
  final Uri authorizationEndpoint;

  /// Where codes are exchanged for tokens.
  final Uri tokenEndpoint;

  /// Where signing keys are published.
  final Uri jwksUri;

  /// Where refresh tokens are revoked, when the server advertises it.
  ///
  /// Not validated against the issuer here: whoever sends a token to it checks
  /// that it is the server's own origin first.
  final Uri? revocationEndpoint;

  /// Throws [InvalidSignInConfiguration] unless this metadata belongs to
  /// [expectedIssuer].
  ///
  /// The `issuer` must equal [expectedIssuer] (a trailing slash aside), and
  /// the three endpoints must be same-origin with the issuer.
  void checkBelongs(Uri expectedIssuer) {
    if (!_sameDocument(issuer, expectedIssuer)) {
      throw const InvalidSignInConfiguration('issuer is not the server origin');
    }
    for (final endpoint in [authorizationEndpoint, tokenEndpoint, jwksUri]) {
      if (!_sameOrigin(endpoint, issuer)) {
        throw const InvalidSignInConfiguration('endpoint is cross-origin');
      }
    }
  }

  /// The persisted form of this metadata.
  Map<String, dynamic> toJson() => {
    'issuer': issuer.toString(),
    'authorization_endpoint': authorizationEndpoint.toString(),
    'token_endpoint': tokenEndpoint.toString(),
    'jwks_uri': jwksUri.toString(),
    if (revocationEndpoint != null)
      'revocation_endpoint': revocationEndpoint.toString(),
  };

  static Uri _url(Map<String, dynamic> json, String member) {
    final value = json[member];
    if (value is! String) {
      throw InvalidSignInConfiguration('$member is missing');
    }
    final url = Uri.tryParse(value);
    if (url == null || !_isHttpUrl(url)) {
      throw InvalidSignInConfiguration('$member is not an http(s) URL');
    }
    return url;
  }

  static Uri? _optionalUrl(Map<String, dynamic> json, String member) {
    final value = json[member];
    final url = value is String ? Uri.tryParse(value) : null;
    return url != null && _isHttpUrl(url) ? url : null;
  }

  static bool _isHttpUrl(Uri url) =>
      url.hasScheme &&
      url.host.isNotEmpty &&
      url.userInfo.isEmpty &&
      (url.scheme == 'https' || url.scheme == 'http');

  static bool _sameOrigin(Uri url, Uri origin) =>
      _isHttpUrl(url) && _isHttpUrl(origin) && url.origin == origin.origin;

  static bool _sameDocument(Uri url, Uri origin) =>
      _sameOrigin(url, origin) &&
      _trimSlash(url.path) == _trimSlash(origin.path);

  static String _trimSlash(String path) =>
      path.endsWith('/') ? path.substring(0, path.length - 1) : path;
}
