import 'package:http/http.dart' as http;

/// Sends through [inner] only what [check] lets pass.
final class GuardedTransport extends http.BaseClient {
  /// Guards [inner] with [check], which throws to keep a request from being sent.
  GuardedTransport(this.inner, this.check);

  /// The transport that sends.
  final http.Client inner;

  /// Called before each request.
  final void Function() check;

  @override
  Future<http.StreamedResponse> send(http.BaseRequest request) {
    check();
    return inner.send(request);
  }
}
