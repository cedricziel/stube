import 'dart:math';

import 'package:http/http.dart' as http;
import 'package:stube_api/stube_api.dart';

/// The problem type of a route that needs a more recent sign-in.
const stepUpRequired = 'urn:stube:problem:step-up-required';

/// A fresh sign-in is used as it is: it has nothing to refresh and no session to end.
final class FreshSignIn implements AuthHandler {
  /// Uses [accessToken] for every request.
  const FreshSignIn(this.accessToken);

  @override
  final String accessToken;

  @override
  Future<String?> refresh() async => null;

  @override
  Future<void> startStepUp() async {}

  @override
  Future<void> signOut() async {}
}

/// A fresh `Idempotency-Key`. Keep it for retries of the same request.
String newIdempotencyKey() {
  final random = Random.secure();
  return List.generate(
    16,
    (_) => random.nextInt(256).toRadixString(16).padLeft(2, '0'),
  ).join();
}

/// StubeClient can replay after a transport failure, a conflict or a token refresh.
/// Check the original household and deadline on every send, including after suspension.
final class GuardedTransport extends http.BaseClient {
  /// Runs [check] before each send through [inner].
  GuardedTransport(this.inner, this.check);

  /// The transport that sends.
  final http.Client inner;

  /// Throws when the request must not go out any more.
  final void Function() check;

  @override
  Future<http.StreamedResponse> send(http.BaseRequest request) {
    check();
    return inner.send(request);
  }
}
