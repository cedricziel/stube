import 'dart:async';
import 'dart:typed_data';

import 'package:flutter/foundation.dart'
    show ValueListenable, ValueNotifier, visibleForTesting;
import 'package:flutter/gestures.dart';
import 'package:flutter/rendering.dart'
    show
        BoxHitTestResult,
        OpacityLayer,
        PaintingContext,
        PipelineOwner,
        RenderObjectVisitor,
        RenderProxyBox;
import 'package:flutter/scheduler.dart' show SchedulerPhase;
import 'package:flutter/semantics.dart' show SemanticsService;
import 'package:flutter/services.dart'
    show HardwareKeyboard, KeyRepeatEvent, LogicalKeyboardKey;
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'album_removal_question.dart';
import 'device_word.dart';
import 'owner_album_contents_view.dart' show AlbumInnerBack;
import 'owner_albums_section.dart';
import 'photo_capture_time.dart';
import 'photo_faces.dart';
import 'photo_zoom_pivot.dart';
import 'photos_kept_notice.dart';
import 'photos_link_problem.dart' show ViewerProblemView;
import 'photos_link_sheet.dart';
import 'photos_send_copy.dart';
import 'photos_send_copy_panel.dart';
import 'photos_sheet_over.dart';
import 'photos_video_page.dart';
import 'texts/people_words.dart';
import 'texts/viewer_words.dart';

/// Where to move among the Library's stills.
enum PhotosLibraryStillDirection {
  /// The still before the current one.
  previous,

  /// The still after the current one.
  next,

  /// The first eligible still in the month shown.
  first,

  /// The last eligible still in the month shown.
  last,
}

/// The stills of one accepted month in grid order and where the current one sits.
class PhotosLibraryStillOrder {
  /// Orders [stills] and finds [current] among them by id and `thumb_v`.
  PhotosLibraryStillOrder(
    List<PhotosTimelineBucketItem> stills,
    PhotosTimelineBucketItem current, {
    this.moreBefore = false,
    this.moreAfter = false,
    this.totalKnown = true,
  }) : stills = List.unmodifiable(stills),
       index = stills.indexWhere(
         (still) => still.id == current.id && still.thumbV == current.thumbV,
       );

  /// Every still the month shows, in the order the grid renders them.
  final List<PhotosTimelineBucketItem> stills;

  /// Position of the current still, or -1 once it left the month.
  final int index;

  /// Whether stills before these exist outside them: a newer month's.
  final bool moreBefore;

  /// Whether stills after these exist outside them: an older month's, or more of
  /// an album still to be loaded. Moving next from the last one asks for them.
  final bool moreAfter;

  /// Whether [count] is all there is to say "of" about.
  final bool totalKnown;

  /// How many stills the month shows.
  int get count => stills.length;

  /// Whether a still precedes the current one, in this month or a newer one.
  bool get hasPrevious => index > 0 || (index == 0 && moreBefore);

  /// Whether a still follows the current one, among these or beyond them.
  bool get hasNext => index >= 0 && (moreAfter || index < count - 1);

  /// The still before the current one in this month, if any.
  PhotosTimelineBucketItem? get previous =>
      index > 0 ? stills[index - 1] : null;

  /// The still after the current one among [stills], if any.
  PhotosTimelineBucketItem? get next =>
      index >= 0 && index < count - 1 ? stills[index + 1] : null;
}

/// Moves the open Library still preview through the same path its controls use.
class PhotosLibraryStillPreviewDriver {
  bool Function(PhotosLibraryStillDirection direction)? _move;
  PhotosLibraryStillOrder? Function()? _order;

  /// Binds the Library screen's move path and order read to the preview it just opened.
  void attach(
    bool Function(PhotosLibraryStillDirection direction) move,
    PhotosLibraryStillOrder? Function() order,
  ) {
    _move = move;
    _order = order;
  }

  /// Moves the most recently opened preview; false at an edge or when none is open.
  @visibleForTesting
  bool debugMoveStillPreview(PhotosLibraryStillDirection direction) =>
      _move?.call(direction) ?? false;

  /// Reads the most recently opened preview's order; null when it cannot move.
  @visibleForTesting
  PhotosLibraryStillOrder? debugStillOrder() => _order?.call();
}

/// Takes the open photo out of the album it was opened from, once the person agreed to [question].
/// [run] answers with why it failed; after a removal the viewer's owner closes it. Both are worded
/// in the language of the page.
typedef AlbumPhotoRemoval = ({
  ViewerText question,
  Future<ViewerText?> Function() run,
});

/// Creates the account-bound client used to read a Library still preview.
typedef PhotosLibraryPreviewClientFactory = OwnerAlbumContentsClient Function({
  required AccountSession session,
  required bool Function() isCurrent,
});

/// Stops stale preview pixels and semantics synchronously on ownership loss.
@visibleForTesting
class PhotosLibraryPreviewPaintGate extends SingleChildRenderObjectWidget {
  /// Creates a paint gate for one preview lifetime.
  const PhotosLibraryPreviewPaintGate({
    required this.revocation,
    required super.child,
    super.key,
  });

  /// Advances once when the selected preview can no longer be shown.
  final ValueListenable<int> revocation;

  @override
  PhotosLibraryPreviewPaintGateRenderObject createRenderObject(
    BuildContext context,
  ) => PhotosLibraryPreviewPaintGateRenderObject(revocation);

  @override
  void updateRenderObject(
    BuildContext context,
    covariant PhotosLibraryPreviewPaintGateRenderObject renderObject,
  ) => renderObject.updateRevocation(revocation);
}

/// Render state for [PhotosLibraryPreviewPaintGate].
@visibleForTesting
class PhotosLibraryPreviewPaintGateRenderObject extends RenderProxyBox {
  /// Creates a render gate subscribed to one preview lifetime.
  PhotosLibraryPreviewPaintGateRenderObject(this._revocation)
    : _paintSuppressed = _revocation.value > 0;

  ValueListenable<int> _revocation;
  bool _paintSuppressed;
  bool _listening = false;

  /// Whether this render object suppresses its child immediately.
  bool get paintSuppressed =>
      _paintSuppressed && (layer as OpacityLayer?)?.alpha == 0;

  @override
  bool get alwaysNeedsCompositing => true;

  /// Switches the signal when the framework reuses this render object.
  void updateRevocation(ValueListenable<int> revocation) {
    if (identical(_revocation, revocation)) return;
    if (_listening) _revocation.removeListener(_onRevoked);
    _revocation = revocation;
    _paintSuppressed = revocation.value > 0;
    if (attached) {
      revocation.addListener(_onRevoked);
      _listening = true;
      _onRevoked();
    }
    markNeedsPaint();
    markNeedsSemanticsUpdate();
  }

  @override
  void attach(PipelineOwner owner) {
    super.attach(owner);
    _revocation.addListener(_onRevoked);
    _listening = true;
    _onRevoked();
  }

  @override
  void detach() {
    if (_listening) _revocation.removeListener(_onRevoked);
    _listening = false;
    super.detach();
  }

  @override
  void dispose() {
    if (_listening) _revocation.removeListener(_onRevoked);
    _listening = false;
    super.dispose();
  }

  void _onRevoked() {
    if (_paintSuppressed || _revocation.value == 0) return;
    _paintSuppressed = true;
    markNeedsPaint();
    markNeedsSemanticsUpdate();
  }

  @override
  void paint(PaintingContext context, Offset offset) {
    layer = context.pushOpacity(
      offset,
      _paintSuppressed ? 0 : 255,
      _paintSuppressed ? (_, _) {} : super.paint,
      oldLayer: layer as OpacityLayer?,
    );
  }

  @override
  bool hitTest(BoxHitTestResult result, {required Offset position}) =>
      !_paintSuppressed && super.hitTest(result, position: position);

  @override
  void visitChildrenForSemantics(RenderObjectVisitor visitor) {
    if (!_paintSuppressed) super.visitChildrenForSemantics(visitor);
  }
}

/// A memory-only still preview for one accepted Library item.
///
/// The caller owns navigation, accepted-item quarantine, and the active
/// account. This page owns only the current preview request and decoded bytes.
class PhotosLibraryStillPreview extends StatefulWidget {
  /// Creates a preview of one authorized photo rendition.
  const PhotosLibraryStillPreview({
    required this.session,
    required this.item,
    required this.isSessionActive,
    required this.isCurrent,
    required this.ownershipChanges,
    required this.createClient,
    required this.onAssetDenied,
    this.closeOnDenial = true,
    required this.onReauthenticationRequired,
    this.onSignInAgain,
    required this.retryDeadline,
    required this.onRetryAfter,
    this.openSourceFile,
    this.sendCopy,
    this.linkSharer = const SharePlusLinkSharer(),
    this.onViewerHold = _noHold,
    this.onAutomaticRetire = _noRetireHook,
    this.order,
    this.monthLabel = '',
    this.month,
    this.place = ViewerPlace.library,
    this.viewOnly = false,
    this.removal,
    this.onSetCover,
    this.notice,
    this.attribution,
    this.onMove,
    this.onClose,
    this.beside = false,
    this.visible = true,
    this.now = DateTime.now,
    super.key,
  });

  /// The account that owns [item].
  final AccountSession session;

  /// Exact accepted Library item, including its current thumbnail version.
  final PhotosTimelineBucketItem item;

  /// Confirms that [session] is still the active account.
  final bool Function(AccountSession session) isSessionActive;

  /// Confirms the originating accepted month and rendition are still current.
  final bool Function() isCurrent;

  /// Notifies when the screen, accepted body, or session may have changed.
  final ValueListenable<int> ownershipChanges;

  /// Builds the session-scoped owner client with Library auth policy.
  final PhotosLibraryPreviewClientFactory createClient;

  /// Removes only this exact item from its still-current accepted month.
  final VoidCallback onAssetDenied;

  /// Whether a denial closes the page; false when [onAssetDenied] replaces it with an answer.
  final bool closeOnDenial;

  /// Clears the Library into its scoped reauthentication state.
  final VoidCallback onReauthenticationRequired;

  /// Starts sign-in again beside what is shown. With it a refused read keeps the page open
  /// and says so, and [onReauthenticationRequired] is called only for an ended sign-in.
  final VoidCallback? onSignInAgain;

  /// When the server last asked this account to wait before another request
  /// for [item]'s preview, if that moment has not passed.
  final DateTime? Function() retryDeadline;

  /// Remembers a server-requested wait, so closing and reopening this preview
  /// does not skip it.
  final ValueChanged<DateTime> onRetryAfter;

  /// Offers "Send copy" of the original through the system share sheet when set; without
  /// it the viewer has no such action.
  final PhotosSendCopyService? sendCopy;

  /// Where "Send link" of a new public link goes.
  final PhotosLinkSharer linkSharer;

  /// Opens a source file while the requesting panel is current, when hosted in Hub.
  final SourceFileOpener? openSourceFile;

  /// Remembers a `429 urn:stube:problem:rate-limited` wait for every preview
  /// request of this viewer, whichever asset it names. No other status starts it.
  final ValueChanged<DateTime> onViewerHold;

  /// Called once, before any pop or route removal, when this preview retires on
  /// its own: ownership lost, a typed denial or a 401. Never on manual Back.
  final VoidCallback onAutomaticRetire;

  /// The stills of [item]'s month in grid order; none shows no navigation.
  final PhotosLibraryStillOrder? order;

  /// The heading the position is exposed with, unless [month] gives it.
  final String monthLabel;

  /// The month shown, named in the language of the viewer.
  final DateTime? month;

  /// What [order] covers, for the words at its first and last photo and on the arrow back.
  final ViewerPlace place;

  /// Whether the photo is shared with the person, who may look at it and save it but not change
  /// or pass it on.
  final bool viewOnly;

  /// Offers "Remove from album" when set.
  final AlbumPhotoRemoval? removal;

  /// Offers "Set as album cover" under More actions of a photo that can leave its album.
  final VoidCallback? onSetCover;

  /// A short word from the viewer's owner over the photo, such as that more photos are loading.
  /// It gets the context of the viewer, for the names of months.
  final String Function(BuildContext context)? notice;

  /// Who added the photo to the shared album it was opened from.
  final ViewerText? attribution;

  /// Moves to the adjacent still, the one path Previous, Next and a swipe call.
  final bool Function(PhotosLibraryStillDirection direction)? onMove;

  /// Closes the viewer wherever it is by then; none closes the page it is on.
  final VoidCallback? onClose;

  /// Whether it is shown beside the grid instead of on a page of its own.
  final bool beside;

  /// Whether the person can see the viewer, so a system Back is meant for it. Only a viewer
  /// beside the grid can be hidden, behind another destination.
  final bool visible;

  /// Where the preview reads the time; a test passes a fake.
  final DateTime Function() now;

  @override
  State<PhotosLibraryStillPreview> createState() =>
      _PhotosLibraryStillPreviewState();
}

void _noRetireHook() {}

/// What a double tap, Enter or Space zooms to, and the most the preview alone is enlarged.
const _previewZoom = 2.0;

/// The most a pinch or the + key zooms to, with the original once it has loaded.
const _maxZoom = 5.0;

/// The longest side the original is decoded at, so a large photo cannot exhaust memory.
const _originalSide = 4096;

/// A larger original is not read into memory; the preview stays.
const _originalMaxBytes = 100 * 1024 * 1024;

/// `failed` can be asked for again; `unshowable` is too large or not decodable here.
enum _Original { none, loading, shown, failed, unshowable }

typedef _Zoom = ({double scale, Alignment pivot});
const _fit = (scale: 1.0, pivot: Alignment.center);

/// "Photo 3 of 42", "Photo 3" while the total is unknown, or null when [order]
/// offers no navigation: the shown still has left its set or is the only one.
String? _positionOf(
  PhotosLibraryStillOrder? order, [
  ViewerWords says = const EnglishViewerWords(),
]) => order == null || !(order.hasPrevious || order.hasNext)
    ? null
    : says.position(order.index + 1, order.totalKnown ? order.count : null);

void _noHold(DateTime _) {}

/// [order] when it offers navigation, else null.
PhotosLibraryStillOrder? _shownOrder(PhotosLibraryStillOrder? order) =>
    _positionOf(order) == null ? null : order;

class _PhotosLibraryStillPreviewState extends State<PhotosLibraryStillPreview> {
  final _paintRevocation = ValueNotifier<int>(0);
  final _imageFocus = FocusNode(debugLabel: 'still image');
  final _backFocus = FocusNode(debugLabel: 'back to library');
  final _previousFocus = FocusNode(debugLabel: 'previous still');
  final _nextFocus = FocusNode(debugLabel: 'next still');
  final _resetFocus = FocusNode(debugLabel: 'reset zoom');
  final _infoFocus = FocusNode(debugLabel: 'photo info');
  Object? _infoRequest;
  LibraryPhotoInfo? _info;
  StubeProblem? _infoProblem;
  final _albumFocus = FocusNode(debugLabel: 'add to album');
  final _linkFocus = FocusNode(debugLabel: 'share link');

  /// Whether the server lets this person pass the shown photo on.
  var _mayShare = false;
  var _linking = false;

  /// Whether a tap beside the link sheet must not close it.
  var _linkHeld = false;
  bool _choosingAlbum = false;
  DateTime? _albumRetryAfter;
  final _pageFocus = FocusNode(debugLabel: 'photo', skipTraversal: true);
  final _moreFocus = FocusNode(debugLabel: 'more actions');
  final _keepFocus = FocusNode(debugLabel: 'keep in album');
  bool _askingRemoval = false;
  bool _removing = false;
  ViewerText? _removalError;

  /// The viewer's content, kept while it moves between a page of its own and the pane.
  final _content = GlobalKey();

  /// The words of the page around [_content], as last built.
  ViewerWords _says = const EnglishViewerWords();
  final _sendFocus = FocusNode(debugLabel: 'send copy');
  final _saveFocus = FocusNode(debugLabel: 'save to device');
  final _sendKey = GlobalKey();
  PhotosSendCopyController? _sendCopy;

  /// Who is in the photo.
  late final _faces = PhotoFaces(
    session: widget.session,
    httpClient: () => widget
        .createClient(
          session: widget.session,
          isCurrent: () => _isCurrent(_generation),
        )
        .httpClient,
    isCurrent: () => _isCurrent(_generation),
    onAuthenticationFailure: (_) async => _endForSignIn(),
    onSignInAgain: widget.onSignInAgain == null
        ? null
        : (_) async => widget.onSignInAgain?.call(),
    copies: widget.sendCopy,
    now: widget.now,
  );
  final _positionFocus = FocusNode(
    debugLabel: 'still position',
    skipTraversal: true,
  );
  ThumbnailTransfer? _transfer;
  StreamIterator<List<int>>? _iterator;
  MemoryImage? _image;
  MemoryImage? _retiredImage;
  ImageProvider? _original;
  ImageProvider? _retiredOriginal;
  _Original _originalState = _Original.none;
  ThumbnailTransfer? _originalTransfer;
  StubeProblem? _problem;
  var _generation = 0;
  var _loading = true;
  var _closed = false;

  /// The server refused a read although the sign-in has not ended.
  var _refused = false;
  var _retired = false;
  var _handlingTerminalResult = false;
  var _popScheduled = false;
  final _zoom = ValueNotifier<_Zoom>(_fit);
  final _surface = GlobalKey();
  var _zoomed = false;
  var _swipe = true;
  _Zoom _fromZoom = _fit;
  var _fromFocal = Offset.zero;
  var _tapAt = Offset.zero;
  late int _ownershipRevision;
  ModalRoute<dynamic>? _route;
  NavigatorState? _navigator;

  @override
  void initState() {
    super.initState();
    _ownershipRevision = widget.ownershipChanges.value;
    widget.ownershipChanges.addListener(_onOwnershipChanged);
    final sendCopy = widget.sendCopy;
    if (sendCopy != null) {
      _sendCopy = PhotosSendCopyController(
        service: sendCopy,
        session: widget.session,
        createClient: widget.createClient,
        onSignInRequired: _endForSignIn,
      );
    }
    _faces.addListener(_facesChanged);
    _announce();
    _start();
  }

  void _facesChanged() {
    if (mounted) setState(() {});
  }

  /// Asks who a face is, over the photo and its details.
  void _askWho(PhotosAssetFace face) {
    final page = _content.currentContext;
    if (page == null || !_isCurrent(_generation)) return;
    unawaited(_faces.ask(page, widget.item.id, face));
  }

  /// Requests [PhotosLibraryStillPreview.item] once, unless a server-requested wait
  /// for it is still running.
  void _start() {
    final deadline = widget.retryDeadline();
    final wait = deadline?.difference(widget.now());
    if (wait != null && wait > Duration.zero) {
      _loading = false;
      _problem = StubeProblem(
        type: 'urn:stube:problem:rate-limited',
        title: 'Too many requests',
        status: 429,
        retryAfter: wait,
      );
      return;
    }
    unawaited(_load(++_generation));
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _route = ModalRoute.of(context);
    _navigator = Navigator.of(context);
  }

  @override
  void didUpdateWidget(PhotosLibraryStillPreview oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (!identical(oldWidget.ownershipChanges, widget.ownershipChanges)) {
      oldWidget.ownershipChanges.removeListener(_onOwnershipChanged);
      _ownershipRevision = widget.ownershipChanges.value;
      widget.ownershipChanges.addListener(_onOwnershipChanged);
    }
    _checkOwnership();
    if (_closed || _retired || _handlingTerminalResult) return;
    _handOffVanishingFocus();
    final moved =
        oldWidget.item.id != widget.item.id ||
        oldWidget.item.thumbV != widget.item.thumbV;
    final newMonth =
        widget.monthLabel != oldWidget.monthLabel ||
        widget.month != oldWidget.month;
    if (newMonth || _positionOf(widget.order) != _positionOf(oldWidget.order)) {
      _announce(moved: moved, newMonth: newMonth);
    }
    if (moved) {
      _refused = false;
      _moveToCurrentItem();
    }
  }

  /// Says the position once the frame is built, plus the edge a move reached.
  void _announce({bool moved = false, bool newMonth = false}) {
    final order = widget.order;
    if (order == null || _positionOf(order) == null) return;
    final edge = !moved || newMonth
        ? null
        // An unknown total with nothing loaded ahead is not the end.
        : order.next == null && (order.totalKnown || !order.moreAfter)
        ? PhotosLibraryStillDirection.last
        : order.previous == null
        ? PhotosLibraryStillDirection.first
        : null;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted || _closed || _retired) return;
      final position = _positionOf(order, _says)!;
      final message = newMonth
          ? '$position, ${_heading()}'
          : switch (edge) {
              null => position,
              PhotosLibraryStillDirection.first =>
                '$position. ${_says.first(widget.place)}',
              _ => '$position. ${_says.last(widget.place)}',
            };
      unawaited(
        SemanticsService.sendAnnouncement(
          View.of(context),
          message,
          Directionality.of(context),
        ),
      );
    });
  }

  /// What the shown photos belong to: the month in the viewer's language, or the album.
  String _heading() => switch (widget.month) {
    null => widget.monthLabel,
    final month => MaterialLocalizations.of(
      _content.currentContext ?? context,
    ).formatMonthYear(month),
  };

  /// Only a focused Previous or Next that this update removes hands its focus on,
  /// once the frame is built, to the opposite control. None survives only when
  /// the month is left with a lone still, which shows no controls and no label,
  /// so the image region takes the focus.
  void _handOffVanishingFocus() {
    final order = _shownOrder(widget.order);
    final lostPrevious =
        _previousFocus.hasFocus && !(order?.hasPrevious ?? false);
    final lostNext = _nextFocus.hasFocus && !(order?.hasNext ?? false);
    if (!lostPrevious && !lostNext) return;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted || _closed || _retired) return;
      final now = _shownOrder(widget.order);
      final survivor = lostPrevious
          ? (now?.hasNext ?? false ? _nextFocus : null)
          : (now?.hasPrevious ?? false ? _previousFocus : null);
      (survivor ?? _imageFocus).requestFocus();
    });
  }

  /// Leaves what is on top, as a system Back does: an open panel first, then the photo.
  void _back() => unawaited(Navigator.of(context).maybePop());

  void _move(PhotosLibraryStillDirection direction) {
    if (_closed || _retired || _askingRemoval) return;
    widget.onMove?.call(direction);
  }

  RenderBox? get _box =>
      _surface.currentContext?.findRenderObject() as RenderBox?;

  bool get _canZoom =>
      _image != null &&
      !_loading &&
      !_closed &&
      !_retired &&
      _size?.isEmpty == false;

  Size? get _size {
    final box = _box;
    return box != null && box.hasSize ? box.size : null;
  }

  /// One recognizer owns every touch, so a swipe, a pinch and a pan never race.
  void _onScaleStart(ScaleStartDetails details) {
    if (_zoomed || details.pointerCount > 1) _swipe = false;
    _fromZoom = _zoom.value;
    _fromFocal = _box?.globalToLocal(details.focalPoint) ?? Offset.zero;
  }

  void _onScaleUpdate(ScaleUpdateDetails details) {
    if (details.pointerCount > 1) _swipe = false;
    if (!_canZoom || (_fromZoom.scale <= 1 && details.scale == 1)) {
      return;
    }
    _zoomAt(
      _box!.globalToLocal(details.focalPoint),
      _fromFocal,
      _fromZoom,
      _fromZoom.scale * details.scale,
    );
  }

  void _onScaleEnd(ScaleEndDetails details) {
    if (details.pointerCount > 0) {
      _swipe = false;
      return;
    }
    final velocity = details.velocity.pixelsPerSecond;
    final swipe = _swipe && !_zoomed && _shownOrder(widget.order) != null;
    _swipe = true;
    if (swipe &&
        velocity.dx.abs() >= kMinFlingVelocity &&
        velocity.dx.abs() > velocity.dy.abs()) {
      _move(
        velocity.dx < 0
            ? PhotosLibraryStillDirection.next
            : PhotosLibraryStillDirection.previous,
      );
    }
  }

  void _toggleCenteredZoom() {
    if (!_canZoom || !_isCurrent(_generation)) return;
    if (_zoomed) return _resetZoom();
    final center = _size!.center(Offset.zero);
    _zoomAt(center, center, _fit, _previewZoom);
  }

  void _onDoubleTap() {
    if (_zoomed) return _resetZoom();
    if (!_canZoom) return;
    final at = _box!.globalToLocal(_tapAt);
    _zoomAt(at, at, _fit, _previewZoom);
  }

  /// Zooms to [scale] (1x to 5x) keeping the point at [from] under [focal].
  void _zoomAt(Offset focal, Offset from, _Zoom start, double scale) {
    if (scale < 1.02) return _resetZoom();
    final size = _size!;
    final s = scale.clamp(1.0, _maxZoom);
    final translation = start.pivot.alongSize(size) * (1 - start.scale);
    final held = (from - translation) / start.scale;
    // Scaling around p translates by (1 - s) * p. Keep that pivot relative
    // to the image so resizing preserves the visible region on the first frame.
    final pivot = (focal - held * s) / (1 - s);
    _zoom.value = (scale: s, pivot: photoZoomPivot(pivot, size));
    if (s > _previewZoom) unawaited(_loadOriginal());
    if (_zoomed) return;
    setState(() => _zoomed = true);
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted || !_zoomed || _closed || _retired) return;
      unawaited(
        SemanticsService.sendAnnouncement(
          View.of(context),
          _says.zoomedIn,
          Directionality.of(context),
        ),
      );
    });
  }

  /// Zooms around the centre one keyboard step in or out.
  void _stepZoom(double factor) {
    final center = _size!.center(Offset.zero);
    _zoomAt(center, center, _zoom.value, _zoom.value.scale * factor);
  }

  /// Reads the original of the shown still once, for detail the preview does not have. The
  /// preview stays under it, so nothing moves and a photo this phone can't decode stays visible.
  Future<void> _loadOriginal() async {
    final generation = _generation;
    if (_originalState != _Original.none || !_isCurrent(generation)) return;
    final wait = widget.retryDeadline()?.difference(widget.now());
    if (wait != null && wait > Duration.zero) {
      return _setOriginal(_Original.failed);
    }
    final transfer = _originalTransfer = ThumbnailTransfer();
    bool current() => _isCurrent(generation) && !transfer.isCancelled;
    _setOriginal(_Original.loading);
    StreamIterator<List<int>>? iterator;
    try {
      final client = widget.createClient(
        session: widget.session,
        isCurrent: current,
      );
      final stream = await client.getAssetOriginal(
        assetId: widget.item.id,
        transfer: transfer,
      );
      if (!current()) return await _discard(stream);
      iterator = StreamIterator(stream);
      final bytes = BytesBuilder(copy: false);
      while (await iterator.moveNext()) {
        if (!current()) return;
        bytes.add(iterator.current);
        if (bytes.length > _originalMaxBytes) {
          return _setOriginal(_Original.unshowable);
        }
      }
      if (!current()) return;
      _original = ResizeImage(
        MemoryImage(bytes.takeBytes()),
        width: _originalSide,
        height: _originalSide,
        policy: ResizeImagePolicy.fit,
      );
      setState(() {});
    } on Object catch (error) {
      if (!current()) return;
      if (error is StubeProblem && _handleReadProblem(error)) return;
      _setOriginal(_Original.failed);
    } finally {
      if (iterator != null) await _cancelIterator(iterator);
      if (identical(_originalTransfer, transfer)) _originalTransfer = null;
    }
  }

  void _evictRetiredOriginal() {
    final original = _retiredOriginal;
    if (original != null) unawaited(original.evict());
  }

  void _setOriginal(_Original state) {
    if (mounted && _originalState != state) {
      setState(() => _originalState = state);
    }
  }

  /// Drops the original and any request for it.
  void _dropOriginal() {
    _originalTransfer?.cancel();
    _originalTransfer = null;
    _originalState = _Original.none;
    final original = _original;
    _original = null;
    if (original == null) return;
    _retiredOriginal = original;
    _evictRetiredOriginal();
    // Again once the displaced image has left the tree, as for the preview.
    WidgetsBinding.instance.addPostFrameCallback(
      (_) => _evictRetiredOriginal(),
    );
  }

  /// Back to 1x. Focus on Reset follows it to the image; any other focus stays.
  void _resetZoom() {
    if (!_zoomed) return;
    if (_resetFocus.hasFocus) _imageFocus.requestFocus();
    _clearZoom();
    if (mounted) setState(() {});
  }

  void _clearZoom() {
    _zoomed = false;
    // Zooming in again asks again.
    if (_originalState == _Original.failed) {
      _originalState = _Original.none;
    }
    _zoom.value = _fit;
  }

  /// Drops the previous item's request and pixels, then loads the new item once.
  /// Every result is guarded by [_generation], so a late answer for the item left
  /// behind can never reach the new one.
  void _moveToCurrentItem() {
    _clearInfo();
    _choosingAlbum = false;
    _askingRemoval = false;
    _mayShare = false;
    _linking = false;
    _linkHeld = false;
    _faces.leave();
    ++_generation;
    _cancelRequest();
    _dropOriginal();
    _sendCopy?.stop();
    final image = _image;
    if (image != null) PaintingBinding.instance.imageCache.evict(image);
    _image = null;
    _problem = null;
    _loading = true;
    _resetZoom();
    _start();
  }

  bool _isCurrent(int generation) =>
      mounted &&
      !_closed &&
      !_retired &&
      generation == _generation &&
      widget.isCurrent() &&
      widget.isSessionActive(widget.session);

  Future<void> _load(int generation) async {
    if (!_isCurrent(generation)) return;
    final transfer = ThumbnailTransfer();
    _transfer = transfer;
    StreamIterator<List<int>>? iterator;
    try {
      final client = widget.createClient(
        session: widget.session,
        isCurrent: () => _isCurrent(generation) && !transfer.isCancelled,
      );
      if (client.endSessionOnAuthenticationFailure) {
        throw StateError('Library preview cannot end the active session');
      }
      final stream = await client.getAssetThumbnail(
        assetId: widget.item.id,
        variant: 'preview',
        // A photo opened from a link has no version yet.
        version: widget.item.thumbV.isEmpty ? null : widget.item.thumbV,
        transfer: transfer,
      );
      if (!_isCurrent(generation)) {
        await _discard(stream);
        return;
      }
      iterator = StreamIterator<List<int>>(stream);
      _iterator = iterator;
      final bytes = BytesBuilder(copy: false);
      while (await iterator.moveNext()) {
        if (!_isCurrent(generation)) return;
        bytes.add(iterator.current);
      }
      if (!_isCurrent(generation)) return;
      final image = MemoryImage(bytes.takeBytes());
      setState(() {
        _image = image;
        _problem = null;
        _loading = false;
      });
      if (!widget.viewOnly) unawaited(_askMayShare(generation));
      unawaited(_faces.read(widget.item.id));
    } on Object catch (error) {
      if (!_isCurrent(generation)) return;
      final problem = error is StubeProblem ? error : ViewerProblem.preview;
      if (_handleReadProblem(problem)) return;
      setState(() {
        _problem = problem;
        _loading = false;
      });
    } finally {
      if (iterator != null) {
        if (identical(_iterator, iterator)) _iterator = null;
        await _cancelIterator(iterator);
      }
      if (identical(_transfer, transfer)) _transfer = null;
    }
  }

  SharingClient _sharing(int generation) {
    bool current() => _isCurrent(generation);
    final client = widget.createClient(
      session: widget.session,
      isCurrent: current,
    );
    return SharingClient.forSession(
      widget.session,
      httpClient: client.httpClient,
      isCurrent: current,
      onAuthenticationFailure: (_) async {
        if (current()) _endForSignIn();
      },
    );
  }

  /// Without an answer there is no action: seeing a photo does not say it may be passed on.
  Future<void> _askMayShare(int generation) async {
    try {
      final may = await _sharing(generation).mayShare(widget.item.id);
      if (may && _isCurrent(generation)) setState(() => _mayShare = true);
    } on Object catch (error) {
      debugPrint('Could not ask about sharing: ${error.runtimeType}');
    }
  }

  void _openLink() {
    if (_isCurrent(_generation)) setState(() => _linking = true);
  }

  void _closeLink() {
    if (!mounted || !_linking) return;
    setState(() {
      _linking = false;
      _linkHeld = false;
    });
    _linkFocus.requestFocus();
  }

  Widget? _linkSheet() {
    if (!_linking || !_isCurrent(_generation)) return null;
    final generation = _generation;
    return PopScope<void>(
      canPop: false,
      onPopInvokedWithResult: (didPop, _) {
        if (!didPop) _closeLink();
      },
      child: PhotosLinkSheet(
        key: ValueKey(widget.item.id),
        sharing: _sharing(generation),
        object: widget.item.id,
        motion: widget.item.hasMotion,
        sharer: widget.linkSharer,
        says: _says,
        now: widget.now,
        onHeld: (held) {
          if (_isCurrent(generation) && held != _linkHeld) {
            setState(() => _linkHeld = held);
          }
        },
        onClose: _closeLink,
      ),
    );
  }

  /// Asks the server again after a refusal; a shown photo stays while it does.
  Future<void> _tryAfterRefusal() async {
    final generation = _generation;
    if (!_isCurrent(generation)) return;
    setState(() => _refused = false);
    if (_image == null) return _retry();
    try {
      await widget
          .createClient(
            session: widget.session,
            isCurrent: () => _isCurrent(generation),
          )
          .photoInfo(widget.item.id);
      if (!_isCurrent(generation)) return;
      if (!widget.viewOnly) unawaited(_askMayShare(generation));
      unawaited(_faces.read(widget.item.id));
    } on Object catch (error) {
      if (!_isCurrent(generation)) return;
      if (error is StubeProblem) _handleReadProblem(error);
    }
  }

  bool _handleReadProblem(StubeProblem problem) {
    if (problem.status == 401 ||
        problem.type == 'urn:stube:problem:unauthenticated' ||
        // A token that is gone reports as a passing failure, but nobody is signed in.
        widget.onSignInAgain != null && photosSignInEnded(widget.session)) {
      _endForSignIn();
      return true;
    }
    if (problem.type == 'urn:stube:problem:forbidden' ||
        problem.type == 'urn:stube:problem:not-found') {
      _handlingTerminalResult = true;
      _closed = true;
      _loading = false;
      _problem = null;
      _retirePreview();
      widget.onAutomaticRetire();
      widget.onAssetDenied();
      _handlingTerminalResult = false;
      if (widget.closeOnDenial) _dismissOwnedRoute();
      return true;
    }
    final wait = problem.retryAfter;
    if (wait != null && wait > Duration.zero) {
      final until = widget.now().add(wait);
      widget.onRetryAfter(until);
      if (problem.status == 429 &&
          problem.type == 'urn:stube:problem:rate-limited') {
        widget.onViewerHold(until);
      }
    }
    return false;
  }

  bool _openingFile = false;
  bool _fileFailed = false;

  Future<void> _openFile(String id) async {
    final generation = _generation;
    final request = _infoRequest;
    bool current() =>
        _isCurrent(generation) &&
        request != null &&
        identical(request, _infoRequest);
    if (_openingFile || !current()) return;
    setState(() {
      _openingFile = true;
      _fileFailed = false;
    });
    final opened = await widget.openSourceFile!(id, current);
    if (!current()) return;
    if (opened) {
      _dismissOwnedRoute();
      return;
    }
    setState(() {
      _openingFile = false;
      _fileFailed = true;
    });
  }

  void _clearInfo() {
    _openingFile = false;
    _fileFailed = false;
    _infoRequest = null;
    _info = null;
    _infoProblem = null;
  }

  void _closeInfo() {
    final generation = _generation;
    setState(_clearInfo);
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (_isCurrent(generation) && _infoFocus.context != null) {
        _infoFocus.requestFocus();
      }
    });
  }

  Future<void> _readInfo() async {
    final generation = _generation;
    if (!_isCurrent(generation)) return;
    final request = Object();
    bool current() =>
        identical(request, _infoRequest) && _isCurrent(generation);
    setState(() {
      _clearInfo();
      _infoRequest = request;
    });
    final wait = widget.retryDeadline()?.difference(widget.now());
    if (wait != null && wait > Duration.zero) {
      _infoProblem = StubeProblem(
        type: 'urn:stube:problem:rate-limited',
        title: 'Too many requests',
        status: 429,
        retryAfter: wait,
      );
      return;
    }
    try {
      final client = widget.createClient(
        session: widget.session,
        isCurrent: current,
      );
      final info = await client.photoInfo(
        widget.item.id,
        language: StubeLanguageScope.of(context).tag,
      );
      if (current()) setState(() => _info = info);
    } on Object catch (error) {
      if (!current()) return;
      final problem = error is StubeProblem ? error : ViewerProblem.info;
      if (_handleReadProblem(problem)) return;
      setState(() => _infoProblem = problem);
    }
  }

  Widget _infoPanel(BuildContext context) {
    final info = _info;
    final problem = _infoProblem;
    if (problem != null) {
      return ViewerProblemView(
        problem: problem,
        onRetry: _readInfo,
        now: widget.now,
      );
    }
    if (info == null) return StubeLoading(label: _says.loadingInfo);
    final theme = Theme.of(context);
    final tokens = theme.extension<StubeTokens>()!;
    final taken = photoTakenWords(
      context,
      info.takenLocal,
      dayOnly: info.noCaptureDate,
    );
    final guessed = info.noCaptureDate
        ? _says.takenFromFileDay
        : info.fromFileName
        ? _says.takenFromFileName
        : null;
    final quiet = theme.textTheme.bodyMedium?.copyWith(
      color: theme.colorScheme.onSurfaceVariant,
    );
    final size = [?info.dimensions, _says.size(info.bytes)].join(' · ');
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        if (taken != null || info.place.isNotEmpty)
          Padding(
            padding: EdgeInsets.all(tokens.space4),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                if (taken != null)
                  Text(taken, style: theme.textTheme.titleMedium),
                if (taken != null && guessed != null)
                  Text(guessed, style: quiet),
                if (info.place.isNotEmpty) Text(info.place, style: quiet),
              ],
            ),
          ),
        if (_faces.items.isNotEmpty)
          FaceList(
            faces: _faces.items,
            pictures: _faces.pictures,
            onPick: _askWho,
          ),
        if (info.camera.isNotEmpty)
          ListTile(
            leading: const Icon(Icons.photo_camera_outlined),
            title: Text(info.camera),
          ),
        ListTile(
          leading: const Icon(Icons.image_outlined),
          title: Text(info.name),
          subtitle: Text(size),
        ),
        if (widget.openSourceFile != null && info.sourceFile != null)
          Padding(
            padding: EdgeInsets.all(tokens.space4),
            child: OutlinedButton.icon(
              onPressed: _openingFile
                  ? null
                  : () => _openFile(info.sourceFile!),
              icon: const Icon(Icons.folder_outlined),
              label: Text(
                _openingFile ? _says.openingFiles : _says.openInFiles,
              ),
            ),
          ),
        if (_fileFailed)
          Semantics(
            liveRegion: true,
            child: Padding(
              padding: EdgeInsets.symmetric(horizontal: tokens.space4),
              child: Text(_says.fileFailed),
            ),
          ),
        SizedBox(height: tokens.space4),
      ],
    );
  }

  /// The info over the lower part of the photo, on a phone: pulled or tapped away, or closed.
  Widget _infoSheet(BuildContext context) {
    final theme = Theme.of(context);
    final tokens = theme.extension<StubeTokens>()!;
    final request = _infoRequest;
    void close() {
      if (identical(request, _infoRequest)) _closeInfo();
    }

    return PhotosLibraryPreviewPaintGate(
      revocation: _paintRevocation,
      child: Semantics(
        scopesRoute: true,
        namesRoute: true,
        explicitChildNodes: true,
        label: _says.info,
        child: Stack(
          children: [
            ModalBarrier(
              color: theme.colorScheme.scrim.withValues(alpha: 0.32),
              semanticsLabel: _says.closeInfo,
              onDismiss: close,
            ),
            NotificationListener<DraggableScrollableNotification>(
              onNotification: (drag) {
                if (drag.extent <= drag.minExtent) {
                  WidgetsBinding.instance.addPostFrameCallback((_) => close());
                }
                return false;
              },
              child: DraggableScrollableSheet(
                key: ObjectKey(request),
                initialChildSize: 0.55,
                minChildSize: 0.25,
                maxChildSize: 0.92,
                builder: (context, scroll) => Material(
                  key: const ValueKey('photos-info-sheet'),
                  color: theme.colorScheme.surfaceContainerLow,
                  clipBehavior: Clip.antiAlias,
                  borderRadius: BorderRadius.vertical(
                    top: Radius.circular(tokens.radiusLg),
                  ),
                  child: CustomScrollView(
                    controller: scroll,
                    slivers: [
                      SliverAppBar(
                        pinned: true,
                        primary: false,
                        automaticallyImplyLeading: false,
                        backgroundColor: theme.colorScheme.surfaceContainerLow,
                        title: Text(_says.info),
                        actions: [
                          IconButton(
                            autofocus: true,
                            tooltip: _says.closeInfo,
                            onPressed: close,
                            icon: const Icon(Icons.close),
                          ),
                        ],
                      ),
                      SliverToBoxAdapter(
                        child: SafeArea(top: false, child: _infoPanel(context)),
                      ),
                    ],
                  ),
                ),
              ),
            ),
          ],
        ),
      ),
    );
  }

  /// Ends the viewer because the account must sign in again, as a 401 on the preview does.
  /// With [PhotosLibraryStillPreview.onSignInAgain] it stays open unless the sign-in ended.
  void _endForSignIn() {
    if (!mounted || _closed || _retired || _handlingTerminalResult) return;
    if (widget.onSignInAgain != null && !photosSignInEnded(widget.session)) {
      _sendCopy?.stop();
      _faces.leave();
      setState(() {
        _refused = true;
        _loading = false;
        _problem = null;
        _clearInfo();
        _choosingAlbum = false;
        _linking = false;
        _linkHeld = false;
      });
      return;
    }
    _handlingTerminalResult = true;
    _closed = true;
    _loading = false;
    _problem = null;
    _retirePreview();
    widget.onAutomaticRetire();
    widget.onReauthenticationRequired();
    _handlingTerminalResult = false;
    _dismissOwnedRoute();
  }

  /// Sends a copy of the original once the person has read what it contains.
  void _confirmSendCopy() {
    final sendCopy = _sendCopy;
    if (sendCopy == null || !_isCurrent(_generation)) return;
    final generation = _generation;
    final box = _sendKey.currentContext?.findRenderObject();
    final origin = box is RenderBox && box.hasSize
        ? box.localToGlobal(Offset.zero) & box.size
        : null;
    unawaited(
      sendCopy.confirm(
        assetId: widget.item.id,
        origin: origin,
        isCurrent: () => _isCurrent(generation),
      ),
    );
  }

  Future<void> _retry() async {
    if (_loading || !_isCurrent(_generation)) return;
    final image = _image;
    if (image != null) PaintingBinding.instance.imageCache.evict(image);
    setState(() {
      _image = null;
      _problem = null;
      _loading = true;
    });
    unawaited(_load(++_generation));
  }

  void _checkOwnership() {
    if (_closed || _retired || _handlingTerminalResult) return;
    if (_isCurrent(_generation)) return;
    _retireAndDismiss();
  }

  void _onOwnershipChanged() {
    if (_closed || _retired || _handlingTerminalResult) return;
    final revision = widget.ownershipChanges.value;
    final revoked = revision != _ownershipRevision;
    _ownershipRevision = revision;
    if (revoked) {
      _retireAndDismiss();
    } else {
      _checkOwnership();
    }
  }

  void _retireAndDismiss() {
    final firstRetirement = !_retired;
    _retirePreview();
    if (firstRetirement) widget.onAutomaticRetire();
    _closed = true;
    _loading = false;
    _problem = null;
    if (_popScheduled) return;
    _popScheduled = true;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      _popScheduled = false;
      if (!mounted) return;
      _popOwnedRoute();
    });
  }

  void _close() {
    if (_closed) return;
    _retirePreview();
    if (mounted) {
      setState(() {
        _closed = true;
        _loading = false;
        _problem = null;
      });
    } else {
      _closed = true;
    }
  }

  void _popOwnedRoute() => _dismissOwnedRoute();

  void _dismissOwnedRoute() {
    if (!mounted) return;
    if (widget.onClose case final close?) return close();
    final route = _route;
    final navigator = _navigator;
    if (route == null || navigator == null || !route.isActive) {
      return;
    }
    if (!identical(route.navigator, navigator)) return;
    if (route.isCurrent) {
      if (navigator.canPop()) navigator.pop();
    } else {
      navigator.removeRoute(route);
    }
  }

  void _onPopInvoked(bool didPop) {
    if (didPop) {
      _close();
    } else if (_infoRequest != null) {
      _closeInfo();
    } else if (_askingRemoval) {
      _keepInAlbum();
    } else if (widget.beside && widget.visible) {
      widget.onClose?.call();
    }
  }

  void _retirePreview({bool rebuild = true}) {
    if (_retired) return;
    _retired = true;
    _clearInfo();
    _faces.leave();
    ++_generation;
    _cancelRequest();
    _dropOriginal();
    _sendCopy?.stop();
    final image = _image;
    _image = null;
    _retiredImage = image;
    _evictRetiredImage();
    _paintRevocation.value++;
    if (rebuild) _showRetired();
  }

  void _cancelRequest() {
    _transfer?.cancel();
    _transfer = null;
    final iterator = _iterator;
    _iterator = null;
    if (iterator != null) unawaited(_cancelIterator(iterator));
  }

  /// Evicts now, and again once the displaced [Image] has left the tree: until then it can
  /// resolve the same provider again and put the decoded pixels back in the cache.
  void _evictRetiredImage() {
    final image = _retiredImage;
    if (image != null) PaintingBinding.instance.imageCache.evict(image);
  }

  /// Replaces the retired preview's widgets so none of them outlive the revocation.
  void _showRetired() {
    if (!mounted) return;
    void rebuild() {
      if (!mounted) return;
      setState(() {});
      WidgetsBinding.instance.addPostFrameCallback((_) => _evictRetiredImage());
    }

    if (WidgetsBinding.instance.schedulerPhase ==
        SchedulerPhase.persistentCallbacks) {
      WidgetsBinding.instance.addPostFrameCallback((_) => rebuild());
    } else {
      rebuild();
    }
  }

  @override
  void dispose() {
    widget.ownershipChanges.removeListener(_onOwnershipChanged);
    _retirePreview(rebuild: false);
    _sendCopy?.dispose();
    _faces.dispose();
    _evictRetiredImage();
    _paintRevocation.dispose();
    _zoom.dispose();
    for (final node in [
      _imageFocus,
      _backFocus,
      _previousFocus,
      _nextFocus,
      _resetFocus,
      _infoFocus,
      _linkFocus,
      _albumFocus,
      _pageFocus,
      _moreFocus,
      _keepFocus,
      _sendFocus,
      _saveFocus,
      _positionFocus,
    ]) {
      node.dispose();
    }
    super.dispose();
  }

  Future<void> _cancelIterator(StreamIterator<List<int>> iterator) async {
    try {
      await iterator.cancel();
    } on Object {
      // Leaving this page makes any transport cleanup error irrelevant.
    }
  }

  Future<void> _discard(Stream<List<int>> stream) async {
    try {
      await stream.listen((_) {}).cancel();
    } on Object {
      // A stale response is never presented.
    }
  }

  @override
  Widget build(BuildContext context) => CallbackShortcuts(
    bindings: {const SingleActivator(LogicalKeyboardKey.escape): _back},
    child: Focus(
      focusNode: _pageFocus,
      autofocus: true,
      // The photo takes its keys as soon as it opens, before anything else is focused.
      onKeyEvent: _onKey,
      child: _inLanguage(
        Builder(
          key: _content,
          builder: (context) {
            _says = ViewerWords.of(context);
            final page = _page(context);
            return PhotosSheetOver(
              sheet: _linkSheet(),
              held: _linkHeld,
              child: page,
            );
          },
        ),
      ),
    ),
  );

  /// A page of its own is translated; the pane beside the grid speaks as the grid does.
  Widget _inLanguage(Widget content) =>
      widget.beside ? content : StubeTranslated(child: content);

  void _askRemoval() {
    if (!_isCurrent(_generation)) return;
    setState(() {
      _askingRemoval = true;
      _removalError = null;
    });
    _focusOnceBuilt(_keepFocus);
  }

  void _keepInAlbum() {
    if (_removing) return;
    setState(() => _askingRemoval = false);
    _focusOnceBuilt(_moreFocus);
  }

  void _focusOnceBuilt(FocusNode node) =>
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted && node.context != null) node.requestFocus();
      });

  Future<void> _remove(AlbumPhotoRemoval removal) async {
    if (_removing || !_isCurrent(_generation)) return;
    // The buttons leave while the request runs, and the person may move on meanwhile.
    _pageFocus.requestFocus();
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
    if (failure != null && _pageFocus.hasPrimaryFocus) {
      _focusOnceBuilt(_keepFocus);
    }
  }

  Widget _removalQuestion(AlbumPhotoRemoval removal) => AlbumRemovalQuestion(
    question: removal.question(_says),
    error: _removalError?.call(_says),
    removing: _removing,
    cancelFocus: _keepFocus,
    onCancel: _keepInAlbum,
    onRemove: () => _remove(removal),
  );

  void _playMotion() {
    final generation = _generation;
    if (!_isCurrent(generation)) return;
    unawaited(
      Navigator.of(context).push<void>(
        MaterialPageRoute<void>(
          builder: (_) => PhotosVideoPage(
            assetId: widget.item.id,
            motion: true,
            session: widget.session,
            isCurrent: () => _isCurrent(generation),
            ownershipChanges: _paintRevocation,
            createClient: widget.createClient,
            onReauthenticationRequired: _endForSignIn,
            onSignInAgain: widget.onSignInAgain,
          ),
        ),
      ),
    );
  }

  Widget _photoActions(StubeTokens tokens) => Row(
    mainAxisSize: MainAxisSize.min,
    children: [
      _control(
        tokens,
        focusNode: _infoFocus,
        tooltip: _says.info,
        onPressed: (_sendCopy?.busy ?? false) ? null : _readInfo,
        icon: const Icon(Icons.info_outline),
      ),
      if (widget.removal == null) _albumButton(tokens),
      if (widget.removal == null && _mayShare)
        _control(
          tokens,
          focusNode: _linkFocus,
          tooltip: _says.shareLink,
          onPressed: (_sendCopy?.busy ?? false) ? null : _openLink,
          icon: const Icon(Icons.link),
        ),
    ],
  );

  Widget _albumButton(StubeTokens tokens) => _control(
    tokens,
    focusNode: _albumFocus,
    tooltip: _says.addToAlbum,
    onPressed: (_sendCopy?.busy ?? false) ? null : _chooseAlbum,
    icon: const Icon(Icons.playlist_add),
  );

  void _chooseAlbum() {
    if (_isCurrent(_generation)) setState(() => _choosingAlbum = true);
  }

  /// What does not fit beside the title on a small phone once a photo can leave its album.
  Widget _moreActions(StubeTokens tokens) => _focusRing(
    tokens,
    _moreFocus,
    tokens.radiusFull,
    MenuAnchor(
      childFocusNode: _moreFocus,
      menuChildren: [
        if (widget.onSetCover case final setCover?)
          MenuItemButton(onPressed: setCover, child: Text(_says.setCover)),
        if (!widget.viewOnly)
          MenuItemButton(
            onPressed: _chooseAlbum,
            child: Text(_says.addToAlbum),
          ),
        if (_mayShare)
          MenuItemButton(onPressed: _openLink, child: Text(_says.shareLink)),
        MenuItemButton(
          onPressed: _askRemoval,
          child: Text(_says.removeFromAlbum),
        ),
      ],
      builder: (context, menu, _) => IconButton(
        focusNode: _moreFocus,
        tooltip: _says.more,
        iconSize: tokens.targetMin,
        style: IconButton.styleFrom(
          minimumSize: Size.square(tokens.touchTarget),
        ),
        onPressed: _askingRemoval || (_sendCopy?.busy ?? false)
            ? null
            : () => menu.isOpen ? menu.close() : menu.open(),
        icon: const Icon(Icons.more_vert),
      ),
    ),
  );

  final _pickerBack = AlbumInnerBack();

  Widget _albumPicker() {
    final generation = _generation;
    bool current() => _choosingAlbum && _isCurrent(generation);
    void back() {
      if (!_pickerBack.close()) setState(() => _choosingAlbum = false);
    }

    final client = widget.createClient(
      session: widget.session,
      isCurrent: current,
    );
    return _panel(
      _says.addToAlbum,
      back,
      OwnerAlbumsSection(
        addAssetIds: [widget.item.id],
        pickerBack: _pickerBack,
        session: widget.session,
        httpClient: client.httpClient,
        isSessionActive: (session) =>
            identical(session, widget.session) && current(),
        onAuthenticationFailure: (_) async {
          if (current()) _endForSignIn();
        },
        retryDeadline: (_) => _albumRetryAfter,
        onRetryAfter: (_, deadline) => _albumRetryAfter = deadline,
        now: widget.now,
      ),
    );
  }

  Widget _panel(String title, VoidCallback back, Widget child) {
    return PopScope<void>(
      canPop: !widget.visible,
      onPopInvokedWithResult: (didPop, _) {
        if (didPop) {
          _close();
        } else if (widget.visible && _isCurrent(_generation)) {
          back();
        }
      },
      child: PhotosLibraryPreviewPaintGate(
        revocation: _paintRevocation,
        child: Scaffold(
          appBar: StubeAppBar(
            title: title,
            leading: BackButton(onPressed: back),
          ),
          body: SafeArea(child: SingleChildScrollView(child: child)),
        ),
      ),
    );
  }

  Widget _page(BuildContext context) {
    final canRender = !_closed && !_retired && _isCurrent(_generation);
    if (!canRender && !_closed && !_retired && !_handlingTerminalResult) {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted) _checkOwnership();
      });
    }
    final order = canRender ? _shownOrder(widget.order) : null;
    final showImage = canRender && !_loading && _image != null;
    final removal = showImage && _askingRemoval ? widget.removal : null;
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final info = showImage && _infoRequest != null;
    // A phone either way up; a wider window has room for a page of its own.
    final sheet =
        info &&
        MediaQuery.sizeOf(context).shortestSide < tokens.breakpointCompact;
    if (info && !sheet) {
      return _panel(_says.info, _closeInfo, _infoPanel(context));
    }
    if (showImage && _choosingAlbum) return _albumPicker();
    final motion = showImage && widget.item.hasMotion;
    // While zoomed only to hide them again, and never under a notice.
    final facesButton =
        showImage &&
        _faces.items.isNotEmpty &&
        (!_zoomed || (_faces.shown && _originalNotice == null));
    final showReset = showImage && _zoomed;
    final beside = widget.beside;
    // A narrow bar shrinks the date to make room for its buttons, unreadably so with large
    // text or a full row of them. The link's place counts before the server said yes, so the
    // photo does not move when it does.
    final buttons = widget.viewOnly
        ? 0
        : 1 +
              (widget.removal == null ? 2 : 1) +
              (_sendCopy == null ? 0 : 1) +
              (widget.sendCopy?.saver == null || _sendCopy == null ? 0 : 1);
    final width = MediaQuery.sizeOf(context).width;
    final dateBelow =
        width < tokens.breakpointCompact &&
        (stubeLargeText(context) ||
            width - (buttons + 1) * tokens.touchTarget < 72);
    final date = PhotosLibraryPreviewPaintGate(
      revocation: _paintRevocation,
      child: PhotoTakenTitle(widget.item),
    );
    final viewer = PopScope<void>(
      canPop: !sheet && !_askingRemoval && (!beside || !widget.visible),
      onPopInvokedWithResult: (didPop, _) => _onPopInvoked(didPop),
      child: Scaffold(
        appBar: AppBar(
          leading: _control(
            tokens,
            focusNode: _backFocus,
            tooltip: beside ? _says.closePhoto : _says.back(widget.place),
            onPressed: _removing ? null : _back,
            icon: Icon(beside ? Icons.close : Icons.arrow_back),
          ),
          titleSpacing: tokens.space1,
          title: dateBelow ? null : date,
          actions: [
            if (showImage && !widget.viewOnly)
              if (_sendCopy == null)
                _photoActions(tokens)
              else
                ListenableBuilder(
                  listenable: _sendCopy!,
                  builder: (context, _) => _photoActions(tokens),
                ),
            if (showImage && !widget.viewOnly && _sendCopy != null)
              ListenableBuilder(
                listenable: _sendCopy!,
                builder: (context, _) => KeyedSubtree(
                  key: _sendKey,
                  child: _control(
                    tokens,
                    key: const ValueKey('photos-library-still-send-copy'),
                    focusNode: _sendFocus,
                    tooltip: _says.sendCopy,
                    onPressed: _sendCopy!.busy ? null : _sendCopy!.ask,
                    icon: StubeIcon('share', size: tokens.targetMin),
                  ),
                ),
              ),
            if (showImage &&
                _sendCopy != null &&
                widget.sendCopy?.saver != null)
              ListenableBuilder(
                listenable: _sendCopy!,
                builder: (context, _) => _control(
                  tokens,
                  key: const ValueKey('photos-library-still-save-to-device'),
                  focusNode: _saveFocus,
                  tooltip: _says.saveTo(deviceWord()),
                  onPressed: _sendCopy!.busy
                      ? null
                      : () => _sendCopy!.ask(
                          action: PhotosCopyAction.save,
                          savedBefore: widget.sendCopy!.hasSaved(
                            widget.session,
                            widget.item.id,
                          ),
                          hasMotion: widget.item.hasMotion,
                        ),
                  icon: StubeIcon('download', size: tokens.targetMin),
                ),
              ),
            if (showImage && widget.removal != null)
              if (_sendCopy case final copy?)
                ListenableBuilder(
                  listenable: copy,
                  builder: (context, _) => _moreActions(tokens),
                )
              else
                _moreActions(tokens),
          ],
        ),
        // The bar holds its space whenever an image is shown, so Reset appearing
        // or leaving never resizes the image the zoom was clamped against.
        bottomNavigationBar: order == null && !showImage
            ? null
            : PhotosLibraryPreviewPaintGate(
                revocation: _paintRevocation,
                child: removal != null
                    ? _removalQuestion(removal)
                    : order == null
                    ? _resetBar(tokens, showReset)
                    : _navigationBar(context, order, showReset),
              ),
        body: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            if (dateBelow)
              // Clear of a cutout at the side, as the bar above is.
              SafeArea(
                top: false,
                bottom: false,
                child: Padding(
                  padding: EdgeInsets.symmetric(horizontal: tokens.space5),
                  child: Semantics(header: true, child: date),
                ),
              ),
            Expanded(
              child: Stack(
                fit: StackFit.expand,
                children: [
                  GestureDetector(
                    behavior: HitTestBehavior.opaque,
                    excludeFromSemantics: true,
                    onScaleStart: _onScaleStart,
                    onScaleUpdate: _onScaleUpdate,
                    onScaleEnd: _onScaleEnd,
                    // Only a shown image waits for a second tap, so Retry is not delayed.
                    onDoubleTapDown: showImage
                        ? (details) => _tapAt = details.globalPosition
                        : null,
                    onDoubleTap: showImage ? _onDoubleTap : null,
                    child: Center(
                      child: PhotosLibraryPreviewPaintGate(
                        revocation: _paintRevocation,
                        child: !canRender
                            ? const SizedBox.shrink()
                            : _imageStop(
                                tokens,
                                _loading
                                    ? StubeLoading(label: _says.loadingPhoto)
                                    : _image != null
                                    ? Semantics(
                                        image: true,
                                        label: _says.picture,
                                        hint: _zoomed
                                            ? _says.resetZoom
                                            : _says.zoomIn,
                                        onTap: _toggleCenteredZoom,
                                        child: KeyedSubtree(
                                          key: const ValueKey(
                                            'photos-library-still-zoom-surface',
                                          ),
                                          child: ClipRect(
                                            key: _surface,
                                            child: Stack(
                                              children: [
                                                ListenableBuilder(
                                                  listenable: _zoom,
                                                  builder: (_, image) =>
                                                      Transform.scale(
                                                        scale:
                                                            _zoom.value.scale,
                                                        alignment:
                                                            _zoom.value.pivot,
                                                        child: image,
                                                      ),
                                                  child: _pixels(),
                                                ),
                                                if (_faces.items.isNotEmpty)
                                                  Positioned.fill(
                                                    child: FaceFrames(
                                                      faces: _faces.items,
                                                      zoom: _zoom,
                                                      shown: _faces.shown,
                                                      onPick: _askWho,
                                                    ),
                                                  ),
                                              ],
                                            ),
                                          ),
                                        ),
                                      )
                                    : _refused
                                    ? _refusal()
                                    : _previewError(_problem!),
                              ),
                      ),
                    ),
                  ),
                  // Above the picture's corner, so a zoomed detail stays uncovered.
                  if (motion && !_zoomed)
                    Align(
                      alignment: AlignmentDirectional.topStart,
                      child: Padding(
                        padding: EdgeInsetsDirectional.only(
                          start: tokens.space2,
                          top: tokens.space2,
                          bottom: tokens.space2,
                          // The button for the faces keeps its corner.
                          end: facesButton
                              ? tokens.space2 * 2 + tokens.touchTarget
                              : tokens.space2,
                        ),
                        child: PhotosLibraryPreviewPaintGate(
                          revocation: _paintRevocation,
                          child: FilledButton.tonalIcon(
                            onPressed: _playMotion,
                            icon: const Icon(Icons.motion_photos_on),
                            label: Text(_says.playMotion),
                          ),
                        ),
                      ),
                    ),
                  if (facesButton)
                    Align(
                      alignment: AlignmentDirectional.topEnd,
                      child: Padding(
                        padding: EdgeInsets.all(tokens.space2),
                        child: PhotosLibraryPreviewPaintGate(
                          revocation: _paintRevocation,
                          child: _facesButton(context, tokens),
                        ),
                      ),
                    ),
                  if (canRender)
                    if (widget.notice?.call(context) ?? _originalNotice
                        case final notice?)
                      Align(
                        alignment: Alignment.topCenter,
                        child: _noticeOf(tokens, notice),
                      ),
                  if (canRender)
                    Align(
                      alignment: Alignment.bottomCenter,
                      child: Column(
                        mainAxisSize: MainAxisSize.min,
                        children: [
                          // Over the photo, which stays as it was.
                          if (_refused && showImage)
                            Flexible(
                              child: Material(
                                color: Theme.of(context).colorScheme.surface,
                                child: _refusal(),
                              ),
                            ),
                          if (widget.attribution case final line?)
                            _noticeOf(tokens, line(_says)),
                          if (_sendCopy case final copy?)
                            Flexible(
                              child: PhotosSendCopyPanel(
                                controller: copy,
                                onConfirm: _confirmSendCopy,
                              ),
                            ),
                        ],
                      ),
                    ),
                ],
              ),
            ),
          ],
        ),
      ),
    );
    // The viewer keeps its place in the tree, so its zoom and focus outlive the sheet.
    return Stack(
      fit: StackFit.expand,
      children: [
        ExcludeFocus(
          excluding: sheet,
          child: ExcludeSemantics(excluding: sheet, child: viewer),
        ),
        if (sheet) _infoSheet(context),
      ],
    );
  }

  /// Shows and hides the frames, for who has no mouse to point with.
  Widget _facesButton(BuildContext context, StubeTokens tokens) {
    final says = PeopleWords.of(context);
    return IconButton.filledTonal(
      tooltip: _faces.shown ? says.hideFaces : says.showFaces,
      isSelected: _faces.shown,
      style: IconButton.styleFrom(minimumSize: Size.square(tokens.touchTarget)),
      onPressed: () => _faces.shown = !_faces.shown,
      icon: const Icon(Icons.face_outlined),
      selectedIcon: const Icon(Icons.face),
    );
  }

  /// The preview, with the original over it once that has loaded and decoded.
  Widget _pixels() {
    final preview = _image!;
    final original = _original;
    return Stack(
      children: [
        Image(
          image: preview,
          fit: BoxFit.contain,
          errorBuilder: (context, error, stackTrace) {
            _showDecodeFailure(preview);
            return const SizedBox.shrink();
          },
        ),
        if (original != null)
          Positioned.fill(
            child: Image(
              key: const ValueKey('photos-library-still-original'),
              image: original,
              excludeFromSemantics: true,
              fit: BoxFit.contain,
              frameBuilder: (_, child, frame, _) {
                if (frame != null) _settleOriginal(original, _Original.shown);
                return child;
              },
              errorBuilder: (_, _, _) {
                _settleOriginal(original, _Original.unshowable);
                return const SizedBox.shrink();
              },
            ),
          ),
      ],
    );
  }

  void _settleOriginal(ImageProvider original, _Original state) {
    if (_originalState == state) return;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (identical(_original, original)) _setOriginal(state);
    });
  }

  String? get _originalNotice => !_zoomed
      ? null
      : switch (_originalState) {
          _Original.loading => _says.loadingDetail,
          _Original.failed => _says.detailFailed,
          _Original.unshowable => _says.detailUnavailable,
          _Original.none || _Original.shown => null,
        };

  Widget _noticeOf(StubeTokens tokens, String notice) => IgnorePointer(
    child: Semantics(
      liveRegion: true,
      child: Container(
        margin: EdgeInsets.all(tokens.space2),
        padding: EdgeInsets.symmetric(
          horizontal: tokens.space3,
          vertical: tokens.space1,
        ),
        decoration: BoxDecoration(
          color: Theme.of(context).colorScheme.surface,
          borderRadius: BorderRadius.circular(tokens.radiusSm),
        ),
        child: Text(notice, style: Theme.of(context).textTheme.bodySmall),
      ),
    ),
  );

  // Move the viewport by a quarter of its size. The same clamp as touch
  // panning keeps the edge visible even when the key is held.
  void _arrow(Offset direction) {
    if (_zoomed) {
      final size = _size!;
      final delta =
          Offset(direction.dx * size.width, direction.dy * size.height) / 4;
      final start = _zoom.value;
      _zoomAt(-delta, Offset.zero, start, start.scale);
      return;
    }
    final order = _shownOrder(widget.order);
    if (order == null) return;
    if (direction.dx < 0 && order.hasPrevious) {
      _move(PhotosLibraryStillDirection.previous);
    } else if (direction.dx > 0 && order.hasNext) {
      _move(PhotosLibraryStillDirection.next);
    }
  }

  /// The viewer's one stop between Back and the controls.
  Widget _imageStop(StubeTokens tokens, Widget child) => Focus(
    key: const ValueKey('photos-library-still-image'),
    focusNode: _imageFocus,
    onKeyEvent: _onKey,
    child: _focusRing(tokens, _imageFocus, tokens.radiusSm, child),
  );

  KeyEventResult _onKey(FocusNode node, KeyEvent event) {
    if (!node.hasPrimaryFocus ||
        !_canZoom ||
        !_isCurrent(_generation) ||
        (_sendCopy?.busy ?? false)) {
      return KeyEventResult.ignored;
    }
    final key = event.logicalKey;
    if (!_zoomed &&
        (key == LogicalKeyboardKey.home || key == LogicalKeyboardKey.end) &&
        SingleActivator(key).accepts(event, HardwareKeyboard.instance)) {
      final order = _shownOrder(widget.order);
      final first = key == LogicalKeyboardKey.home;
      if (event is! KeyRepeatEvent &&
          order != null &&
          (first ? order.previous : order.next) != null) {
        _move(
          first
              ? PhotosLibraryStillDirection.first
              : PhotosLibraryStillDirection.last,
        );
      }
      return KeyEventResult.handled;
    }
    final zoom = switch (event.character) {
      '+' || '=' => 1.5,
      '-' => 1 / 1.5,
      _ => null,
    };
    if (zoom != null) {
      _stepZoom(zoom);
      return KeyEventResult.handled;
    }
    final direction = switch (key) {
      LogicalKeyboardKey.arrowLeft => const Offset(-1, 0),
      LogicalKeyboardKey.arrowRight => const Offset(1, 0),
      LogicalKeyboardKey.arrowUp => const Offset(0, -1),
      LogicalKeyboardKey.arrowDown => const Offset(0, 1),
      _ => null,
    };
    if (direction != null &&
        (_zoomed || direction.dx != 0) &&
        SingleActivator(key).accepts(event, HardwareKeyboard.instance)) {
      if (_zoomed || event is! KeyRepeatEvent) _arrow(direction);
      return KeyEventResult.handled;
    }
    if (const SingleActivator(
          LogicalKeyboardKey.enter,
          includeRepeats: false,
        ).accepts(event, HardwareKeyboard.instance) ||
        const SingleActivator(
          LogicalKeyboardKey.space,
          includeRepeats: false,
        ).accepts(event, HardwareKeyboard.instance)) {
      _toggleCenteredZoom();
      return KeyEventResult.handled;
    }
    return KeyEventResult.ignored;
  }

  /// Draws the token focus ring over [child] while [node] has focus.
  Widget _focusRing(
    StubeTokens tokens,
    FocusNode node,
    double radius,
    Widget child,
  ) => ListenableBuilder(
    listenable: node,
    builder: (context, child) => DecoratedBox(
      position: DecorationPosition.foreground,
      decoration: BoxDecoration(
        border: node.hasFocus
            ? Border.all(
                color: Color(tokens.colors.focus),
                width: tokens.space1 / 2,
              )
            : null,
        borderRadius: BorderRadius.circular(radius),
      ),
      child: child,
    ),
    child: child,
  );

  /// An icon button whose glyph is at least [StubeTokens.targetMin] and whose
  /// touch area is at least [StubeTokens.touchTarget].
  Widget _control(
    StubeTokens tokens, {
    required FocusNode focusNode,
    required String tooltip,
    required VoidCallback? onPressed,
    required Widget icon,
    Key? key,
  }) => _focusRing(
    tokens,
    focusNode,
    tokens.radiusFull,
    IconButton(
      key: key,
      focusNode: focusNode,
      tooltip: tooltip,
      iconSize: tokens.targetMin,
      style: IconButton.styleFrom(minimumSize: Size.square(tokens.touchTarget)),
      onPressed: onPressed,
      icon: icon,
    ),
  );

  Widget _navigationBar(
    BuildContext context,
    PhotosLibraryStillOrder order,
    bool showReset,
  ) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final position = _positionOf(order, _says)!;
    Widget slot(Widget? control) =>
        SizedBox.square(dimension: tokens.touchTarget, child: control);
    Widget button(PhotosLibraryStillDirection direction) {
      final next = direction == PhotosLibraryStillDirection.next;
      return _control(
        tokens,
        key: ValueKey('photos-library-still-${next ? 'next' : 'previous'}'),
        focusNode: next ? _nextFocus : _previousFocus,
        tooltip: next ? _says.next : _says.previous,
        onPressed: () => _move(direction),
        icon: StubeIcon(
          next ? 'chevron-right' : 'chevron-left',
          size: tokens.targetMin,
        ),
      );
    }

    return SafeArea(
      child: Padding(
        padding: EdgeInsets.symmetric(
          horizontal: tokens.space4,
          vertical: tokens.space2,
        ),
        child: Row(
          children: <Widget>[
            slot(
              order.hasPrevious
                  ? button(PhotosLibraryStillDirection.previous)
                  : null,
            ),
            Expanded(
              child: Focus(
                key: const ValueKey('photos-library-still-position-focus'),
                focusNode: _positionFocus,
                child: Semantics(
                  container: true,
                  excludeSemantics: true,
                  label: '$position, ${_heading()}',
                  child: Text(
                    position,
                    key: const ValueKey('photos-library-still-position'),
                    textAlign: TextAlign.center,
                    style: Theme.of(context).textTheme.bodyMedium,
                  ),
                ),
              ),
            ),
            slot(
              order.hasNext ? button(PhotosLibraryStillDirection.next) : null,
            ),
            if (showReset) _resetControl(tokens),
          ],
        ),
      ),
    );
  }

  /// Reset sits beside Next, or alone when the month shows no navigation.
  Widget _resetControl(StubeTokens tokens) => SizedBox.square(
    dimension: tokens.touchTarget,
    child: _control(
      tokens,
      key: const ValueKey('photos-library-still-reset'),
      focusNode: _resetFocus,
      tooltip: _says.resetZoom,
      onPressed: _resetZoom,
      icon: const Icon(Icons.zoom_out_map),
    ),
  );

  Widget _resetBar(StubeTokens tokens, bool showReset) => SafeArea(
    child: Padding(
      padding: EdgeInsets.symmetric(
        horizontal: tokens.space4,
        vertical: tokens.space2,
      ),
      child: Row(
        mainAxisAlignment: MainAxisAlignment.end,
        children: <Widget>[
          showReset
              ? _resetControl(tokens)
              : SizedBox.square(dimension: tokens.touchTarget),
        ],
      ),
    ),
  );

  void _showDecodeFailure(MemoryImage image) {
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted || !identical(_image, image)) return;
      PaintingBinding.instance.imageCache.evict(image);
      _clearZoom();
      setState(() {
        _image = null;
        _problem = ViewerProblem.display;
      });
    });
  }

  Widget _refusal() => PhotosViewerRefusal(
    onSignIn: widget.onSignInAgain!,
    onTryAgain: () => unawaited(_tryAfterRefusal()),
  );

  Widget _previewError(StubeProblem problem) => SingleChildScrollView(
    child: Semantics(
      liveRegion: true,
      container: true,
      child: ConstrainedBox(
        constraints: const BoxConstraints(maxWidth: 480),
        child: ViewerProblemView(
          problem: problem,
          onRetry: _retry,
          now: widget.now,
        ),
      ),
    ),
  );
}
