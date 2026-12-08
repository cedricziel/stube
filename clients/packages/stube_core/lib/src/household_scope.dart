import 'dart:convert';

/// The key every per-account cache and sync state is stored under.
///
/// The General app switches households and each one keeps its own data, so the
/// key carries the server, the account and the household: switching never
/// mixes two households' caches or change states.
class HouseholdScope {
  /// Creates the scope of one account in one household on one server.
  const HouseholdScope({
    required this.server,
    required this.account,
    required this.household,
  });

  /// The server the account signed in to.
  final Uri server;

  /// The account's global ID.
  final String account;

  /// The household's global ID.
  final String household;

  /// One path segment, safe on every platform and long enough not to collide.
  String get cacheKey => base64Url
      .encode(utf8.encode('$server\u0000$account\u0000$household'))
      .replaceAll('=', '');

  @override
  bool operator ==(Object other) =>
      other is HouseholdScope &&
      other.server == server &&
      other.account == account &&
      other.household == household;

  @override
  int get hashCode => Object.hash(server, account, household);

  @override
  String toString() => 'HouseholdScope($server, $account, $household)';
}
