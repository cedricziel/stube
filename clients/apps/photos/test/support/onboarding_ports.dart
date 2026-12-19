import 'dart:async';

import 'package:photos/backup/backup_access.dart';
import 'package:photos/backup/library_source.dart' show LibraryAccess;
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
  var deviceName = 'Pixel 8';

  late final PhotosBackupOnboardingPorts ports = PhotosBackupOnboardingPorts(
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
    openSettings: () async {
      calls.add('settings');
      settingsOpened++;
    },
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
