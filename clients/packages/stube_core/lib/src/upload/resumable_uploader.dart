import 'dart:math';

import 'package:http/http.dart' as http;
import 'package:stube_api/stube_api.dart';

import 'exchange.dart';
import 'failure.dart';
import 'state_store.dart';
import 'upload_source.dart';
import 'wire.dart';

/// The upload draft's interop version the server implements.
const _interopVersion = '11';

/// The chunk size when the caller does not choose one: 8 MiB.
const defaultUploadChunkBytes = 8 * 1024 * 1024;

/// An upload over [StubeClient.send]: check first, create, append in chunks.
///
/// [upload] checks first and sends nothing when the server holds the content; otherwise it
/// creates an upload, appends [chunkBytes] at a time and verifies every answer. Every request
/// is sent once and a body is never replayed: a failure is returned with the key and the
/// path saved in the store, and recovering from it is the job of the layers that follow.
class ResumableUploader {
  /// An uploader over [client] that keeps its progress in the store.
  ///
  /// Throws [ArgumentError] when [chunkBytes] is not positive, before any request.
  ///
  /// [newIdempotencyKey] makes the creation key; the default is 128 random bits.
  ResumableUploader({
    required StubeClient client,
    required this._store,
    int chunkBytes = defaultUploadChunkBytes,
    String Function()? newIdempotencyKey,
  }) : chunkBytes = _positive(chunkBytes),
       _client = client,
       _core = CoreApi(client),
       _newKey = newIdempotencyKey ?? _randomKey;

  /// The most bytes one append carries.
  final int chunkBytes;

  final StubeClient _client;
  final CoreApi _core;
  final UploadStateStore _store;
  final String Function() _newKey;

  /// Uploads [size] bytes from [source] whose BLAKE3 is [blake3] (64 lowercase hex
  /// digits), remembering its progress under [itemKey].
  ///
  /// Expected outcomes are returned, as an [UploadCompleted], an [UploadAlreadyPresent]
  /// or an [UploadFailure]; a failure keeps what was saved.
  /// A hash or size out of range is [UploadFailureKind.invalidInput], before any request.
  Future<UploadResult> upload({
    required String itemKey,
    required String blake3,
    required int size,
    required UploadSource source,
  }) async {
    if (!isValidUploadInput(blake3, size)) {
      return const UploadFailed(UploadFailureKind.invalidInput);
    }
    try {
      return await _run(itemKey, blake3, size, source);
    } on UploadStop catch (stop) {
      // What a retry could not use is forgotten: the upload is gone, the server stored
      // other content, or the server would never take this size.
      if (const {
        UploadFailureKind.uploadGone,
        UploadFailureKind.digestMismatch,
        UploadFailureKind.payloadTooLarge,
      }.contains(stop.failure.kind)) {
        await _store.clear(itemKey);
      }
      return stop.failure;
    }
  }

  Future<UploadResult> _run(
    String itemKey,
    String blake3,
    int size,
    UploadSource source,
  ) async {
    final claimExpiresAt = await _checkPresent(blake3);
    if (claimExpiresAt != null) {
      await _store.clear(itemKey);
      return UploadAlreadyPresent(claimExpiresAt);
    }
    final state = UploadState(
      blake3: blake3,
      size: size,
      idempotencyKey: _newKey(),
    );
    await _store.save(itemKey, state);
    final path = verifyCreated(
      await _send(
        'POST',
        '/api/v1/uploads',
        headers: {
          'upload-length': '$size',
          'stube-blake3': blake3,
          'idempotency-key': state.idempotencyKey,
        },
      ),
      size: size,
      trustOffset: true,
    );
    await _store.save(itemKey, state.withUploadPath(path));
    var offset = 0;
    while (true) {
      final length = min(chunkBytes, size - offset);
      final last = offset + length == size;
      final response = await _append(path, source, offset, length, last);
      if (last) {
        final completion = verifyCompleted(response, blake3, size);
        await _store.clear(itemKey);
        return UploadCompleted(completion);
      }
      offset = verifyAppended(response, offset + length);
    }
  }

  Future<DateTime?> _checkPresent(String blake3) async {
    final answer = await callUpload(
      () => _core.checkBlobs(body: BlobCheckRequest(hashes: [blake3])),
    );
    for (final present in answer.present) {
      if (present.blake3 == blake3) return present.expiresAt;
    }
    return null;
  }

  Future<http.Response> _append(
    String path,
    UploadSource source,
    int offset,
    int length,
    bool last,
  ) {
    final guard = SourceGuard();
    return _send(
      'PATCH',
      path,
      headers: {
        'content-type': 'application/partial-upload',
        'upload-offset': '$offset',
        'upload-complete': last ? '?1' : '?0',
      },
      body: guard.bind(source, offset, length),
      contentLength: length,
      guard: guard,
    );
  }

  Future<http.Response> _send(
    String method,
    String path, {
    Map<String, String> headers = const {},
    Stream<List<int>>? body,
    int? contentLength,
    SourceGuard? guard,
  }) => callUpload(
    () => _client.send(
      method,
      path,
      headers: {'upload-draft-interop-version': _interopVersion, ...headers},
      body: body,
      contentLength: contentLength,
    ),
    guard: guard,
  );

  static int _positive(int chunkBytes) => chunkBytes > 0
      ? chunkBytes
      : throw ArgumentError.value(
          chunkBytes,
          'chunkBytes',
          'a chunk has at least one byte',
        );

  static String _randomKey() {
    final random = Random.secure();
    return [
      for (var i = 0; i < 16; i++)
        random.nextInt(256).toRadixString(16).padLeft(2, '0'),
    ].join();
  }
}
