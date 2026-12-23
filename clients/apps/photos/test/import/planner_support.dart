import 'dart:async';

import 'package:photos/import/import_planner.dart';
import 'package:photos/import/import_queue.dart';
import 'package:photos/import/remote_access.dart';
import 'package:stube_core/hashing.dart';

/// The BLAKE3 of [bytes], the way the server names content.
String blake3Of(List<int> bytes) =>
    (Blake3Hasher()..update(bytes)).finalizeHex();

/// A synthetic file: [length] bytes that differ per [seed].
List<int> bytesOf(int seed, {int length = 64}) => [
  for (var i = 0; i < length; i++) (seed * 31 + i * 7) & 0xff,
];

/// Stands in for the Stube server: the library lookup and the blob check, with
/// a record of every request it received. It holds no bytes and sends none.
final class FakeServer implements LibraryLookup, BlobPresence {
  /// Assets the caller's library holds, by hash. Trashed and hidden assets are
  /// not here, as the real lookup leaves them out.
  final Map<String, String> library = {};

  /// Content the household stores and the caller may claim, whether or not an
  /// asset in the library shows it.
  final Set<String> blobs = {};

  /// Answers 403 to the lookup.
  bool lookupForbidden = false;

  /// The lookup fails as a server that cannot be reached does.
  bool lookupDown = false;

  /// When set, the lookup throws it (a rate limit, say).
  Object? lookupError;

  /// Runs at every lookup, before it answers (it may throw).
  void Function()? onLookup;

  /// Answers 403 to the blob check.
  bool checkForbidden = false;

  /// The hashes of every lookup request, in order.
  final List<List<String>> lookups = [];

  /// The hashes of every blob check request, in order.
  final List<List<String>> checks = [];

  /// When set, the answer waits until it completes (the request is recorded
  /// first, so a test can tell it is in flight).
  Completer<void>? lookupGate;
  Completer<void>? checkGate;

  @override
  Future<Map<String, String>> lookup(List<String> blake3) async {
    lookups.add(List.of(blake3));
    onLookup?.call();
    await lookupGate?.future;
    if (lookupDown) throw const RemoteFailure();
    if (lookupError case final error?) throw error;
    if (lookupForbidden) throw const RemoteAccessDenied();
    return {for (final h in blake3) h: ?library[h]};
  }

  @override
  Future<Set<String>> present(List<String> blake3) async {
    checks.add(List.of(blake3));
    await checkGate?.future;
    if (checkForbidden) throw const RemoteAccessDenied();
    return blake3.where(blobs.contains).toSet();
  }
}

/// Staged files by staged name, read in pieces of [pieceSize] bytes. It records
/// every read so a test can say how far the hashing got.
final class FakeSource implements StagedSource {
  FakeSource({this.pieceSize = 16});

  /// Bytes per read.
  final int pieceSize;

  /// The staged files by [ImportItemRow.stagedName].
  final Map<String, List<int>> files = {};

  /// Called after every read with the running read count (all files).
  void Function(int reads)? onRead;

  /// Read number (1-based, counted over all files) to a gate that read waits for.
  final Map<int, Completer<void>> gates = {};

  /// Called when a read reports the end of a file.
  void Function()? onEof;

  /// Called when a reader is closed.
  void Function()? onClose;

  /// Staged names in the order they were opened.
  final List<String> opened = [];

  /// Reads that returned bytes.
  int reads = 0;

  /// Readers closed.
  int closed = 0;

  @override
  Future<PieceReader> open(ImportItemRow item) async {
    opened.add(item.stagedName);
    return _Reader(this, files[item.stagedName]!);
  }
}

final class _Reader implements PieceReader {
  _Reader(this._source, this._bytes);

  final FakeSource _source;
  final List<int> _bytes;
  int _offset = 0;

  @override
  Future<List<int>?> read() async {
    if (_offset >= _bytes.length) {
      _source.onEof?.call();
      return null;
    }
    await _source.gates[_source.reads + 1]?.future;
    final end = (_offset + _source.pieceSize).clamp(0, _bytes.length);
    final piece = _bytes.sublist(_offset, end);
    _offset = end;
    _source.reads++;
    _source.onRead?.call(_source.reads);
    return piece;
  }

  @override
  Future<void> close() async {
    _source.closed++;
    _source.onClose?.call();
  }
}

/// A hasher that counts its updates.
final class CountingHasher implements Blake3Hasher {
  CountingHasher(this.counter);

  final List<int> counter;
  final Blake3Hasher _inner = Blake3Hasher();

  @override
  void update(List<int> bytes) {
    counter.add(bytes.length);
    _inner.update(bytes);
  }

  @override
  String finalizeHex() => _inner.finalizeHex();
}
