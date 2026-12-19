/// Completed uploads a host hands to a module (web contract 1.3.0,
/// `Intent.uploads`; mobile-apps amendment A17).
library;

/// How long a claim must still last when the module takes it, so that the
/// module has time to use it. A claim that lapses sooner is stale.
const Duration uploadClaimMargin = Duration(seconds: 30);

/// One file Hub uploaded: what a module needs to claim it, and nothing of the
/// phone (no upload id, path, address or byte).
final class UploadClaim {
  /// A claim on the content with [blake3] that lapses at [claimExpiresAt].
  const UploadClaim({
    required this.name,
    required this.type,
    required this.blake3,
    required this.size,
    required this.claimExpiresAt,
  });

  /// The file's name to show; no separator or control character.
  final String name;

  /// The media type, such as `application/pdf`.
  final String type;

  /// The BLAKE3 of the bytes, 64 lowercase hexadecimal characters.
  final String blake3;

  /// The size in bytes.
  final int size;

  /// When the account's claim lapses.
  final DateTime claimExpiresAt;

  /// The JSON of `UploadClaim` in `@stube/sdk`: exactly five fields, the time as
  /// an ISO 8601 UTC instant.
  Map<String, Object?> toJson() => {
    'name': name,
    'type': type,
    'blake3': blake3,
    'size': size,
    'claimExpiresAt': claimExpiresAt.toUtc().toIso8601String(),
  };

  @override
  String toString() => 'UploadClaim(size: $size)';
}

/// The finished uploads of one share, meant for one module route in one
/// household and account.
///
/// A host delivers them at most once, to the page it mounts at [path], and only
/// when the web session is the one for [accountId] and [householdId].
final class UploadsHandoff {
  /// A hand-off of [claims] to [moduleId] at its route [path].
  const UploadsHandoff({
    required this.accountId,
    required this.householdId,
    required this.moduleId,
    required this.path,
    required this.claims,
  });

  /// The account's global ID that uploaded the files.
  final String accountId;

  /// The household's global ID the uploads belong to.
  final String householdId;

  /// The module that takes the share, such as `files`.
  final String moduleId;

  /// The module-relative route for it, such as `/save`.
  final String path;

  /// The claims, in the order they were shared.
  final List<UploadClaim> claims;

  @override
  String toString() => 'UploadsHandoff($moduleId, ${claims.length})';
}

/// Why a host did not hand the claims over.
enum UploadsRefusal {
  /// No claims are waiting for this page: another page, account, household,
  /// module or route, an unsupported bundle, or claims already taken.
  denied,

  /// A claim lapsed, or lapses too soon to be used.
  stale,
}

/// An [UploadsRefusal] as an exception.
final class UploadsRefused implements Exception {
  /// Creates the refusal.
  const UploadsRefused(this.refusal);

  /// Why nothing was handed over.
  final UploadsRefusal refusal;

  @override
  String toString() => 'UploadsRefused(${refusal.name})';
}
