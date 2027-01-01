import 'package:http/http.dart' as http;

/// Hub's transport, which notes where the server refused the sign-in and says when all of it
/// loads again. The parts are each app's API, the core, the app manifest and the web handoff, so
/// that one of them loading says nothing about another.
final class RefusalWatch extends http.BaseClient {
  /// Creates it over [inner].
  RefusalWatch(this.inner, {required this.onAllAccepted});

  /// The client that sends.
  final http.Client Function() inner;

  /// Called when the last refused part answers again.
  final void Function() onAllAccepted;

  final _refused = <String>{};

  /// How often everything refused has loaded again.
  int get recoveries => _recoveries;
  var _recoveries = 0;

  /// Starts over, for another account's requests.
  void forget() => _refused.clear();

  @override
  Future<http.StreamedResponse> send(http.BaseRequest request) async {
    final response = await inner().send(request);
    final path = request.url.path;
    final part = switch (request.url.pathSegments) {
      // api-path: matched against outgoing requests, not a request this code makes
      _ when path == '/api/v1/ui/manifest' || path == '/bff/handoff' => path,
      ['api', final app, ...] => app,
      _ => null,
    };
    if (part == null) return response;
    if (response.statusCode == 401) {
      _refused.add(part);
    } else if (response.statusCode < 300 &&
        _refused.remove(part) &&
        _refused.isEmpty) {
      _recoveries++;
      onAllAccepted();
    }
    return response;
  }
}
