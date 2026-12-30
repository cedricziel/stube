import 'dart:async';

import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'device_word.dart';
import 'photos_send_copy.dart';
import 'texts/send_copy_words.dart';

/// Where a send of one copy stands.
enum PhotosSendCopyPhase {
  /// Nothing is being sent.
  idle,

  /// The person is reading what a copy contains and has not agreed yet.
  confirming,

  /// The original is being fetched into a temporary file. This can be cancelled.
  preparing,

  /// The copy has been handed to the device's photo library. The device may already be
  /// storing it, so this can no longer be cancelled.
  committing,
}

/// What the person asked a copy for.
enum PhotosCopyAction {
  /// Hand the copy to the system share sheet.
  send,

  /// Add the copy to this device's photo library.
  save,
}

/// One viewer's "Send copy": the person's agreement, the fetch and its cancellation.
///
/// It owns no route and no dialog, so a viewer that retires takes it along; [dispose] and
/// [reset] cancel the fetch, and the service removes the temporary file whichever way it
/// ends.
class PhotosSendCopyController extends ChangeNotifier {
  /// Creates the controller of the viewer of [session]'s photo.
  PhotosSendCopyController({
    required this.service,
    required this.session,
    required this.createClient,
    required this.onSignInRequired,
  });

  /// Fetches, shares and cleans up.
  final PhotosSendCopyService service;

  /// The account that owns the photo.
  final AccountSession session;

  /// Builds the account-bound client with Library auth policy.
  final OwnerAlbumContentsClient Function({
    required AccountSession session,
    required bool Function() isCurrent,
  })
  createClient;

  /// Called when the server asks the account to sign in again.
  final VoidCallback onSignInRequired;

  var _phase = PhotosSendCopyPhase.idle;
  var _action = PhotosCopyAction.send;
  var _savedBefore = false;
  var _hasMotion = false;
  var _video = false;
  var _refused = false;
  String? Function(SendCopyWords says)? _failure;
  String Function(SendCopyWords says)? _notice;
  ThumbnailTransfer? _transfer;
  var _disposed = false;
  var _committing = false;
  var _preview = false;
  var _removeMetadata = false;

  /// Whether a send is going on, in any phase, or a save handed to the device has not
  /// answered yet, even if the viewer moved on. No second action starts meanwhile.
  bool get busy => _phase != PhotosSendCopyPhase.idle || _committing;

  /// Where the send stands.
  PhotosSendCopyPhase get phase => _phase;

  /// Why the last send ended without a copy leaving, if it did.
  String? get failure => failureIn(const EnglishSendCopyWords());

  /// [failure] in the language of [says].
  String? failureIn(SendCopyWords says) => _failure?.call(says);

  /// What the last save said, when it landed.
  String? get notice => noticeIn(const EnglishSendCopyWords());

  /// [notice] in the language of [says].
  String? noticeIn(SendCopyWords says) => _notice?.call(says);

  /// What the question and the progress are about.
  PhotosCopyAction get action => _action;

  /// Whether this photo was already saved by this run of the app, so saving it again adds a
  /// second copy.
  bool get savedBefore => _savedBefore;

  /// Whether the photo has a motion clip that a save takes along.
  bool get hasMotion => _hasMotion;

  /// Whether the server refused a copy: this account no longer gets the file.
  bool get refused => _refused;

  /// Whether the copy is of a video, which goes as the original alone.
  bool get video => _video;

  /// Whether the person chose to send a copy without its metadata. It is off for every send
  /// and never remembered, and it does not apply to saving.
  bool get removeMetadata => _removeMetadata;

  /// Whether this send requests the screen-sized rendition.
  bool get preview => _preview;

  /// Switches the rendition before any download starts.
  void selectPreview(bool value) {
    if (_phase != PhotosSendCopyPhase.confirming ||
        _action != PhotosCopyAction.send ||
        _removeMetadata) {
      return;
    }
    _preview = value;
    notifyListeners();
  }

  /// Turns "Remove metadata" on or off while the question is shown.
  void setRemoveMetadata(bool value) {
    if (_phase != PhotosSendCopyPhase.confirming ||
        _action != PhotosCopyAction.send ||
        _preview ||
        _removeMetadata == value) {
      return;
    }
    _removeMetadata = value;
    notifyListeners();
  }

  /// Shows what a copy contains and asks the person to agree. [savedBefore] says that a save
  /// of this photo already happened, which the question then states. [hasMotion] says that the
  /// photo has a motion clip: a save takes it along, a send does not.
  void ask({
    PhotosCopyAction action = PhotosCopyAction.send,
    bool savedBefore = false,
    bool hasMotion = false,
    bool video = false,
  }) {
    if (busy) return;
    _failure = null;
    _notice = null;
    _action = action;
    _savedBefore = savedBefore;
    _hasMotion = hasMotion;
    _video = video;
    _preview = false;
    _removeMetadata = false;
    _phase = PhotosSendCopyPhase.confirming;
    notifyListeners();
  }

  /// Goes back without sending anything, and forgets a failure shown.
  void dismiss() {
    if (_phase == PhotosSendCopyPhase.preparing ||
        _phase == PhotosSendCopyPhase.committing) {
      return;
    }
    _failure = null;
    _notice = null;
    _removeMetadata = false;
    _phase = PhotosSendCopyPhase.idle;
    notifyListeners();
  }

  /// Cancels the fetch, or goes back from the question, and says so.
  void cancel() {
    if (_phase == PhotosSendCopyPhase.committing) return;
    final changed =
        _phase != PhotosSendCopyPhase.idle ||
        _failure != null ||
        _notice != null;
    stop();
    if (changed && !_disposed) notifyListeners();
  }

  /// Cancels the fetch and forgets the question and any failure, without telling listeners.
  /// The viewer calls it while it rebuilds or retires: the photo changed, or the viewer left,
  /// and nothing carries over.
  void stop() {
    final transfer = _transfer;
    _transfer = null;
    // A copy handed to the device is not taken back; its answer is dropped, not reported.
    if (_phase != PhotosSendCopyPhase.committing) transfer?.cancel();
    _phase = PhotosSendCopyPhase.idle;
    _failure = null;
    _notice = null;
    _removeMetadata = false;
  }

  /// Fetches the chosen rendition of [assetId] and opens the share sheet. The person agreed to the
  /// contents of a copy before this is called. [isCurrent] says whether the viewer, its photo
  /// and its account are still the ones this send began with.
  Future<void> confirm({
    required String assetId,
    required bool Function() isCurrent,
    Rect? origin,
  }) async {
    if (_phase != PhotosSendCopyPhase.confirming || _disposed || _committing) {
      return;
    }
    final removeMetadata =
        !_preview && _removeMetadata && _action == PhotosCopyAction.send;
    final withMotion = _hasMotion;
    final transfer = ThumbnailTransfer();
    _transfer = transfer;
    _phase = PhotosSendCopyPhase.preparing;
    notifyListeners();
    PhotosSendCopyResult result;
    try {
      final client = createClient(
        session: session,
        isCurrent: () => isCurrent() && !transfer.isCancelled,
      );
      if (client.endSessionOnAuthenticationFailure) {
        throw StateError('a copy cannot end the active session');
      }
      result = _action == PhotosCopyAction.save
          ? await service.save(
              client: client,
              assetId: assetId,
              transfer: transfer,
              isCurrent: () => isCurrent() && !transfer.isCancelled,
              withMotion: withMotion,
              video: _video,
              onCommitting: () {
                _committing = true;
                if (identical(_transfer, transfer) && !_disposed) {
                  _phase = PhotosSendCopyPhase.committing;
                  notifyListeners();
                }
              },
            )
          : await service.send(
              client: client,
              assetId: assetId,
              transfer: transfer,
              isCurrent: () => isCurrent() && !transfer.isCancelled,
              origin: origin,
              preview: _preview,
              removeMetadata: removeMetadata,
              video: _video,
            );
    } on Object {
      result = const PhotosSendCopyResult(PhotosSendCopyStatus.failed);
    }
    _committing = false;
    // A cancelled or replaced send has already left the screen.
    if (!identical(_transfer, transfer) || _disposed) {
      // The answer is dropped, but a save that was still being stored no longer holds the
      // actions back.
      if (!_disposed) notifyListeners();
      return;
    }
    _transfer = null;
    _phase = PhotosSendCopyPhase.idle;
    _refused =
        result.status == PhotosSendCopyStatus.unavailable ||
        result.status == PhotosSendCopyStatus.signInRequired;
    final (action, preview, video) = (_action, _preview, _video);
    _failure = (says) => says.failure(
      result.status,
      deviceWord(),
      action: action,
      preview: preview,
      video: video,
    );
    _notice = switch (result.status) {
      PhotosSendCopyStatus.saved => (says) => says.saved(
        withMotion ? SavedMotion.livePhoto : SavedMotion.none,
      ),
      PhotosSendCopyStatus.savedWithVideo => (says) => says.saved(
        SavedMotion.video,
      ),
      PhotosSendCopyStatus.savedWithoutMotion => (
        says,
      ) => says.savedWithoutMotion,
      _ => null,
    };
    notifyListeners();
    if (result.status == PhotosSendCopyStatus.signInRequired) {
      onSignInRequired();
    }
  }

  @override
  void dispose() {
    _disposed = true;
    final transfer = _transfer;
    _transfer = null;
    if (_phase != PhotosSendCopyPhase.committing) transfer?.cancel();
    super.dispose();
  }
}

/// The question, the progress and the failure of a send, laid over the foot of the viewer.
class PhotosSendCopyPanel extends StatelessWidget {
  /// Creates the panel of [controller]; [onConfirm] starts the send once the person agreed.
  const PhotosSendCopyPanel({
    required this.controller,
    required this.onConfirm,
    super.key,
  });

  /// The send this panel shows.
  final PhotosSendCopyController controller;

  /// Starts the send; the person has read what a copy contains.
  final VoidCallback onConfirm;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: controller,
    builder: (context, _) {
      final tokens = Theme.of(context).extension<StubeTokens>()!;
      final says = SendCopyWords.of(context);
      final failure = controller.failureIn(says);
      final notice = controller.noticeIn(says);
      final content = switch (controller.phase) {
        PhotosSendCopyPhase.confirming => _question(says, tokens),
        PhotosSendCopyPhase.preparing => _progress(says, tokens),
        PhotosSendCopyPhase.committing => _committingNow(says, tokens),
        PhotosSendCopyPhase.idle when failure != null => _failed(says, failure),
        PhotosSendCopyPhase.idle when notice != null => _saved(says, notice),
        PhotosSendCopyPhase.idle => null,
      };
      if (content == null) return const SizedBox.shrink();
      return Semantics(
        liveRegion: true,
        container: true,
        child: Material(
          key: const ValueKey('photos-send-copy-panel'),
          elevation: tokens.space1,
          child: SingleChildScrollView(
            padding: EdgeInsets.all(tokens.space4),
            child: content,
          ),
        ),
      );
    },
  );

  String _questionText(SendCopyWords says) {
    final video = controller.video;
    if (controller.action == PhotosCopyAction.save) {
      return says.save(
        deviceWord(),
        video: video,
        again: controller.savedBefore,
        motion: !controller.hasMotion
            ? SavedMotion.none
            : controller.service.saver?.pairsLivePhotos ?? false
            ? SavedMotion.livePhoto
            : SavedMotion.video,
      );
    }
    if (!video && controller.preview) return says.sendPreview;
    if (!video && controller.removeMetadata) return says.sendCleaned;
    return says.sendOriginal(video: video);
  }

  Widget _question(SendCopyWords says, StubeTokens tokens) => Column(
    mainAxisSize: MainAxisSize.min,
    crossAxisAlignment: CrossAxisAlignment.start,
    children: [
      if (controller.action == PhotosCopyAction.send &&
          !controller.removeMetadata &&
          !controller.video) ...[
        SegmentedButton<bool>(
          segments: [
            ButtonSegment(value: false, label: Text(says.original)),
            ButtonSegment(value: true, label: Text(says.preview)),
          ],
          selected: {controller.preview},
          onSelectionChanged: (choice) =>
              controller.selectPreview(choice.single),
        ),
        SizedBox(height: tokens.space3),
      ],
      StubeMessageBlock.info(message: _questionText(says)),
      if (controller.action == PhotosCopyAction.send &&
          !controller.preview &&
          !controller.video)
        StubeSwitchTile(
          key: const ValueKey('photos-send-copy-remove-metadata'),
          title: says.removeMetadata,
          value: controller.removeMetadata,
          onChanged: controller.setRemoveMetadata,
        ),
      SizedBox(height: tokens.space3),
      Wrap(
        alignment: WrapAlignment.end,
        spacing: tokens.space2,
        runSpacing: tokens.space2,
        children: [
          TextButton(
            key: const ValueKey('photos-send-copy-back'),
            onPressed: controller.dismiss,
            child: Text(says.cancel),
          ),
          FilledButton(
            key: const ValueKey('photos-send-copy-confirm'),
            autofocus: true,
            onPressed: onConfirm,
            child: Text(
              controller.action == PhotosCopyAction.save
                  ? (controller.savedBefore
                        ? says.saveAgain
                        : says.saveTo(deviceWord()))
                  : says.chooseWhere,
            ),
          ),
        ],
      ),
    ],
  );

  Widget _progress(SendCopyWords says, StubeTokens tokens) => Row(
    children: [
      SizedBox.square(
        dimension: tokens.iconSm,
        child: const CircularProgressIndicator(strokeWidth: 2),
      ),
      SizedBox(width: tokens.space3),
      Expanded(child: Text(says.preparing(preview: controller.preview))),
      TextButton(
        key: const ValueKey('photos-send-copy-cancel'),
        onPressed: controller.cancel,
        child: Text(says.cancel),
      ),
    ],
  );

  Widget _committingNow(SendCopyWords says, StubeTokens tokens) => Row(
    children: [
      SizedBox.square(
        dimension: tokens.iconSm,
        child: const CircularProgressIndicator(strokeWidth: 2),
      ),
      SizedBox(width: tokens.space3),
      Expanded(child: Text(says.saving)),
    ],
  );

  Widget _saved(SendCopyWords says, String message) => Row(
    children: [
      Expanded(child: StubeMessageBlock.info(message: message)),
      TextButton(
        key: const ValueKey('photos-send-copy-dismiss'),
        onPressed: controller.dismiss,
        child: Text(says.dismiss),
      ),
    ],
  );

  Widget _failed(SendCopyWords says, String message) => Row(
    children: [
      Expanded(child: StubeMessageBlock.error(message: message)),
      TextButton(
        key: const ValueKey('photos-send-copy-dismiss'),
        onPressed: controller.dismiss,
        child: Text(says.dismiss),
      ),
    ],
  );
}
