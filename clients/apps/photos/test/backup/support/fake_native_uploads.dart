import 'dart:io';

import 'package:http/http.dart' as http;
import 'package:photos/backup/native_uploads.dart';

/// The system's background sessions, in memory: what the platform keeps for the account, with the
/// limits it enforces. A chunk runs until a test [finish]es it; [finish] with [serverFor] sends the
/// chunk's bytes to the server the way the system would, so the next run finds them there.
final class FakeNativeUploads implements NativeUploads {
  /// An empty set of sessions whose chunk files live in [root].
  FakeNativeUploads(this.root, {this.maxChunks = 40, this.maxBytes});

  /// The chunk folder.
  final Directory root;

  /// How many chunks the account may have in the system's hands.
  final int maxChunks;

  /// How many bytes of chunk files the account may have in the system's hands, if limited.
  final int? maxBytes;

  final _chunks = <_Entry>[];
  final directoryPolicies = <NativeTransferPolicy>[];
  final submitted = <NativeChunk>[];
  final authorizations = <String>[];
  var resubmits = 0;
  var acknowledged = 0;
  var swept = 0;
  var quiesced = <String>[];
  var quiet = true;
  final purged = <String>[];
  final stopped = <(String, bool)>[];
  final retained = <List<String>>[];
  var moves = 0;

  /// The sessions the platform has made (policy codes) and not ended: [directory] and [submit]
  /// make one, a purge ends them all.
  final sessions = <String>{};

  /// [move] answers false: the chunk's file is gone.
  var moveRefuses = false;

  /// An error the channel throws from the named method, or null.
  final failing = <String, Object>{};

  /// Like [failing], only for calls about this item.
  final failingFor = <String, String>{};

  /// The folder [directory] answers when it is not [root].
  String? directoryOverride;

  /// The time a [finish] is stamped with.
  DateTime Function()? clock;

  /// Runs first in [submit]; a test holds the hand-over here.
  Future<void> Function()? beforeSubmit;

  /// Runs in [sweep]; a test turns a setting here, as a person would while a start looks.
  Future<void> Function()? onSweep;
  var lastHeaders = <String, String>{};
  var lastUrl = '';

  /// The server's transport, for [finish] to PATCH through.
  http.Client? serverFor;

  /// Chunks in the system's hands, as Dart lists them.
  List<NativeChunk> get chunks => [for (final e in _chunks) e.view];

  /// How many chunks are running.
  int get running => _chunks.where((e) => e.running).length;

  /// Forgets every chunk as a purge of the journal would, deleting the files.
  void wipe() {
    for (final e in _chunks) {
      _delete(e.file);
    }
    _chunks.clear();
  }

  /// The task of [chunk] ended with [result]; with a server, the bytes are sent first when the
  /// result is accepted.
  Future<void> finish(NativeChunk chunk, NativeChunkResult result) async {
    final entry = _chunks.firstWhere((e) => e.id == chunk.id);
    if (result is NativeAccepted && serverFor != null) {
      final bytes = File('${root.path}/${entry.file}').readAsBytesSync();
      final answer = await serverFor!.send(
        http.Request('PATCH', Uri.parse(entry.url))
          ..headers.addAll({
            for (final h in entry.headers.entries) h.key.toLowerCase(): h.value,
            'authorization': entry.token,
          })
          ..bodyBytes = bytes,
      );
      await answer.stream.drain<void>();
      if (answer.statusCode >= 300) {
        throw StateError(
          'the fake server refused the chunk: ${answer.statusCode}',
        );
      }
    }
    entry
      ..running = false
      ..result = result
      ..finishedAt = (clock ?? DateTime.now)();
  }

  /// The app never heard how [chunk] ended (it was killed first): no result, no task.
  void forgetResult(NativeChunk chunk) =>
      _chunks.firstWhere((e) => e.id == chunk.id)
        ..running = false
        ..result = null;

  void _maybeFail(String method) {
    final error = failing[method];
    if (error != null) throw error;
  }

  void _delete(String file) {
    final f = File('${root.path}/$file');
    if (f.existsSync()) f.deleteSync();
  }

  @override
  Future<String> directory(
    String accountKey,
    NativeTransferPolicy policy,
  ) async {
    _maybeFail('directory');
    directoryPolicies.add(policy);
    sessions.add(policy.code);
    return directoryOverride ?? root.path;
  }

  @override
  Future<void> submit(
    String accountKey,
    NativeTransferPolicy policy, {
    required String id,
    required String itemKey,
    required String file,
    required String url,
    required int offset,
    required int length,
    required Map<String, String> headers,
    required String authorization,
  }) async {
    await beforeSubmit?.call();
    _maybeFail('submit');
    sessions.add(policy.code);
    final held = _chunks.fold<int>(0, (sum, e) => sum + e.length);
    if ((_chunks.length >= maxChunks ||
            (maxBytes != null && held + length > maxBytes!)) &&
        !_chunks.any((e) => e.id == id)) {
      _delete(file);
      throw const NativeBusy();
    }
    final entry = _Entry(
      policy: policy,
      id: id,
      itemKey: itemKey,
      file: file,
      url: url,
      offset: offset,
      length: length,
      headers: headers,
      token: authorization,
    );
    _chunks.add(entry);
    lastHeaders = headers;
    lastUrl = url;
    authorizations.add(authorization);
    submitted.add(entry.view);
  }

  /// Runs after [list] took its snapshot: what starts here is not in the list the caller holds.
  void Function()? afterList;

  @override
  Future<List<NativeChunk>> list(String accountKey) async {
    _maybeFail('list');
    final snapshot = chunks;
    afterList?.call();
    return snapshot;
  }

  /// A task of [chunk] starts at this moment, as a scheduled run's resubmit would.
  void start(NativeChunk chunk) {
    _chunks.firstWhere((e) => e.id == chunk.id)
      ..running = true
      ..result = null;
  }

  /// Chunks whose acknowledging throws, by id.
  final failingAcknowledge = <String>{};

  @override
  Future<bool> acknowledge(NativeChunk chunk) async {
    if (failingAcknowledge.contains(chunk.id)) {
      throw StateError('acknowledge failed');
    }
    final at = _chunks.indexWhere((e) => e.id == chunk.id);
    if (at < 0) return true;
    // Like the platform: what runs now is not dropped, whatever the caller's list said.
    if (_chunks[at].running) {
      refusedAcknowledge++;
      return false;
    }
    _delete(_chunks[at].file);
    _chunks.removeAt(at);
    acknowledged++;
    return true;
  }

  /// How often an acknowledge was refused because the chunk's task runs.
  var refusedAcknowledge = 0;

  @override
  Future<bool> resubmit(NativeChunk chunk, String authorization) async {
    final entry = _chunks.where((e) => e.id == chunk.id).firstOrNull;
    if (entry == null || !File('${root.path}/${entry.file}').existsSync()) {
      return false;
    }
    entry
      ..attempt += 1
      ..running = true
      ..result = null
      ..finishedAt = null
      ..token = authorization;
    resubmits++;
    authorizations.add(authorization);
    return true;
  }

  @override
  Future<bool> quiesce(
    String accountKey,
    String itemKey, {
    Duration timeout = const Duration(seconds: 10),
  }) async {
    quiesced.add(itemKey);
    if (failingFor['quiesce'] == itemKey) throw StateError('no channel');
    if (!quiet) return false;
    for (final e in _chunks.where((e) => e.itemKey == itemKey && e.running)) {
      e
        ..running = false
        ..result = const NativeCancelled();
    }
    return true;
  }

  @override
  Future<void> sweep() async {
    _maybeFail('sweep');
    swept++;
    await onSweep?.call();
  }

  @override
  Future<void> purge(String accountKey) async {
    _maybeFail('purge');
    purged.add(accountKey);
    sessions.clear();
    wipe();
  }

  @override
  Future<void> stopAll(String accountKey, {required bool drop}) async {
    _maybeFail('stopAll');
    stopped.add((accountKey, drop));
    for (final e in _chunks.where((e) => e.running && quiet)) {
      e
        ..running = false
        ..result = const NativeCancelled();
    }
    if (drop) wipe();
  }

  @override
  Future<bool> move(
    NativeChunk chunk,
    String accountKey,
    NativeTransferPolicy policy,
  ) async {
    _maybeFail('move');
    final entry = _chunks.where((e) => e.id == chunk.id).firstOrNull;
    if (moveRefuses ||
        entry == null ||
        entry.running ||
        entry.policy == policy) {
      return false;
    }
    entry
      ..policy = policy
      ..result = null
      ..finishedAt = null;
    moves++;
    return true;
  }

  @override
  Future<void> retain(Iterable<String> accountKeys) async {
    _maybeFail('retain');
    retained.add([...accountKeys]);
  }
}

final class _Entry {
  _Entry({
    required this.policy,
    required this.id,
    required this.itemKey,
    required this.file,
    required this.url,
    required this.offset,
    required this.length,
    required this.headers,
    required this.token,
  });

  NativeTransferPolicy policy;
  final String id;
  final String itemKey;
  final String file;
  final String url;
  final int offset;
  final int length;
  final Map<String, String> headers;
  String token;
  var attempt = 0;
  var running = true;
  NativeChunkResult? result;
  DateTime? finishedAt;

  NativeChunk get view => NativeChunk(
    session: 'dev.stube.photos.upload.fake.${policy.code}',
    id: id,
    itemKey: itemKey,
    file: file,
    url: url,
    offset: offset,
    length: length,
    attempt: attempt,
    running: running,
    result: result,
    finishedAt: finishedAt,
  );
}
