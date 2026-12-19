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

  /// The original is being fetched into a temporary file.
  preparing,
}

/// The words for a send that ended without a copy leaving, or null when nothing is to be said.
String? photosSendCopyFailureMessage(PhotosSendCopyStatus status) =>
    switch (status) {
      PhotosSendCopyStatus.tooLarge =>
        'This photo is too large to send as a copy. Nothing was shared.',
      PhotosSendCopyStatus.unavailable =>
        'The original is not available right now. Nothing was shared.',
      PhotosSendCopyStatus.failed =>
        'The copy could not be prepared. Nothing was shared. Try again.',
      _ => null,
    };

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
  String? _failure;
  ThumbnailTransfer? _transfer;
  var _disposed = false;

  /// Where the send stands.
  PhotosSendCopyPhase get phase => _phase;

  /// Why the last send ended without a copy leaving, if it did.
  String? get failure => _failure;

  /// Shows what a copy contains and asks the person to agree.
  void ask() {
    if (_phase != PhotosSendCopyPhase.idle) return;
    _failure = null;
    _phase = PhotosSendCopyPhase.confirming;
    notifyListeners();
  }

  /// Goes back without sending anything, and forgets a failure shown.
  void dismiss() {
    if (_phase == PhotosSendCopyPhase.preparing) return;
    _failure = null;
    _phase = PhotosSendCopyPhase.idle;
    notifyListeners();
  }

  /// Cancels the fetch, or goes back from the question, and says so.
  void cancel() {
    final changed = _phase != PhotosSendCopyPhase.idle || _failure != null;
    stop();
    if (changed && !_disposed) notifyListeners();
  }

  /// Cancels the fetch and forgets the question and any failure, without telling listeners.
  /// The viewer calls it while it rebuilds or retires: the photo changed, or the viewer left,
  /// and nothing carries over.
  void stop() {
    final transfer = _transfer;
    _transfer = null;
    transfer?.cancel();
    _phase = PhotosSendCopyPhase.idle;
    _failure = null;
  }

  /// Fetches the original of [assetId] and opens the share sheet. The person agreed to the
  /// contents of a copy before this is called. [isCurrent] says whether the viewer, its photo
  /// and its account are still the ones this send began with.
  Future<void> confirm({
    required String assetId,
    required bool Function() isCurrent,
    Rect? origin,
  }) async {
    if (_phase != PhotosSendCopyPhase.confirming || _disposed) return;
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
      result = await service.send(
        client: client,
        assetId: assetId,
        transfer: transfer,
        isCurrent: () => isCurrent() && !transfer.isCancelled,
        origin: origin,
      );
    } on Object {
      result = const PhotosSendCopyResult(PhotosSendCopyStatus.failed);
    }
    // A cancelled or replaced send has already left the screen.
    if (!identical(_transfer, transfer) || _disposed) return;
    _transfer = null;
    _phase = PhotosSendCopyPhase.idle;
    _failure = photosSendCopyFailureMessage(result.status);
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
    transfer?.cancel();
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
      final content = switch (controller.phase) {
        PhotosSendCopyPhase.confirming => _question(tokens),
        PhotosSendCopyPhase.preparing => _progress(tokens),
        PhotosSendCopyPhase.idle when failure != null => _failed(
          tokens,
          failure,
        ),
        PhotosSendCopyPhase.idle => null,
      };
      if (content == null) return const SizedBox.shrink();
      return Semantics(
        liveRegion: true,
        container: true,
        child: Material(
          key: const ValueKey('photos-send-copy-panel'),
          elevation: tokens.space1,
          child: Padding(
            padding: EdgeInsets.all(tokens.space4),
            child: content,
          ),
        ),
      );
    },
  );

  Widget _question(StubeTokens tokens) => Column(
    mainAxisSize: MainAxisSize.min,
    crossAxisAlignment: CrossAxisAlignment.start,
    children: [
      const StubeMessageBlock.info(
        message:
            'This sends the original file, unchanged. It can include where '
            'and when the photo was taken. Nothing is sent until you pick '
            'an app or a person in the next step.',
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
            child: const Text('Choose where to send'),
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
      const Expanded(child: Text('Preparing a copy of the original')),
      TextButton(
        key: const ValueKey('photos-send-copy-cancel'),
        onPressed: controller.cancel,
        child: const Text('Cancel'),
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
