import 'dart:async';

import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'photos_library_still_preview.dart';
import 'photos_link_problem.dart';
import 'photos_send_copy.dart';
import 'photos_video_page.dart';
import 'texts/viewer_words.dart';

/// The one photo a link names, in the Library's viewer without its neighbours.
///
/// The photo is read first, so a photo this account can't see shows "Not found" and nothing else.
class PhotosLinkedPhoto extends StatefulWidget {
  /// Creates the page for [assetId].
  const PhotosLinkedPhoto({
    required this.assetId,
    required this.session,
    required this.isSessionActive,
    required this.createClient,
    required this.onReauthenticationRequired,
    this.onSignInAgain,
    this.openSourceFile,
    this.sendCopy,
    super.key,
  });

  /// The photo's global id.
  final String assetId;

  /// The account that opened the link.
  final AccountSession session;

  /// Confirms that the page still belongs to the account.
  final bool Function(AccountSession session) isSessionActive;

  /// Builds a client that returns a 401 instead of ending the session.
  final PhotosLibraryPreviewClientFactory createClient;

  /// Starts sign-in again.
  final VoidCallback onReauthenticationRequired;

  /// See [PhotosLibraryStillPreview.onSignInAgain].
  final VoidCallback? onSignInAgain;

  /// Opens a source file, when hosted in Hub.
  final SourceFileOpener? openSourceFile;

  /// Enables the viewer's copy actions.
  final PhotosSendCopyService? sendCopy;

  @override
  State<PhotosLinkedPhoto> createState() => _PhotosLinkedPhotoState();
}

class _PhotosLinkedPhotoState extends State<PhotosLinkedPhoto> {
  final _ownership = ValueNotifier<int>(0);
  PhotosTimelineBucketItem? _item;
  StubeProblem? _problem;
  DateTime? _retryAfter;

  bool get _current => mounted && widget.isSessionActive(widget.session);

  @override
  void initState() {
    super.initState();
    unawaited(_load());
  }

  @override
  void dispose() {
    _ownership.dispose();
    super.dispose();
  }

  Future<void> _load() async {
    if (_problem != null) setState(() => _problem = null);
    try {
      final item = await widget
          .createClient(session: widget.session, isCurrent: () => _current)
          .linkedPhoto(widget.assetId);
      if (_current) setState(() => _item = item);
    } on Object catch (error) {
      if (!_current) return;
      final problem = error is StubeProblem ? error : ViewerProblem.open;
      if (problem.status == 401) widget.onReauthenticationRequired();
      setState(() => _problem = problem);
    }
  }

  @override
  Widget build(BuildContext context) {
    final item = _item;
    if (item != null && item.kind == 'photo') {
      return PhotosLibraryStillPreview(
        session: widget.session,
        item: item,
        isSessionActive: widget.isSessionActive,
        isCurrent: () => _current,
        ownershipChanges: _ownership,
        createClient: widget.createClient,
        closeOnDenial: false,
        onAssetDenied: () => setState(() {
          _item = null;
          _problem = const StubeProblem(
            type: 'urn:stube:problem:not-found',
            title: 'Not found',
            status: 404,
          );
        }),
        onReauthenticationRequired: widget.onReauthenticationRequired,
        onSignInAgain: widget.onSignInAgain,
        retryDeadline: () => _retryAfter,
        onRetryAfter: (deadline) => _retryAfter = deadline,
        openSourceFile: widget.openSourceFile,
        sendCopy: widget.sendCopy,
      );
    }
    if (item != null) {
      return PhotosVideoPage(
        assetId: item.id,
        session: widget.session,
        isCurrent: () => _current,
        createClient: widget.createClient,
        onReauthenticationRequired: widget.onReauthenticationRequired,
        onSignInAgain: widget.onSignInAgain,
      );
    }
    final problem = _problem;
    return StubeTranslated(
      child: Builder(
        builder: (context) {
          final says = ViewerWords.of(context);
          return Scaffold(
            appBar: AppBar(title: Text(says.photo)),
            body: Center(
              child: problem == null
                  ? StubeLoading(label: says.openingPhoto)
                  : PhotosLinkProblem(
                      thing: 'photo',
                      problem: problem,
                      onRetry: _load,
                    ),
            ),
          );
        },
      ),
    );
  }
}
