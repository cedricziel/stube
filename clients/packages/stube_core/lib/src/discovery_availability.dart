import 'discovery_fetch.dart';
import 'server_registry.dart';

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
  const DiscoverySnapshot({
    this.identity,
    this.generation = 0,
    this.status = DiscoveryStatus.idle,
    this.failure,
    this.retryAt,
    this.confirmation,
    this.capabilities,
    this.lastKnown,
  });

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

/// What one trigger did. Act only when [confirms].
final class DiscoveryResult {
  /// Creates a result of [snapshot] for [generation].
  const DiscoveryResult(this.snapshot, this.generation, {this.discardReason});

  /// The coordinator's snapshot when the result was made.
  final DiscoverySnapshot snapshot;

  /// The generation the trigger ran in.
  final int generation;

  /// Set when the round no longer applies; such a result carries no outcome.
  final DiscoveryDiscard? discardReason;

  /// The round no longer applies.
  bool get discarded => discardReason != null;

  /// True only for a success of the current generation.
  bool get confirms =>
      !discarded && snapshot.status == DiscoveryStatus.succeeded;
}
