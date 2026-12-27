import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:flutter/foundation.dart';
import 'package:http/http.dart' as http;
import 'package:stube_core/stube_core.dart';

import 'photos_library_filter.dart';

/// Keeps what the Library has shown on this phone and answers with it when the server can't be
/// reached.
///
/// Only a failed connection falls back to the saved copy. An answer from the server, a refusal
/// or an error included, is always passed on, and a month the server lists with another ETag, or
/// no longer lists, is deleted with its thumbnails.
///
/// The files are caches: one folder per month under [directory], which must be inside the
/// account's session cache, so a sign-out deletes them.
class SavedPhotosLibrary {
  /// Wraps [client] for one signed-in [session], keeping files under [directory].
  SavedPhotosLibrary({
    required this._client,
    required AccountSession session,
    required this._isCurrent,
    required Directory directory,
    this.maxThumbnailBytes = 1 << 30,
    this.patience = const Duration(seconds: 10),
  }) : _session = session,
       _base = Directory('${directory.path}/photos-library'),
       _scope = _name(
         '${session.record.signInId ?? ''} ${session.record.household ?? ''}',
       );

  final PhotosLibraryClient _client;
  final AccountSession _session;
  final bool Function() _isCurrent;
  final Directory _base;

  /// This sign-in and household: a later sign-in never reads what an incomplete sign-out left.
  final String _scope;

  late final _root = Directory('${_base.path}/$_scope');

  /// The most the saved months may use; the oldest months go first.
  final int maxThumbnailBytes;

  /// How long an unanswered month index may hold back a saved one.
  final Duration patience;

  final _offline = ValueNotifier<bool>(false);

  /// The months the server last listed, newest first, with their ETags.
  var _etags = <String, String>{};

  /// Months given up for the size limit since then; they are not saved again.
  final _evicted = <String>{};
  var _used = 0;
  final _monthOf = <String, String>{};
  Future<void> _disk = Future.value();
  var _suspended = false;
  Timer? _wait;

  /// Whether the Library shows the saved copy because the server can't be reached.
  ValueListenable<bool> get offline => _offline;

  // The month index could not be read because the server can't be reached and nothing is saved:
  // the Library shows its own failure with a Retry.
  var _indexUnreachable = false;

  // The month index could not be read because no token could be asked for (the account's lock was
  // busy): not an offline server, but the Library shows its failure until it looks again.
  var _tokenBusy = false;

  /// Whether what the Library shows is the saved copy or its failure for want of the server (or of
  /// a token), so that looking again once it is there again changes what the person sees.
  bool get needsLook => _offline.value || _indexUnreachable || _tokenBusy;

  /// Reads the month index, or the saved months when the server can't be reached.
  ///
  /// Only the whole Library is saved: a filtered one is read from the server alone.
  Future<PhotosTimelineBucketList> listTimelineBuckets({
    PhotosLibraryFilter filter = PhotosLibraryFilter.all,
  }) async {
    if (filter != PhotosLibraryFilter.all) {
      return _filtered(
        () => _client.listTimelineBuckets(view: filter.view, kind: filter.kind),
      );
    }
    final generation = _client.refreshGeneration();
    try {
      final list = await _answerInTime(_client.listTimelineBuckets());
      _offline.value = false;
      _indexUnreachable = false;
      _tokenBusy = false;
      _etags = {for (final bucket in list.buckets) bucket.key: bucket.etag};
      _write(() => _saveIndex(list));
      return list;
    } on Object catch (error) {
      if (error is StubeProblem &&
          error.type == 'urn:stube:problem:not-found') {
        _write(() => _delete(_base));
      }
      _tokenBusy = _refreshBusy(error);
      if (!_unreachable(error)) {
        if (error is! StateError) _offline.value = false;
        rethrow;
      }
      final saved = await _read(_savedIndex);
      _check(generation);
      if (saved == null) {
        _indexUnreachable = true;
        // Also for a token refresh that got no answer, which reports a server problem.
        throw http.ClientException("Can't reach the server");
      }
      _indexUnreachable = false;
      _offline.value = true;
      _etags = {for (final bucket in saved.buckets) bucket.key: bucket.etag};
      return saved;
    }
  }

  Future<T> _filtered<T>(Future<T> Function() read) async {
    try {
      final result = await read();
      _offline.value = false;
      return result;
    } on StubeProblem catch (error) {
      if (error.type == 'urn:stube:problem:not-found') {
        _write(() => _delete(_base));
      }
      rethrow;
    }
  }

  /// Reads one month, or its saved copy while the Library is offline.
  Future<PhotosTimelineBucketContents> getTimelineBucket(
    String key, {
    PhotosLibraryFilter filter = PhotosLibraryFilter.all,
  }) async {
    if (filter != PhotosLibraryFilter.all) {
      return _filtered(
        () async => _remember(
          key,
          await _client.getTimelineBucket(
            key: key,
            view: filter.view,
            kind: filter.kind,
          ),
        ),
      );
    }
    if (_offline.value) {
      final generation = _client.refreshGeneration();
      final saved = await _read(() => _savedMonth(key));
      _check(generation);
      if (saved != null) {
        tagPhotosTimelineBucket(saved.$2, saved.$1);
        return _remember(key, saved.$2);
      }
    }
    final etag = _etags[key];
    final generation = _client.refreshGeneration();
    final PhotosTimelineBucketContents contents;
    try {
      contents = await _client.getTimelineBucket(key: key);
    } on Object catch (error) {
      if (error is StubeProblem &&
          error.type == 'urn:stube:problem:not-found') {
        // Without its ETag, nothing asked for before is saved either.
        _etags.remove(key);
        _write(() => _delete(_month(key)));
      }
      if (!_unreachable(error)) rethrow;
      final saved = await _read(() => _savedMonth(key));
      _check(generation);
      if (saved == null || saved.$1 != etag) rethrow;
      _offline.value = true;
      tagPhotosTimelineBucket(saved.$2, saved.$1);
      return _remember(key, saved.$2);
    }
    // Saved under the body's own tag, so that a body newer than the index is
    // not taken for the one the index names.
    final bodyEtag = photosTimelineBucketEtag(contents) ?? etag;
    if (etag != null) {
      _write(() async {
        // A newer index may have replaced this month since.
        if (_etags[key] != etag) return;
        await _add(
          key,
          _monthFile(key),
          utf8.encode(
            jsonEncode({'etag': bodyEtag, 'body': contents.toJson()}),
          ),
        );
      });
    }
    return _remember(key, contents);
  }

  /// Opens a thumbnail: the saved one, which never changes for its [thumbV], or the server's.
  Future<Stream<List<int>>> getAssetThumbnail({
    required String assetId,
    required String thumbV,
    required ThumbnailTransfer transfer,
    required bool Function() canSendRequest,
  }) async {
    final month = _monthOf[assetId];
    final file = month == null
        ? null
        : File('${_month(month).path}/t-${_name('$assetId $thumbV')}');
    final generation = _client.refreshGeneration();
    final saved = file == null
        ? null
        : await _read(
            () async => await file.exists() ? file.readAsBytes() : null,
          );
    if (saved != null && saved.isNotEmpty) {
      transfer.settleWithoutRequest();
      _check(generation);
      return Stream.value(saved);
    }
    final stream = await _client.getAssetThumbnail(
      assetId: assetId,
      thumbV: thumbV,
      transfer: transfer,
      canSendRequest: canSendRequest,
    );
    if (file == null) return stream;
    final etag = _etags[month];
    final bytes = BytesBuilder(copy: false);
    return stream.transform(
      StreamTransformer.fromHandlers(
        handleData: (chunk, sink) {
          bytes.add(chunk);
          sink.add(chunk);
        },
        handleDone: (sink) {
          final body = bytes.takeBytes();
          _write(() async {
            if (body.isEmpty || etag == null || _etags[month] != etag) return;

            await _add(month!, file, body);
          });
          sink.close();
        },
      ),
    );
  }

  /// Stops saving and waits for the write in progress, so a sign-out can delete the files.
  Future<void> suspend() {
    _suspended = true;
    return _disk;
  }

  /// Saves again, for an account that stayed signed in.
  void resume() => _suspended = false;

  /// Stops for good, when the app no longer shows this account.
  void dispose() {
    _wait?.cancel();
    _suspended = true;
  }

  /// Waits for the writes asked for so far.
  @visibleForTesting
  Future<void> get written => _disk;

  /// [reply], or a [TimeoutException] when it takes longer than [patience] and months are saved.
  Future<PhotosTimelineBucketList> _answerInTime(
    Future<PhotosTimelineBucketList> reply,
  ) {
    final answer = Completer<PhotosTimelineBucketList>();
    void settle(void Function() complete) {
      if (!answer.isCompleted) complete();
    }

    _wait?.cancel();
    final wait = _wait = Timer(patience, () async {
      if (await _read(_savedIndex) == null) return;
      settle(
        () => answer.completeError(TimeoutException('no answer', patience)),
      );
    });
    reply
        .then(
          (list) => settle(() => answer.complete(list)),
          onError: (Object error, StackTrace trace) =>
              settle(() => answer.completeError(error, trace)),
        )
        .whenComplete(wait.cancel);
    return answer.future;
  }

  bool _refreshBusy(Object error) =>
      error is StubeProblem &&
      error.type == sessionRefreshUnavailable.type &&
      _session.tokens.lastRefreshFailure == RefreshFailure.busy;

  bool _unreachable(Object error) =>
      error is TimeoutException ||
      (error is http.ClientException &&
          error is! http.RequestAbortedException) ||
      (error is StubeProblem &&
          error.type == sessionRefreshUnavailable.type &&
          _session.tokens.serverUnreachable &&
          // A refresh that could not start (its lock is busy) asked nobody: the flag is still the
          // one an earlier request left, and the server may be there.
          !_refreshBusy(error));

  void _check(int generation) {
    if (!_isCurrent() || _client.refreshGeneration() != generation) {
      throw StateError('request is no longer current');
    }
  }

  PhotosTimelineBucketContents _remember(
    String key,
    PhotosTimelineBucketContents contents,
  ) {
    for (final item in contents.items) {
      _monthOf[item.id] = key;
    }
    return contents;
  }

  /// The saved index, holding only the months whose contents are saved too and can be read.
  Future<PhotosTimelineBucketList?> _savedIndex() async {
    final file = _indexFile;
    if (!await file.exists()) return null;
    final list = PhotosTimelineBucketList.fromJson(
      jsonDecode(await file.readAsString()) as Map<String, dynamic>,
    );
    final months = [
      for (final bucket in list.buckets)
        if (await _unchanged(bucket)) bucket,
    ];
    return months.isEmpty ? null : PhotosTimelineBucketList(buckets: months);
  }

  Future<(String, PhotosTimelineBucketContents)?> _savedMonth(
    String key,
  ) async {
    final file = _monthFile(key);
    if (!await file.exists()) return null;
    final json = jsonDecode(await file.readAsString()) as Map<String, dynamic>;
    return (
      json['etag'] as String,
      PhotosTimelineBucketContents.fromJson(
        json['body'] as Map<String, dynamic>,
      ),
    );
  }

  Future<void> _saveIndex(PhotosTimelineBucketList list) async {
    final current = {
      for (final bucket in list.buckets) _month(bucket.key).path: bucket,
    };
    if (await _base.exists()) {
      await for (final entry in _base.list()) {
        if (entry is Directory && entry.path != _root.path) {
          await _delete(entry);
        }
      }
    }
    if (await _root.exists()) {
      await for (final entry in _root.list()) {
        if (entry is! Directory) continue;
        final bucket = current[entry.path];
        if (bucket == null || !await _unchanged(bucket)) await _delete(entry);
      }
    }
    final index = jsonEncode(list.toJson());
    if (!await _indexFile.exists() ||
        await _indexFile.readAsString() != index) {
      await _put(_indexFile, utf8.encode(index));
    }
    _evicted.clear();
    await _trim();
  }

  /// Saves [bytes] for month [key] and keeps to the size limit.
  Future<void> _add(String key, File file, List<int> bytes) async {
    if (_evicted.contains(key)) return;
    await _put(file, bytes);
    _used += bytes.length;
    if (_used > maxThumbnailBytes) await _trim();
  }

  /// Measures the saved months, newest first, and deletes those past the limit.
  Future<void> _trim() async {
    final sizes = <String, int>{};
    for (final key in _etags.keys.toList()) {
      final month = _month(key);
      if (!await month.exists()) continue;
      var size = 0;
      await for (final entry in month.list()) {
        size += (await entry.stat()).size;
      }
      sizes[key] = size;
    }
    // A month that went while the files were read must not push out another.
    sizes.removeWhere((key, _) => !_etags.containsKey(key));
    _used = 0;
    final past = <String>[];
    for (final MapEntry(:key, value: size) in sizes.entries) {
      if (past.isNotEmpty || _used + size > maxThumbnailBytes) {
        past.add(key);
      } else {
        _used += size;
      }
    }
    _evicted.addAll(past);
    for (final key in past) {
      await _delete(_month(key));
    }
  }

  Future<bool> _unchanged(PhotosTimelineBucket bucket) async {
    try {
      return (await _savedMonth(bucket.key))?.$1 == bucket.etag;
    } on Object {
      return false;
    }
  }

  File get _indexFile => File('${_root.path}/index.json');

  Directory _month(String key) => Directory('${_root.path}/m-${_name(key)}');

  File _monthFile(String key) => File('${_month(key).path}/month.json');

  /// [value] as one safe path segment, whatever the server sent.
  static String _name(String value) =>
      base64Url.encode(utf8.encode(value)).replaceAll('=', '');

  /// Reads after the writes asked for so far; a missing or damaged file is no copy.
  Future<T?> _read<T>(Future<T?> Function() read) async {
    await _disk;
    try {
      return await read();
    } on Object {
      return null;
    }
  }

  /// Saving is best effort: a full or failing disk never fails what the person sees.
  void _write(Future<void> Function() write) {
    _disk = _disk.then((_) async {
      if (_suspended || !_isCurrent()) return;
      try {
        await write();
      } on Object {
        // The next answer is saved again.
      }
    });
  }

  static Future<void> _put(File file, List<int> bytes) async {
    await file.parent.create(recursive: true);
    final part = File('${file.path}.part');
    await part.writeAsBytes(bytes);
    await part.rename(file.path);
  }

  static Future<void> _delete(Directory directory) async {
    if (await directory.exists()) await directory.delete(recursive: true);
  }
}
