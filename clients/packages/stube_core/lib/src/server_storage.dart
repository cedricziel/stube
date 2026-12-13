import 'dart:convert';
import 'dart:io';

import 'atomic_file.dart';
import 'server.dart';

/// Where the server registry keeps the servers the person added.
///
/// The apps back this with their own storage; tests use
/// [InMemoryServerStorage].
abstract interface class ServerStorage {
  /// Reads the persisted servers, in the order they were added.
  ///
  /// Implementations restore each entry with [Server.tryFromJson] and drop the
  /// ones it cannot parse, so one corrupt record never fails the read.
  Future<List<Server>> load();

  /// Replaces the persisted servers with [servers].
  Future<void> save(List<Server> servers);
}

/// A [ServerStorage] that keeps servers for the lifetime of the process.
class InMemoryServerStorage implements ServerStorage {
  /// Creates storage that starts with [initial].
  InMemoryServerStorage([List<Server> initial = const []])
    : _servers = List.of(initial);

  List<Server> _servers;

  @override
  Future<List<Server>> load() async => List.of(_servers);

  @override
  Future<void> save(List<Server> servers) async => _servers = List.of(servers);
}

/// A [ServerStorage] that keeps the servers in one JSON file.
///
/// Every save replaces the file atomically, so a crash mid-write leaves the
/// previous list. A file that is missing or cannot be parsed reads as empty:
/// the servers hold nothing the person cannot add again.
class FileServerStorage implements ServerStorage {
  /// Creates storage in [file]; its folder is created on the first save.
  FileServerStorage(this.file);

  /// The file the servers are kept in.
  final File file;

  @override
  Future<List<Server>> load() async {
    final Object? decoded;
    try {
      decoded = jsonDecode(await file.readAsString());
    } on FileSystemException {
      return [];
    } on FormatException {
      return [];
    }
    final entries = decoded is Map<String, dynamic> ? decoded['servers'] : null;
    if (entries is! List<Object?>) {
      return [];
    }
    return [for (final entry in entries) ?Server.tryFromJson(entry)];
  }

  @override
  Future<void> save(List<Server> servers) => writeFileAtomically(
    file,
    jsonEncode({
      'servers': [for (final s in servers) s.toJson()],
    }),
  );
}
