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
