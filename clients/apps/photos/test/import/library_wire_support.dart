import 'dart:async';
import 'dart:convert';

import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:stube_api/stube_api.dart';
import 'package:stube_core/upload.dart';

/// The 64-digit lowercase hash for [n], synthetic.
String hashN(int n) => n.toRadixString(16).padLeft(64, '0');

/// The global asset id the lookup answers for [n].
String assetN(int n) =>
    'stube:photos:asset:00000000-0000-4000-8000-${n.toRadixString(16).padLeft(12, '0')}';

/// One request the wire saw.
typedef WireRequest = ({
  String method,
  String path,
  Map<String, String> headers,
  String query,
  Map<String, dynamic> body,
});

/// Answers the two routes the import adapters use, the way the server does
/// (`stube-photos` `lookup.rs`, `stube-blobs` `check.rs`): same limits, same
/// shapes, and no host or token in anything it says back.
final class LibraryWire {
  static const lookupPath = '/api/photos/v1/assets/lookup';
  static const checkPath = '/api/v1/blobs/check';
  static const bearer = 'tok-secret-4711';
  static final origin = Uri.parse('https://home.example');

  /// Assets the caller's library holds, by lowercase hash.
  final Map<String, String> library = {};

  /// Blobs the caller's account holds, by lowercase hash.
  final Set<String> blobs = {};

  /// Every request, in order.
  final List<WireRequest> seen = [];

  /// How many requests reached the transport, counted the moment it is
  /// called (`seen` is filled only once the body has been read).
  int dispatched = 0;

  /// The abort trigger each dispatched request carried, in order.
  final List<Future<void>?> triggers = [];

  /// The hashes of each lookup / check request.
  List<List<String>> get lookups => [
    for (final r in seen)
      if (r.path == lookupPath) (r.body['blake3'] as List).cast<String>(),
  ];
  List<List<String>> get checks => [
    for (final r in seen)
      if (r.path == checkPath) (r.body['hashes'] as List).cast<String>(),
  ];

  /// Replaces the answer to a request (0-based per route); null = the server's.
  http.Response? Function(String path, int nth, WireRequest request)? answer;

  /// Runs after the request is recorded, before the answer: throw to fail the
  /// connection, await to hold the answer back.
  FutureOr<void> Function(String path, int nth, WireRequest request)? onRequest;

  final Map<String, int> _count = {};

  late final http.Client client = MockClient.streaming((request, body) async {
    dispatched++;
    triggers.add(request is http.Abortable ? request.abortTrigger : null);
    final bytes = await body.toBytes();
    final decoded = jsonDecode(utf8.decode(bytes));
    final r = (
      method: request.method,
      path: request.url.path,
      headers: {...request.headers},
      query: request.url.query,
      body: decoded as Map<String, dynamic>,
    );
    seen.add(r);
    final nth = _count.update(r.path, (n) => n + 1, ifAbsent: () => 0);
    await onRequest?.call(r.path, nth, r);
    final response = answer?.call(r.path, nth, r) ?? _serve(r);
    return http.StreamedResponse(
      Stream.value(response.bodyBytes),
      response.statusCode,
      headers: response.headers,
    );
  });

  /// A client for the account, sending [bearer].
  StubeClient get stube => StubeClient(
    baseUrl: origin,
    httpClient: client,
    bearerToken: () => bearer,
  );

  /// The SDK uploader over [stube].
  ResumableUploader uploader({UploadTimeouts? timeouts}) => ResumableUploader(
    client: stube,
    store: InMemoryUploadStateStore(),
    timeouts: timeouts,
  );

  static http.Response json(
    int status,
    Object? body, {
    Map<String, String> headers = const {},
  }) => http.Response(
    jsonEncode(body),
    status,
    headers: {'content-type': 'application/json', ...headers},
  );

  static http.Response problem(
    int status,
    String type, {
    Map<String, String> headers = const {},
  }) => http.Response(
    jsonEncode({'type': type, 'title': 'secret-title', 'status': status}),
    status,
    headers: {'content-type': 'application/problem+json', ...headers},
  );

  static final _hex = RegExp(r'^[0-9a-fA-F]{64}$');
  static final _lower = RegExp(r'^[0-9a-f]{64}$');

  http.Response _serve(WireRequest r) {
    if (r.path == lookupPath) {
      final asked = (r.body['blake3'] as List).cast<String>();
      if (asked.length > 1000 || !asked.every(_hex.hasMatch)) {
        return problem(422, 'urn:stube:problem:validation');
      }
      return json(200, {
        'found': {
          // Reverse order on purpose: nothing may depend on position.
          for (final h
              in asked.map((h) => h.toLowerCase()).toSet().toList().reversed)
            if (library.containsKey(h)) h: library[h],
        },
      });
    }
    final asked = (r.body['hashes'] as List).cast<String>();
    if (asked.length > 1000 || !asked.every(_lower.hasMatch)) {
      return problem(400, 'urn:stube:problem:validation');
    }
    return json(200, {
      'present': [
        for (final h in asked)
          if (blobs.contains(h))
            {'blake3': h, 'expires_at': '2030-01-02T03:04:05Z'},
      ],
      'absent': [
        for (final h in asked)
          if (!blobs.contains(h)) h,
      ],
    });
  }
}
