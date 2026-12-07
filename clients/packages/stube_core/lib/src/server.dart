import 'server_info.dart';

/// A Stube server the person added, with the documents the app cached for it.
class Server {
  /// Creates a [Server] from already-fetched documents.
  const Server({required this.origin, required this.info});

  /// Restores a persisted server.
  factory Server.fromJson(Map<String, dynamic> json) => Server(
    origin: Uri.parse(json['origin']! as String),
    info: ServerInfo.fromJson(json['info']! as Map<String, dynamic>),
  );

  /// The origin the app talks to: the entered origin, or `public_url` after a
  /// confirmed switch.
  final Uri origin;

  /// The discovery document served at `/.well-known/stube`.
  final ServerInfo info;

  /// The persisted form of this server.
  Map<String, dynamic> toJson() => {
    'origin': origin.toString(),
    'info': info.toJson(),
  };
}
