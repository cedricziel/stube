import 'dart:io';

import 'package:flutter/services.dart';
import 'package:stube_photos/stube_photos.dart';

/// The native sheet retains the destination only for this export.
final class MacPhotosPanel implements PhotosArchivePanel {
  /// Creates the Hub save panel.
  const MacPhotosPanel();

  static const _channel = MethodChannel('dev.stube.general/photosArchive');
  static bool _busy = false;

  @override
  Future<Directory> createScratchDirectory() =>
      Directory.systemTemp.createTemp('stube-photos-');

  @override
  Future<bool> save({
    required String sourcePath,
    bool Function()? isCurrent,
    String? message,
  }) async {
    if (_busy || isCurrent == null || !isCurrent()) return false;
    _busy = true;
    try {
      _channel.setMethodCallHandler(
        (call) async =>
            call.method == 'current' &&
            call.arguments == sourcePath &&
            isCurrent(),
      );
      return await _channel.invokeMethod<bool>('save', {
            'path': sourcePath,
            'message': ?message,
          }) ??
          false;
    } finally {
      _channel.setMethodCallHandler(null);
      _busy = false;
    }
  }
}
