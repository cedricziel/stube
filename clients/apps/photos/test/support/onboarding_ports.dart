import 'dart:async';

import 'package:photos/backup/account_scope.dart';
import 'package:photos/backup/backup_access.dart';
import 'package:photos/backup/existing_device_folders.dart';
import 'package:photos/backup/library_source.dart'
    show LibraryAccess, LibraryAlbum;
import 'package:photos/photos_backup_album_choice.dart';
import 'package:photos/photos_backup_onboarding.dart';
import 'package:photos/photos_backup_setup_form.dart';

BackupAccess access(
  LibraryAccess media, {
  bool location = true,
  int? selected,
}) => BackupAccess(media: media, location: location, selectedCount: selected);

/// The onboarding flow's ports as a test fake: every call is recorded in order, and every
/// answer is held until the test completes it.
class FakePorts {
  final calls = <String>[];
  final reads = <Completer<BackupAccess>>[];
  final readScopes = <Object>[];
  final requests = <Completer<BackupAccess>>[];
  final counts = <BackupSetupCountRequest>[];
  final countReplies = <Completer<int>>[];
  final registrations = <BackupOnboardingSubmission>[];
  final registerReplies = <Completer<void>>[];
  final starts = <BackupOnboardingSubmission>[];
  final startReplies = <Completer<void>>[];
  var settingsOpened = 0;

  /// Makes opening the settings fail, or hold when [holdSettings] is set.
  Object? settingsFailure;
  var holdSettings = false;
  final settingsReplies = <Completer<void>>[];
  var deviceName = 'Pixel 8';

  /// The phone's albums, offered when set before [ports] is first read.
  List<LibraryAlbum>? albums;

  /// The Continue ports, present only when [withContinuing] is set before [ports] is first read.
  bool withContinuing = false;

  /// How the form names the phone in "Keep backing up automatically", set before [ports] is first
  /// read; null does not offer the choice.
  String? automaticPhone;
  Object continueSession = Object();
  final finds = <Completer<ExistingDeviceFolders>>[];
  final findScopes = <AccountScope>[];
  final prepares = <BackupContinueSubmission>[];
  final prepareReplies = <Completer<void>>[];

  /// The start of a prepared Continue, present only when [withContinueStart] is also set.
  bool withContinueStart = false;

  /// The pending Continue ports, given to the Continue ports when set before [ports] is read.
  PhotosBackupPendingPorts? pending;
  final continueStarts = <BackupContinueSubmission>[];
  final continueStartReplies = <Completer<void>>[];

  late final PhotosBackupOnboardingPorts ports = PhotosBackupOnboardingPorts(
    automaticPhone: automaticPhone,
    continuing: !withContinuing
        ? null
        : PhotosBackupContinuePorts(
            session: continueSession,
            pending: pending,
            find: (scope) {
              calls.add('find');
              findScopes.add(scope);
              final reply = Completer<ExistingDeviceFolders>();
              finds.add(reply);
              return reply.future;
            },
            prepareContinue: (submission) {
              calls.add('prepare');
              prepares.add(submission);
              final reply = Completer<void>();
              prepareReplies.add(reply);
              return reply.future;
            },
            startContinue: !withContinueStart
                ? null
                : (submission) {
                    calls.add('start-continue');
                    continueStarts.add(submission);
                    final reply = Completer<void>();
                    continueStartReplies.add(reply);
                    return reply.future;
                  },
          ),
    readAccess: (scope) {
      calls.add('read');
      readScopes.add(scope);
      final reply = Completer<BackupAccess>();
      reads.add(reply);
      return reply.future;
    },
    requestAccess: (scope) {
      calls.add('request');
      final reply = Completer<BackupAccess>();
      requests.add(reply);
      return reply.future;
    },
    showSettings: () async {
      calls.add('settings');
      settingsOpened++;
      if (holdSettings) {
        final reply = Completer<void>();
        settingsReplies.add(reply);
        await reply.future;
      }
      if (settingsFailure case final failure?) throw failure;
    },
    albums: albums == null
        ? null
        : (scope) => BackupSetupAlbums(
            list: () async => albums!,
            cover: (_) async => null,
          ),
    countItems: (request) {
      calls.add('count');
      counts.add(request);
      final reply = Completer<int>();
      countReplies.add(reply);
      return reply.future;
    },
    suggestedDeviceName: (_) => deviceName,
    registerDevice: (submission) {
      calls.add('register');
      registrations.add(submission);
      final reply = Completer<void>();
      registerReplies.add(reply);
      return reply.future;
    },
    startFirstRun: (submission) {
      calls.add('start');
      starts.add(submission);
      final reply = Completer<void>();
      startReplies.add(reply);
      return reply.future;
    },
  );
}
