/// The server and account a backup ledger belongs to (mobile-apps D6).
///
/// One ledger database exists per scope; the caller picks where the file lives
/// (inside the account's own folder), so two accounts never share a database.
final class AccountScope {
  /// A scope for [account] on [server].
  const AccountScope({required this.server, required this.account});

  /// The server the account signed in to, as the app stores it.
  final String server;

  /// The account's id on that server.
  final String account;

  @override
  bool operator ==(Object other) =>
      other is AccountScope &&
      other.server == server &&
      other.account == account;

  @override
  int get hashCode => Object.hash(server, account);

  @override
  String toString() => 'AccountScope($server, $account)';
}
