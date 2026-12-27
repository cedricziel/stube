import 'dart:async';
import 'dart:io';
import 'dart:math';
import 'dart:typed_data';

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:path_provider/path_provider.dart';
import 'package:share_plus/share_plus.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_module/stube_module.dart' show SaveDialog;

import 'photos_jpeg_strip.dart';
import 'photos_webp_strip.dart';

/// The most bytes one copy may hold. A larger original is refused, not trimmed, so the disk a
/// copy can take is bounded; the stream is written as it arrives and never held in memory.
const photosSendCopyMaxBytes = 256 * 1024 * 1024;

/// The most bytes a copy of a video may hold: phones record several hundred megabytes a minute.
const photosSendCopyMaxVideoBytes = 2 * 1024 * 1024 * 1024;

/// The most photos and videos one share sheet is offered.
const photosShareMaxItems = 50;

/// The largest total a share of several may hold.
const photosShareMaxTotalBytes = 500 * 1024 * 1024;

/// How old a temporary copy must be before a sweep removes it: longer than any copy that is
/// still being sent.
const photosSendCopySweepAge = Duration(hours: 1);

/// How long a send waits for a body or a file to close once it is over.
const photosSendCopyTeardownWait = Duration(seconds: 2);

const _folder = 'stube-send-copy';
const _sniffBytes = 64;
const _longestName = 60;
const _flushAfterBytes = 1024 * 1024;

/// How a send ended.
enum PhotosSendCopyStatus {
  /// The platform confirmed that the person chose a destination in the share sheet.
  shared,

  /// The person closed the share sheet without choosing one.
  dismissed,

  /// The share sheet opened but the platform does not say whether anything was sent. The app
  /// does not claim it was.
  unconfirmed,

  /// The copy was added to this device's photo library. With motion it is one Live Photo.
  saved,

  /// The photo was added with its motion clip as a second file, a video next to it, because
  /// this device cannot keep the two as one Live Photo.
  savedWithVideo,

  /// The photo was added, but its motion clip could not be: the photo is in the library
  /// without its motion.
  savedWithoutMotion,

  /// The device would not let the app add to its photo library.
  permissionDenied,

  /// The device has no room for the copy.
  noSpace,

  /// The device cannot store this kind of file as a photo.
  unsupported,

  /// The person cancelled before the share sheet opened.
  cancelled,

  /// The account, the photo or the viewer changed first; nothing was shared.
  stale,

  /// The person asked for a copy without metadata and it could not be made: the photo is not a
  /// JPEG, or one this remover cannot rewrite with certainty. Nothing was shared, and the
  /// original is never sent in its place.
  metadataNotRemoved,

  /// The original is larger than [photosSendCopyMaxBytes], or several together are larger
  /// than [photosShareMaxTotalBytes].
  tooLarge,

  /// More than [photosShareMaxItems] were chosen; nothing was requested.
  tooMany,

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

/// One of several to share.
class PhotosSendItem {
  /// Creates the choice of [assetId].
  const PhotosSendItem({required this.assetId, this.video = false});

  /// The global id of the photo or video.
  final String assetId;

  /// Whether it is a video, which goes as the original alone.
  final bool video;
}

/// The way a share of several ended.
class PhotosSendSeveralResult {
  /// Creates the result [status].
  const PhotosSendSeveralResult(this.status, {this.failed = const []});

  /// How the share ended.
  final PhotosSendCopyStatus status;

  /// The ids that were not ready: not fetched, or, with
  /// [PhotosSendCopyStatus.metadataNotRemoved], not cleaned.
  final List<String> failed;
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

  /// Opens one sheet for all of [files].
  Future<PhotosCopyShareOutcome> shareAll(
    List<PhotosCopyFile> files, {
    Rect? origin,
  });
}

/// The native share sheets of Android and iOS, through `share_plus`.
///
/// It shares one file, and never a link, a text or a fallback such as mail or a download.
class SharePlusCopySharer implements PhotosCopySharer {
  /// Creates the platform sharer.
  const SharePlusCopySharer();

  @override
  Future<PhotosCopyShareOutcome> share(PhotosCopyFile file, {Rect? origin}) =>
      shareAll([file], origin: origin);

  @override
  Future<PhotosCopyShareOutcome> shareAll(
    List<PhotosCopyFile> files, {
    Rect? origin,
  }) async {
    final result = await SharePlus.instance.share(
      ShareParams(
        files: [
          for (final file in files)
            XFile(file.path, name: file.name, mimeType: file.mimeType),
        ],
        fileNameOverrides: [for (final file in files) file.name],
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

/// Why the device refused to store a copy.
enum PhotosCopySaveFailure {
  /// The app may not add to the photo library.
  permissionDenied,

  /// There is no room.
  noSpace,

  /// The file is not a photo the device can store.
  unsupported,

  /// Anything else.
  other,
}

/// A saver's refusal.
class PhotosCopySaveException implements Exception {
  /// Creates the refusal for [failure].
  const PhotosCopySaveException(this.failure);

  /// Why the copy was not stored.
  final PhotosCopySaveFailure failure;
}

/// The device's photo library, written to and never read.
///
/// Asking for access and saving are two steps, so the caller can look again at whether the
/// person still wants the copy after a permission prompt and before the one step that cannot
/// be undone.
abstract interface class PhotosCopySaver {
  /// Asks, if needed, for permission to add to the library, and says whether it was given.
  /// It never asks to read.
  Future<bool> requestAccess();

  /// Adds the file's bytes, unchanged, to the photo library, all or nothing: a copy that
  /// could not be stored completely is not left behind. Throws a [PhotosCopySaveException]
  /// when the device refuses.
  ///
  /// With a [motion] clip the photo is kept with its motion: as one Live Photo where the
  /// device has them, else as the photo and the clip as a video beside it. The result says
  /// which. A photo that landed but whose clip did not is [PhotosCopySaved.photoOnly]; a photo
  /// that did not land throws.
  Future<PhotosCopySaved> save(PhotosCopyFile file, {PhotosCopyFile? motion});

  /// Whether this device keeps a photo and its motion clip as one Live Photo. Where it does
  /// not, a motion clip is saved beside the photo as a video.
  bool get pairsLivePhotos;
}

/// How a saved photo landed in the library.
enum PhotosCopySaved {
  /// One photo, as it was asked.
  photo,

  /// A photo and its motion clip as one Live Photo.
  livePhoto,

  /// A photo and, beside it, its motion clip as a video.
  photoAndVideo,

  /// The photo, without the motion clip that could not be stored.
  photoOnly,
}

/// The channel to the app's own photo library code on each platform.
const photosSaveChannel = MethodChannel('dev.stube.photos/save');

/// The photo library of Android and iOS, through the app's own native code.
///
/// iOS adds a `PHAssetCreationRequest` from the file under add-only access. Android inserts
/// a pending `MediaStore` row, streams the file into it, publishes it only after the stream
/// closed, and deletes the row if anything failed. The file is copied byte for byte, so its
/// metadata stays in it.
class PlatformCopySaver implements PhotosCopySaver {
  /// Creates the saver over [channel]. [pairsLivePhotos] says whether this device keeps a
  /// photo and its clip as one Live Photo (iOS); where it does not, or where it refuses a pair,
  /// the clip is stored as a video beside the photo.
  const PlatformCopySaver({
    this.channel = photosSaveChannel,
    this._pairsLivePhotos,
  });

  /// The channel to the native code.
  final MethodChannel channel;

  final bool? _pairsLivePhotos;

  @override
  bool get pairsLivePhotos => _pairsLivePhotos ?? Platform.isIOS;

  @override
  Future<bool> requestAccess() async {
    try {
      return await channel.invokeMethod<bool>('requestAccess') ?? false;
    } on PlatformException {
      return false;
    } on MissingPluginException {
      return false;
    }
  }

  @override
  Future<PhotosCopySaved> save(
    PhotosCopyFile file, {
    PhotosCopyFile? motion,
  }) async {
    if (motion == null) {
      await _store(file);
      return PhotosCopySaved.photo;
    }
    if (pairsLivePhotos) {
      try {
        await _store(file, motion: motion);
        return PhotosCopySaved.livePhoto;
      } on PhotosCopySaveException catch (error) {
        // A pair the device refuses (the two do not belong together) is stored as two files;
        // any other refusal would refuse them as well.
        if (error.failure != PhotosCopySaveFailure.unsupported) rethrow;
      }
    }
    await _store(file);
    try {
      await _store(motion);
    } on Object {
      return PhotosCopySaved.photoOnly;
    }
    return PhotosCopySaved.photoAndVideo;
  }

  Future<void> _store(PhotosCopyFile file, {PhotosCopyFile? motion}) async {
    try {
      await channel.invokeMethod<void>('save', {
        'path': file.path,
        'name': file.name,
        'mimeType': file.mimeType,
        if (motion != null) 'motionPath': motion.path,
        if (motion != null) 'motionName': motion.name,
        if (motion != null) 'motionMimeType': motion.mimeType,
      });
    } on MissingPluginException {
      // No native side took the call, so nothing can have been stored.
      throw const PhotosCopySaveException(PhotosCopySaveFailure.other);
    } on PlatformException catch (error) {
      throw PhotosCopySaveException(switch (error.code) {
        'permission_denied' => PhotosCopySaveFailure.permissionDenied,
        'no_space' => PhotosCopySaveFailure.noSpace,
        'unsupported' => PhotosCopySaveFailure.unsupported,
        _ => PhotosCopySaveFailure.other,
      });
    }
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

  /// Whether a send gave [name] to a copy, alone or as one of several: the only names of
  /// this feature's own files in another folder, such as the share plugin's cache.
  static bool isCopyName(String name) =>
      _fileNames.contains(name.replaceFirst(RegExp(r' [1-9]\d?(?=\.|$)'), ''));

  static final Set<String> _fileNames = {
    for (final kind in [unknown, ..._kinds.values]) 'Photo${kind.extension}',
    for (final extension in ['', '.mp4', '.mov', '.webm', '.mkv', '.avi'])
      'Video$extension',
  };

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

  /// The kind of a motion clip that starts with [head]: a `QuickTime` movie, as an iPhone
  /// writes it, or an MP4.
  static PhotosCopyKind clip(List<int> head) {
    final brand = head.length >= 12
        ? String.fromCharCodes(head.sublist(4, 12))
        : '';
    return brand.startsWith('ftypqt')
        ? const PhotosCopyKind._('video/quicktime', '.mov')
        : const PhotosCopyKind._('video/mp4', '.mp4');
  }

  /// The kind of a file the library calls a video, from a signature in [head]: any ISO
  /// container whatever its brand, `QuickTime` without one, `WebM`, Matroska or AVI. Anything
  /// else stays [unknown]: no type is made up.
  static PhotosCopyKind video(List<int> head) {
    String text(int from, int to) =>
        head.length < to ? '' : String.fromCharCodes(head.sublist(from, to));
    final atom = text(4, 8);
    if (atom == 'ftyp') return clip(head);
    // Old `QuickTime` movies carry no brand.
    if (const {'moov', 'mdat', 'wide', 'free', 'skip'}.contains(atom)) {
      return const PhotosCopyKind._('video/quicktime', '.mov');
    }
    if (text(0, 4) == 'RIFF' && text(8, 12) == 'AVI ') {
      return const PhotosCopyKind._('video/x-msvideo', '.avi');
    }
    if (text(0, 4) != '\x1A\x45\xDF\xA3') return unknown;
    // The EBML header names its format in the DocType element, id 0x4282, whose length here
    // takes one byte.
    for (var i = 4; i + 3 <= head.length; i++) {
      if (head[i] != 0x42 || head[i + 1] != 0x82 || head[i + 2] < 0x80) {
        continue;
      }
      return switch (text(i + 3, i + 3 + head[i + 2] - 0x80)) {
        'webm' => const PhotosCopyKind._('video/webm', '.webm'),
        'matroska' => const PhotosCopyKind._('video/x-matroska', '.mkv'),
        _ => unknown,
      };
    }
    return unknown;
  }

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
        // What phones and cameras write; anything else stays unknown.
        'qt  ' => clip(head),
        'isom' ||
        'iso2' ||
        'iso4' ||
        'iso5' ||
        'iso6' ||
        'mp41' ||
        'mp42' ||
        'avc1' ||
        'M4V ' ||
        'MSNV' ||
        'XAVC' ||
        '3gp4' ||
        '3gp5' => clip(head),
        _ => unknown,
      };
    }
    return unknown;
  }
}

/// Downloads one selected rendition to a temporary file, offers it to the system share sheet and
/// removes the file afterwards, whatever happened.
///
/// The bytes are written exactly as the server sends them, so metadata such as the location
/// stays in the file. Nothing else is shared or fetched: a failed original is never replaced
/// by a smaller rendition, and no link is created.
class PhotosSendCopyService {
  /// Creates the service. [tempRoot] is the app's temporary directory.
  PhotosSendCopyService({
    required this.sharer,
    this.saver,
    this.archiveDialog,
    Future<Directory> Function()? tempRoot,
    this.maxBytes = photosSendCopyMaxBytes,
    this.maxVideoBytes = photosSendCopyMaxVideoBytes,
    this.maxTotalBytes = photosShareMaxTotalBytes,
    this.now = DateTime.now,
    Random? random,
    bool? sweepsShareCache,
    this.teardownWait = photosSendCopyTeardownWait,
    @visibleForTesting IOSink Function(File file)? openForWrite,
  }) : _openForWrite = openForWrite ?? _openFile,
       _tempRoot = tempRoot ?? getTemporaryDirectory,
       _random = random ?? Random.secure(),
       _sweepsShareCache = sweepsShareCache ?? Platform.isAndroid;

  /// The system share sheet.
  final PhotosCopySharer sharer;

  /// The device's photo library, or null where a copy cannot be saved.
  final PhotosCopySaver? saver;

  /// System file export, where the host supports saving album archives.
  final SaveDialog? archiveDialog;

  final _saved = <String>{};

  String _savedKey(AccountSession session, String assetId) =>
      '${session.record.server}|${session.record.accountId}|$assetId';

  /// Whether this run of the app already saved the photo [assetId] for [session]'s account.
  /// A second save adds a second copy, so the person is asked first; the library itself is
  /// never read, and another account or server never sees the hint.
  bool hasSaved(AccountSession session, String assetId) =>
      _saved.contains(_savedKey(session, assetId));

  /// The most bytes a copy of a photo may hold.
  final int maxBytes;

  /// The most bytes a copy of a video may hold.
  final int maxVideoBytes;

  /// The largest total [sendSeveral] offers.
  final int maxTotalBytes;

  /// The clock a sweep reads.
  final DateTime Function() now;

  /// How long closing the body and the file may take once a send is over. A source whose
  /// cancellation never completes is left behind after this, not waited for.
  final Duration teardownWait;

  final IOSink Function(File file) _openForWrite;
  final Future<Directory> Function() _tempRoot;
  final Random _random;

  /// Android's share plugin keeps its own copy of what it shares under `share_plus` in the
  /// cache, until the next share. A sweep clears an old one too.
  final bool _sweepsShareCache;

  /// Removes copies an earlier run left behind, such as after the app was killed while the
  /// share sheet was open. Only this feature's own files older than [age] go, so a send in
  /// progress stays: everything in its own folder, and in the share plugin's cache only the
  /// regular files named like a copy (`Photo.jpg`). A symbolic link is never followed; in its
  /// own folder the link itself goes, in the plugin's cache it stays. A send runs this first,
  /// so opening the viewer touches no storage.
  Future<void> sweep({Duration age = photosSendCopySweepAge}) async {
    try {
      final root = await _tempRoot();
      final cutoff = now().subtract(age);
      await _sweepFolder(Directory('${root.path}/$_folder'), cutoff);
      if (_sweepsShareCache) {
        await _sweepFolder(
          Directory('${root.path}/share_plus'),
          cutoff,
          ownNames: PhotosCopyKind.isCopyName,
        );
      }
    } on Object {
      // A sweep that cannot run leaves the files for the next one.
    }
  }

  Future<void> _sweepFolder(
    Directory folder,
    DateTime cutoff, {
    bool Function(String name)? ownNames,
  }) async {
    if (FileSystemEntity.typeSync(folder.path, followLinks: false) !=
        FileSystemEntityType.directory) {
      return;
    }
    for (final entry in folder.listSync(followLinks: false)) {
      try {
        if (ownNames != null) {
          final name = entry.uri.pathSegments.lastWhere((s) => s.isNotEmpty);
          if (entry is! File || !ownNames(name)) continue;
        }
        if (entry is Link || entry.statSync().modified.isBefore(cutoff)) {
          await _delete(entry);
        }
      } on Object {
        // An entry that cannot be read stays for the next sweep.
      }
    }
  }

  /// Fetches the original or requested preview of [assetId] with [client] and offers it to the share sheet.
  ///
  /// [transfer] cancels the fetch; [isCurrent] is read before every chunk and before the
  /// sheet opens, so a changed account or photo shares nothing.
  ///
  /// With [removeMetadata] the sheet is offered a rewritten JPEG instead of the original (see
  /// [stripJpegFile]). Any other type, and any JPEG the remover refuses, ends the send with
  /// [PhotosSendCopyStatus.metadataNotRemoved]; the original is never offered in its place, and
  /// it is deleted before the rewritten file is handed over.
  Future<PhotosSendCopyResult> send({
    required OwnerAlbumContentsClient client,
    required String assetId,
    required ThumbnailTransfer transfer,
    required bool Function() isCurrent,
    Rect? origin,
    bool removeMetadata = false,
    bool preview = false,
    bool video = false,
  }) => _deliver(
    preview: preview,
    video: video,
    client: client,
    assetId: assetId,
    transfer: transfer,
    isCurrent: isCurrent,
    deliver: (file, _, _, interrupted) async {
      var offered = file;
      if (removeMetadata) {
        final clean = await _withoutMetadata(file, interrupted);
        if (clean is PhotosSendCopyStatus) return clean;
        offered = clean as PhotosCopyFile;
        // Rewriting takes time: the person may have cancelled or the account changed.
        final early = interrupted();
        if (early != null) return early;
      }
      return _shared(await sharer.share(offered, origin: origin));
    },
  );

  /// Fetches [items] one after another with [client] and offers them to one share sheet, as
  /// numbered copies. It takes the choices of [send]; a video goes as its original, also
  /// with [preview].
  ///
  /// More than [photosShareMaxItems] request nothing, and more than [maxTotalBytes] in all
  /// offers nothing. With [removeMetadata], one that cannot be cleaned offers nothing. When
  /// only some could be fetched, [onPartial] is asked with how many are ready of how many;
  /// without a yes nothing is offered. [onProgress] is told how many are done.
  Future<PhotosSendSeveralResult> sendSeveral({
    required OwnerAlbumContentsClient client,
    required List<PhotosSendItem> items,
    required ThumbnailTransfer transfer,
    required bool Function() isCurrent,
    Rect? origin,
    bool removeMetadata = false,
    bool preview = false,
    void Function(int done, int total)? onProgress,
    Future<bool> Function(int ready, int total)? onPartial,
  }) async {
    if (items.length > photosShareMaxItems) {
      return const PhotosSendSeveralResult(PhotosSendCopyStatus.tooMany);
    }
    PhotosSendCopyStatus? interrupted() => transfer.isCancelled
        ? PhotosSendCopyStatus.cancelled
        : isCurrent()
        ? null
        : PhotosSendCopyStatus.stale;
    final failed = <String>[];
    Directory? folder;
    try {
      var early = interrupted();
      if (early != null) return PhotosSendSeveralResult(early);
      folder = await _newFolder();
      if (folder == null) {
        return const PhotosSendSeveralResult(PhotosSendCopyStatus.failed);
      }
      final ready = <PhotosCopyFile>[];
      final uncleaned = <String>[];
      var reason = PhotosSendCopyStatus.failed;
      var total = 0;
      for (final (index, item) in items.indexed) {
        early = interrupted();
        if (early != null) return PhotosSendSeveralResult(early);
        onProgress?.call(index, items.length);
        final own = Directory('${folder.path}/$index');
        await own.create();
        Object fetched;
        try {
          fetched = await _fetch(
            preview: preview && !item.video,
            ofVideo: item.video,
            client: client,
            assetId: item.assetId,
            transfer: transfer,
            isCurrent: isCurrent,
            folder: own,
            budget: maxTotalBytes - total,
          );
        } on StubeProblem catch (problem) {
          fetched = _statusOf(problem);
        } on Object {
          fetched = interrupted() ?? PhotosSendCopyStatus.failed;
        }
        if (fetched case final PhotosSendCopyStatus status) {
          if (status
              case PhotosSendCopyStatus.cancelled ||
                  PhotosSendCopyStatus.stale ||
                  PhotosSendCopyStatus.tooLarge ||
                  PhotosSendCopyStatus.signInRequired) {
            return PhotosSendSeveralResult(status);
          }
          reason = status;
          failed.add(item.assetId);
          continue;
        }
        var file = fetched as PhotosCopyFile;
        total += await File(file.path).length();
        if (removeMetadata) {
          final clean = await _withoutMetadata(file, interrupted);
          if (clean == PhotosSendCopyStatus.metadataNotRemoved) {
            uncleaned.add(item.assetId);
            await _delete(own);
            continue;
          }
          if (clean is PhotosSendCopyStatus) {
            return PhotosSendSeveralResult(clean);
          }
          file = clean as PhotosCopyFile;
        }
        ready.add(await _numbered(file, index + 1));
      }
      onProgress?.call(items.length, items.length);
      if (uncleaned.isNotEmpty) {
        return PhotosSendSeveralResult(
          PhotosSendCopyStatus.metadataNotRemoved,
          failed: uncleaned,
        );
      }
      if (ready.isEmpty) {
        return PhotosSendSeveralResult(reason, failed: failed);
      }
      if (failed.isNotEmpty) {
        final answer = await Future.any<bool>([
          onPartial?.call(ready.length, items.length) ?? Future.value(false),
          transfer.cancelled.then((_) => false),
        ]);
        if (!answer) {
          return PhotosSendSeveralResult(
            PhotosSendCopyStatus.cancelled,
            failed: failed,
          );
        }
      }
      early = interrupted();
      if (early != null) return PhotosSendSeveralResult(early);
      return PhotosSendSeveralResult(
        _shared(await sharer.shareAll(ready, origin: origin)),
        failed: failed,
      );
    } on Object {
      return PhotosSendSeveralResult(
        interrupted() ?? PhotosSendCopyStatus.failed,
      );
    } finally {
      if (folder != null) await _delete(folder);
    }
  }

  static PhotosSendCopyStatus _shared(PhotosCopyShareOutcome outcome) =>
      switch (outcome) {
        PhotosCopyShareOutcome.completed => PhotosSendCopyStatus.shared,
        PhotosCopyShareOutcome.dismissed => PhotosSendCopyStatus.dismissed,
        PhotosCopyShareOutcome.unknown => PhotosSendCopyStatus.unconfirmed,
      };

  /// Gives [file] its number among several: a sheet and its cache need distinct names.
  Future<PhotosCopyFile> _numbered(PhotosCopyFile file, int number) async {
    final dot = file.name.lastIndexOf('.');
    final name = dot < 0
        ? '${file.name} $number'
        : '${file.name.substring(0, dot)} $number${file.name.substring(dot)}';
    final renamed = await File(file.path)
        .rename('${File(file.path).parent.path}/$name');
    return PhotosCopyFile(
      path: renamed.path,
      name: name,
      mimeType: file.mimeType,
    );
  }

  /// A new folder for one run's copies, after a sweep; null where the feature's folder is
  /// not a real directory: a link there would send the copy, and its later deletion,
  /// somewhere else.
  Future<Directory?> _newFolder() async {
    await sweep();
    final root = await _tempRoot();
    final own = '${root.path}/$_folder';
    final kind = FileSystemEntity.typeSync(own, followLinks: false);
    if (kind != FileSystemEntityType.notFound &&
        kind != FileSystemEntityType.directory) {
      return null;
    }
    final folder = Directory('$own/${_uniqueName()}');
    await folder.create(recursive: true);
    return folder;
  }

  /// Rewrites the JPEG [file] without its metadata next to it, deletes [file] and returns the
  /// rewritten one, or the status that ended the attempt. Nothing is returned that was not
  /// verified, and a failure to delete the original ends the send.
  Future<Object> _withoutMetadata(
    PhotosCopyFile file,
    PhotosSendCopyStatus? Function() interrupted,
  ) async {
    if (file.mimeType != 'image/jpeg') {
      return PhotosSendCopyStatus.metadataNotRemoved;
    }
    final original = File(file.path);
    final folder = Directory('${original.parent.path}/private');
    await folder.create();
    final rewritten = File('${folder.path}/Photo.jpg');
    final result = await stripJpegFile(
      source: original,
      target: rewritten,
      isInterrupted: () => interrupted() != null,
    );
    switch (result) {
      case PhotosJpegInterrupted():
        return interrupted() ?? PhotosSendCopyStatus.cancelled;
      case PhotosJpegRefused():
        return PhotosSendCopyStatus.metadataNotRemoved;
      case PhotosJpegStripped():
        break;
    }
    await original.delete();
    if (original.existsSync()) return PhotosSendCopyStatus.failed;
    return PhotosCopyFile(
      path: rewritten.path,
      name: 'Photo.jpg',
      mimeType: 'image/jpeg',
    );
  }

  /// Fetches the original of [assetId] with [client] and adds it, unchanged, to the device's
  /// photo library. It takes the same steps as [send], and only the last differs: nothing is
  /// shared, and a photo whose type the device does not know is refused, not renamed.
  ///
  /// The saved photo gets the file name the server gives: its own name for who holds the file,
  /// and the time it was taken for who sees it only through a shared album.
  ///
  /// Until the library is asked to store the copy, a cancel, a changed account or a refused
  /// permission stops everything. Just before it is asked, [onCommitting] runs, and from then
  /// on the save cannot be undone: it is neither interrupted nor reported as not saved. An
  /// answer that does not say whether the copy landed is [PhotosSendCopyStatus.unconfirmed].
  ///
  /// With [withMotion] the photo's motion clip is fetched too, before anything is stored. A clip
  /// the server does not hand out (not found, not allowed) is left out and the photo is saved
  /// alone ([PhotosSendCopyStatus.savedWithoutMotion]); any other failure of the clip ends the
  /// save with nothing added. The device then keeps the two as
  /// one Live Photo ([PhotosSendCopyStatus.saved]) or, where it cannot, as the photo and a video
  /// ([PhotosSendCopyStatus.savedWithVideo]). A photo that landed while its clip did not is
  /// [PhotosSendCopyStatus.savedWithoutMotion].
  Future<PhotosSendCopyResult> save({
    required OwnerAlbumContentsClient client,
    required String assetId,
    required ThumbnailTransfer transfer,
    required bool Function() isCurrent,
    void Function()? onCommitting,
    bool withMotion = false,
    bool video = false,
  }) => _deliver(
    video: video,
    client: client,
    assetId: assetId,
    transfer: transfer,
    isCurrent: isCurrent,
    withMotion: withMotion,
    deliver: (file, motion, given, interrupted) async {
      final target = saver;
      // Without an extension the type is unknown, and a library cannot take that.
      if (target == null || file.name == 'Photo' || file.name == 'Video') {
        return PhotosSendCopyStatus.unsupported;
      }
      if (!await target.requestAccess()) {
        return PhotosSendCopyStatus.permissionDenied;
      }
      // The permission prompt takes as long as the person does.
      final early = interrupted();
      if (early != null) return early;
      onCommitting?.call();
      final PhotosCopySaved landed;
      try {
        final name = _savedName(given, file.name);
        landed = await target.save(
          PhotosCopyFile(path: file.path, name: name, mimeType: file.mimeType),
          motion: motion == null
              ? null
              : PhotosCopyFile(
                  path: motion.path,
                  name: _withExtension(name, motion.name),
                  mimeType: motion.mimeType,
                ),
        );
      } on PhotosCopySaveException catch (error) {
        return switch (error.failure) {
          PhotosCopySaveFailure.permissionDenied =>
            PhotosSendCopyStatus.permissionDenied,
          PhotosCopySaveFailure.noSpace => PhotosSendCopyStatus.noSpace,
          PhotosCopySaveFailure.unsupported => PhotosSendCopyStatus.unsupported,
          PhotosCopySaveFailure.other => PhotosSendCopyStatus.failed,
        };
      } on Object {
        return PhotosSendCopyStatus.unconfirmed;
      }
      _saved.add(_savedKey(client.session, assetId));
      return switch (landed) {
        PhotosCopySaved.photoAndVideo => PhotosSendCopyStatus.savedWithVideo,
        PhotosCopySaved.photoOnly => PhotosSendCopyStatus.savedWithoutMotion,
        PhotosCopySaved.photo ||
        PhotosCopySaved.livePhoto => PhotosSendCopyStatus.saved,
      };
    },
  );

  /// [name] with the extension of [other].
  static String _withExtension(String name, String other) =>
      '${name.substring(0, name.lastIndexOf('.'))}${other.substring(other.lastIndexOf('.'))}';

  /// The server's [given] name with the extension of [plain], which the bytes decided, or
  /// [plain] when no usable name was given. Nothing in it can name a folder.
  static String _savedName(String? given, String plain) {
    final dot = given?.lastIndexOf('.') ?? -1;
    final stem = (dot > 0 ? given!.substring(0, dot) : given ?? '')
        .replaceAll(RegExp(r'[\x00-\x1f\x7f/\\:*?"<>|]'), '_')
        .replaceFirst(RegExp(r'^[.\s]+'), '')
        .trimRight();
    if (stem.isEmpty) return plain;
    final short = String.fromCharCodes(stem.runes.take(_longestName));
    return '$short${plain.substring(plain.lastIndexOf('.'))}';
  }

  Future<PhotosSendCopyResult> _deliver({
    bool preview = false,
    bool withMotion = false,
    bool video = false,
    required OwnerAlbumContentsClient client,
    required String assetId,
    required ThumbnailTransfer transfer,
    required bool Function() isCurrent,
    required Future<PhotosSendCopyStatus> Function(
      PhotosCopyFile file,
      PhotosCopyFile? motion,
      String? givenName,
      PhotosSendCopyStatus? Function() interrupted,
    )
    deliver,
  }) async {
    PhotosSendCopyStatus? interrupted() => transfer.isCancelled
        ? PhotosSendCopyStatus.cancelled
        : isCurrent()
        ? null
        : PhotosSendCopyStatus.stale;
    Directory? folder;
    try {
      var early = interrupted();
      if (early != null) return PhotosSendCopyResult(early);
      folder = await _newFolder();
      if (folder == null) {
        return const PhotosSendCopyResult(PhotosSendCopyStatus.failed);
      }
      // Setting up the folder takes time: the person may have cancelled or the account
      // changed meanwhile, and then no request is made.
      early = interrupted();
      if (early != null) return PhotosSendCopyResult(early);
      final file = await _fetch(
        preview: preview,
        ofVideo: video,
        client: client,
        assetId: assetId,
        transfer: transfer,
        isCurrent: isCurrent,
        folder: folder,
      );
      if (file is PhotosSendCopyStatus) return PhotosSendCopyResult(file);
      // The clip's own answer must not rename the photo.
      final givenName = transfer.fileName;
      Object? clip;
      var motionMissing = false;
      if (withMotion) {
        try {
          clip = await _fetch(
            motion: true,
            client: client,
            assetId: assetId,
            transfer: transfer,
            isCurrent: isCurrent,
            folder: folder,
          );
        } on StubeProblem catch (problem) {
          // A clip this person cannot get (no access through a shared album, the pair is gone)
          // never keeps the photo from being saved; any other failure may pass, so it ends the
          // save for a retry.
          if (_statusOf(problem) != PhotosSendCopyStatus.unavailable) rethrow;
          motionMissing = true;
        }
        if (clip is PhotosSendCopyStatus) return PhotosSendCopyResult(clip);
      }
      if (transfer.isCancelled) {
        return const PhotosSendCopyResult(PhotosSendCopyStatus.cancelled);
      }
      if (!isCurrent()) {
        return const PhotosSendCopyResult(PhotosSendCopyStatus.stale);
      }
      final status = await deliver(
        file as PhotosCopyFile,
        clip as PhotosCopyFile?,
        givenName,
        interrupted,
      );
      return PhotosSendCopyResult(
        motionMissing && status == PhotosSendCopyStatus.saved
            ? PhotosSendCopyStatus.savedWithoutMotion
            : status,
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

  /// Writes the selected rendition into [folder] and returns its description, or the status that ended
  /// the fetch first.
  ///
  /// Waiting for the next chunk, a flush or the close also ends when the person cancels or the
  /// file cannot be written, so a stalled body cannot hold a send open.
  Future<Object> _fetch({
    bool preview = false,
    bool motion = false,
    bool ofVideo = false,
    required OwnerAlbumContentsClient client,
    required String assetId,
    required ThumbnailTransfer transfer,
    required bool Function() isCurrent,
    required Directory folder,
    int? budget,
  }) async {
    final interrupt = Completer<PhotosSendCopyStatus>();
    void interruptWith(PhotosSendCopyStatus status) {
      if (!interrupt.isCompleted) interrupt.complete(status);
    }

    unawaited(
      transfer.cancelled.then(
        (_) => interruptWith(PhotosSendCopyStatus.cancelled),
      ),
    );
    // Resolves to the status that ended the wait, or null when [work] finished first.
    Future<PhotosSendCopyStatus?> unlessInterrupted(Future<void> work) async {
      final first = await Future.any<Object?>([
        work.then<Object?>((_) => null),
        interrupt.future,
      ]);
      return first as PhotosSendCopyStatus?;
    }

    final stream = motion
        ? await client.getAssetMotion(assetId: assetId, transfer: transfer)
        : preview
        ? await client.getAssetThumbnail(
            assetId: assetId,
            variant: 'preview',
            transfer: transfer,
          )
        : await client.getAssetOriginal(assetId: assetId, transfer: transfer);
    final iterator = StreamIterator<List<int>>(stream);
    final head = BytesBuilder();
    IOSink? sink;
    PhotosCopyFile? described;
    var total = 0;
    var limit = maxBytes;
    final left = budget;
    int capped(int own) => left == null ? own : min(own, left);
    var pending = 0;
    // The flush, or the last flush and close, still running on the sink. A sink must not be
    // closed while it runs, so a send that ends early closes it once, after it settles.
    Future<void>? busy;
    var closing = false;
    Future<void> track(Future<void> work) {
      late final Future<void> tracked;
      tracked = work.whenComplete(() {
        if (identical(busy, tracked)) busy = null;
      });
      return busy = tracked;
    }

    void open() {
      final bytes = head.toBytes();
      final kind = motion
          ? PhotosCopyKind.clip(bytes)
          : ofVideo
          ? PhotosCopyKind.video(bytes)
          : PhotosCopyKind.of(bytes);
      final video = !motion && (ofVideo || kind.mimeType.startsWith('video/'));
      if (video) limit = maxVideoBytes;
      limit = capped(limit);
      final name =
          '${motion
              ? 'Motion'
              : video
              ? 'Video'
              : 'Photo'}${kind.extension}';
      described = PhotosCopyFile(
        path: '${folder.path}/$name',
        name: name,
        mimeType: kind.mimeType,
      );
      sink = _openCopy(described!);
      // A write that fails ends the send, also while the body has nothing more to say.
      unawaited(
        sink!.done.then<void>(
          (_) {},
          onError: (Object _) => interruptWith(PhotosSendCopyStatus.failed),
        ),
      );
      sink!.add(head.takeBytes());
    }

    try {
      while (true) {
        final step = await Future.any<Object>([
          iterator.moveNext(),
          interrupt.future,
        ]);
        if (step is PhotosSendCopyStatus) return step;
        if (interrupt.isCompleted) return await interrupt.future;
        if (step != true) break;
        if (transfer.isCancelled) return PhotosSendCopyStatus.cancelled;
        if (!isCurrent()) return PhotosSendCopyStatus.stale;
        // The source may reuse its buffer for the next chunk: keep our own copy.
        final chunk = Uint8List.fromList(iterator.current);
        total += chunk.length;
        if (total > (sink == null ? capped(maxVideoBytes) : limit)) {
          return PhotosSendCopyStatus.tooLarge;
        }
        final writing = sink;
        if (writing == null) {
          head.add(chunk);
          if (head.length >= _sniffBytes) open();
          // The first chunks are counted before the kind, and so the limit, is known.
          if (sink != null && total > limit) {
            return PhotosSendCopyStatus.tooLarge;
          }
          continue;
        }
        writing.add(chunk);
        pending += chunk.length;
        if (pending >= _flushAfterBytes) {
          final ended = await unlessInterrupted(track(writing.flush()));
          if (ended != null) return ended;
          pending = 0;
        }
      }
      if (total == 0) return PhotosSendCopyStatus.failed;
      if (sink == null) open();
      if (total > limit) return PhotosSendCopyStatus.tooLarge;
      final writing = sink!;
      closing = true;
      final ended = await unlessInterrupted(
        track(writing.flush().then((_) => writing.close())),
      );
      if (ended != null) return ended;
      sink = null;
      if (preview && !motion && !ofVideo) {
        return await _cleanPreview(
          described!,
          () => transfer.isCancelled
              ? PhotosSendCopyStatus.cancelled
              : isCurrent()
              ? null
              : PhotosSendCopyStatus.stale,
        );
      }
      return described!;
    } finally {
      await _bounded(iterator.cancel);
      if (sink != null) {
        final running = busy;
        await _bounded(
          () => closing && running != null
              ? running
              : running != null
              ? running
                    .then<void>((_) {}, onError: (Object _) {})
                    .then((_) => sink!.close())
              : sink!.close(),
        );
      }
    }
  }

  /// Rewrites the preview [copy] without the metadata a server may have stored with it. A
  /// server makes previews as JPEG, or as WebP. Anything else, or one that cannot be checked,
  /// is not handed on.
  Future<Object> _cleanPreview(
    PhotosCopyFile copy,
    PhotosSendCopyStatus? Function() interrupted,
  ) async {
    if (copy.mimeType == 'image/jpeg') {
      final clean = await _withoutMetadata(copy, interrupted);
      return clean == PhotosSendCopyStatus.metadataNotRemoved
          ? PhotosSendCopyStatus.unavailable
          : clean;
    }
    final file = File(copy.path);
    final clean = webpWithoutMetadata(await file.readAsBytes());
    if (clean == null) return PhotosSendCopyStatus.unavailable;
    await file.writeAsBytes(clean, flush: true);
    return copy;
  }

  IOSink _openCopy(PhotosCopyFile copy) => _openForWrite(File(copy.path));

  static IOSink _openFile(File file) => file.openWrite();

  /// Runs [action] and waits at most [teardownWait] for it, ignoring how it ends.
  Future<void> _bounded(Future<void> Function() action) async {
    try {
      final done = Future<void>.sync(action)..ignore();
      await done.timeout(teardownWait);
    } on Object {
      // Closing is best effort: the folder is deleted next whatever is left open.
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
