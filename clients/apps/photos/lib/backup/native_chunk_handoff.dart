import 'dart:async';
import 'dart:io';
import 'dart:math';

import 'package:stube_core/upload.dart';

import 'backup_policy.dart';
import 'backup_sign_in.dart';
import 'ledger_upload_state_store.dart';
import 'native_resends.dart';
import 'native_uploads.dart';

/// The chunk size of a run that has the Wi-Fi to itself: it goes to the system in 32 MiB pieces.
const scheduledWifiChunkBytes = 32 * 1024 * 1024;

/// The chunk size of everything else, and the size a chunk is cut down to after it failed on the
/// network twice: 8 MiB, the SDK's own default.
const smallChunkBytes = defaultUploadChunkBytes;

/// What the [ResumableUploader] of a scheduled run takes as its chunk size: [scheduledWifiChunkBytes]
/// on Wi-Fi, [smallChunkBytes] on mobile data or a line the run knows nothing about. A run the person
/// started with the app open never hands chunks over.
int nativeChunkBytesFor(DeviceConditions conditions) =>
    conditions.network.link == NetworkLink.wifi
    ? scheduledWifiChunkBytes
    : smallChunkBytes;

/// After this many sends of one chunk without the server's offset moving, the item is counted as a
/// failed attempt (`upload-stalled`) instead of being sent again: 32 MiB each time would go on for
/// ever against a hotel's login page that answers 200.
const maxChunkAttempts = 6;

/// Takes over the append of an upload for the system's background session (the [ChunkHandoff] of a
/// scheduled run). The uploader still creates the upload and asks `HEAD` where it stands; this
/// decides, from the system's journal, what the next bytes are and who sends them. A chunk counts
/// only for the upload it was cut for (its address) and the offset `HEAD` reports now:
///
/// * a chunk of another upload (the old one was gone, or the item's content changed) is stopped and
///   dropped, and never counts as under way;
/// * a chunk that still runs: nothing to do;
/// * a chunk that ended without the server's offset moving past it (a `401`, a lost connection, a
///   cancel, a transient error) is sent again with a fresh token, unless the server asked to wait
///   ([UploadServerFailure.retryAfter]); from its second failed send a chunk longer than
///   [smallChunkBytes] is cut again at that size, as is one the server refused as too large (`413`,
///   a proxy's body limit), and the run remembers the smaller size for every later chunk;
/// * a chunk refused as unauthenticated is sent again with a token refreshed for it, at most once a
///   wake. If that one is refused too while its token is still good, the server does not accept the
///   sign-in: every chunk is dropped, so nothing wakes the app again, and the run stops with
///   [signInRefused]. No refused send counts towards the next rule;
/// * a chunk sent [maxChunkAttempts] times without moving the offset is dropped and the item
///   counts a failed attempt;
/// * a chunk the server took, or refused as out of step (`409`, `412`, `416`), is dropped and the
///   next one is cut from the offset `HEAD` reported;
/// * a `507` is the full store the open-app run knows, and any other refusal ends the item.
///
/// The decision is the system's journal and the offset the server reports; nothing is stored in the
/// ledger. When the system holds as much as it takes ([NativeBusy]) the run is told to stage and start
/// no more ([UploadFailed.handoffFull]); an error of the channel or of the phone's storage ends the
/// run's work with a fixed code, never as a wait and never as a fault of the photo.
///
/// Nothing here is logged: neither the item, the account nor a file name leaves this class.
final class NativeChunkHandoff {
  /// A handoff for the account [accountKey] on the server [server]. [accessToken] is the account's
  /// current token (null: signed out) and is asked for right before a chunk goes out. [policy] is
  /// the person's backup policy, which says which networks a chunk may use. One handoff serves one
  /// run: what it learns about the system's room and the right chunk size holds for that run only.
  NativeChunkHandoff({
    required this.uploads,
    required this.accountKey,
    required this.server,
    required this.accessToken,
    required this.policy,
    this.automatic = _always,
    this.signedOut = _always,
    this.held = const {},
    this.freshToken,
    NativeResends? resends,
    DateTime Function()? clock,
    Random? random,
  }) : resends = resends ?? NativeResends(),
       _clock = clock ?? DateTime.now,
       _random = random ?? Random.secure();

  /// The system's sessions.
  final NativeUploads uploads;

  /// The account's key.
  final String accountKey;

  /// The server's origin; the upload's path is resolved against it.
  final Uri server;

  /// The account's access token, or null when it is signed out.
  final Future<String?> Function() accessToken;

  /// A newly refreshed token for a chunk that came back refused, and until when it is good;
  /// null when the account is signed out. Without it [accessToken] is used.
  final Future<({String token, DateTime? until})?> Function()? freshToken;

  /// What earlier wakes resent with such a token.
  final NativeResends resends;

  /// The person's policy as it is saved now: read again for every chunk, so a change of the network
  /// rule during a run counts for the next chunk. `null` (the record is gone or cannot be read):
  /// nothing new is handed over.
  final Future<BackupPolicy?> Function() policy;

  /// Whether automatic backup is on now, read before every chunk: nothing new is handed over once
  /// the person turned it off.
  final Future<bool> Function() automatic;

  /// Whether the account is confirmed signed out (revoked by the server, or no tokens kept), as
  /// distinct from a session that is merely not the active one any more. Only a confirmed sign-out
  /// purges the account's uploads after a handoff.
  final Future<bool> Function() signedOut;

  /// The items whose chunks the start of the run could not put in order ([NativeReconciled.held]):
  /// nothing new is handed over for them in this run.
  final Set<String> held;

  static Future<bool> _always() async => true;

  final DateTime Function() _clock;
  final Random _random;

  var _cap = 1 << 62;
  var _full = false;

  // Asked for once a wake, by whichever chunk needs it first.
  Future<({String token, DateTime? until})?>? _forced;
  var _refused = false;

  /// Whether the system took as much as it would: nothing more is worth staging or creating.
  bool get full => _full;

  static const _fullAnswer = UploadFailed(
    UploadFailureKind.handedOver,
    handoffFull: true,
  );
  static const _taken = UploadFailed(UploadFailureKind.handedOver);
  static const _switchedOff = UploadFailed(
    UploadFailureKind.handedOver,
    handoffFull: true,
    handoffStop: 'automatic-off',
  );
  static const _signedOut = UploadFailed(UploadFailureKind.signInRequired);
  static const _refusedSignIn = UploadFailed(
    UploadFailureKind.handedOver,
    handoffFull: true,
    handoffStop: signInRefused,
  );

  /// The handoff of [ResumableUploader].
  Future<UploadFailure> call(ChunkHandoffRequest request) async {
    final resource = ItemKeyCodec.decode(request.itemKey).resource;
    final url = server.resolve(request.path).toString();
    var length = min(request.length, _cap);
    try {
      if (_refused) return _refusedSignIn;
      // The old chunk of such an item may still go where the person does not want it: it is left
      // alone and nothing new is made for it until a later run has put it in order.
      if (held.contains(request.itemKey)) return _taken;
      if (!await automatic()) return _switchedOff;
      final current = await policy();
      if (current == null) return _taken;
      final transfer = NativeTransferPolicy.forResource(current, resource);
      var mine = await _chunksOf(request.itemKey);
      // Being full only stops items that hold nothing yet: one with a chunk in the journal is
      // what frees the room (a finished chunk is dropped, linked or followed by the next).
      if (_full && mine.isEmpty) return _fullAnswer;
      final stale = [
        for (final c in mine)
          if (c.url != url) c,
      ];
      if (stale.any((c) => c.running)) {
        // Another upload's task: stopped before anything is decided, or left alone.
        if (!await uploads.quiesce(accountKey, request.itemKey)) return _taken;
        mine = await _chunksOf(request.itemKey);
      }
      for (final chunk in mine.where((c) => c.url != url)) {
        // Refused when its task runs now: it is not ours to drop and nothing is written beside it.
        if (!await uploads.acknowledge(chunk)) return _taken;
      }
      final same = [
        for (final c in mine)
          if (c.url == url) c,
      ];
      if (same.any((c) => c.running)) return _taken;
      for (final chunk in same) {
        final verdict = await _decide(chunk, request, transfer);
        switch (verdict) {
          case _Done(:final answer):
            return answer;
          case _CutAgain(:final bytes):
            length = min(length, bytes);
            _cap = min(_cap, bytes);
          case _Next():
            break;
        }
      }
      return await _cut(request, transfer, url, length);
    } on NativeBusy {
      _full = true;
      return _fullAnswer;
    } on Object {
      // The channel is not there or broke: nothing was sent, and no photo is at fault.
      return const UploadFailed(
        UploadFailureKind.handedOver,
        handoffFull: true,
        handoffStop: 'error',
      );
    }
  }

  /// Whether the system holds a chunk of [itemKey]: such an item is always worked first and never
  /// turned away for the system being full.
  Future<bool> holdsChunk(String itemKey) async =>
      (await _chunksOf(itemKey)).isNotEmpty;

  Future<bool> _confirmedSignedOut() async {
    try {
      return await signedOut();
    } on Object {
      return false;
    }
  }

  Future<List<NativeChunk>> _chunksOf(String itemKey) async => [
    for (final chunk in await uploads.list(accountKey))
      if (chunk.itemKey == itemKey) chunk,
  ];

  /// What to do with one chunk of the upload the request is for.
  Future<_Verdict> _decide(
    NativeChunk chunk,
    ChunkHandoffRequest request,
    NativeTransferPolicy transfer,
  ) async {
    if (chunk.offset != request.offset) {
      // Behind (or ahead of) where the server stands: nobody can use it as it is.
      if (!await uploads.acknowledge(chunk)) return const _Done(_taken);
      return const _Next();
    }
    final result = chunk.result;
    if (result is NativeRefused) {
      if (!await uploads.acknowledge(chunk)) return const _Done(_taken);
      return switch (result.status) {
        413 when chunk.length > smallChunkBytes => const _CutAgain(
          smallChunkBytes,
        ),
        409 || 412 || 416 => const _Next(),
        final status => _Done(UploadFailed(_refusedAs(status))),
      };
    }
    if (result is NativeRetryLater && result.status == 507) {
      if (!await uploads.acknowledge(chunk)) return const _Done(_taken);
      return _Done(
        UploadServerFailure(status: 507, problemType: 'about:blank'),
      );
    }
    if (result is NativeRetryLater) {
      final wait = _waitLeft(chunk, result);
      if (wait != null) {
        return _Done(
          UploadServerFailure(
            status: result.status,
            problemType: 'about:blank',
            retryAfter: wait,
          ),
        );
      }
    }
    final resent = await resends.of(chunk.id);
    final refusedSends = resent?.refused ?? 0;
    final sends = chunk.attempt - refusedSends;
    if (result is! NativeCancelled &&
        result is! NativeAuthStale &&
        sends >= maxChunkAttempts - 1) {
      if (!await uploads.acknowledge(chunk)) return const _Done(_taken);
      return const _Done(UploadFailed(UploadFailureKind.stalled));
    }
    if (sends >= 1 &&
        chunk.length > smallChunkBytes &&
        (result is NativeNetwork ||
            result is NativeAccepted ||
            result is NativeRetryLater)) {
      if (!await uploads.acknowledge(chunk)) return const _Done(_taken);
      return const _CutAgain(smallChunkBytes);
    }
    ({String token, DateTime? until})? fresh;
    if (result is NativeAuthStale) {
      if (resent != null &&
          resent.attempt == chunk.attempt &&
          _refusedWhileGood(resent.until, chunk.finishedAt)) {
        _refused = true;
        await uploads.stopAll(accountKey, drop: true);
        await resends.clear();
        return const _Done(_refusedSignIn);
      }
      fresh = await (_forced ??= freshToken?.call());
    }
    final token = fresh?.token ?? await accessToken();
    final home = await _homeFor(chunk, transfer);
    if (token != null && home != null) {
      // The token and the move took time: the person may have turned backup off or changed the
      // network rule since. The chunk stays as it is; the next run's start puts it in order.
      final stopped = await _lastLook(
        transfer,
        ItemKeyCodec.decode(request.itemKey).resource,
      );
      if (stopped != null) return _Done(stopped);
      // Noted first: what it says holds only for the attempt the resubmit makes.
      if (result is NativeAuthStale) {
        await resends.save(chunk.id, (
          attempt: chunk.attempt + 1,
          refused: refusedSends + 1,
          until: fresh?.until,
        ));
      }
      if (await uploads.resubmit(home, 'Bearer $token')) {
        final settled = await _settledAfterHandover(
          request.itemKey,
          home.id,
          transfer,
          ItemKeyCodec.decode(request.itemKey).resource,
        );
        return _Done(settled ?? _taken);
      }
    }
    // Refused when its task runs now: it is not ours to drop.
    if (!await uploads.acknowledge(home ?? chunk)) return const _Done(_taken);
    return const _Next();
  }

  // A token that had run out by the time the server answered says nothing about the server.
  static bool _refusedWhileGood(DateTime? until, DateTime? answered) =>
      until != null && answered != null && answered.isBefore(until);

  /// The chunk where it may be sent again: in a session that allows no network the item's policy
  /// does not (a chunk made while mobile data was allowed is never resent over it after the person
  /// chose Wi-Fi only). Null when it cannot be moved there.
  Future<NativeChunk?> _homeFor(
    NativeChunk chunk,
    NativeTransferPolicy transfer,
  ) async {
    final now = NativeTransferPolicy.ofSession(chunk.session);
    if (now == null || !now.exceeds(transfer)) return chunk;
    if (!await uploads.move(chunk, accountKey, transfer)) return null;
    return (await uploads.list(accountKey))
        .where((c) => c.id == chunk.id)
        .firstOrNull;
  }

  /// How much of the server's `Retry-After` is left for [chunk], or null when it has passed or was
  /// never asked.
  Duration? _waitLeft(NativeChunk chunk, NativeRetryLater result) {
    final asked = result.retryAfter;
    final at = chunk.finishedAt;
    if (asked == null || asked <= 0 || at == null) return null;
    final until = at.add(Duration(milliseconds: (asked * 1000).round()));
    final left = until.difference(_clock());
    return left > Duration.zero ? left : null;
  }

  UploadFailureKind _refusedAs(int status) => switch (status) {
    403 => UploadFailureKind.forbidden,
    413 => UploadFailureKind.payloadTooLarge,
    404 || 410 => UploadFailureKind.uploadGone,
    _ => UploadFailureKind.contractViolation,
  };

  /// Drops what the system holds for [itemKey]: its upload is complete or the server holds the
  /// content, so a chunk that still runs is stopped and every chunk and its file goes. What cannot
  /// be dropped now (a task that does not stop in time) is left for the next run's tidying.
  Future<void> release(String itemKey) async {
    final mine = [
      for (final chunk in await uploads.list(accountKey))
        if (chunk.itemKey == itemKey) chunk,
    ];
    if (mine.isEmpty) return;
    final quiet =
        !mine.any((c) => c.running) ||
        await uploads.quiesce(accountKey, itemKey, timeout: _releaseWait);
    if (!quiet) return;
    for (final chunk in mine) {
      await uploads.acknowledge(chunk);
    }
  }

  static const _releaseWait = Duration(seconds: 3);

  /// Writes the next [length] bytes of the request into a chunk file and hands it over. A [NativeBusy]
  /// and any other error of the channel go to the caller; the chunk file never stays behind.
  Future<UploadFailure> _cut(
    ChunkHandoffRequest request,
    NativeTransferPolicy transfer,
    String url,
    int length,
  ) async {
    final last = request.last && length == request.length;
    final resource = ItemKeyCodec.decode(request.itemKey).resource;
    // A signed-out account makes no folder, no session and no file: the token is asked first.
    if (await accessToken() == null) return _signedOut;
    final directory = await uploads.directory(accountKey, transfer);
    final id = _newId();
    final name = 'chunk-$id';
    final file = File('$directory/$name');
    var submitted = false;
    try {
      switch (await _write(file, request.source, request.offset, length)) {
        case _Read.short:
          return const UploadFailed(UploadFailureKind.sourceChanged);
        case _Read.unreadable:
          return const UploadFailed(UploadFailureKind.sourceUnreadable);
        case _Read.noRoom:
          // The phone cannot hold the copy: the item is untouched and the run stops handing over.
          return const UploadFailed(
            UploadFailureKind.handedOver,
            handoffFull: true,
            handoffStop: 'waiting-for-space',
          );
        case _Read.ok:
          break;
      }
      // The last look before the hand-over: a sign-out since the first one must not get a chunk up.
      final token = await accessToken();
      if (token == null) return _signedOut;
      // Turned off, or moved to another network rule, while the chunk was written: nothing new
      // goes to the system. The file is deleted and the item is cut again by a later run.
      final stopped = await _lastLook(transfer, resource);
      if (stopped != null) return stopped;
      await uploads.submit(
        accountKey,
        transfer,
        id: id,
        itemKey: request.itemKey,
        file: name,
        url: url,
        offset: request.offset,
        length: length,
        headers: {
          'Upload-Offset': '${request.offset}',
          'Upload-Complete': last ? '?1' : '?0',
          'Content-Type': 'application/partial-upload',
        },
        authorization: 'Bearer $token',
      );
      submitted = true;
      // The system has the chunk: a setting changed while it was handed over (its stop-and-drop
      // may have listed the system's chunks before this one was in) is dealt with now. The change
      // is saved before its stop-and-drop lists the chunks, and these reads come after the submit,
      // so either the change saw this chunk or this look sees the change.
      final settled = await _settledAfterHandover(
        request.itemKey,
        id,
        transfer,
        resource,
      );
      if (settled != null) return settled;
      final String? after;
      try {
        after = await accessToken();
      } on Object {
        // The system has the chunk, and a refresh that failed is not a sign-out.
        return _taken;
      }
      if (after == null) {
        // Not the active session any more. Only a confirmed sign-out (revoked, or no tokens kept)
        // may take the account's uploads with it: a session that was merely replaced (another
        // account, a server switch, the same account open again) purges nothing.
        if (!await _confirmedSignedOut()) return _taken;
        // The account was signed out while the chunk went in, possibly after its purge: whatever was
        // made for it since goes too, and the run does not wait for a task that will never be sent.
        try {
          await uploads.purge(accountKey);
        } on Object {
          // The sign-out's own purge and the next start's retain are still to come.
        }
        return _signedOut;
      }
      return _taken;
    } finally {
      // After a submit that went through the platform owns the file; before it, or after a
      // refusal or an error, nobody else ever would.
      if (!submitted) await _delete(file);
    }
  }

  /// The look right before a chunk goes to the system: null when it may, else the answer. The
  /// switch is on and the saved policy still gives [resource] the network rule [transfer] was made
  /// for; a policy that is gone or unreadable, or that now asks for another rule, hands over nothing.
  Future<UploadFailure?> _lastLook(
    NativeTransferPolicy transfer,
    String resource,
  ) async {
    if (_refused) return _refusedSignIn;
    if (!await automatic()) return _switchedOff;
    final saved = await policy();
    if (saved == null ||
        NativeTransferPolicy.forResource(saved, resource) != transfer) {
      return _taken;
    }
    return null;
  }

  /// The look after a chunk is with the system, for a setting that changed while it was handed over:
  /// null when nothing did. Backup turned off: everything of the account stops and goes, as turning it
  /// off does. A network rule stricter than the chunk's session: the item's task stops and the chunk
  /// is dropped, for a later run to cut again. A policy that cannot be read leaves the chunk, which
  /// went by a rule that held when it was handed over.
  Future<UploadFailure?> _settledAfterHandover(
    String itemKey,
    String id,
    NativeTransferPolicy transfer,
    String resource,
  ) async {
    if (!await automatic()) {
      await uploads.stopAll(accountKey, drop: true);
      return _switchedOff;
    }
    final saved = await policy();
    if (saved == null ||
        !transfer.exceeds(NativeTransferPolicy.forResource(saved, resource))) {
      return null;
    }
    if (await uploads.quiesce(accountKey, itemKey)) {
      for (final chunk in await _chunksOf(itemKey)) {
        if (chunk.id == id) await uploads.acknowledge(chunk);
      }
    }
    return _taken;
  }

  Future<_Read> _write(
    File file,
    UploadSource source,
    int offset,
    int length,
  ) async {
    var count = 0;
    var sourceFailed = false;
    final stream = source
        .open(offset, length)
        .transform(
          StreamTransformer<List<int>, List<int>>.fromHandlers(
            handleData: (bytes, sink) {
              count += bytes.length;
              sink.add(bytes);
            },
            handleError: (error, stack, sink) {
              sourceFailed = true;
              sink.addError(error, stack);
            },
          ),
        );
    final sink = file.openWrite();
    try {
      await sink.addStream(stream);
      await sink.close();
    } on Object {
      try {
        await sink.close();
      } on Object {
        // The same failure again.
      }
      return sourceFailed ? _Read.unreadable : _Read.noRoom;
    }
    return count == length ? _Read.ok : _Read.short;
  }

  Future<void> _delete(File file) async {
    try {
      await file.delete();
    } on Object {
      // A file that is not there is what was wanted.
    }
  }

  String _newId() {
    final bytes = [for (var i = 0; i < 16; i++) _random.nextInt(256)];
    return [for (final b in bytes) b.toRadixString(16).padLeft(2, '0')].join();
  }
}

/// A [ResumableUploader] for a scheduled run: it hands appends to [handoff], and when an upload
/// is complete (or the server held the content all along) it releases the chunks the system still
/// keeps for the item, which are a second copy of the photo.
final class NativeHandoffUploader implements ResumableUploader {
  /// Wraps [inner], which must have been made with `handoff: handoff.call`.
  NativeHandoffUploader(this._inner, this._handoff);

  final ResumableUploader _inner;
  final NativeChunkHandoff _handoff;

  @override
  int get chunkBytes => _inner.chunkBytes;

  @override
  Future<UploadResult> upload({
    required String itemKey,
    required String blake3,
    required int size,
    required UploadSource source,
    Future<void>? cancel,
    PresenceChecked? presence,
    void Function(int bytes)? onProgress,
  }) async {
    // The system takes no more: no new upload is created and no copy is cut for nothing.
    if (_handoff.full && !await _handoff.holdsChunk(itemKey)) {
      return const UploadFailed(
        UploadFailureKind.handedOver,
        handoffFull: true,
      );
    }
    final result = await _inner.upload(
      itemKey: itemKey,
      blake3: blake3,
      size: size,
      source: source,
      cancel: cancel,
      presence: presence,
      onProgress: onProgress,
    );
    if (result is UploadCompleted || result is UploadAlreadyPresent) {
      try {
        await _handoff.release(itemKey);
      } on Object {
        // The next run's tidying finds them.
      }
    }
    return result;
  }

  @override
  Future<PresenceResult> checkPresence(
    Iterable<String> blake3, {
    Future<void>? cancel,
  }) => _inner.checkPresence(blake3, cancel: cancel);
}

enum _Read { ok, short, unreadable, noRoom }

sealed class _Verdict {
  const _Verdict();
}

/// The chunk is dealt with; the next one is looked at, or cut.
final class _Next extends _Verdict {
  const _Next();
}

/// The call ends with [answer].
final class _Done extends _Verdict {
  const _Done(this.answer);

  final UploadFailure answer;
}

/// The next chunk is cut at no more than [bytes].
final class _CutAgain extends _Verdict {
  const _CutAgain(this.bytes);

  final int bytes;
}
