import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:flutter/foundation.dart';
import 'package:http/http.dart' as http;
import 'package:stube_core/stube_core.dart';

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
       _root = Directory(
         '${directory.path}/photos-library/${_name(session.record.household ?? '')}',
       );

  final PhotosLibraryClient _client;
  final AccountSession _session;
  final bool Function() _isCurrent;
  final Directory _root;

  /// The most the thumbnails may use; the oldest months go first.
  final int maxThumbnailBytes;

  /// How long an unanswered month index may hold back a saved one.
  final Duration patience;

  final _offline = ValueNotifier<bool>(false);
  var _etags = <String, String>{};
  final _monthOf = <String, String>{};
  Future<void> _disk = Future.value();
  var _suspended = false;
  Timer? _wait;

  /// Whether the Library shows the saved copy because the server can't be reached.
  ValueListenable<bool> get offline => _offline;

  /// Reads the month index, or the saved months when the server can't be reached.
  Future<PhotosTimelineBucketList> listTimelineBuckets() async {
    final generation = _client.refreshGeneration();
    try {
      final list = await _answerInTime(_client.listTimelineBuckets());
      _offline.value = false;
      _etags = {for (final bucket in list.buckets) bucket.key: bucket.etag};
      _write(() => _saveIndex(list));
      return list;
    } on Object catch (error) {
      if (error is StubeProblem &&
          error.type == 'urn:stube:problem:not-found') {
        _write(() => _delete(_root));
      }
      if (!_unreachable(error)) {
        if (error is! StateError) _offline.value = false;
        rethrow;
      }
      final saved = await _read(_savedIndex);
      _check(generation);
      if (saved == null) {
        // Also for a token refresh that got no answer, which reports a server problem.
        throw http.ClientException("Can't reach the server");
      }
      _offline.value = true;
      _etags = {for (final bucket in saved.buckets) bucket.key: bucket.etag};
      return saved;
    }
  }

  /// Reads one month, or its saved copy while the Library is offline.
  Future<PhotosTimelineBucketContents> getTimelineBucket(String key) async {
    if (_offline.value) {
      final generation = _client.refreshGeneration();
      final saved = await _read(() => _savedMonth(key));
      _check(generation);
      if (saved != null) return _remember(key, saved.$2);
    }
    final etag = _etags[key];
    final contents = await _client.getTimelineBucket(key: key);
    if (etag != null) {
      _write(() async {
        // A newer index may have replaced this month since.
        if (_etags[key] != etag) return;
        await _put(
          _monthFile(key),
          utf8.encode(jsonEncode({'etag': etag, 'body': contents.toJson()})),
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
            if (body.isEmpty || _etags[month] != etag) return;

            await _put(file, body);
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

  bool _unreachable(Object error) =>
      error is TimeoutException ||
      (error is http.ClientException &&
          error is! http.RequestAbortedException) ||
      (error is StubeProblem &&
          error.type == sessionRefreshUnavailable.type &&
          _session.tokens.serverUnreachable);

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

  /// The saved index, holding only the months whose contents are saved too.
  Future<PhotosTimelineBucketList?> _savedIndex() async {
    final file = _indexFile;
    if (!await file.exists()) return null;
    final list = PhotosTimelineBucketList.fromJson(
      jsonDecode(await file.readAsString()) as Map<String, dynamic>,
    );
    final months = [
      for (final bucket in list.buckets)
        if (await _monthFile(bucket.key).exists()) bucket,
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
    if (await _root.exists()) {
      await for (final entry in _root.list()) {
        if (entry is! Directory) continue;
        final bucket = current[entry.path];
        if (bucket == null || !await _unchanged(bucket)) await _delete(entry);
      }
    }
    await _put(_indexFile, utf8.encode(jsonEncode(list.toJson())));
    var used = 0;
    for (final bucket in list.buckets) {
      final month = _month(bucket.key);
      if (!await month.exists()) continue;
      await for (final entry in month.list()) {
        used += (await entry.stat()).size;
      }
      if (used > maxThumbnailBytes) await _delete(month);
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
