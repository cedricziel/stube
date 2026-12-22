import 'dart:async';
import 'dart:math';

import 'package:http/http.dart' as http;

/// What the server has said about its pace (a `429`), shared by every request of one import.
///
/// The limit is on the client, not on an item: when the server refuses, every request is refused
/// for a moment, so the import waits once as a whole instead of each item asking and being turned
/// away. The wait is the server's own (`Retry-After`) but never less than a floor that doubles
/// while the refusals go on (2 s up to 30 s) and starts over with the first request the server
/// takes. Nothing here sends or delays a request; the engine reads [refusals] and [remaining].
final class ServerPace {
  /// A pace with the given clock and sleep (a test moves time itself).
  ServerPace({
    DateTime Function()? now,
    Future<void> Function(Duration)? sleep,
    this.floor = const Duration(seconds: 2),
    this.floorCap = const Duration(seconds: 30),
    this.longest = const Duration(minutes: 2),
    this.recent = const Duration(seconds: 30),
  }) : _now = now ?? DateTime.now,
       _sleep = sleep ?? ((d) => Future<void>.delayed(d));

  /// The first wait of a run of refusals, when the server named none.
  final Duration floor;

  /// The longest the floor grows to.
  final Duration floorCap;

  /// The longest wait at all, whatever the server asked for.
  final Duration longest;

  /// How long after a refusal a request that lost its connection is taken for a refused one.
  final Duration recent;

  final DateTime Function() _now;
  final Future<void> Function(Duration) _sleep;

  int _refusals = 0;
  int _streak = 0;
  DateTime? _until;
  DateTime? _last;

  /// How many refusals there have been: a step that sees this change was refused.
  int get refusals => _refusals;

  /// How long until requests may go again; zero when they may.
  Duration get remaining {
    final until = _until;
    if (until == null) return Duration.zero;
    final left = until.difference(_now());
    return left.isNegative ? Duration.zero : left;
  }

  /// Whether the server refused a request a moment ago.
  bool get recentlyRefused {
    final last = _last;
    return last != null && _now().difference(last) <= recent;
  }

  /// The server answered `429`, with the wait it asked for when it asked.
  ///
  /// A refusal that is only taken to be one ([answered] false: a connection lost after a real one)
  /// makes the import wait but does not renew [recentlyRefused], so a network that is really down
  /// is not taken for the server's pace for ever.
  void refused(Duration? retryAfter, {bool answered = true}) {
    _refusals++;
    _streak++;
    // The exponent stops where the floor has reached its cap: a longer run of refusals must not
    // overflow the multiplication into a zero or negative wait.
    final doublings = min(_streak - 1, 16);
    final grown = floor * (1 << doublings);
    final floorNow = grown > floorCap ? floorCap : grown;
    var wait = retryAfter != null && retryAfter > floorNow
        ? retryAfter
        : floorNow;
    if (wait > longest) wait = longest;
    final now = _now();
    if (answered) _last = now;
    final until = now.add(wait);
    final held = _until;
    if (held == null || until.isAfter(held)) _until = until;
  }

  /// The server took a request: the next refusal starts from the floor again.
  void accepted() => _streak = 0;

  /// Waits out the refusal, a second at a time so [stop] is looked at; false when [stop] says so.
  Future<bool> waitOut(bool Function() stop) async {
    while (remaining > Duration.zero) {
      if (stop()) return false;
      final left = remaining;
      await _sleep(
        left < const Duration(seconds: 1) ? left : const Duration(seconds: 1),
      );
    }
    return !stop();
  }
}

/// Tells a [ServerPace] what the server answers, and nothing more: every request still goes out.
///
/// A request with a body that loses its connection a moment after a refusal is answered as a
/// refusal: a server that turns a request away before it reads the body can cut the connection,
/// and the client then reports a lost connection rather than the `429` it was sent. A lost
/// connection with no refusal before it is the network's and is passed on.
final class PacedClient extends http.BaseClient {
  /// [inner] reporting to [pace].
  PacedClient(this._inner, this._pace);

  final http.Client _inner;
  final ServerPace _pace;

  @override
  Future<http.StreamedResponse> send(http.BaseRequest request) async {
    final http.StreamedResponse response;
    try {
      response = await _inner.send(request);
    } on http.ClientException {
      if (_pace.recentlyRefused && (request.contentLength ?? 1) > 0) {
        _pace.refused(null, answered: false);
        return http.StreamedResponse(
          const Stream<List<int>>.empty(),
          429,
          request: request,
          headers: const {'retry-after': '1'},
        );
      }
      rethrow;
    }
    if (response.statusCode == 429) {
      _pace.refused(_retryAfter(response.headers['retry-after']));
    } else if (response.statusCode < 500) {
      _pace.accepted();
    }
    return response;
  }

  static Duration? _retryAfter(String? header) {
    final seconds = int.tryParse(header?.trim() ?? '');
    return seconds == null || seconds < 0 ? null : Duration(seconds: seconds);
  }
}
