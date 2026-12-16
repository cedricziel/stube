import 'dart:async';

import 'discovery_fetch.dart';
import 'server.dart';
import 'server_registry.dart';

/// What starts a discovery round.
enum DiscoveryTrigger {
  /// The app started with an account restored.
  launch,

  /// The app returned to the foreground.
  foreground,

  /// Another account became active.
  accountChange,

  /// A server switch was confirmed and an account of the new server is bound.
  confirmedSwitch,

  /// The session was replaced or reauthenticated.
  sessionReplacement,

  /// The person asked to retry.
  manualRetry,
}

/// Why the coordinator was unbound.
enum DiscoveryUnbind {
  /// The account signed out.
  signOut,

  /// A server switch was confirmed; nothing is bound until the new identity is.
  confirmedSwitch,
}

/// Where the coordinator is: `idle` exactly when no identity is bound.
enum DiscoveryStatus {
  /// No identity is bound.
  idle,

  /// A request is in flight.
  pending,

  /// The latest round of this generation succeeded.
  succeeded,

  /// The latest round of this generation failed.
  failed,
}

/// What the app may do with one capability.
enum CapabilityKind {
  /// This generation's own round found the member.
  supported,

  /// This generation's own round did not find the member.
  unsupported,

  /// Nothing is established: idle or pending.
  unknown,

  /// This generation's latest round failed.
  failed,
}

/// Why a caller's round no longer applies.
enum DiscoveryDiscard {
  /// A later foreground started a new request after the window.
  superseded,

  /// Another identity was bound.
  identityChanged,

  /// Sign-out or a confirmed switch unbound the coordinator.
  unbound,

  /// The stored server is missing or no longer matches.
  storedServerChanged,
}

/// The server and account a round belongs to; the origin is normalized as the registry does.
final class DiscoveryIdentity {
  /// Creates an identity; [accountKey] names the signed-in account.
  DiscoveryIdentity({required Uri origin, required this.accountKey})
    : origin = ServerRegistry.normalizedOrigin(origin);

  /// The normalized origin of the stored server.
  final Uri origin;

  /// The account the app is signed in as on [origin].
  final String accountKey;

  @override
  bool operator ==(Object other) =>
      other is DiscoveryIdentity &&
      other.origin == origin &&
      other.accountKey == accountKey;

  @override
  int get hashCode => Object.hash(origin, accountKey);
}

/// The identity and generation whose own round succeeded.
final class DiscoveryConfirmation {
  /// Creates a confirmation.
  const DiscoveryConfirmation(this.identity, this.generation);

  /// Who was confirmed.
  final DiscoveryIdentity identity;

  /// The generation of the confirming round.
  final int generation;
}

/// One capability as the app may use it.
final class CapabilityAvailability {
  const CapabilityAvailability._(this.kind, this.lastKnown, this.member);

  /// What the current generation established.
  final CapabilityKind kind;

  /// The last applied success for this origin and account: supported, unsupported or unknown.
  final CapabilityKind lastKnown;

  /// The capability's JSON object, when supported or last known supported. Never walk it deeply.
  final Map<String, Object?>? member;

  /// Show the capability: supported now, or failed or pending and supported before.
  bool get offered =>
      kind == CapabilityKind.supported ||
      (kind != CapabilityKind.unsupported &&
          lastKnown == CapabilityKind.supported);

  /// Send a request that depends on the capability: only when this generation confirmed it.
  bool get confirmed => kind == CapabilityKind.supported;
}

/// What the latest round of the current generation established.
final class DiscoverySnapshot {
  /// Creates a snapshot; the coordinator is its producer, apps construct one only in tests.
  ///
  /// [capabilities] and [lastKnown] are copied into unmodifiable deep copies, so the snapshot
  /// never aliases the caller's maps.
  DiscoverySnapshot({
    this.identity,
    this.generation = 0,
    this.status = DiscoveryStatus.idle,
    this.failure,
    this.retryAt,
    this.confirmation,
    Map<String, Map<String, Object?>>? capabilities,
    Map<String, Map<String, Object?>>? lastKnown,
  }) : capabilities = _copy(capabilities),
       lastKnown = _copy(lastKnown);

  /// For the coordinator, whose maps are already deep copies made by the fetch.
  const DiscoverySnapshot._trusted({
    required this.identity,
    required this.generation,
    required this.status,
    required this.failure,
    required this.retryAt,
    required this.confirmation,
    required this.capabilities,
    required this.lastKnown,
  });

  static Map<String, Map<String, Object?>>? _copy(
    Map<String, Map<String, Object?>>? source,
  ) => source == null ? null : ServerRegistry.frozenCapabilities(source);

  /// The bound identity, or null when idle.
  final DiscoveryIdentity? identity;

  /// Opaque and increasing; issued by the coordinator on every bind.
  final int generation;

  /// Where the coordinator is.
  final DiscoveryStatus status;

  /// Why the latest round failed, while [status] is `failed`.
  final DiscoveryFailureReason? failure;

  /// The Retry-After time of a rate-limited round, if any.
  final DateTime? retryAt;

  /// Non-null only while [status] is `succeeded`.
  final DiscoveryConfirmation? confirmation;

  /// The members the succeeded round found, by name; null otherwise. Read through [capability].
  final Map<String, Map<String, Object?>>? capabilities;

  /// The members of the last applied success for this origin and account, if any. Read through
  /// [capability].
  final Map<String, Map<String, Object?>>? lastKnown;

  /// The availability of the capability member [name].
  CapabilityAvailability capability(String name) {
    final known = lastKnown;
    final previous = known == null
        ? CapabilityKind.unknown
        : known.containsKey(name)
        ? CapabilityKind.supported
        : CapabilityKind.unsupported;
    final kind = switch (status) {
      DiscoveryStatus.succeeded =>
        (capabilities ?? const {}).containsKey(name)
            ? CapabilityKind.supported
            : CapabilityKind.unsupported,
      DiscoveryStatus.failed => CapabilityKind.failed,
      _ => CapabilityKind.unknown,
    };
    final member = kind == CapabilityKind.supported
        ? capabilities![name]
        : previous == CapabilityKind.supported
        ? known![name]
        : null;
    return CapabilityAvailability._(kind, previous, member);
  }
}

/// How a caller got a round it did not send itself.
enum DiscoveryShared {
  /// It joined a request already in flight.
  joined,

  /// It took a finished round of the current generation.
  reused,
}

/// What one trigger did. Act only when [confirms].
final class DiscoveryResult {
  /// Creates a result of [snapshot] for [generation]. A held result is neither discarded nor
  /// shared.
  const DiscoveryResult(
    this.snapshot,
    this.generation, {
    this.discardReason,
    this.shared,
    this.heldUntil,
  }) : assert(
         heldUntil == null || (discardReason == null && shared == null),
         'a held result is neither discarded nor shared',
       );

  /// The coordinator's snapshot when the result was made.
  final DiscoverySnapshot snapshot;

  /// The generation the trigger ran in.
  final int generation;

  /// Set when the round no longer applies; such a result carries no outcome.
  final DiscoveryDiscard? discardReason;

  /// Set when this caller got another trigger's round: joined or reused.
  final DiscoveryShared? shared;

  /// The Retry-After deadline that stopped this trigger; null when nothing held it.
  final DateTime? heldUntil;

  /// The round no longer applies.
  bool get discarded => discardReason != null;

  /// A Retry-After hold stopped the trigger: nothing was sent and nothing is confirmed.
  bool get held => heldUntil != null;

  /// True only for a same-generation success: own, joined or reused. Never when held,
  /// discarded, failed or pending, whatever the snapshot shows.
  bool get confirms =>
      !discarded &&
      !held &&
      snapshot.status == DiscoveryStatus.succeeded &&
      snapshot.generation == generation &&
      snapshot.confirmation?.generation == generation;
}

class _Round {
  _Round(this.id, this.generation, this.key, this.sentAt);

  final int id;
  final int generation;
  final Uri key;
  final DateTime sentAt;
  final sender = Completer<DiscoveryResult>();
  final joiners = <Completer<DiscoveryResult>>[];
  final abandonedSignal = Completer<void>();
  var abandoned = false;
  var inflight = true;
  DiscoveryFailureReason? failure;
  var succeeded = false;
}

/// Keeps the active server's discovery capabilities current, bound to one identity.
///
/// Only the coordinator issues and compares the generation. A reply applies only to the identity,
/// generation and request that started it.
final class DiscoveryAvailability {
  /// A foreground within this long of the latest round's send joins or reuses it.
  static const coalesceWindow = Duration(seconds: 2);

  /// Creates a coordinator over [registry]; [storedLookup] and [clock] exist for tests.
  DiscoveryAvailability({
    required ServerRegistry registry,
    DateTime Function()? clock,
    Server? Function(Uri key)? storedLookup,
  }) : _registry = registry,
       _clock = clock ?? DateTime.now,
       _lookup =
           storedLookup ??
           ((key) => registry.servers
               .where((s) => ServerRegistry.normalizedOrigin(s.origin) == key)
               .firstOrNull);

  final ServerRegistry _registry;
  final DateTime Function() _clock;
  final Server? Function(Uri key) _lookup;
  final _events = StreamController<DiscoverySnapshot>.broadcast();
  final _lastKnown = <(Uri, String), Map<String, Map<String, Object?>>>{};

  /// Retry-After deadline per normalized origin, kept in memory across accounts and generations.
  final _holds = <Uri, DateTime>{};
  DiscoveryIdentity? _identity;
  var _generation = 0;
  var _requestIds = 0;
  _Round? _round;
  var _status = DiscoveryStatus.idle;
  DiscoveryFailureReason? _failure;
  DateTime? _retryAt;
  DiscoveryConfirmation? _confirmation;
  Map<String, Map<String, Object?>>? _capabilities;
  late DiscoverySnapshot _snapshot = _build();

  /// The latest snapshot.
  DiscoverySnapshot get snapshot => _snapshot;

  /// One event per call that changes the snapshot.
  Stream<DiscoverySnapshot> get snapshots => _events.stream;

  DiscoverySnapshot _build() {
    final id = _identity;
    return DiscoverySnapshot._trusted(
      identity: id,
      generation: _generation,
      status: _status,
      failure: _failure,
      retryAt: _retryAt,
      confirmation: _confirmation,
      capabilities: _capabilities,
      lastKnown: id == null ? null : _lastKnown[(id.origin, id.accountKey)],
    );
  }

  void _publish() {
    _snapshot = _build();
    _events.add(_snapshot);
  }

  /// Binds [identity] and starts a new generation with its own round, abandoning the old one.
  ///
  /// Throws [ArgumentError] for an empty account key or a trigger that is not an identity trigger.
  Future<DiscoveryResult> bind(
    DiscoveryIdentity identity, {
    required DiscoveryTrigger trigger,
  }) {
    if (identity.accountKey.isEmpty) {
      throw ArgumentError.value(identity, 'identity', 'empty account key');
    }
    if (trigger == DiscoveryTrigger.foreground ||
        trigger == DiscoveryTrigger.manualRetry) {
      throw ArgumentError.value(trigger, 'trigger', 'not an identity trigger');
    }
    final old = _detach();
    _generation++;
    _identity = identity;
    _clearOutcome();
    if (!_stored(identity.origin)) {
      return _unbound(old, DiscoveryDiscard.identityChanged);
    }
    final hold = _holdAhead(identity.origin);
    if (hold != null) {
      return _heldBind(old, hold);
    }
    return _send(old, DiscoveryDiscard.identityChanged);
  }

  /// Runs a round for a foreground or a manual retry of the bound identity (rows 1 to 7).
  Future<DiscoveryResult> refresh(DiscoveryTrigger trigger) {
    if (trigger != DiscoveryTrigger.foreground &&
        trigger != DiscoveryTrigger.manualRetry) {
      throw ArgumentError.value(trigger, 'trigger', 'not a refresh trigger');
    }
    if (_identity == null) {
      return Future.value(_result(DiscoveryDiscard.unbound));
    }
    final round = _round;
    final foreground = trigger == DiscoveryTrigger.foreground;
    final inWindow =
        round != null && _clock().difference(round.sentAt) <= coalesceWindow;
    if (round != null && round.inflight && (!foreground || inWindow)) {
      return _join(round);
    }
    if (!_stored(_identity!.origin)) {
      return _unbound(_detach(), DiscoveryDiscard.storedServerChanged);
    }
    final hold = _holdAhead(_identity!.origin);
    if (hold != null) {
      return round != null && round.inflight
          ? _join(round)
          : Future.value(_result(null, hold));
    }
    if (foreground &&
        inWindow &&
        !round.inflight &&
        (round.succeeded ||
            round.failure != DiscoveryFailureReason.rateLimited)) {
      return Future.value(
        DiscoveryResult(
          _snapshot,
          _snapshot.generation,
          shared: DiscoveryShared.reused,
        ),
      );
    }
    return _send(_detach(), DiscoveryDiscard.superseded);
  }

  /// Row 2: takes part in the round already in flight; its own terminal result, flagged joined.
  Future<DiscoveryResult> _join(_Round round) {
    final joiner = Completer<DiscoveryResult>();
    round.joiners.add(joiner);
    return joiner.future;
  }

  /// Unbinds on sign-out or a confirmed switch: idle, nothing offered or sent, the in-flight
  /// reply discarded. Only the next [bind] starts a round. A no-op while unbound.
  void unbind({required DiscoveryUnbind reason}) {
    if (_identity == null) {
      return;
    }
    final old = _detach();
    _toIdle();
    _publish();
    _discard(old, DiscoveryDiscard.unbound);
  }

  /// Drops the last known values of [accountKey]; call on sign-out.
  void forgetAccount(String accountKey) =>
      _lastKnown.removeWhere((key, _) => key.$2 == accountKey);

  bool _stored(Uri key) {
    final server = _lookup(key);
    return server != null &&
        ServerRegistry.normalizedOrigin(server.origin) == key;
  }

  void _clearOutcome() {
    _failure = null;
    _retryAt = null;
    _confirmation = null;
    _capabilities = null;
  }

  DiscoveryResult _result([DiscoveryDiscard? discard, DateTime? heldUntil]) =>
      DiscoveryResult(
        _snapshot,
        _snapshot.generation,
        discardReason: discard,
        heldUntil: heldUntil,
      );

  /// Row 3: this origin's Retry-After deadline, if it is still ahead; one reached counts as past.
  DateTime? _holdAhead(Uri key) {
    final deadline = _holds[key];
    return deadline != null && deadline.isAfter(_clock()) ? deadline : null;
  }

  /// Row 3 for a bind: bound, `failed(rateLimited, hold)`, no confirmation, nothing sent.
  Future<DiscoveryResult> _heldBind(_Round? old, DateTime hold) {
    _status = DiscoveryStatus.failed;
    _failure = DiscoveryFailureReason.rateLimited;
    _retryAt = hold;
    _publish();
    _discard(old, DiscoveryDiscard.identityChanged);
    return Future.value(_result(null, hold));
  }

  /// Abandons the round in flight in this turn; its callers complete when [_discard] runs, each
  /// stamped with its own round's generation, never the current one.
  _Round? _detach() {
    final round = _round;
    _round = null;
    if (round == null || !round.inflight) {
      return null;
    }
    round.abandoned = true;
    round.abandonedSignal.complete();
    return round;
  }

  void _discard(_Round? round, DiscoveryDiscard reason) {
    if (round == null) {
      return;
    }
    for (final caller in [round.sender, ...round.joiners]) {
      if (!caller.isCompleted) {
        caller.complete(
          DiscoveryResult(_snapshot, round.generation, discardReason: reason),
        );
      }
    }
  }

  /// Row 6: nothing stored to fetch, so end idle and unbound without a request.
  Future<DiscoveryResult> _unbound(_Round? old, DiscoveryDiscard oldReason) {
    _toIdle();
    _publish();
    _discard(old, oldReason);
    return Future.value(_result(DiscoveryDiscard.storedServerChanged));
  }

  void _toIdle() {
    _identity = null;
    _status = DiscoveryStatus.idle;
    _clearOutcome();
  }

  /// Row 7: registers the round before any await, then fetches.
  Future<DiscoveryResult> _send(_Round? old, DiscoveryDiscard oldReason) {
    final identity = _identity!;
    final round = _Round(++_requestIds, _generation, identity.origin, _clock());
    _round = round;
    _status = DiscoveryStatus.pending;
    _clearOutcome();
    _publish();
    _discard(old, oldReason);
    unawaited(_run(round));
    return round.sender.future;
  }

  bool _isCurrent(_Round round) =>
      round.inflight &&
      !round.abandoned &&
      identical(_round, round) &&
      round.generation == _generation;

  Future<void> _run(_Round round) async {
    DiscoveryFetch result;
    try {
      result = await _registry.fetchDiscovery(
        round.key,
        isCurrent: () => _isCurrent(round),
        storedNow: () => _lookup(round.key),
        abandoned: round.abandonedSignal.future,
      );
    } on Object {
      result = const DiscoveryFetchFailed(DiscoveryFailureReason.unreachable);
    }
    final retryAt = switch (result) {
      DiscoveryFetchFailed(:final retryAt) => retryAt,
      DiscoveryFetchSuperseded(:final retryAt) => retryAt,
      DiscoveryFetched() => null,
    };
    final kept = _holds[round.key];
    if (retryAt != null && (kept == null || retryAt.isAfter(kept))) {
      _holds[round.key] = retryAt;
    }
    if (!_isCurrent(round)) {
      return;
    }
    round.inflight = false;
    switch (result) {
      case DiscoveryFetched(:final capabilities):
        final id = _identity!;
        _capabilities = capabilities;
        _lastKnown[(id.origin, id.accountKey)] = capabilities;
        _status = DiscoveryStatus.succeeded;
        _confirmation = DiscoveryConfirmation(id, round.generation);
        round.succeeded = true;
      case DiscoveryFetchFailed(
        reason: DiscoveryFailureReason.storedServerChanged,
      ):
        _toIdle();
        _round = null;
        _publish();
        _discard(round, DiscoveryDiscard.storedServerChanged);
        return;
      case DiscoveryFetchFailed(:final reason, :final retryAt):
        _status = DiscoveryStatus.failed;
        _failure = reason;
        _retryAt = _holdAhead(round.key) ?? retryAt;
        round.failure = reason;
      case DiscoveryFetchSuperseded():
        _status = DiscoveryStatus.failed;
        _failure = DiscoveryFailureReason.unreachable;
        round.failure = DiscoveryFailureReason.unreachable;
    }
    _publish();
    round.sender.complete(_result());
    for (final joiner in round.joiners) {
      joiner.complete(
        DiscoveryResult(
          _snapshot,
          round.generation,
          shared: DiscoveryShared.joined,
        ),
      );
    }
  }
}
