import 'dart:io';

import 'package:flutter/services.dart';

/// The free space of the volume a staging directory lives on (mobile-apps D6, step 2).
abstract interface class StagingSpaceBridge {
  /// The bytes an app can still write on the volume holding [path], which need not exist yet.
  Future<int> freeBytes(String path);
}

/// The free space could not be read. Carries no path, only a fixed code.
final class StagingSpaceFailure implements Exception {
  /// The platform gave no usable answer.
  const StagingSpaceFailure();

  @override
  String toString() => 'StagingSpaceFailure';
}

/// [StagingSpaceBridge] over the app's channel (`StagingSpacePlugin.kt` on Android,
/// `StagingSpace.swift` on iOS).
///
/// Anything but a non-negative whole number, a platform error and a missing plugin all end as [StagingSpaceFailure]: a figure that cannot be read is never
/// taken to mean "plenty" or "none".
final class MethodChannelStagingSpaceBridge implements StagingSpaceBridge {
  /// The bridge on the app's channel.
  const MethodChannelStagingSpaceBridge();

  static const _channel = MethodChannel('dev.stube.photos/staging_space');

  @override
  Future<int> freeBytes(String path) async {
    final Object? answer;
    try {
      answer = await _channel.invokeMethod<Object?>('freeBytes', {
        'path': path,
      });
    } on PlatformException {
      throw const StagingSpaceFailure();
    } on MissingPluginException {
      throw const StagingSpaceFailure();
    }
    if (answer is! int || answer < 0) throw const StagingSpaceFailure();
    return answer;
  }
}

/// The `freeBytes` callback of `stageResource` and `stageBackup`, answering for the volume
/// that holds [directory]. It asks again on every call, so the figure is never older than the
/// probe that needs it. [reserve] bytes are kept back from the answer (never below zero): room that
/// another writer on the same volume will need, such as the copies the system's background sessions
/// are handed.
Future<int> Function() freeBytesOf(
  Directory directory, {
  StagingSpaceBridge bridge = const MethodChannelStagingSpaceBridge(),
  int reserve = 0,
}) => () async {
  final free = await bridge.freeBytes(directory.path);
  return free > reserve ? free - reserve : 0;
};
