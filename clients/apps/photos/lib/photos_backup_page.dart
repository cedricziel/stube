import 'dart:async';

import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

import 'backup/backup_enrollment.dart';
import 'backup/backup_ledger.dart';
import 'photos_backup_status_controller.dart';
import 'photos_backup_status_screen.dart';

/// The Backup screen of one account on this phone, with its lifecycle (mobile-apps 18.1c).
///
/// It asks [resolve] which device this installation has enrolled, and shows the Backup status of
/// that device from its ledger, or says plainly that backup is not set up (no enrollment) or that
/// it cannot tell. It never enrols or scans, and a missing or unclear enrollment is never shown
/// as success.
///
/// It owns what [resolve] hands it: leaving the page closes the ledger, and an answer that
/// arrives after the page left (or after it was replaced) is closed unread. A different account
/// is a different page: give it a different key, and nothing of the old one reaches it.
class PhotosBackupPage extends StatefulWidget {
  /// Creates the page. [now] is the clock the waits and the last run are measured against.
  const PhotosBackupPage({
    required this.resolve,
    this.now = DateTime.now,
    super.key,
  });

  /// Finds this installation's enrollment for the account; see [resolveBackupEnrollment].
  final Future<BackupEnrollment> Function() resolve;

  /// The current time.
  final DateTime Function() now;

  @override
  State<PhotosBackupPage> createState() => _PhotosBackupPageState();
}

class _PhotosBackupPageState extends State<PhotosBackupPage> {
  BackupEnrollment? _found;
  PhotosBackupStatusController? _controller;
  BackupLedger? _ledger;
  var _generation = 0;

  @override
  void initState() {
    super.initState();
    unawaited(_look());
  }

  Future<void> _look() async {
    final generation = ++_generation;
    BackupEnrollment found;
    try {
      found = await widget.resolve();
    } on Object {
      found = const BackupEnrollmentUnresolved(
        BackupEnrollmentProblem.unreadable,
      );
    }
    if (!mounted || generation != _generation) {
      await _close(found is BackupEnrolled ? found.ledger : null);
      return;
    }
    final old = _release();
    PhotosBackupStatusController? controller;
    if (found is BackupEnrolled) {
      _ledger = found.ledger;
      controller = _controller = PhotosBackupStatusController(
        ledger: found.ledger,
        deviceId: found.deviceId,
        now: widget.now,
      );
      unawaited(controller.refresh());
    }
    setState(() => _found = found);
    await _close(old);
  }

  void _lookAgain() {
    setState(() => _found = null);
    unawaited(_look());
  }

  /// Ends the controller and hands back the ledger to close.
  BackupLedger? _release() {
    _controller?.dispose();
    _controller = null;
    final ledger = _ledger;
    _ledger = null;
    return ledger;
  }

  static Future<void> _close(BackupLedger? ledger) async {
    try {
      await ledger?.close();
    } on Object {
      // Closing is best effort; there is nothing left to show.
    }
  }

  @override
  void dispose() {
    _generation++;
    unawaited(_close(_release()));
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final found = _found;
    final controller = _controller;
    if (found is BackupEnrolled && controller != null) {
      return PhotosBackupStatusScreen(
        status: controller.status,
        onRetryFailed: controller.retryFailed,
        onReload: controller.refresh,
        now: widget.now,
      );
    }
    return Scaffold(
      appBar: AppBar(title: const Text('Backup')),
      body: SafeArea(
        child: switch (found) {
          null || BackupEnrolled() => const StubeLoading(
            label: "Looking for this phone's backup",
          ),
          BackupNotEnrolled() => StubeEmptyState(
            title: 'Backup is not set up on this phone',
            icon: 'photos',
            description:
                'Nothing is being backed up from this phone to this account.',
            action: _lookAgainButton(),
          ),
          BackupEnrollmentUnresolved(:final reason) => _Unresolved(
            message: _unresolvedMessage(reason),
            action: _lookAgainButton(),
          ),
        },
      ),
    );
  }

  Widget _lookAgainButton() => TextButton(
    key: const ValueKey('photos-backup-look-again'),
    onPressed: _lookAgain,
    child: const Text('Check again'),
  );
}

String _unresolvedMessage(BackupEnrollmentProblem reason) => switch (reason) {
  BackupEnrollmentProblem.severalDevices =>
    'Backup could not tell which device this phone is, so it shows nothing.',
  BackupEnrollmentProblem.otherAccount =>
    'The backup record on this phone belongs to another account.',
  BackupEnrollmentProblem.unreadable =>
    'The backup record on this phone could not be read.',
  BackupEnrollmentProblem.unavailable =>
    'This version of Photos cannot open the backup record on this phone.',
};

class _Unresolved extends StatelessWidget {
  const _Unresolved({required this.message, required this.action});

  final String message;
  final Widget action;

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    return Center(
      child: ConstrainedBox(
        constraints: BoxConstraints(maxWidth: tokens.breakpointCompact),
        child: ListView(
          padding: EdgeInsets.all(tokens.space4),
          children: <Widget>[
            StubeMessageBlock.error(message: message),
            Align(alignment: AlignmentDirectional.centerStart, child: action),
          ],
        ),
      ),
    );
  }
}
