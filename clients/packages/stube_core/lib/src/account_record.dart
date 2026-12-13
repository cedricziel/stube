import 'dart:convert';
import 'dart:io';

import 'atomic_file.dart';
import 'oauth_client.dart';

/// The key one account on one server is stored under: its refresh token in the
/// [SecretStore], its lock file, its in-memory session.
///
/// The key carries the server and the account, so the same person on two
/// servers, or two people on one server, never share a secret or a lock.
String accountKeyFor(Uri server, String accountId) => base64Url
    .encode(utf8.encode('$server\u0000$accountId'))
    .replaceAll('=', '');

/// What the app remembers about a signed-in account besides its refresh token.
///
/// Holds no token of any kind: the refresh token lives in the keystore and the
/// access token in memory, so this record is safe in an ordinary file.
class AccountRecord {
  /// Creates a record.
  const AccountRecord({
    required this.server,
    required this.accountId,
    this.household,
    this.name,
    this.email,
  });

  /// Records [account], who signed in to [server].
  factory AccountRecord.fromSignedIn(Uri server, SignedInAccount account) =>
      AccountRecord(
        server: server,
        accountId: account.subject,
        household: account.household,
        name: account.name,
        email: account.email,
      );

  /// Restores a persisted record.
  factory AccountRecord.fromJson(Map<String, dynamic> json) => AccountRecord(
    server: Uri.parse(json['server']! as String),
    accountId: json['account_id']! as String,
    household: json['household'] as String?,
    name: json['name'] as String?,
    email: json['email'] as String?,
  );

  /// Restores one persisted entry, or null when it cannot be parsed.
  static AccountRecord? tryFromJson(Object? json) {
    if (json is! Map<String, dynamic>) {
      return null;
    }
    try {
      return AccountRecord.fromJson(json);
    } on Object {
      return null;
    }
  }

  /// The server the account signed in to.
  final Uri server;

  /// The account's global ID.
  final String accountId;

  /// The household the account was last bound to, when known.
  final String? household;

  /// The display name, when the `profile` scope was granted.
  final String? name;

  /// The email address, when the `email` scope was granted.
  final String? email;

  /// The key this account's secret and lock are stored under.
  String get accountKey => accountKeyFor(server, accountId);

  /// The persisted form of this record.
  Map<String, dynamic> toJson() => {
    'server': server.toString(),
    'account_id': accountId,
    if (household != null) 'household': household,
    if (name != null) 'name': name,
    if (email != null) 'email': email,
  };

  @override
  String toString() => 'AccountRecord($server, $accountId, $household)';
}

/// The accounts the person signed in, kept in one JSON file.
///
/// Every write replaces the file atomically. An upsert or removal reads the
/// file first, so two isolates changing it at the same moment can lose one
/// change; sign-in and sign-out are person-driven and rare.
class FileAccountStorage {
  /// Creates storage in [file]; its folder is created on the first write.
  FileAccountStorage(this.file);

  /// The file the records are kept in.
  final File file;

  /// The stored accounts, oldest first; unparseable entries are dropped.
  Future<List<AccountRecord>> load() async {
    final Object? decoded;
    try {
      decoded = jsonDecode(await file.readAsString());
    } on FileSystemException {
      return [];
    } on FormatException {
      return [];
    }
    final entries = decoded is Map<String, dynamic>
        ? decoded['accounts']
        : null;
    if (entries is! List<Object?>) {
      return [];
    }
    return [for (final entry in entries) ?AccountRecord.tryFromJson(entry)];
  }

  /// Stores [record], replacing the one with the same account key.
  Future<void> upsert(AccountRecord record) async {
    final records = await load();
    final index = records.indexWhere((r) => r.accountKey == record.accountKey);
    if (index < 0) {
      records.add(record);
    } else {
      records[index] = record;
    }
    await _save(records);
  }

  /// Forgets the account stored under [accountKey].
  Future<void> remove(String accountKey) async {
    final records = await load()
      ..removeWhere((r) => r.accountKey == accountKey);
    await _save(records);
  }

  Future<void> _save(List<AccountRecord> records) => writeFileAtomically(
    file,
    jsonEncode({
      'accounts': [for (final r in records) r.toJson()],
    }),
  );
}
