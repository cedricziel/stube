import 'dart:async';
import 'dart:io';

import 'package:stube_core/hashing.dart';
import 'package:stube_core/upload.dart';

import 'shared_uploads_host.dart';

/// One shared file as the platform describes it for review. It holds no path and no address.
final class SharedFileInfo {
  /// A file at [index] of the share.
  const SharedFileInfo({
    required this.index,
    required this.name,
    required this.type,
    this.size,
  });

  /// Its place in the share, which the platform keeps the address for.
  final int index;

  /// A name safe to show: no separator or control character.
  final String name;

  /// The type the platform says it has, such as `application/pdf`.
  final String type;

  /// The size the sender declared, or null; only for display, never trusted.
  final int? size;
}

/// A copy of one shared file in the app's private cache, which only this share uses.
final class StagedCopy {
  /// The copy [file] of [size] bytes.
  const StagedCopy(this.file, this.size);

  /// The private copy.
  final File file;

  /// Its size in bytes.
  final int size;
}

/// Uploads one hashed file, like `ResumableUploader.upload`.
typedef UploadFile = Future<UploadResult> Function({
  required String itemKey,
  required String blake3,
  required int size,
  required UploadSource source,
  Future<void>? cancel,
});

/// What stopped a share, for [shareProblemMessage].
enum ShareProblem {
  /// A quota is used up: see [ShareUploadStopped.scope].
  quota,

  /// The account may not upload here.
  forbidden,

  /// A file is larger than the server takes.
  tooLarge,

  /// The account has to sign in again.
  signIn,

  /// The server could not be reached or did not answer in time.
  offline,

  /// A shared file could not be read, or changed while it was.
  unreadable,

  /// A file is not what its type says, or Hub does not take that type.
  notSupported,

  /// Anything else.
  failed,
}

/// How [ShareUpload.run] ended.
sealed class ShareUploadResult {
  const ShareUploadResult();
}

/// Every file is on the server; the copies are gone.
final class ShareUploaded extends ShareUploadResult {
  /// The finished uploads in share order.
  const ShareUploaded(this.uploads);

  /// The uploads.
  final List<SharedUpload> uploads;
}

/// A file did not upload; the share stays so that a retry can finish it.
final class ShareUploadStopped extends ShareUploadResult {
  /// A stop for [problem]; [scope] names the quota for [ShareProblem.quota].
  const ShareUploadStopped(this.problem, {this.retryable = false, this.scope});

  /// What went wrong.
  final ShareProblem problem;

  /// Whether sending again can work.
  final bool retryable;

  /// `account`, `household` or `instance` for a quota, else null.
  final String? scope;

  /// The words the person reads.
  String get message => shareProblemMessage(problem, scope: scope);
}

/// The person (or the app) cancelled; nothing is left behind.
final class ShareUploadCancelled extends ShareUploadResult {
  /// The cancelled outcome.
  const ShareUploadCancelled();
}

/// The words for [problem]. A quota names its level; nothing here comes from the server's text.
String shareProblemMessage(ShareProblem problem, {String? scope}) =>
    switch (problem) {
      ShareProblem.quota => switch (scope) {
        'account' =>
          'Your storage is full. Delete files for good or ask a household '
              'admin for more space.',
        // Deleting frees a household's space only once the server cleans up.
        'household' =>
          "This household's storage is full. Ask a household admin for more "
              'space.',
        'instance' =>
          'The server is out of space. Ask whoever runs it to make room.',
        _ => 'There is no space left for this upload. Ask a household admin.',
      },
      ShareProblem.forbidden => "You can't upload files to this household.",
      ShareProblem.tooLarge => 'That file is larger than this server accepts.',
      ShareProblem.signIn => 'Your sign-in ended. Sign in again.',
      ShareProblem.offline =>
        "Couldn't reach the server. Check your connection and try again.",
      ShareProblem.unreadable => "Couldn't read a shared file. Share it again.",
      ShareProblem.notSupported => 'Only PDF files can be shared to Hub.',
      ShareProblem.failed => "Couldn't upload the file. Try again.",
    };

/// The signature a file of each type starts with. A type not listed here is refused.
const _signatures = <String, List<int>>{
  'application/pdf': [0x25, 0x50, 0x44, 0x46, 0x2D], // %PDF-
};

/// Uploads the files of one reviewed share, once, and removes every copy (mobile-apps task 26.2b).
///
/// Nothing runs before [run], which the person's Send starts. Each file is copied once by
/// [stage], checked and hashed here (BLAKE3, and the first bytes must be what its type says),
/// then uploaded through [upload], normally `ResumableUploader.upload`: it asks the server
/// first, so a file the server holds, or one an earlier pass finished, is not sent again. A file
/// that finished is not repeated by a retry, and a second [run] while one is going returns that
/// same run. The copies are deleted when everything is uploaded, on [cancel] and on [close];
/// after a failure they stay so a retry does not copy again. The share is only ever known to
/// this class by index: it never sees an address, and nothing here is logged.
final class ShareUpload {
  /// Prepares the upload of [files]. [shareId] makes the item keys unique to this share.
  ShareUpload({
    required this.shareId,
    required this.files,
    required this.stage,
    required this.discard,
    required this.upload,
  });

  /// Unique to this share; the upload client's item keys are built from it.
  final String shareId;

  /// The files to upload.
  final List<SharedFileInfo> files;

  /// Copies the file at an index into the private cache; null when it cannot be read.
  final Future<StagedCopy?> Function(int index) stage;

  /// Deletes every copy and forgets the share's addresses.
  final Future<void> Function() discard;

  /// Uploads one hashed file, like `ResumableUploader.upload`.
  final UploadFile upload;

  final _prepared = <int, ({StagedCopy copy, String blake3})>{};
  final _done = <int, SharedUpload>{};
  final _cancelled = Completer<void>();
  Future<ShareUploadResult>? _running;
  Future<void>? _closing;

  /// Whether [cancel] or [close] ended this share.
  bool get isClosed => _cancelled.isCompleted;

  /// Uploads every file that is not finished. Returns the run in progress when called twice.
  Future<ShareUploadResult> run() {
    if (isClosed) return Future.value(const ShareUploadCancelled());
    final running = _running ??= _run().whenComplete(() => _running = null);
    return running;
  }

  /// Stops the upload and deletes every copy; later calls do nothing.
  Future<void> cancel() => close();

  /// Stops any upload, deletes every copy and forgets the share. Safe to call twice.
  Future<void> close() => _closing ??= _close();

  Future<void> _close() async {
    if (!_cancelled.isCompleted) _cancelled.complete();
    try {
      await _running;
    } on Object {
      // The run ended on its own; there is nothing to wait for.
    }
    await _discard();
  }

  Future<void> _discard() async {
    _prepared.clear();
    try {
      await discard();
    } on Object {
      // A copy that cannot be deleted now is swept at the next start.
    }
  }

  Future<ShareUploadResult> _run() async {
    for (final file in files) {
      if (isClosed) return const ShareUploadCancelled();
      if (_done.containsKey(file.index)) continue;
      final ({StagedCopy copy, String blake3}) prepared;
      try {
        final found = _prepared[file.index] ??= await _prepare(file);
        prepared = found;
      } on _Stop catch (stop) {
        return isClosed ? const ShareUploadCancelled() : stop.result;
      }
      final UploadResult result;
      try {
        result = await upload(
          itemKey: '$shareId:${file.index}',
          blake3: prepared.blake3,
          size: prepared.copy.size,
          source: _FileSource(prepared.copy.file),
          cancel: _cancelled.future,
        );
      } on Object {
        return isClosed
            ? const ShareUploadCancelled()
            : const ShareUploadStopped(ShareProblem.failed, retryable: true);
      }
      switch (result) {
        case UploadCompleted(:final completion):
          _done[file.index] = SharedUpload(
            name: file.name,
            type: file.type,
            blake3: prepared.blake3,
            size: prepared.copy.size,
            claimExpiresAt: completion.claimExpiresAt,
            uploadId: completion.uploadId,
          );
        case UploadAlreadyPresent(:final claimExpiresAt):
          _done[file.index] = SharedUpload(
            name: file.name,
            type: file.type,
            blake3: prepared.blake3,
            size: prepared.copy.size,
            claimExpiresAt: claimExpiresAt,
          );
        case UploadFailure():
          return isClosed ? const ShareUploadCancelled() : _stopped(result);
      }
    }
    if (isClosed) return const ShareUploadCancelled();
    final uploads = [for (final file in files) _done[file.index]!];
    await _discard();
    return ShareUploaded(uploads);
  }

  Future<({StagedCopy copy, String blake3})> _prepare(
    SharedFileInfo file,
  ) async {
    final signature = _signatures[file.type];
    if (signature == null) throw const _Stop(ShareProblem.notSupported);
    final StagedCopy? copy;
    try {
      copy = await stage(file.index);
    } on Object {
      throw const _Stop(ShareProblem.unreadable);
    }
    if (copy == null || isClosed) throw const _Stop(ShareProblem.unreadable);
    if (await FileSystemEntity.type(copy.file.path, followLinks: false) !=
        FileSystemEntityType.file) {
      throw const _Stop(ShareProblem.unreadable);
    }
    final hasher = Blake3Hasher();
    final head = <int>[];
    var length = 0;
    try {
      await for (final chunk in copy.file.openRead()) {
        if (isClosed) throw const _Stop(ShareProblem.unreadable);
        if (head.length < signature.length) {
          head.addAll(chunk.take(signature.length - head.length));
        }
        length += chunk.length;
        if (length > copy.size) throw const _Stop(ShareProblem.unreadable);
        hasher.update(chunk);
      }
    } on FileSystemException {
      throw const _Stop(ShareProblem.unreadable);
    }
    if (length != copy.size) throw const _Stop(ShareProblem.unreadable);
    if (head.length < signature.length) {
      throw const _Stop(ShareProblem.notSupported);
    }
    for (var i = 0; i < signature.length; i++) {
      if (head[i] != signature[i]) throw const _Stop(ShareProblem.notSupported);
    }
    return (copy: copy, blake3: hasher.finalizeHex());
  }

  ShareUploadStopped _stopped(UploadFailure failure) {
    if (failure is UploadServerFailure) {
      if (failure.status == 507) {
        return ShareUploadStopped(ShareProblem.quota, scope: failure.scope);
      }
      if (failure.status == 403) {
        return const ShareUploadStopped(ShareProblem.forbidden);
      }
      return ShareUploadStopped(
        ShareProblem.failed,
        retryable: failure.retryable,
      );
    }
    return switch (failure.kind) {
      UploadFailureKind.forbidden => const ShareUploadStopped(
        ShareProblem.forbidden,
      ),
      UploadFailureKind.payloadTooLarge => const ShareUploadStopped(
        ShareProblem.tooLarge,
      ),
      UploadFailureKind.signInRequired => const ShareUploadStopped(
        ShareProblem.signIn,
      ),
      UploadFailureKind.sourceChanged || UploadFailureKind.sourceUnreadable =>
        const ShareUploadStopped(ShareProblem.unreadable),
      UploadFailureKind.network ||
      UploadFailureKind.timedOut ||
      UploadFailureKind.sessionUnavailable ||
      UploadFailureKind.authRetry ||
      UploadFailureKind.busy => const ShareUploadStopped(
        ShareProblem.offline,
        retryable: true,
      ),
      _ => ShareUploadStopped(
        ShareProblem.failed,
        retryable: failure.retryable,
      ),
    };
  }
}

final class _Stop implements Exception {
  const _Stop(this.problem);

  final ShareProblem problem;

  ShareUploadStopped get result => ShareUploadStopped(problem);
}

final class _FileSource implements UploadSource {
  const _FileSource(this._file);

  final File _file;

  @override
  Stream<List<int>> open(int offset, int length) => length == 0
      ? const Stream.empty()
      : _file.openRead(offset, offset + length);
}
