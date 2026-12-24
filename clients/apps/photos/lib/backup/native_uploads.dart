import 'package:flutter/foundation.dart'
    show TargetPlatform, defaultTargetPlatform;
import 'package:flutter/services.dart';

import 'account_scope.dart';
import 'backup_policy.dart';

/// The most bytes of chunk files an account has in the system's hands, across all its sessions
/// (`BackgroundUploadService`'s limit): the room a scheduled run must keep free besides what it
/// stages, because every chunk is a second copy written to the same volume.
const nativeChunkReserveBytes = 256 << 20;

/// The key the system's sessions know [scope] by: the server's origin and the account's id. The
/// platform turns it into a file-safe name and never logs it.
String nativeAccountKey(AccountScope scope) =>
    '${scope.server}|${scope.account}';

/// Which networks a chunk handed to the system may use (the flags of an `URLSessionConfiguration`).
/// A policy is fixed when the system's session is made, so each distinct policy is a session of its
/// own on the platform side.
final class NativeTransferPolicy {
  /// A policy by its three flags.
  const NativeTransferPolicy({
    this.cellular = false,
    this.expensive = false,
    this.constrained = false,
  });

  /// Wi-Fi only.
  static const wifiOnly = NativeTransferPolicy();

  /// Mobile data, which is also an expensive network; Low Data Mode still holds the transfer.
  static const mobileData = NativeTransferPolicy(
    cellular: true,
    expensive: true,
  );

  /// What [policy] allows for the ledger resource [resource].
  factory NativeTransferPolicy.forResource(
    BackupPolicy policy,
    String resource,
  ) {
    final video = isVideoResource(resource);
    final cellular = switch (policy.cellular) {
      CellularUse.never => false,
      CellularUse.photos => !video,
      CellularUse.photosAndVideos => true,
    };
    return cellular ? mobileData : wifiOnly;
  }

  /// Mobile data may be used.
  final bool cellular;

  /// Expensive networks (a hotspot, mobile data) may be used.
  final bool expensive;

  /// Low Data Mode networks may be used.
  final bool constrained;

  /// The policy of the session named [identifier] (`dev.stube.photos.upload.<account>.<code>`), or
  /// null for a name that is not one.
  static NativeTransferPolicy? ofSession(String identifier) {
    final code = identifier.substring(identifier.lastIndexOf('.') + 1);
    if (code == 'w') return wifiOnly;
    if (code.isEmpty ||
        code.split('').any((l) => !'cek'.contains(l)) ||
        code.split('').toSet().length != code.length) {
      return null;
    }
    return NativeTransferPolicy(
      cellular: code.contains('c'),
      expensive: code.contains('e'),
      constrained: code.contains('k'),
    );
  }

  /// Whether this policy allows a network that [other] does not.
  bool exceeds(NativeTransferPolicy other) =>
      (cellular && !other.cellular) ||
      (expensive && !other.expensive) ||
      (constrained && !other.constrained);

  /// The letters the platform names a session's policy by: `w` for Wi-Fi only, else `c`, `e`, `k`.
  String get code {
    final letters =
        '${cellular ? 'c' : ''}${expensive ? 'e' : ''}${constrained ? 'k' : ''}';
    return letters.isEmpty ? 'w' : letters;
  }

  /// The map the platform reads.
  Map<String, Object?> toWire() => {
    'cellular': cellular,
    'expensive': expensive,
    'constrained': constrained,
  };

  @override
  bool operator ==(Object other) =>
      other is NativeTransferPolicy &&
      other.cellular == cellular &&
      other.expensive == expensive &&
      other.constrained == constrained;

  @override
  int get hashCode => Object.hash(cellular, expensive, constrained);
}

/// How the system's transfer of one chunk ended.
sealed class NativeChunkResult {
  const NativeChunkResult();

  /// Reads the platform's map; null for a map this app does not know.
  static NativeChunkResult? fromWire(Object? wire) {
    if (wire is! Map) return null;
    return switch (wire['kind']) {
      'accepted' => NativeAccepted((wire['offset'] as num?)?.toInt()),
      'authStale' => const NativeAuthStale(),
      'refused' => NativeRefused((wire['status'] as num?)?.toInt() ?? 0),
      'retryLater' => NativeRetryLater(
        (wire['status'] as num?)?.toInt() ?? 0,
        (wire['retryAfter'] as num?)?.toDouble(),
      ),
      'network' => NativeNetwork((wire['code'] as num?)?.toInt() ?? 0),
      'cancelled' => const NativeCancelled(),
      _ => null,
    };
  }
}

/// A `2xx`; [offset] is the `Upload-Offset` of the answer, when it had one.
final class NativeAccepted extends NativeChunkResult {
  /// An accepted chunk.
  const NativeAccepted(this.offset);

  /// The server's new offset, if it said.
  final int? offset;
}

/// A `401`: the token the task was made with had expired when it went out.
final class NativeAuthStale extends NativeChunkResult {
  /// A stale token.
  const NativeAuthStale();
}

/// Another `4xx` that sending the same chunk again does not mend.
final class NativeRefused extends NativeChunkResult {
  /// A refusal with [status].
  const NativeRefused(this.status);

  /// The HTTP status.
  final int status;
}

/// A `408`, `429` or `5xx`.
final class NativeRetryLater extends NativeChunkResult {
  /// A retryable answer with [status] and the seconds of its `Retry-After`, when a number.
  const NativeRetryLater(this.status, this.retryAfter);

  /// The HTTP status.
  final int status;

  /// Seconds the server asked to wait, if it said.
  final double? retryAfter;
}

/// The transfer failed below HTTP.
final class NativeNetwork extends NativeChunkResult {
  /// A network failure with the system's [code].
  const NativeNetwork(this.code);

  /// The `URLError` code.
  final int code;
}

/// The task was cancelled.
final class NativeCancelled extends NativeChunkResult {
  /// A cancelled chunk.
  const NativeCancelled();
}

/// One chunk of the system's journal as Dart reads it.
final class NativeChunk {
  /// A chunk of [session].
  const NativeChunk({
    required this.session,
    required this.id,
    required this.itemKey,
    required this.file,
    required this.url,
    required this.offset,
    required this.length,
    required this.attempt,
    required this.running,
    required this.result,
    this.finishedAt,
  });

  /// The platform's map; null when it is not a chunk.
  static NativeChunk? fromWire(Object? wire) {
    if (wire is! Map) return null;
    final session = wire['session'];
    final id = wire['id'];
    final itemKey = wire['itemKey'];
    final file = wire['file'];
    final url = wire['url'];
    final offset = wire['offset'];
    final length = wire['length'];
    if (session is! String ||
        id is! String ||
        itemKey is! String ||
        file is! String ||
        url is! String ||
        offset is! num ||
        length is! num) {
      return null;
    }
    return NativeChunk(
      session: session,
      id: id,
      itemKey: itemKey,
      file: file,
      url: url,
      offset: offset.toInt(),
      length: length.toInt(),
      attempt: (wire['attempt'] as num?)?.toInt() ?? 0,
      running: wire['running'] == true,
      result: NativeChunkResult.fromWire(wire['result']),
      finishedAt: switch (wire['finishedAt']) {
        final num ms => DateTime.fromMillisecondsSinceEpoch(
          ms.toInt(),
          isUtc: true,
        ),
        _ => null,
      },
    );
  }

  /// The identifier of the session that holds the chunk.
  final String session;

  /// The chunk's id.
  final String id;

  /// The item the chunk belongs to.
  final String itemKey;

  /// The chunk's file in the session's chunk folder.
  final String file;

  /// The address the chunk is sent to: the upload it belongs to.
  final String url;

  /// The upload offset of the chunk's first byte.
  final int offset;

  /// The chunk's size in bytes.
  final int length;

  /// How often the chunk was sent; 0 for the first time.
  final int attempt;

  /// Whether the system still has the chunk's task.
  final bool running;

  /// How the last send ended, or null while it runs or when the app never heard.
  final NativeChunkResult? result;

  /// When that send ended, with [result].
  final DateTime? finishedAt;
}

/// The account is at its limit of chunks or bytes in the system's hands; ask again after some were
/// acknowledged.
final class NativeBusy implements Exception {
  /// A refusal for the limits.
  const NativeBusy();
}

/// Dart's way to hand chunks to the system's background sessions and to read what came back
/// (`BackgroundUploadService.swift`). Every key is the account's own key as this app makes it; the
/// platform turns it into a file-safe name and never logs it.
abstract interface class NativeUploads {
  /// The folder for the chunk files of the session of [accountKey] under [policy]; a [NativeBusy]
  /// when the session is still ending.
  Future<String> directory(String accountKey, NativeTransferPolicy policy);

  /// Hands the written chunk file [file] to the session, sent with [authorization] (the whole header
  /// value). A [NativeBusy] when the account is at its limits: the file is deleted then.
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
  });

  /// Every chunk of the account, in every session.
  Future<List<NativeChunk>> list(String accountKey);

  /// Forgets the chunk and its result and deletes its file; false, and nothing dropped, when the
  /// chunk's task still runs at this moment (the platform checks, not the caller's earlier list: a
  /// task started since would send a chunk the journal no longer knows).
  Future<bool> acknowledge(NativeChunk chunk);

  /// Sends the chunk again as its next attempt; false when it cannot (unknown or its file is gone).
  Future<bool> resubmit(NativeChunk chunk, String authorization);

  /// Stops the tasks of [itemKey] and waits until each has ended and its result is recorded; false
  /// when one still runs after [timeout]: the caller must not write to that upload.
  Future<bool> quiesce(
    String accountKey,
    String itemKey, {
    Duration timeout = const Duration(seconds: 10),
  });

  /// Deletes the chunk files nobody owns any more.
  Future<void> sweep();

  /// Ends the account's sessions and deletes their journals and chunk files: the account is gone
  /// (signed out, replaced or its server removed), and no copy of a photo may stay or go up.
  Future<void> purge(String accountKey);

  /// Stops everything of the account that waits or runs; with [drop] the chunks, their results and
  /// files go as well.
  Future<void> stopAll(String accountKey, {required bool drop});

  /// Moves a chunk that is not running into the session of [accountKey] under [policy]; false when
  /// it runs, is unknown or its file is gone. It has no task there: the next resend decides.
  Future<bool> move(
    NativeChunk chunk,
    String accountKey,
    NativeTransferPolicy policy,
  );

  /// Purges every account whose key is not in [accountKeys]: the app may have been killed during a
  /// sign-out. Call it only with a list that was really read.
  Future<void> retain(Iterable<String> accountKeys);
}

/// The system's background uploads where there are any (iPhone). Everywhere else the run sends the
/// bytes itself.
NativeUploads? platformNativeUploads() =>
    defaultTargetPlatform == TargetPlatform.iOS
    ? MethodChannelNativeUploads()
    : null;

/// [NativeUploads] over `dev.stube.photos/background_upload`.
final class MethodChannelNativeUploads implements NativeUploads {
  /// The uploads on [channel], which tests replace.
  MethodChannelNativeUploads({MethodChannel? channel})
    : _channel = channel ?? const MethodChannel(channelName);

  /// The channel's name.
  static const channelName = 'dev.stube.photos/background_upload';

  final MethodChannel _channel;

  Future<T?> _call<T>(String method, Map<String, Object?> arguments) async {
    try {
      return await _channel.invokeMethod<T>(method, arguments);
    } on PlatformException catch (error) {
      if (error.code == 'busy') throw const NativeBusy();
      rethrow;
    }
  }

  Map<String, Object?> _session(
    String accountKey,
    NativeTransferPolicy policy,
  ) => {'accountKey': accountKey, 'policy': policy.toWire()};

  @override
  Future<String> directory(
    String accountKey,
    NativeTransferPolicy policy,
  ) async => (await _call<String>('directory', _session(accountKey, policy)))!;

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
  }) => _call<void>('submit', {
    ..._session(accountKey, policy),
    'authorization': authorization,
    'chunk': {
      'id': id,
      'itemKey': itemKey,
      'file': file,
      'url': url,
      'offset': offset,
      'length': length,
      'headers': headers,
    },
  });

  @override
  Future<List<NativeChunk>> list(String accountKey) async {
    final wire = await _call<List<Object?>>('list', {'accountKey': accountKey});
    return [
      for (final map in wire ?? const <Object?>[]) ?NativeChunk.fromWire(map),
    ];
  }

  @override
  Future<bool> acknowledge(NativeChunk chunk) async =>
      await _call<bool>('acknowledge', {
        'session': chunk.session,
        'id': chunk.id,
      }) ??
      false;

  @override
  Future<bool> resubmit(NativeChunk chunk, String authorization) async =>
      await _call<bool>('resubmit', {
        'session': chunk.session,
        'id': chunk.id,
        'authorization': authorization,
      }) ??
      false;

  @override
  Future<bool> quiesce(
    String accountKey,
    String itemKey, {
    Duration timeout = const Duration(seconds: 10),
  }) async =>
      await _call<bool>('quiesce', {
        'accountKey': accountKey,
        'itemKey': itemKey,
        'timeoutSeconds': timeout.inMilliseconds / 1000,
      }) ??
      false;

  @override
  Future<void> sweep() => _call<void>('sweep', {});

  @override
  Future<void> purge(String accountKey) =>
      _call<void>('purge', {'accountKey': accountKey});

  @override
  Future<void> stopAll(String accountKey, {required bool drop}) =>
      _call<void>('stopAll', {'accountKey': accountKey, 'drop': drop});

  @override
  Future<bool> move(
    NativeChunk chunk,
    String accountKey,
    NativeTransferPolicy policy,
  ) async =>
      await _call<bool>('move', {
        ..._session(accountKey, policy),
        'session': chunk.session,
        'id': chunk.id,
      }) ??
      false;

  @override
  Future<void> retain(Iterable<String> accountKeys) => _call<void>('retain', {
    'accountKeys': [...accountKeys],
  });
}
