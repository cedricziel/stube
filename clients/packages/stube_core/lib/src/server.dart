import 'openid_metadata.dart';
import 'server_info.dart';

/// A Stube server the person added, with the documents the app cached for it.
class Server {
  /// Creates a [Server] from already-fetched documents.
  const Server({
    required this.origin,
    required this.info,
    this.metadata,
    this.metadataExpiresAt,
  });

  /// Restores a persisted server.
  factory Server.fromJson(Map<String, dynamic> json) {
    final metadata = json['metadata'];
    final expiresAt = json['metadata_expires_at'];
    return Server(
      origin: Uri.parse(json['origin']! as String),
      info: ServerInfo.fromJson(json['info']! as Map<String, dynamic>),
      metadata: metadata == null
          ? null
          : OpenIdMetadata.fromJson(metadata as Map<String, dynamic>),
      metadataExpiresAt: expiresAt == null
          ? null
          : DateTime.parse(expiresAt as String),
    );
  }

  /// The origin the app talks to: the entered origin, or `public_url` after a
  /// confirmed switch.
  final Uri origin;

  /// The discovery document served at `/.well-known/stube`.
  final ServerInfo info;

  /// The OpenID configuration, when it has been fetched.
  final OpenIdMetadata? metadata;

  /// When [metadata] must be fetched again, from its `Cache-Control` lifetime.
  final DateTime? metadataExpiresAt;

  /// Whether [metadata] may still be used at [now].
  bool metadataIsFresh(DateTime now) {
    final expiresAt = metadataExpiresAt;
    return metadata != null && expiresAt != null && now.isBefore(expiresAt);
  }

  /// The persisted form of this server.
  Map<String, dynamic> toJson() => {
    'origin': origin.toString(),
    'info': info.toJson(),
    if (metadata != null) 'metadata': metadata!.toJson(),
    if (metadataExpiresAt != null)
      'metadata_expires_at': metadataExpiresAt!.toUtc().toIso8601String(),
  };
}
