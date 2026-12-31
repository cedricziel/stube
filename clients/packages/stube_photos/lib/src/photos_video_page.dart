import 'dart:async';

import 'package:flutter/services.dart' show LogicalKeyboardKey;
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';
import 'package:video_player/video_player.dart';

import 'album_removal_question.dart';
import 'device_word.dart';
import 'photos_kept_notice.dart';
import 'photos_library_still_preview.dart';
import 'photos_link_problem.dart';
import 'photos_send_copy.dart';
import 'photos_send_copy_panel.dart';
import 'texts/viewer_words.dart';

/// One video, streamed from the server in ranges as it plays.
///
/// The server is asked for the video before the player opens it, so the player starts with a fresh
/// token and a video this account can't see shows "Not found". The player keeps that token for
/// later ranges; when it no longer works, Retry reads the video again and continues where it
/// stopped.
class PhotosVideoPage extends StatefulWidget {
  /// Creates the page for [assetId].
  const PhotosVideoPage({
    required this.assetId,
    required this.session,
    required this.isCurrent,
    required this.createClient,
    required this.onReauthenticationRequired,
    this.onSignInAgain,
    this.ownershipChanges,
    this.onDenied,
    this.motion = false,
    this.attribution,
    this.removal,
    this.onSetCover,
    this.copies,
    super.key,
  });

  /// The global id of the video, or of the photo when [motion] is set.
  final String assetId;

  /// Plays the clip paired with a motion photo.
  final bool motion;

  /// Who added the video to the shared album it was opened from.
  final ViewerText? attribution;

  /// Offers "Remove from album" when set; its owner closes the page after a removal.
  final AlbumPhotoRemoval? removal;

  /// Offers "Set as album cover" beside "Remove from album".
  final VoidCallback? onSetCover;

  /// Offers "Send copy" and, where the device can, "Save to device"; never for a motion clip.
  final PhotosSendCopyService? copies;

  /// The account that opened it.
  final AccountSession session;

  /// Whether the page still belongs to the account and household that opened it.
  final bool Function() isCurrent;

  /// Says when [isCurrent] may have changed; the page closes once it is false.
  final Listenable? ownershipChanges;

  /// Called when the server no longer shows this account the video.
  final VoidCallback? onDenied;

  /// Builds a client that returns a 401 instead of ending the session.
  final PhotosLibraryPreviewClientFactory createClient;

  /// Starts sign-in again.
  final VoidCallback onReauthenticationRequired;

  /// Starts sign-in again from this page. With it a refusal is said here, a playing video
  /// stays, and [onReauthenticationRequired] is called only for an ended sign-in.
  final VoidCallback? onSignInAgain;

  @override
  State<PhotosVideoPage> createState() => _PhotosVideoPageState();
}

class _PhotosVideoPageState extends State<PhotosVideoPage> {
  VideoPlayerController? _player;

  /// The player that still loads.
  VideoPlayerController? _opening;
  StubeProblem? _problem;
  Duration _position = Duration.zero;
  double? _dragging;
  ModalRoute<dynamic>? _route;
  var _run = 0;
  bool _askingRemoval = false;
  bool _removing = false;
  ViewerText? _removalError;
  PhotosSendCopyController? _copy;

  void _askCopy(PhotosCopyAction action) {
    final copy = _copy;
    if (copy == null || copy.busy || !widget.isCurrent()) return;
    unawaited(_player?.pause());
    copy.ask(
      action: action,
      video: true,
      savedBefore:
          action == PhotosCopyAction.save &&
          widget.copies!.hasSaved(widget.session, widget.assetId),
    );
  }

  void _sendCopy() {
    final box = context.findRenderObject() as RenderBox?;
    unawaited(
      _copy?.confirm(
        assetId: widget.assetId,
        isCurrent: () => mounted && widget.isCurrent(),
        origin: box == null ? null : box.localToGlobal(Offset.zero) & box.size,
      ),
    );
  }

  /// The server no longer shows this account the video, so there is nothing to copy.
  bool get _denied => const {401, 403, 404}.contains(_problem?.status);

  void _askRemoval() {
    unawaited(_player?.pause());
    setState(() {
      _askingRemoval = true;
      _removalError = null;
    });
  }

  void _keepInAlbum() {
    if (!_removing) setState(() => _askingRemoval = false);
  }

  Future<void> _remove(AlbumPhotoRemoval removal) async {
    if (_removing || !widget.isCurrent()) return;
    setState(() {
      _removing = true;
      _removalError = null;
    });
    final failure = await removal.run();
    if (!mounted) return;
    setState(() {
      _removing = false;
      _removalError = failure;
    });
  }

  /// The server refused a read although the sign-in has not ended.
  var _signInNeeded = false;

  bool _live(int run) => mounted && run == _run && widget.isCurrent();

  @override
  void initState() {
    super.initState();
    widget.ownershipChanges?.addListener(_checkOwnership);
    final copies = widget.copies;
    if (copies != null && !widget.motion) {
      _copy = PhotosSendCopyController(
        service: copies,
        session: widget.session,
        createClient: widget.createClient,
        onSignInRequired: widget.onReauthenticationRequired,
      );
    }
    unawaited(_open());
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _route = ModalRoute.of(context);
  }

  @override
  void dispose() {
    _run++;
    widget.ownershipChanges?.removeListener(_checkOwnership);
    _release();
    _copy?.dispose();
    super.dispose();
  }

  void _release() {
    for (final player in [_player, _opening].nonNulls) {
      player.removeListener(_playerChanged);
      unawaited(_dispose(player));
    }
    _player = _opening = null;
  }

  /// The player resumes itself when the app returns. Disposed during that call, it starts a timer
  /// that never ends, so the call is sent first and a pause waits for it.
  static Future<void> _dispose(VideoPlayerController player) async {
    await Future<void>.value();
    try {
      await player.pause();
    } finally {
      await player.dispose();
    }
  }

  void _checkOwnership() {
    if (!mounted || widget.isCurrent()) return;
    // No setState: this can fire while the Library underneath is building.
    _run++;
    _release();
    _copy?.stop();
    final route = _route;
    WidgetsBinding.instance.ensureVisualUpdate();
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (route != null && route.isActive) route.navigator?.removeRoute(route);
    });
  }

  Future<void> _open() async {
    final run = ++_run;
    setState(() {
      _release();
      _problem = null;
      _signInNeeded = false;
    });
    try {
      final source = await _client(run)
          .videoSource(widget.assetId, motion: widget.motion);
      if (!_live(run)) return;
      final player = _opening = VideoPlayerController.networkUrl(
        source.url,
        httpHeaders: source.headers,
      );
      await player.initialize();
      if (_position > Duration.zero) await player.seekTo(_position);
      if (!_live(run)) return;
      setState(() {
        _opening = null;
        _player = player..addListener(_playerChanged);
      });
      await player.play();
    } on StubeProblem catch (problem) {
      if (_live(run)) return _refused(problem);
      // A revoked sign-in ends the account's hold on this page before the answer arrives.
      if (run == _run) _checkOwnership();
    } on Object {
      if (_live(run)) return _fail(run);
      if (run == _run) _checkOwnership();
    }
  }

  OwnerAlbumContentsClient _client(int run) =>
      widget.createClient(session: widget.session, isCurrent: () => _live(run));

  void _refused(StubeProblem problem) {
    // A token that is gone reports as a passing failure, but nobody is signed in.
    final ended =
        widget.onSignInAgain != null && photosSignInEnded(widget.session);
    if (problem.status == 401 && widget.onSignInAgain != null && !ended) {
      setState(() => _signInNeeded = true);
      return;
    }
    if (problem.status == 401 || ended) widget.onReauthenticationRequired();
    setState(() => _problem = problem);
    if (problem.status == 403 || problem.status == 404) {
      widget.onDenied?.call();
    }
  }

  /// The player doesn't say why it failed, so the server is asked whether it refused.
  Future<void> _fail(int run) async {
    setState(() {
      _release();
      _problem = ViewerProblem.play;
    });
    try {
      await _client(run).checkVideo(widget.assetId, motion: widget.motion);
    } on StubeProblem catch (problem) {
      if (!_live(run)) {
        if (run == _run) _checkOwnership();
      } else if (const {401, 403, 404}.contains(problem.status)) {
        _refused(problem);
      }
    } on Object {
      // Out of reach: the player's own failure stands.
    }
  }

  void _playerChanged() {
    final value = _player!.value;
    if (value.hasError) {
      unawaited(_fail(_run));
      return;
    }
    setState(() => _position = value.position);
  }

  void _toggle() {
    final player = _player;
    if (player == null) return;
    final value = player.value;
    if (value.isPlaying) {
      unawaited(player.pause());
      return;
    }
    // A finished video starts over.
    if (value.position >= value.duration) {
      unawaited(player.seekTo(Duration.zero).then((_) => player.play()));
    } else {
      unawaited(player.play());
    }
  }

  @override
  Widget build(BuildContext context) =>
      StubeTranslated(child: Builder(builder: _page));

  Widget _page(BuildContext context) {
    final says = ViewerWords.of(context);
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    // The motion photo's long name does not fit a narrow bar at large text.
    final titleBelow =
        widget.motion &&
        stubeLargeText(context) &&
        MediaQuery.sizeOf(context).width < tokens.breakpointCompact;
    final title = Text(widget.motion ? says.motionPhoto : says.video);
    return CallbackShortcuts(
      bindings: {
        const SingleActivator(
          LogicalKeyboardKey.escape,
          includeRepeats: false,
        ): () =>
            unawaited(Navigator.of(context).maybePop()),
      },
      child: Focus(
        autofocus: true,
        child: PopScope<void>(
          canPop: !_askingRemoval,
          onPopInvokedWithResult: (didPop, _) {
            if (!didPop) _keepInAlbum();
          },
          child: Scaffold(
            appBar: AppBar(
              title: titleBelow ? null : title,
              actions: [
                if (_copy case final copy? when !_askingRemoval && !_denied)
                  ListenableBuilder(
                    listenable: copy,
                    builder: (context, _) => Row(
                      children: copy.refused
                          ? const []
                          : [
                              IconButton(
                                tooltip: says.sendCopy,
                                icon: const Icon(Icons.share),
                                onPressed: copy.busy
                                    ? null
                                    : () => _askCopy(PhotosCopyAction.send),
                              ),
                              if (widget.copies?.saver != null)
                                IconButton(
                                  tooltip: says.saveTo(deviceWord()),
                                  icon: const Icon(Icons.download),
                                  onPressed: copy.busy
                                      ? null
                                      : () => _askCopy(PhotosCopyAction.save),
                                ),
                            ],
                    ),
                  ),
                if (widget.removal != null && !_askingRemoval)
                  PopupMenuButton<void>(
                    tooltip: says.more,
                    itemBuilder: (_) => [
                      if (widget.onSetCover case final setCover?)
                        PopupMenuItem<void>(
                          onTap: setCover,
                          child: Text(says.setCover),
                        ),
                      PopupMenuItem<void>(
                        onTap: _askRemoval,
                        child: Text(says.removeFromAlbum),
                      ),
                    ],
                  ),
              ],
            ),
            body: SafeArea(
              child: Column(
                children: [
                  if (titleBelow)
                    Padding(
                      padding: EdgeInsets.symmetric(horizontal: tokens.space5),
                      child: Align(
                        alignment: AlignmentDirectional.centerStart,
                        child: Semantics(
                          header: true,
                          // One line, so the player keeps its height.
                          child: FittedBox(
                            fit: BoxFit.scaleDown,
                            child: Text(
                              says.motionPhoto,
                              style: Theme.of(context).textTheme.titleMedium,
                            ),
                          ),
                        ),
                      ),
                    ),
                  Expanded(child: _body(context, says)),
                  if (_signInNeeded && _player != null)
                    Flexible(child: _refusal()),
                  if (widget.attribution case final line?)
                    Padding(
                      padding: EdgeInsets.symmetric(vertical: tokens.space2),
                      child: Text(line(says)),
                    ),
                  if (_copy case final copy?)
                    Flexible(
                      child: PhotosSendCopyPanel(
                        controller: copy,
                        onConfirm: _sendCopy,
                      ),
                    ),
                  if (widget.removal case final removal? when _askingRemoval)
                    AlbumRemovalQuestion(
                      question: removal.question(says),
                      error: _removalError?.call(says),
                      removing: _removing,
                      onCancel: _keepInAlbum,
                      onRemove: () => _remove(removal),
                    ),
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }

  /// Asks the server again after a refusal; a player stays while it does.
  Future<void> _tryAfterRefusal() async {
    setState(() => _signInNeeded = false);
    if (_player == null) return _open();
    final run = _run;
    try {
      await _client(run).checkVideo(widget.assetId, motion: widget.motion);
    } on StubeProblem catch (problem) {
      if (_live(run)) _refused(problem);
    } on Object {
      // Out of reach: what plays stays.
    }
  }

  Widget _refusal() => PhotosViewerRefusal(
    onSignIn: widget.onSignInAgain!,
    onTryAgain: () => unawaited(_tryAfterRefusal()),
  );

  Widget _body(BuildContext context, ViewerWords says) {
    if (_signInNeeded && _player == null) return Center(child: _refusal());
    final problem = _problem;
    if (problem != null) {
      return Center(
        child: PhotosLinkProblem(
          thing: widget.motion ? 'clip' : 'video',
          problem: problem,
          onRetry: _open,
        ),
      );
    }
    final player = _player;
    if (player == null) {
      return Center(child: StubeLoading(label: says.loadingVideo));
    }
    final value = player.value;
    final total = value.duration;
    final end = total.inMilliseconds.toDouble();
    final at = (_dragging ?? value.position.inMilliseconds.toDouble()).clamp(
      0.0,
      end,
    );
    String time(double ms) =>
        formatMediaDuration(Duration(milliseconds: ms.round())) ?? '0:00';
    return Column(
      children: [
        Expanded(
          child: Center(
            child: Semantics(
              label: says.video,
              child: AspectRatio(
                aspectRatio: value.aspectRatio,
                child: VideoPlayer(player),
              ),
            ),
          ),
        ),
        Row(
          children: [
            IconButton(
              tooltip: value.isPlaying ? says.pause : says.play,
              icon: Icon(value.isPlaying ? Icons.pause : Icons.play_arrow),
              onPressed: _toggle,
            ),
            Expanded(
              child: Slider(
                value: at,
                max: end,
                semanticFormatterCallback: (ms) =>
                    says.playedOf(time(ms), time(end)),
                // One seek when the person lets go, not a request per pixel.
                onChanged: (ms) => setState(() => _dragging = ms),
                onChangeEnd: (ms) {
                  setState(() => _dragging = null);
                  unawaited(player.seekTo(Duration(milliseconds: ms.round())));
                },
              ),
            ),
            ExcludeSemantics(child: Text('${time(at)} / ${time(end)}')),
            SizedBox(width: Theme.of(context).extension<StubeTokens>()!.space4),
          ],
        ),
      ],
    );
  }
}
