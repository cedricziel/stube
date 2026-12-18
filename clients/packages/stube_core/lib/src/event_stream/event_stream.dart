import 'dart:async';
import 'dart:convert';
import 'dart:math';

import 'package:http/http.dart' as http;

import '../account_sessions.dart';
import '../canonical_origin.dart';
import '../household_scope.dart';
import 'sse_decoder.dart';

/// Where an [EventStream] stands.
enum EventStreamStatus {
  /// Not started.
  idle,

  /// Opening the first connection.
  connecting,

  /// Connected and reading events.
  live,

  /// Waiting to reconnect after the connection ended or failed.
  reconnecting,

  /// The server no longer accepts this account's tokens; the account has to sign in again.
  signInRequired,

  /// The server refuses this account the stream (403); nothing is retried.
  denied,

  /// The server cannot serve the stream (no endpoint, a redirect, a refused request);
  /// nothing is retried.
  unavailable,

  /// The session ended or its household changed; the stream is over.
  stale,

  /// [EventStream.stop] was called.
  stopped,
}

/// Timing of an [EventStream], so that tests and apps can tune it.
final class EventStreamTiming {
  /// Creates the timing; the defaults suit a phone on a home server.
  const EventStreamTiming({
    this.initialBackoff = const Duration(seconds: 5),
    this.maxBackoff = const Duration(seconds: 60),
    this.idleTimeout = const Duration(seconds: 75),
    this.jitter = 0.2,
  });

  /// The wait before the first reconnect. A server's `retry:` hint can lengthen it, never
  /// shorten it.
  final Duration initialBackoff;

  /// The longest wait between two attempts, whatever the server asks.
  final Duration maxBackoff;

  /// How long a connection may stay silent before it is dropped; the server writes a heartbeat
  /// every 25 s.
  final Duration idleTimeout;

  /// The share of each wait that is randomly cut, so that many clients do not reconnect together.
  final double jitter;
}

/// Reads one household's `GET /api/v1/events` stream for one account session.
///
/// It is bound to the [scope] and the [session] it was made for. Once the session is no longer
/// current ([isCurrent]) or its token no longer belongs to the scope's household, it sends
/// nothing, delivers nothing and ends as [EventStreamStatus.stale]; it never signs the account
/// out. The access token goes only to the server's own origin, a redirect is never followed, and
/// [stop] aborts an open request.
///
/// It knows nothing about modules. A `state` event hands each changed collection (such as
/// `files/file`) of this household to [onStateChange], and the consumer runs that collection's
/// `/changes`. A `reset` hands its reason to [onReset], and the consumer resyncs every collection;
/// the reset's id becomes the id to resume from. Both run one at a time, in order, and the
/// stream advances [lastEventId] only after the handler returned. A handler that throws reaches
/// [onError], and the stream reconnects from the last id it finished, so the server replays the
/// event: handlers must be safe to run again.
///
/// A dropped connection reconnects with `Last-Event-ID` after a wait that doubles up to
/// [EventStreamTiming.maxBackoff] and starts again once a connection delivers an event or a
/// heartbeat. A `reauth` event reconnects at once with a freshly refreshed token.
final class EventStream {
  /// Creates a stream of [scope]'s events for [session]; call [start] to open it.
  ///
  /// [lastEventId] is the id to resume from, as a previous run left it in [lastEventId]. A
  /// custom [endpoint] must be on the session's own origin.
  EventStream({
    required AccountSession session,
    required HouseholdScope scope,
    required http.Client httpClient,
    required this._isCurrent,
    required this._onStateChange,
    required this._onReset,
    this._onError,
    this._lastEventId,
    Uri? endpoint,
    this._timing = const EventStreamTiming(),
    this._timer = Timer.new,
    Random? random,
  }) : _session = session,
       _scope = scope,
       _http = httpClient,
       _random = random ?? Random(),
       _endpoint = _checkedEndpoint(session, scope, endpoint);

  final AccountSession _session;
  final HouseholdScope _scope;
  final http.Client _http;
  final bool Function() _isCurrent;
  final Future<void> Function(String, String) _onStateChange;
  final Future<void> Function(String) _onReset;
  final void Function(Object error, StackTrace stackTrace)? _onError;
  final EventStreamTiming _timing;
  final Timer Function(Duration, void Function()) _timer;
  final Random _random;
  final Uri _endpoint;

  final _statuses = StreamController<EventStreamStatus>.broadcast();
  final _stopSignal = Completer<void>();
  var _status = EventStreamStatus.idle;
  String? _lastEventId;
  Future<void>? _running;
  Completer<void>? _abort;
  Timer? _wake;
  Completer<void>? _waiting;
  Duration? _hint;
  var _failures = 0;
  var _reauths = 0;

  static Uri _checkedEndpoint(
    AccountSession session,
    HouseholdScope scope,
    Uri? endpoint,
  ) {
    final origin = canonicalOrigin(session.server.origin);
    if (canonicalOrigin(scope.server) != origin ||
        scope.account != session.record.accountId) {
      throw ArgumentError.value(scope, 'scope', 'is not this session\'s');
    }
    final target = endpoint ?? origin.replace(path: '/api/v1/events');
    if (canonicalOrigin(target) != origin || target.userInfo.isNotEmpty) {
      throw ArgumentError.value(endpoint, 'endpoint', 'is not on the origin');
    }
    return target;
  }

  /// Where the stream stands.
  EventStreamStatus get status => _status;

  /// Every change of [status].
  Stream<EventStreamStatus> get statuses => _statuses.stream;

  /// The id of the last event whose handler finished: what a reconnect resumes from, and what
  /// the app may keep to resume a later run.
  String? get lastEventId => _lastEventId;

  /// Opens the stream and keeps it open until it ends for good or [stop] is called.
  void start() {
    if (_running != null) return;
    _running = _run();
  }

  /// Ends the stream: aborts the open request, cancels any wait and completes once nothing of
  /// it is running. Safe to call again.
  Future<void> stop() async {
    if (!_stopSignal.isCompleted) _stopSignal.complete();
    _abortRequest(_abort);
    _wake?.cancel();
    final waiting = _waiting;
    if (waiting != null && !waiting.isCompleted) waiting.complete();
    await _running;
    _set(EventStreamStatus.stopped);
    if (!_statuses.isClosed) await _statuses.close();
  }

  static void _abortRequest(Completer<void>? abort) {
    if (abort != null && !abort.isCompleted) abort.complete();
  }

  bool get _stopped => _stopSignal.isCompleted;

  bool get _stale =>
      !_isCurrent() || _session.tokens.household != _scope.household;

  void _set(EventStreamStatus status) {
    if (_status == status || _statuses.isClosed) return;
    if (_status == EventStreamStatus.stopped) return;
    _status = status;
    _statuses.add(status);
  }

  /// Whether the loop must end: stopped, or the session or household moved on.
  bool _over() {
    if (_stopped) return true;
    if (_stale) {
      _set(EventStreamStatus.stale);
      return true;
    }
    return false;
  }

  Future<void> _run() async {
    _set(EventStreamStatus.connecting);
    var forceRefresh = false;
    var delay = Duration.zero;
    while (true) {
      if (delay > Duration.zero) {
        _set(EventStreamStatus.reconnecting);
        await _sleep(delay);
      }
      if (_over()) return;
      final String? token;
      try {
        token = forceRefresh
            ? await _session.tokens.refresh()
            : await _session.tokens.accessTokenFor();
      } on Object catch (error, stack) {
        _onError?.call(error, stack);
        delay = _nextDelay();
        continue;
      }
      if (_stopped) return;
      if (!_isCurrent()) {
        _set(EventStreamStatus.stale);
        return;
      }
      if (token == null) {
        if (_session.tokens.serverConfirmedRevocation) {
          _set(EventStreamStatus.signInRequired);
          return;
        }
        delay = _nextDelay();
        continue;
      }
      if (_over()) return;
      final fresh = forceRefresh;
      forceRefresh = false;
      final outcome = await _connect(token, fresh: fresh);
      if (_over()) return;
      switch (outcome) {
        case _Ended.terminal:
          return;
        case _Ended.reauth:
          forceRefresh = true;
          delay = _reauths++ == 0 ? Duration.zero : _nextDelay();
        case _Ended.refreshAndRetry:
          forceRefresh = true;
        case _Ended.dropped:
          delay = _nextDelay();
        case _Ended.rateLimited:
          delay = _nextDelay(atLeast: _retryAfter);
      }
      if (outcome == _Ended.refreshAndRetry) delay = Duration.zero;
    }
  }

  Duration? _retryAfter;

  Duration _nextDelay({Duration? atLeast}) {
    final hint = _hint;
    final base = hint != null && hint > _timing.initialBackoff
        ? hint
        : _timing.initialBackoff;
    final cap = _timing.maxBackoff;
    final factor = 1 << min(_failures, 16);
    _failures++;
    final delay = base > cap ~/ factor ? cap : base * factor;
    final cut = _timing.jitter * _random.nextDouble();
    final jittered = delay * (1 - cut);
    if (atLeast == null || atLeast <= jittered) return jittered;
    return atLeast < cap ? atLeast : cap;
  }

  void _healthy() {
    _failures = 0;
    _reauths = 0;
  }

  Future<void> _sleep(Duration delay) {
    final waiting = _waiting = Completer<void>();
    _wake = _timer(delay, () {
      if (!waiting.isCompleted) waiting.complete();
    });
    return waiting.future;
  }

  Future<_Ended> _connect(String token, {required bool fresh}) async {
    final abort = _abort = Completer<void>();
    if (_stopped) _abortRequest(abort);
    final request =
        http.AbortableRequest('GET', _endpoint, abortTrigger: abort.future)
          ..followRedirects = false
          ..headers.addAll({
            'accept': 'text/event-stream',
            'cache-control': 'no-cache',
            'authorization': 'Bearer $token',
            'last-event-id': ?_lastEventId,
          });
    final http.StreamedResponse response;
    try {
      response = await _http.send(request);
    } on Object catch (error, stack) {
      if (!_over()) _onError?.call(error, stack);
      return _Ended.dropped;
    }
    if (_over()) {
      _abortRequest(abort);
      unawaited(_discard(response));
      return _Ended.dropped;
    }
    final status = response.statusCode;
    if (status != 200) {
      unawaited(_discard(response));
      return _refused(status, response, fresh: fresh);
    }
    final type = response.headers['content-type'] ?? '';
    if (!type.toLowerCase().startsWith('text/event-stream')) {
      unawaited(_discard(response));
      return _Ended.dropped;
    }
    return _read(response, abort);
  }

  _Ended _refused(
    int status,
    http.StreamedResponse response, {
    required bool fresh,
  }) {
    if (status == 401) {
      if (fresh) {
        _set(EventStreamStatus.signInRequired);
        return _Ended.terminal;
      }
      return _Ended.refreshAndRetry;
    }
    if (status == 403) {
      _set(EventStreamStatus.denied);
      return _Ended.terminal;
    }
    if (status == 429 || status == 503) {
      _retryAfter = _parseRetryAfter(response.headers['retry-after']);
      return _Ended.rateLimited;
    }
    if (status == 408 || status >= 500) return _Ended.dropped;
    _set(EventStreamStatus.unavailable);
    return _Ended.terminal;
  }

  Duration? _parseRetryAfter(String? value) {
    final seconds = int.tryParse(value ?? '');
    if (seconds == null || seconds < 0) return null;
    if (seconds > _timing.maxBackoff.inSeconds) return _timing.maxBackoff;
    return Duration(seconds: seconds);
  }

  Future<void> _discard(http.StreamedResponse response) async {
    try {
      await response.stream.listen((_) {}).cancel();
    } on Object {
      // Nothing of a refused or stale response is worth reading.
    }
  }

  Future<_Ended> _read(
    http.StreamedResponse response,
    Completer<void> abort,
  ) async {
    _set(EventStreamStatus.live);
    final done = Completer<_Ended>();
    void finish(_Ended ended) {
      if (!done.isCompleted) done.complete(ended);
    }

    Timer? idle;
    void armIdle() {
      idle?.cancel();
      idle = _timer(_timing.idleTimeout, () => _abortRequest(abort));
    }

    final decoder = SseDecoder(
      onRetry: (hint) => _hint = hint,
      onComment: _healthy,
    );
    var busy = Future<void>.value();
    armIdle();
    final subscription = decoder
        .bind(
          response.stream.map((chunk) {
            armIdle();
            return chunk;
          }),
        )
        .listen(null, cancelOnError: true);
    subscription
      ..onData((event) {
        subscription.pause();
        idle?.cancel();
        busy = _deliver(event).then((ended) {
          if (ended != null) {
            finish(ended);
          } else if (!done.isCompleted) {
            armIdle();
            subscription.resume();
          }
        });
      })
      ..onError((Object error, StackTrace stack) {
        if (!_over() && !abort.isCompleted) _onError?.call(error, stack);
        finish(_Ended.dropped);
      })
      ..onDone(() => finish(_Ended.dropped));
    unawaited(abort.future.then((_) => finish(_Ended.dropped)));
    final ended = await done.future;
    idle?.cancel();
    _abortRequest(abort);
    await subscription.cancel().catchError((Object _) {});
    await busy;
    return ended;
  }

  /// Runs one event's handler; null to carry on, otherwise how the connection ends.
  Future<_Ended?> _deliver(SseEvent event) async {
    if (_over()) return _Ended.dropped;
    if (event.event == 'reauth') return _Ended.reauth;
    _healthy();
    try {
      await _handle(event);
    } on Object catch (error, stack) {
      if (!_over()) _onError?.call(error, stack);
      return _Ended.dropped;
    }
    if (_over()) return _Ended.dropped;
    if (event.id != null) _lastEventId = event.id;
    return null;
  }

  Future<void> _handle(SseEvent event) async {
    switch (event.event) {
      case 'state':
        final changed = _ourCollections(event.data);
        if (changed == null) return _onReset('malformed-state');
        for (final MapEntry(:key, :value) in changed.entries) {
          if (_over()) return;
          await _onStateChange(key, value);
        }
      case 'reset':
        await _onReset(_resetReason(event.data));
    }
  }

  Map<String, String>? _ourCollections(String data) {
    try {
      final body = jsonDecode(data);
      if (body is! Map<String, Object?> || body['@type'] != 'StateChange') {
        return null;
      }
      final changed = body['changed'];
      if (changed is! Map<String, Object?>) return null;
      final ours = <String, String>{};
      for (final MapEntry(:key, :value) in changed.entries) {
        if (!_isOurHousehold(key)) continue;
        if (value is! Map<String, Object?>) return null;
        for (final MapEntry(key: collection, value: state) in value.entries) {
          if (state is! String) return null;
          ours[collection] = state;
        }
      }
      return ours;
    } on FormatException {
      return null;
    }
  }

  bool _isOurHousehold(String key) {
    final household = _scope.household;
    return key == household || household.endsWith(':$key');
  }

  static String _resetReason(String data) {
    try {
      final body = jsonDecode(data);
      if (body is Map<String, Object?> && body['reason'] is String) {
        return body['reason']! as String;
      }
    } on FormatException {
      // Falls through: a reset without a readable reason still resyncs.
    }
    return 'unknown';
  }
}

enum _Ended { dropped, reauth, refreshAndRetry, rateLimited, terminal }
