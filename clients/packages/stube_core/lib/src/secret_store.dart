/// Where the app keeps secrets that must survive a restart.
library;

/// The prefix of every key an account's refresh token lives under.
const refreshTokenKeyPrefix = 'stube.refresh.';

/// The secret key an account's refresh token lives under.
String refreshTokenKey(String accountKey) =>
    '$refreshTokenKeyPrefix$accountKey';

/// The platform keystore: the only place a refresh token may live.
///
/// The implementation must be device-only (iOS
/// `kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly`, so background work can
/// read it while the phone is locked after the first unlock) and excluded from
/// device backups. Access tokens never go here; they live in memory.
abstract interface class SecretStore {
  /// The stored value for [key], or null when it is not there.
  Future<String?> read(String key);

  /// Stores [value] under [key]; the write is durable when the future
  /// completes, because the token it holds is spent by the next request.
  Future<void> write(String key, String value);

  /// Removes [key]; removing a missing key is not an error.
  Future<void> delete(String key);
}

/// A [SecretStore] that can list its keys, so a refresh token whose account
/// record is gone can be found and deleted.
abstract interface class ListableSecretStore implements SecretStore {
  /// Every key in the store, whoever wrote it.
  Future<List<String>> keys();
}
