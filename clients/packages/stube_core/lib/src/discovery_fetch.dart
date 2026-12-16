/// What a read-only discovery fetch ([ServerRegistry.fetchDiscovery]) returns.
sealed class DiscoveryFetch {
  const DiscoveryFetch();
}

/// The fetch succeeded for the stored server.
final class DiscoveryFetched extends DiscoveryFetch {
  /// Creates a result holding the server's [capabilities].
  const DiscoveryFetched(this.capabilities);

  /// The top-level discovery members that are JSON objects and not reserved, by name: an
  /// unmodifiable deep copy.
  final Map<String, Map<String, Object?>> capabilities;
}

/// Why a fetch failed.
enum DiscoveryFailureReason {
  /// A transport error, the 15 s deadline, 408, or a 5xx other than 503.
  unreachable,

  /// 404 or 410, a body that is not JSON, over the size bound, or not a Stube document.
  notAStubeDocument,

  /// 429 or 503; [DiscoveryFetchFailed.retryAt] may carry the Retry-After time.
  rateLimited,

  /// Any other status, 401 and 403 included. The request is never resent with credentials.
  unexpectedStatus,

  /// A 3xx whose `Location` is same-origin, missing or unparsable.
  redirected,

  /// A redirect to another origin, or a `public_url` or link that no longer matches the stored
  /// server.
  serverIdentityChanged,

  /// The stored server is missing or no longer matches the key.
  storedServerChanged,
}

/// The fetch ended with [reason]; nothing was stored.
final class DiscoveryFetchFailed extends DiscoveryFetch {
  /// Creates a failure.
  const DiscoveryFetchFailed(this.reason, {this.retryAt});

  /// What went wrong.
  final DiscoveryFailureReason reason;

  /// The `Retry-After` time of a 429 or 503, capped at ten minutes; null otherwise.
  final DateTime? retryAt;
}

/// The round was abandoned or is no longer current.
///
/// The caller must not apply the round's outcome (no state, no last-known value, no
/// confirmation), with one exception: a non-null [retryAt] is still recorded under the round's
/// own origin key, so a 429 or 503 that arrives after the round was abandoned keeps its backoff.
final class DiscoveryFetchSuperseded extends DiscoveryFetch {
  /// Creates a superseded result carrying the `Retry-After` time of a 429 or 503, if any.
  const DiscoveryFetchSuperseded(this.retryAt);

  /// The `Retry-After` time read from the headers, or null.
  final DateTime? retryAt;
}
