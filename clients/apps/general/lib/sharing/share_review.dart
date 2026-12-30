import 'dart:async';
import 'dart:math';

import 'package:flutter/foundation.dart';
import 'package:stube_module/stube_module.dart' show uploadClaimMargin;

import '../texts/transfers_texts.dart';
import 'share_targets.dart';
import 'share_upload.dart';
import 'shared_files.dart';
import 'shared_uploads_host.dart';

/// Where the review of a share stands.
enum ShareReviewStep {
  /// Reading the files' names and the household's modules; nothing is copied.
  loading,

  /// Waiting for the person to choose a module, then Send.
  ready,

  /// No enabled, authorized module takes this type.
  noTarget,

  /// Hub does not take one of the shared types.
  notSupported,

  /// The share is gone or the server could not be asked.
  unavailable,

  /// Copying and uploading.
  sending,

  /// An upload stopped; the person may send again or cancel.
  stopped,

  /// The module has the uploads.
  done,

  /// Cancelled or ended by the app; every copy is deleted.
  closed,
}

/// Reads `GET /api/v1/ui/manifest` for the account's active household.
typedef ShareManifestReader = Future<Map<String, Object?>> Function();

typedef _Words = String Function(TransfersTexts says, String? language);

/// The review of one share before anything is copied or uploaded (mobile-apps task 26.2d).
///
/// [load] reads only what the platform says about the files and what the server's manifest says
/// about the household; no file is read. The person chooses a module among [targets] and Send
/// starts the one [ShareUpload]. [cancel] (or [dispose]) ends everything: it cancels a running
/// upload, deletes every copy and makes the platform forget the share. A review whose
/// [isCurrent] turned false (another household or account, a newer share) ends the same way.
final class ShareReview extends ChangeNotifier {
  /// Reviews [offer] for the household [householdId] on [host].
  ShareReview({
    required this.offer,
    required this.householdId,
    required this.readManifest,
    required this.host,
    required this.uploader,
    required this.isCurrent,
    this._now = DateTime.now,
  });

  /// The share, held by the platform.
  final SharedFilesOffer offer;

  /// The household the review is for.
  final String householdId;

  /// Reads the manifest of that household.
  final ShareManifestReader readManifest;

  /// The host that takes the finished uploads.
  final SharedUploadsHost host;

  /// Uploads one file, like `ResumableUploader.upload`.
  final UploadFile uploader;

  /// Whether the account and household this review started for are still the active ones.
  final bool Function() isCurrent;

  final DateTime Function() _now;

  ShareReviewStep _step = ShareReviewStep.loading;
  List<SharedFileInfo> _files = const [];
  List<ShareTarget> _targets = const [];
  ShareTarget? _selected;
  String? _householdName;
  _Words? _problem;
  bool _retryable = false;
  ShareUpload? _upload;
  Future<void>? _closing;

  /// Where the review stands.
  ShareReviewStep get step => _step;

  /// The shared files, once read.
  List<SharedFileInfo> get files => _files;

  /// The modules that can take the share, once read.
  List<ShareTarget> get targets => _targets;

  /// The module that will take the share: the only one, or the one the person chose; null until
  /// they choose among several.
  ShareTarget? get selected => _selected;

  /// The household's name from the server, for the person to check, or null without one.
  String? get householdName => _householdName;

  /// What stopped the share, worded by [says] with the app's name in [language], or null.
  String? message(TransfersTexts says, {String? language}) =>
      _problem?.call(says, language);

  /// Whether Send can start now.
  bool get canSend =>
      _selected != null &&
      (_step == ShareReviewStep.ready ||
          (_step == ShareReviewStep.stopped && _retryable));

  /// Reads the names and the household's modules. Nothing is copied or uploaded.
  Future<void> load() async {
    final announced = offer.announcement;
    final files = await offer.source.describe(announced.generation);
    if (_ended) return;
    if (files == null || files.length != announced.count) {
      return _end(ShareReviewStep.unavailable, (says, _) => says.shareGone);
    }
    if (files.any((file) => file.type != 'application/pdf')) {
      return _end(
        ShareReviewStep.notSupported,
        (says, _) => says.shareProblem(ShareProblem.notSupported),
      );
    }
    final Map<String, Object?> manifest;
    try {
      manifest = await readManifest();
    } on Object {
      if (_ended) return;
      return _end(
        ShareReviewStep.unavailable,
        (says, _) => says.shareAppsUnknown,
      );
    }
    if (_ended) return;
    final household = manifest['household'];
    if (household is! Map<String, Object?> || household['id'] != householdId) {
      return _end(
        ShareReviewStep.unavailable,
        (says, _) => says.shareAppsOther,
      );
    }
    final name = household['name'];
    if (name is String && name.trim().isNotEmpty) _householdName = name.trim();
    final targets = [
      for (final target in shareTargets(manifest, [
        for (final file in files) file.type,
      ]))
        if (host.accepts(manifest, target.moduleId, target.path)) target,
    ];
    _files = files;
    if (targets.isEmpty) {
      return _end(ShareReviewStep.noTarget, (says, _) => says.shareNoApp);
    }
    _targets = targets;
    // The only module is shown chosen; with several, nothing is chosen for the person.
    _selected = targets.length == 1 ? targets.single : null;
    _step = ShareReviewStep.ready;
    notifyListeners();
  }

  /// Chooses the module that takes the share.
  void choose(ShareTarget target) {
    if (_step != ShareReviewStep.ready && _step != ShareReviewStep.stopped) {
      return;
    }
    if (!_targets.contains(target)) return;
    _selected = target;
    notifyListeners();
  }

  /// Copies, uploads and hands over the files, once; sending again after a stop continues where
  /// it stopped.
  Future<void> send() async {
    final target = _selected;
    if (!canSend || target == null) return;
    _step = ShareReviewStep.sending;
    _problem = null;
    notifyListeners();
    final upload = _upload ??= ShareUpload(
      shareId: _newShareId(),
      files: _files,
      stage: (index) =>
          offer.source.stage(offer.announcement.generation, index),
      discard: offer.source.discard,
      upload: uploader,
    );
    final result = await upload.run();
    if (_ended || !isCurrent()) return unawaited(cancel());
    switch (result) {
      case ShareUploadCancelled():
        return;
      case ShareUploadStopped(:final problem, :final retryable, :final scope):
        _retryable = retryable || problem == ShareProblem.quota;
        _end(
          ShareReviewStep.stopped,
          (says, _) => says.shareProblem(problem, scope: scope),
          keepOpen: true,
        );
      case ShareUploaded(:final uploads):
        // A claim that lapsed while the module was busy cannot be used, and its copy is gone.
        final usableUntil = _now().add(uploadClaimMargin);
        if (uploads.any((u) => !u.claimExpiresAt.isAfter(usableUntil))) {
          _retryable = false;
          return _end(
            ShareReviewStep.stopped,
            (says, language) => says.shareExpired(target.nameFor(language)),
            keepOpen: true,
          );
        }
        bool taken;
        try {
          taken = await host.receive(
            SharedUploadsHandoff(
              moduleId: target.moduleId,
              path: target.path,
              householdId: householdId,
              uploads: uploads,
            ),
          );
        } on Object {
          taken = false;
        }
        if (_ended || !isCurrent()) return unawaited(cancel());
        if (taken) {
          _step = ShareReviewStep.done;
          notifyListeners();
        } else {
          _retryable = true;
          _end(
            ShareReviewStep.stopped,
            (says, language) => says.shareNotTaken(target.nameFor(language)),
            keepOpen: true,
          );
        }
    }
  }

  /// Ends the review: cancels an upload, deletes every copy and forgets the share.
  Future<void> cancel() => _closing ??= _cancel();

  Future<void> _cancel() async {
    final wasDone = _step == ShareReviewStep.done;
    if (!wasDone) _step = ShareReviewStep.closed;
    try {
      await _upload?.close();
    } finally {
      await offer.source.discard();
    }
    if (!wasDone) notifyListeners();
  }

  bool get _ended => _closing != null || _step == ShareReviewStep.closed;

  /// Ends the share at [step] for [problem]. A final step (not [keepOpen]) also makes the
  /// platform forget the share: nothing more will be sent.
  void _end(ShareReviewStep step, _Words problem, {bool keepOpen = false}) {
    _step = step;
    _problem = problem;
    if (!keepOpen) unawaited(offer.source.discard());
    notifyListeners();
  }

  @override
  void dispose() {
    unawaited(cancel());
    super.dispose();
  }
}

String _newShareId() {
  final random = Random.secure();
  return [
    for (var i = 0; i < 8; i++)
      random.nextInt(256).toRadixString(16).padLeft(2, '0'),
  ].join();
}
