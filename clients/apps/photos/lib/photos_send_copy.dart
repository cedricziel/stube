import 'dart:async';
import 'dart:io';
import 'dart:math';
import 'dart:typed_data';
import 'dart:ui' show Rect;

import 'package:flutter/foundation.dart';
import 'package:path_provider/path_provider.dart';
import 'package:share_plus/share_plus.dart';
import 'package:stube_core/stube_core.dart';

/// The most bytes one copy may hold. A larger original is refused, not trimmed, so the disk a
/// copy can take is bounded; the stream is written as it arrives and never held in memory.
const photosSendCopyMaxBytes = 256 * 1024 * 1024;

/// How old a temporary copy must be before a sweep removes it: longer than any copy that is
/// still being sent.
const photosSendCopySweepAge = Duration(hours: 1);

const _folder = 'stube-send-copy';
const _sniffBytes = 32;
const _flushAfterBytes = 1024 * 1024;

/// How a send ended.
enum PhotosSendCopyStatus {
  /// The person chose a destination in the share sheet.
  shared,

  /// The person closed the share sheet without choosing one.
  dismissed,

  /// The person cancelled before the share sheet opened.
  cancelled,

  /// The account, the photo or the viewer changed first; nothing was shared.
  stale,

  /// The original is larger than [photosSendCopyMaxBytes].
  tooLarge,

  /// The server does not hand out this original now (not found, not allowed).
  unavailable,

  /// The account must sign in again.
  signInRequired,

  /// The copy could not be fetched or stored.
  failed,
}

/// The way a send ended.
class PhotosSendCopyResult {
  /// Creates the result [status].
  const PhotosSendCopyResult(this.status);

  /// How the send ended.
  final PhotosSendCopyStatus status;
}

/// A temporary copy handed to the system share sheet.
class PhotosCopyFile {
  /// Creates the description of the file at [path].
  const PhotosCopyFile({
    required this.path,
    required this.name,
    required this.mimeType,
  });

  /// Where the temporary file lives.
  final String path;

  /// The file name the receiver sees.
  final String name;

  /// What the bytes are, from their own signature.
  final String mimeType;
}

/// What the system share sheet answered.
enum PhotosCopyShareOutcome {
  /// The person picked a destination.
  completed,

  /// The person closed the sheet.
  dismissed,

  /// The platform does not say.
  unknown,
}

/// The system share sheet.
abstract interface class PhotosCopySharer {
  /// Opens the native sheet for [file] and completes when it closes. [origin] anchors it on
  /// a tablet.
  Future<PhotosCopyShareOutcome> share(PhotosCopyFile file, {Rect? origin});
}

/// The native share sheets of Android and iOS, through `share_plus`.
///
/// It shares one file, and never a link, a text or a fallback such as mail or a download.
class SharePlusCopySharer implements PhotosCopySharer {
  /// Creates the platform sharer.
  const SharePlusCopySharer();

  @override
  Future<PhotosCopyShareOutcome> share(
    PhotosCopyFile file, {
    Rect? origin,
  }) async {
    final result = await SharePlus.instance.share(
      ShareParams(
        files: [XFile(file.path, name: file.name, mimeType: file.mimeType)],
        fileNameOverrides: [file.name],
        sharePositionOrigin: origin,
        downloadFallbackEnabled: false,
        mailToFallbackEnabled: false,
      ),
    );
    return switch (result.status) {
      ShareResultStatus.success => PhotosCopyShareOutcome.completed,
      ShareResultStatus.dismissed => PhotosCopyShareOutcome.dismissed,
      ShareResultStatus.unavailable => PhotosCopyShareOutcome.unknown,
    };
  }
}

/// What a file's first bytes say it is.
@immutable
class PhotosCopyKind {
  const PhotosCopyKind._(this.mimeType, this.extension);

  /// The media type.
  final String mimeType;

  /// The file extension, with its dot, or empty when the bytes are not recognized.
  final String extension;

  /// A file whose signature is not known.
  static const unknown = PhotosCopyKind._('application/octet-stream', '');

  static const _kinds = {
    'jpeg': PhotosCopyKind._('image/jpeg', '.jpg'),
    'png': PhotosCopyKind._('image/png', '.png'),
    'gif': PhotosCopyKind._('image/gif', '.gif'),
    'webp': PhotosCopyKind._('image/webp', '.webp'),
    'heic': PhotosCopyKind._('image/heic', '.heic'),
    'heif': PhotosCopyKind._('image/heif', '.heif'),
    'avif': PhotosCopyKind._('image/avif', '.avif'),
    'tiff': PhotosCopyKind._('image/tiff', '.tiff'),
  };

  /// The kind [head] (the first bytes of a file) starts like.
  static PhotosCopyKind of(List<int> head) {
    bool starts(List<int> signature) =>
        head.length >= signature.length &&
        Iterable<int>.generate(signature.length)
            .every((i) => head[i] == signature[i]);
    String text(int from, int to) =>
        head.length < to ? '' : String.fromCharCodes(head.sublist(from, to));
    if (starts(const [0xFF, 0xD8, 0xFF])) return _kinds['jpeg']!;
    if (starts(const [0x89, 0x50, 0x4E, 0x47])) return _kinds['png']!;
    if (text(0, 4) == 'GIF8') return _kinds['gif']!;
    if (text(0, 4) == 'RIFF' && text(8, 12) == 'WEBP') return _kinds['webp']!;
    if (starts(const [0x49, 0x49, 0x2A, 0x00]) ||
        starts(const [0x4D, 0x4D, 0x00, 0x2A])) {
      return _kinds['tiff']!;
    }
    if (text(4, 8) == 'ftyp') {
      return switch (text(8, 12)) {
        'heic' || 'heix' || 'hevc' || 'hevx' => _kinds['heic']!,
        'mif1' || 'msf1' || 'heim' || 'heis' => _kinds['heif']!,
        'avif' || 'avis' => _kinds['avif']!,
        _ => unknown,
      };
    }
    return unknown;
  }
}

/// Downloads one original to a temporary file, offers it to the system share sheet and
/// removes the file afterwards, whatever happened.
///
/// The bytes are written exactly as the server sends them, so metadata such as the location
/// stays in the file. Nothing else is shared or fetched: a failed original is never replaced
/// by a smaller rendition, and no link is created.
class PhotosSendCopyService {
  /// Creates the service. [tempRoot] is the app's temporary directory.
  PhotosSendCopyService({
    required this.sharer,
    Future<Directory> Function()? tempRoot,
    this.maxBytes = photosSendCopyMaxBytes,
    this.now = DateTime.now,
    Random? random,
    bool? sweepsShareCache,
  }) : _tempRoot = tempRoot ?? getTemporaryDirectory,
       _random = random ?? Random.secure(),
       _sweepsShareCache = sweepsShareCache ?? Platform.isAndroid;

  /// The system share sheet.
  final PhotosCopySharer sharer;

  /// The most bytes a copy may hold.
  final int maxBytes;

  /// The clock a sweep reads.
  final DateTime Function() now;

  final Future<Directory> Function() _tempRoot;
  final Random _random;

  /// Android's share plugin keeps its own copy of what it shares under `share_plus` in the
  /// cache, until the next share. A sweep clears an old one too.
  final bool _sweepsShareCache;

  /// Removes copies an earlier run left behind, such as after the app was killed while the
  /// share sheet was open. Only files older than [age] go, so a send in progress stays. A send
  /// runs it first, so opening the viewer touches no storage.
  Future<void> sweep({Duration age = photosSendCopySweepAge}) async {
    try {
      final root = await _tempRoot();
      final cutoff = now().subtract(age);
      for (final folder in [
        Directory('${root.path}/$_folder'),
        if (_sweepsShareCache) Directory('${root.path}/share_plus'),
      ]) {
        if (!folder.existsSync()) continue;
        for (final entry in folder.listSync()) {
          if (entry.statSync().modified.isBefore(cutoff)) {
            await _delete(entry);
          }
        }
      }
    } on Object {
      // A sweep that cannot run leaves the files for the next one.
    }
  }

  /// Fetches the original of [assetId] with [client] and offers it to the share sheet.
  ///
  /// [transfer] cancels the fetch; [isCurrent] is read before every chunk and before the
  /// sheet opens, so a changed account or photo shares nothing.
  Future<PhotosSendCopyResult> send({
    required OwnerAlbumContentsClient client,
    required String assetId,
    required ThumbnailTransfer transfer,
    required bool Function() isCurrent,
    Rect? origin,
  }) async {
    Directory? folder;
    try {
      await sweep();
      final root = await _tempRoot();
      folder = Directory('${root.path}/$_folder/${_uniqueName()}');
      await folder.create(recursive: true);
      final file = await _fetch(
        client: client,
        assetId: assetId,
        transfer: transfer,
        isCurrent: isCurrent,
        folder: folder,
      );
      if (file is PhotosSendCopyStatus) return PhotosSendCopyResult(file);
      if (transfer.isCancelled) {
        return const PhotosSendCopyResult(PhotosSendCopyStatus.cancelled);
      }
      if (!isCurrent()) {
        return const PhotosSendCopyResult(PhotosSendCopyStatus.stale);
      }
      final outcome = await sharer.share(
        file as PhotosCopyFile,
        origin: origin,
      );
      return PhotosSendCopyResult(
        outcome == PhotosCopyShareOutcome.dismissed
            ? PhotosSendCopyStatus.dismissed
            : PhotosSendCopyStatus.shared,
      );
    } on StubeProblem catch (problem) {
      return PhotosSendCopyResult(_statusOf(problem));
    } on Object {
      return PhotosSendCopyResult(
        transfer.isCancelled
            ? PhotosSendCopyStatus.cancelled
            : !isCurrent()
            ? PhotosSendCopyStatus.stale
            : PhotosSendCopyStatus.failed,
      );
    } finally {
      if (folder != null) await _delete(folder);
    }
  }

  /// Writes the original into [folder] and returns its description, or the status that ended
  /// the fetch first.
  Future<Object> _fetch({
    required OwnerAlbumContentsClient client,
    required String assetId,
    required ThumbnailTransfer transfer,
    required bool Function() isCurrent,
    required Directory folder,
  }) async {
    final stream = await client.getAssetOriginal(
      assetId: assetId,
      transfer: transfer,
    );
    final iterator = StreamIterator<List<int>>(stream);
    final head = BytesBuilder(copy: false);
    IOSink? sink;
    PhotosCopyFile? described;
    var total = 0;
    var pending = 0;
    Future<void> open() async {
      final kind = PhotosCopyKind.of(head.toBytes());
      final name = 'Photo${kind.extension}';
      described = PhotosCopyFile(
        path: '${folder.path}/$name',
        name: name,
        mimeType: kind.mimeType,
      );
      sink = File(described!.path).openWrite();
      sink!.add(head.takeBytes());
    }

    try {
      while (await iterator.moveNext()) {
        if (transfer.isCancelled) return PhotosSendCopyStatus.cancelled;
        if (!isCurrent()) return PhotosSendCopyStatus.stale;
        final chunk = iterator.current;
        total += chunk.length;
        if (total > maxBytes) return PhotosSendCopyStatus.tooLarge;
        if (sink == null) {
          head.add(chunk);
          if (head.length >= _sniffBytes) await open();
          continue;
        }
        sink!.add(chunk);
        pending += chunk.length;
        if (pending >= _flushAfterBytes) {
          await sink!.flush();
          pending = 0;
        }
      }
      if (total == 0) return PhotosSendCopyStatus.failed;
      if (sink == null) await open();
      await sink!.flush();
      await sink!.close();
      sink = null;
      return described!;
    } finally {
      try {
        await iterator.cancel();
      } on Object {
        // The body is gone either way.
      }
      try {
        await sink?.close();
      } on Object {
        // The folder is deleted next.
      }
    }
  }

  PhotosSendCopyStatus _statusOf(StubeProblem problem) {
    if (problem.status == 401 ||
        problem.type == 'urn:stube:problem:unauthenticated') {
      return PhotosSendCopyStatus.signInRequired;
    }
    if (problem.type == 'urn:stube:problem:forbidden' ||
        problem.type == 'urn:stube:problem:not-found') {
      return PhotosSendCopyStatus.unavailable;
    }
    return PhotosSendCopyStatus.failed;
  }

  String _uniqueName() => [
    for (var i = 0; i < 8; i++)
      _random.nextInt(256).toRadixString(16).padLeft(2, '0'),
  ].join();

  Future<void> _delete(FileSystemEntity entity) async {
    try {
      await entity.delete(recursive: true);
    } on Object {
      // A file that cannot be removed now is removed by the next sweep.
    }
  }
}
