import 'dart:async';

import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'photos_send_copy.dart';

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

/// The words for a copy that did not leave or land, or null when nothing is to be said.
String? photosSendCopyFailureMessage(
  PhotosSendCopyStatus status, {
  bool preview = false,
  PhotosCopyAction action = PhotosCopyAction.send,
  bool video = false,
}) {
  final nothing = action == PhotosCopyAction.send
      ? 'Nothing was shared.'
      : 'Nothing was saved.';
  final what = action == PhotosCopyAction.send ? 'send as a copy' : 'save';
  final kind = video ? 'video' : 'photo';
  return switch (status) {
    PhotosSendCopyStatus.metadataNotRemoved =>
      'Metadata could not be removed from this photo, so nothing was shared. '
          'This works for supported JPEG photos only: other formats, and photos '
          'with a motion clip, a depth map, an HDR gain map or an unusual '
          'colour profile, cannot be rewritten safely. Turn off "Remove '
          'metadata" to send the original instead.',
    PhotosSendCopyStatus.unsupported when video =>
      'This video cannot be ${action == PhotosCopyAction.save ? 'saved' : 'sent'} '
          'here. Open Stube in a browser to download it.',
    PhotosSendCopyStatus.tooLarge when video =>
      'This video is too large to ${action == PhotosCopyAction.save ? 'save' : 'send'} '
          'here. Open Stube in a browser to '
          'download it.',
    PhotosSendCopyStatus.tooLarge =>
      'This $kind is too large to $what. $nothing',
    PhotosSendCopyStatus.unavailable =>
      preview
          ? 'The preview is not available right now. $nothing'
          : 'The original is not available right now. $nothing',
    PhotosSendCopyStatus.failed =>
      'The copy could not be prepared. $nothing Try again.',
    PhotosSendCopyStatus.permissionDenied =>
      'Photos is not allowed to add to your library. $nothing Allow it in '
          'Settings, then try again.',
    PhotosSendCopyStatus.noSpace =>
      'There is not enough space on this device. $nothing',
    PhotosSendCopyStatus.unconfirmed when action == PhotosCopyAction.save =>
      'The device did not say whether the $kind was saved. Check your Photos '
          'library before you try again.',
    PhotosSendCopyStatus.unsupported =>
      'This device cannot store this kind of $kind. $nothing',
    _ => null,
  };
}

/// What a copy without metadata contains and what it does not hide, shown before it is made.
const photosRemoveMetadataQuestion =
    'This sends a copy of the photo with its metadata removed, instead of '
    'the original. Removed: where and when it was taken, who took it, the '
    'camera and its settings, and any caption or rating. Kept: the picture '
    'itself, unchanged, and its orientation. Anything you can see in the '
    'picture, such as places, signs or people, stays visible. This works for '
    'supported JPEG photos only. Other formats, such as HEIC, are not '
    'supported, and many phone photos carry a motion clip, a depth map or an '
    'HDR gain map, or an unusual colour profile, which the app cannot rewrite '
    'safely. For any of these nothing is sent. Nothing is sent until you pick '
    'an app or a person in the next step.';

/// The words for a copy that landed on the device.
const photosSavedMessage = 'Saved to your Photos library, unchanged.';

/// The words for a photo that landed with its motion as one Live Photo.
const photosSavedLivePhotoMessage =
    'Saved to your Photos library as a Live Photo, unchanged.';

/// The words for a photo that landed with its motion as a video beside it, on a device that
/// keeps no Live Photos.
const photosSavedWithVideoMessage =
    'Saved to your Photos library, unchanged: the photo and, beside it, its '
    'motion as a video.';

/// The words for a photo that landed without its motion clip.
const photosSavedWithoutMotionMessage =
    'The photo was saved to your Photos library, but without its motion.';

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
  String? _failure;
  String? _notice;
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
  String? get failure => _failure;

  /// What the last save said, when it landed.
  String? get notice => _notice;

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
    _failure = photosSendCopyFailureMessage(
      result.status,
      action: _action,
      preview: _preview,
      video: _video,
    );
    _notice = switch (result.status) {
      PhotosSendCopyStatus.saved when withMotion => photosSavedLivePhotoMessage,
      PhotosSendCopyStatus.saved => photosSavedMessage,
      PhotosSendCopyStatus.savedWithVideo => photosSavedWithVideoMessage,
      PhotosSendCopyStatus.savedWithoutMotion =>
        photosSavedWithoutMotionMessage,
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
      final failure = controller.failure;
      final notice = controller.notice;
      final content = switch (controller.phase) {
        PhotosSendCopyPhase.confirming => _question(tokens),
        PhotosSendCopyPhase.preparing => _progress(tokens),
        PhotosSendCopyPhase.committing => _committingNow(tokens),
        PhotosSendCopyPhase.idle when failure != null => _failed(
          tokens,
          failure,
        ),
        PhotosSendCopyPhase.idle when notice != null => _saved(notice),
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

  /// What a save does with the motion, for the device it runs on.
  String get _motionText => controller.service.saver?.pairsLivePhotos ?? false
      ? 'Its motion is saved with it, as a Live Photo.'
      : 'Its motion is saved beside it as a video.';

  String get _questionText => controller.video
      ? _videoQuestion
      : controller.action == PhotosCopyAction.save
      ? 'This adds the original file, unchanged, to your Photos library on '
            'this device. It can include where and when the photo was taken. '
            '${controller.hasMotion ? '$_motionText ' : ''}'
            '${controller.savedBefore ? 'You saved this photo already, so this adds another copy. ' : ''}'
            'Nothing is sent to anyone.'
      : controller.preview
      ? 'This sends a screen-sized copy. It may include metadata. Nothing is sent until you pick an app or a person in the next step.'
      : controller.removeMetadata
      ? photosRemoveMetadataQuestion
      : 'This sends the original file, unchanged. It can include where '
            'and when the photo was taken. Nothing is sent until you pick '
            'an app or a person in the next step.';

  String get _videoQuestion => controller.action == PhotosCopyAction.save
      ? 'This adds the original file, unchanged, to your Photos library on '
            'this device. It can include where and when the video was taken. '
            '${controller.savedBefore ? 'You saved this video already, so this adds another copy. ' : ''}'
            'Nothing is sent to anyone.'
      : 'This sends the original file, unchanged. It can include where and '
            'when the video was taken. Nothing is sent until you pick an app '
            'or a person in the next step.';

  Widget _question(StubeTokens tokens) => Column(
    mainAxisSize: MainAxisSize.min,
    crossAxisAlignment: CrossAxisAlignment.start,
    children: [
      if (controller.action == PhotosCopyAction.send &&
          !controller.removeMetadata &&
          !controller.video) ...[
        SegmentedButton<bool>(
          segments: const [
            ButtonSegment(value: false, label: Text('Original')),
            ButtonSegment(value: true, label: Text('Preview')),
          ],
          selected: {controller.preview},
          onSelectionChanged: (choice) =>
              controller.selectPreview(choice.single),
        ),
        SizedBox(height: tokens.space3),
      ],
      StubeMessageBlock.info(message: _questionText),
      if (controller.action == PhotosCopyAction.send &&
          !controller.preview &&
          !controller.video)
        StubeSwitchTile(
          key: const ValueKey('photos-send-copy-remove-metadata'),
          title: 'Remove metadata (JPEG only)',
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
            child: const Text('Cancel'),
          ),
          FilledButton(
            key: const ValueKey('photos-send-copy-confirm'),
            autofocus: true,
            onPressed: onConfirm,
            child: Text(
              controller.action == PhotosCopyAction.save
                  ? (controller.savedBefore ? 'Save again' : 'Save to device')
                  : 'Choose where to send',
            ),
          ),
        ],
      ),
    ],
  );

  Widget _progress(StubeTokens tokens) => Row(
    children: [
      SizedBox.square(
        dimension: tokens.iconSm,
        child: const CircularProgressIndicator(strokeWidth: 2),
      ),
      SizedBox(width: tokens.space3),
      Expanded(
        child: Text(
          controller.preview
              ? 'Preparing a preview'
              : 'Preparing a copy of the original',
        ),
      ),
      TextButton(
        key: const ValueKey('photos-send-copy-cancel'),
        onPressed: controller.cancel,
        child: const Text('Cancel'),
      ),
    ],
  );

  Widget _committingNow(StubeTokens tokens) => Row(
    children: [
      SizedBox.square(
        dimension: tokens.iconSm,
        child: const CircularProgressIndicator(strokeWidth: 2),
      ),
      SizedBox(width: tokens.space3),
      const Expanded(child: Text('Saving to your Photos library')),
    ],
  );

  Widget _saved(String message) => Row(
    children: [
      Expanded(child: StubeMessageBlock.info(message: message)),
      TextButton(
        key: const ValueKey('photos-send-copy-dismiss'),
        onPressed: controller.dismiss,
        child: const Text('Dismiss'),
      ),
    ],
  );

  Widget _failed(StubeTokens tokens, String message) => Row(
    children: [
      Expanded(child: StubeMessageBlock.error(message: message)),
      TextButton(
        key: const ValueKey('photos-send-copy-dismiss'),
        onPressed: controller.dismiss,
        child: const Text('Dismiss'),
      ),
    ],
  );
}
