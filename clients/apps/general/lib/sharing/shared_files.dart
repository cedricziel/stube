import 'dart:async';
import 'dart:io';

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';

import 'share_upload.dart';

/// A share another app made, as the platform announces it: how many files, and which share.
final class SharedFilesAnnouncement {
  /// A share of [count] files, named [generation] by the platform.
  const SharedFilesAnnouncement({
    required this.generation,
    required this.count,
  });

  /// Tells the platform which share is meant, so a newer one is never mistaken for it.
  final int generation;

  /// How many files it holds.
  final int count;
}

/// Where the files other apps shared to Hub arrive (mobile-apps task 26.2c).
///
/// Nothing here is a path or an address: the platform keeps the addresses and Dart asks for a
/// file by its index. A file is read only by [stage], which the person's Send starts.
abstract interface class SharedFilesSource {
  /// The share nobody was told about yet, once; null when there is none.
  Future<SharedFilesAnnouncement?> take();

  /// The files of share [generation] for the review, in share order; null when it is gone.
  Future<List<SharedFileInfo>?> describe(int generation);

  /// Copies file [index] of share [generation] into the private cache; null when it cannot be.
  Future<StagedCopy?> stage(int generation, int index);

  /// Forgets the share and deletes every copy.
  Future<void> discard();

  /// Fires when a share arrived while the app was already running.
  Stream<void> get arrivals;
}

/// The Android intake `MainActivity` owns (`SharedFiles.kt`): one `ACTION_SEND` or
/// `ACTION_SEND_MULTIPLE` of `application/pdf` with `content:` streams the sender granted. Other
/// platforms have no such channel, so there is never anything to take.
final class PlatformSharedFiles implements SharedFilesSource {
  /// Creates the intake and starts listening for shares while the app runs.
  PlatformSharedFiles() {
    _channel.setMethodCallHandler((call) async {
      if (call.method == 'arrived' && !_arrivals.isClosed) _arrivals.add(null);
    });
  }

  static const _channel = MethodChannel('dev.stube.general/shared_files');
  final _arrivals = StreamController<void>.broadcast();

  @override
  Stream<void> get arrivals => _arrivals.stream;

  @override
  Future<SharedFilesAnnouncement?> take() async {
    try {
      final reply = await _channel.invokeMapMethod<String, Object?>('take');
      final generation = reply?['generation'];
      final count = reply?['count'];
      if (generation is! int || count is! int || count < 1 || count > 20) {
        return null;
      }
      return SharedFilesAnnouncement(generation: generation, count: count);
    } on Object {
      // No channel on this platform, or the engine is going away: nothing was shared.
      return null;
    }
  }

  @override
  Future<List<SharedFileInfo>?> describe(int generation) async {
    try {
      final reply = await _channel.invokeListMethod<Object?>('describe', {
        'generation': generation,
      });
      if (reply == null) return null;
      final files = <SharedFileInfo>[];
      for (final entry in reply) {
        if (entry is! Map) return null;
        final index = entry['index'];
        final name = entry['name'];
        final type = entry['type'];
        final size = entry['size'];
        if (index != files.length ||
            name is! String ||
            type is! String ||
            (size != null && size is! int)) {
          return null;
        }
        files.add(
          SharedFileInfo(
            index: files.length,
            name: name,
            type: type,
            size: size as int?,
          ),
        );
      }
      return files;
    } on Object {
      return null;
    }
  }

  @override
  Future<StagedCopy?> stage(int generation, int index) async {
    try {
      final reply = await _channel.invokeMapMethod<String, Object?>('stage', {
        'generation': generation,
        'index': index,
      });
      final path = reply?['path'];
      final size = reply?['size'];
      if (path is! String || size is! int || size < 0) return null;
      return StagedCopy(File(path), size);
    } on Object {
      return null;
    }
  }

  @override
  Future<void> discard() async {
    try {
      await _channel.invokeMethod<void>('discard');
    } on Object {
      // Nothing to delete on this platform, or the engine is going away.
    }
  }
}

/// A share the person has not reviewed yet.
final class SharedFilesOffer {
  /// An offer of the share [announcement] describes, held by [source].
  const SharedFilesOffer(this.source, this.announcement);

  /// Where the files are, until the share is discarded.
  final SharedFilesSource source;

  /// Which share it is and how many files it holds.
  final SharedFilesAnnouncement announcement;
}

/// The one share the app holds, in memory, until the signed-in screen takes it.
///
/// A share with no host to hand it to is discarded unread: the manifest filter is off until one
/// exists, but `MainActivity` is exported and any app can send it a PDF. A newer share replaces
/// an older one that was not taken ([SharedFilesSource] has already deleted that share's
/// copies), [take] forgets what it returns, and [clear] drops the share and asks the platform to
/// delete every copy. Nothing is written anywhere and nothing is logged.
final class SharedFilesInbox extends ChangeNotifier {
  /// Creates the inbox; [hasHost] says whether any module can take a finished share now.
  SharedFilesInbox({required this.hasHost});

  /// Whether a host that can take completed uploads exists.
  final bool Function() hasHost;

  SharedFilesOffer? _offer;
  SharedFilesSource? _lastSource;
  int _generation = 0;

  /// Whether a share is waiting.
  bool get hasPending => _offer != null;

  /// Accepts a platform reply only while the session it was asked in is still active.
  Future<void> receive(SharedFilesSource source) async {
    final generation = _generation;
    _lastSource = source;
    final announcement = await source.take();
    if (announcement == null) return;
    if (generation != _generation) {
      await source.discard();
      return;
    }
    if (!hasHost()) {
      await source.discard();
      return;
    }
    _offer = SharedFilesOffer(source, announcement);
    notifyListeners();
  }

  /// The waiting share, now forgotten here; the caller owns it and must discard it; null when
  /// none.
  SharedFilesOffer? take() {
    final offer = _offer;
    _offer = null;
    return offer;
  }

  /// Drops the waiting share and any outstanding platform read, and deletes every copy.
  void clear() {
    _generation++;
    _offer = null;
    final source = _lastSource;
    if (source != null) unawaited(source.discard());
  }

  @override
  void dispose() {
    clear();
    super.dispose();
  }
}
