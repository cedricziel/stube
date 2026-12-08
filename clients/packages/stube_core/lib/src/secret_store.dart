/// Where the app keeps secrets that must survive a restart.
library;

/// The secret key an account's refresh token lives under.
String refreshTokenKey(String accountKey) => 'stube.refresh.$accountKey';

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
