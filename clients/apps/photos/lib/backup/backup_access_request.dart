import 'dart:io' show Platform;

import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photo_manager/photo_manager.dart';

import 'backup_access.dart';
import 'library_source.dart';

/// Raises the system's permission prompts for backup. Only [BackupAccessFlow] calls it, and only
/// after the person has read the explanation and chosen to continue.
abstract interface class BackupAccessRequester {
  /// Asks for photos and videos, and for their location, in the system's own prompts.
  Future<void> request();
}

/// Opens the phone's settings page of this app, where the person can change what was allowed.
/// It is not a prompt and changes nothing itself.
abstract interface class AppSettingsOpener {
  /// Shows the app's page in the phone's settings.
  Future<void> open();
}

/// Whether the media-location permission is held; it never asks for it.
abstract interface class MediaLocationReader {
  /// True when Android's `ACCESS_MEDIA_LOCATION` is granted (and always on a platform without
  /// it, where nothing is redacted).
  Future<bool> granted();
}

/// [BackupAccessRequester] over photo_manager. This file holds the only prompt in the app: the
/// scan's own code cannot ask (`no_library_code_can_prompt_for_access`).
final class PhotoManagerBackupAccessRequester implements BackupAccessRequester {
  /// The system prompts, raised by [request] and by nothing else.
  const PhotoManagerBackupAccessRequester();

  @override
  Future<void> request() async {
    await PhotoManager.requestPermissionExtend(
      requestOption: const PermissionRequestOption(
        iosAccessLevel: IosAccessLevel.readWrite,
        androidPermission: AndroidPermission(
          type: RequestType.common,
          mediaLocation: true,
        ),
      ),
    );
  }
}

/// [AppSettingsOpener] over photo_manager. With the requester above it holds the only calls of
/// the plugin that touch permissions (`no_library_code_can_prompt_for_access`).
final class PhotoManagerAppSettingsOpener implements AppSettingsOpener {
  /// The settings page, opened by [open] and by nothing else.
  const PhotoManagerAppSettingsOpener();

  @override
  Future<void> open() => PhotoManager.openSetting();
}

/// [MediaLocationReader] over the Android plugin's `mediaLocation` check.
final class MediaStoreLocationReader implements MediaLocationReader {
  /// The reader on the app's channel; [isAndroid] tells whether the check applies.
  const MediaStoreLocationReader({this.isAndroid = _onAndroid});

  /// Whether this platform has the permission at all.
  final bool Function() isAndroid;

  static const _channel = MethodChannel('dev.stube.photos/media_store');

  static bool _onAndroid() => Platform.isAndroid;

  @override
  Future<bool> granted() async {
    if (!isAndroid()) return true;
    final answer = await _channel.invokeMethod<bool>('mediaLocation');
    if (answer == null) throw const FormatException('no reply');
    return answer;
  }
}

/// Reads the backup's access and, when asked, requests it.
final class BackupAccessFlow {
  /// A flow over the library [source], the [location] grant and the [requester].
  BackupAccessFlow({
    required this.source,
    required this.location,
    required this.requester,
  });

  /// The library whose access is read.
  final LibrarySource source;

  /// The media-location grant.
  final MediaLocationReader location;

  /// The prompts, raised only by [requestAfterExplanation].
  final BackupAccessRequester requester;

  /// The access as it is now. Never prompts.
  Future<BackupAccess> current() async {
    try {
      return BackupAccess(
        media: await source.access(),
        location: await location.granted(),
      );
    } on LibraryPlatformFailed {
      rethrow;
    } on Object catch (cause) {
      throw LibraryPlatformFailed(cause.runtimeType.toString());
    }
  }

  /// Requests what is missing, then reports what was granted; nothing when everything already
  /// is. Call it only after the person confirmed an explanation (see [askForBackupAccess]).
  Future<BackupAccess> requestAfterExplanation() async {
    final before = await current();
    if (before.media == LibraryAccess.full && before.location) return before;
    try {
      await requester.request();
    } on Object catch (cause) {
      throw LibraryPlatformFailed(cause.runtimeType.toString());
    }
    return current();
  }
}

/// Explains why backup needs access, then, only if the person chooses to continue, requests it.
/// Returns what was granted, or null when the person chose not now (nothing is requested).
Future<BackupAccess?> askForBackupAccess(
  BuildContext context,
  BackupAccessFlow flow,
) async {
  final proceed = await showDialog<bool>(
    context: context,
    builder: (_) => AlertDialog(
      title: const Text('Back up your photos and videos'),
      content: const Text(
        'Stube Photos reads your photos and videos to back them up to Stube. '
        'Android will now ask for access to them, then for the location saved '
        'in your photos, so they are backed up exactly as taken. You can '
        'share only some photos and videos instead, and then only those are '
        'backed up. '
        'Stube Photos never changes or deletes them.',
      ),
      actions: [
        TextButton(
          onPressed: () => Navigator.of(context).pop(false),
          child: const Text('Not now'),
        ),
        FilledButton(
          onPressed: () => Navigator.of(context).pop(true),
          child: const Text('Continue'),
        ),
      ],
    ),
  );
  if (proceed != true) return null;
  return flow.requestAfterExplanation();
}
