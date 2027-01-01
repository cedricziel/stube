import 'package:http/http.dart' as http;

/// Adds `Accept-Language` to each request, for the words that the server writes itself.
final class InLanguage extends http.BaseClient {
  /// Asks for the language that the callback names with each request; null asks for none.
  InLanguage(this._inner, this._language);

  final http.Client _inner;
  final String Function()? _language;

  @override
  Future<http.StreamedResponse> send(http.BaseRequest request) {
    if (_language?.call() case final tag?) {
      request.headers['accept-language'] = tag;
    }
    return _inner.send(request);
  }
}
