import 'dart:async';
import 'dart:typed_data';

import 'package:flutter/foundation.dart'
    show ValueListenable, ValueNotifier, visibleForTesting;
import 'package:flutter/gestures.dart' show kMinFlingVelocity;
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
import 'package:flutter/services.dart' show LogicalKeyboardKey;
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

/// Which neighbor a move of the open still preview goes to.
enum PhotosLibraryStillDirection {
  /// The still before the current one.
  previous,

  /// The still after the current one.
  next,
}

/// The stills of one accepted month in grid order and where the current one sits.
class PhotosLibraryStillOrder {
  /// Orders [stills] and finds [current] among them by id and `thumb_v`.
  PhotosLibraryStillOrder(
    List<PhotosTimelineBucketItem> stills,
    PhotosTimelineBucketItem current,
  ) : stills = List.unmodifiable(stills),
      index = stills.indexWhere(
        (still) => still.id == current.id && still.thumbV == current.thumbV,
      );

  /// Every still the month shows, in the order the grid renders them.
  final List<PhotosTimelineBucketItem> stills;

  /// Position of the current still, or -1 once it left the month.
  final int index;

  /// How many stills the month shows.
  int get count => stills.length;

  /// Whether a still precedes the current one.
  bool get hasPrevious => index > 0;

  /// Whether a still follows the current one.
  bool get hasNext => index >= 0 && index < count - 1;

  /// The still before the current one, if any.
  PhotosTimelineBucketItem? get previous =>
      hasPrevious ? stills[index - 1] : null;

  /// The still after the current one, if any.
  PhotosTimelineBucketItem? get next => hasNext ? stills[index + 1] : null;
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
    required this.onReauthenticationRequired,
    required this.retryDeadline,
    required this.onRetryAfter,
    this.onViewerHold = _noHold,
    this.onAutomaticRetire = _noRetireHook,
    this.order,
    this.monthLabel = '',
    this.onMove,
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

  /// Clears the Library into its scoped reauthentication state.
  final VoidCallback onReauthenticationRequired;

  /// When the server last asked this account to wait before another request
  /// for [item]'s preview, if that moment has not passed.
  final DateTime? Function() retryDeadline;

  /// Remembers a server-requested wait, so closing and reopening this preview
  /// does not skip it.
  final ValueChanged<DateTime> onRetryAfter;

  /// Remembers a `429 urn:stube:problem:rate-limited` wait for every preview
  /// request of this viewer, whichever asset it names. No other status starts it.
  final ValueChanged<DateTime> onViewerHold;

  /// Called once, before any pop or route removal, when this preview retires on
  /// its own: ownership lost, a typed denial or a 401. Never on manual Back.
  final VoidCallback onAutomaticRetire;

  /// The month's stills in grid order around [item]; none shows no navigation.
  final PhotosLibraryStillOrder? order;

  /// The month heading the position is exposed with.
  final String monthLabel;

  /// Moves to the adjacent still, the one path Previous, Next and a swipe call.
  final bool Function(PhotosLibraryStillDirection direction)? onMove;

  /// Where the preview reads the time; a test passes a fake.
  final DateTime Function() now;

  @override
  State<PhotosLibraryStillPreview> createState() =>
      _PhotosLibraryStillPreviewState();
}

void _noRetireHook() {}

/// "Photo 3 of 42", or null when [order] offers no navigation: the shown still
/// has left the month or is its only still.
String? _positionOf(PhotosLibraryStillOrder? order) =>
    order == null || order.index < 0 || order.count < 2
    ? null
    : 'Photo ${order.index + 1} of ${order.count}';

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
  final _positionFocus = FocusNode(
    debugLabel: 'still position',
    skipTraversal: true,
  );
  ThumbnailTransfer? _transfer;
  StreamIterator<List<int>>? _iterator;
  MemoryImage? _image;
  MemoryImage? _retiredImage;
  StubeProblem? _problem;
  var _generation = 0;
  var _loading = true;
  var _closed = false;
  var _retired = false;
  var _handlingTerminalResult = false;
  var _popScheduled = false;
  late int _ownershipRevision;
  ModalRoute<dynamic>? _route;
  NavigatorState? _navigator;

  @override
  void initState() {
    super.initState();
    _ownershipRevision = widget.ownershipChanges.value;
    widget.ownershipChanges.addListener(_onOwnershipChanged);
    _announce();
    _start();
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
    if (_positionOf(widget.order) != _positionOf(oldWidget.order)) {
      _announce(moved: moved);
    }
    if (moved) _moveToCurrentItem();
  }

  /// Says the position once the frame is built, plus the edge a move reached.
  void _announce({bool moved = false}) {
    final order = widget.order;
    final position = _positionOf(order);
    if (order == null || position == null) return;
    final edge = !moved
        ? null
        : !order.hasNext
        ? 'Last photo in this month'
        : !order.hasPrevious
        ? 'First photo in this month'
        : null;
    final message = edge == null ? position : '$position. $edge';
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted || _closed || _retired) return;
      unawaited(
        SemanticsService.sendAnnouncement(
          View.of(context),
          message,
          Directionality.of(context),
        ),
      );
    });
  }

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

  void _back() => unawaited(Navigator.of(context).maybePop());

  void _move(PhotosLibraryStillDirection direction) {
    if (_closed || _retired) return;
    widget.onMove?.call(direction);
  }

  void _onSwipe(DragEndDetails details) {
    final velocity = details.primaryVelocity ?? 0;
    if (velocity.abs() < kMinFlingVelocity) return;
    _move(
      velocity < 0
          ? PhotosLibraryStillDirection.next
          : PhotosLibraryStillDirection.previous,
    );
  }

  /// Drops the previous item's request and pixels, then loads the new item once.
  /// Every result is guarded by [_generation], so a late answer for the item left
  /// behind can never reach the new one.
  void _moveToCurrentItem() {
    ++_generation;
    _cancelRequest();
    final image = _image;
    if (image != null) PaintingBinding.instance.imageCache.evict(image);
    _image = null;
    _problem = null;
    _loading = true;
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
        version: widget.item.thumbV,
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
    } on Object catch (error) {
      if (!_isCurrent(generation)) return;
      final problem = error is StubeProblem
          ? error
          : const StubeProblem(
              type: 'urn:stube:problem:internal',
              title: 'Could not load preview',
              status: 500,
            );
      if (problem.status == 401 ||
          problem.type == 'urn:stube:problem:unauthenticated') {
        _handlingTerminalResult = true;
        _closed = true;
        _loading = false;
        _problem = null;
        _retirePreview();
        widget.onAutomaticRetire();
        widget.onReauthenticationRequired();
        _handlingTerminalResult = false;
        _dismissOwnedRoute();
        return;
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
        _dismissOwnedRoute();
        return;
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
    final route = _route;
    final navigator = _navigator;
    if (!mounted || route == null || navigator == null || !route.isActive) {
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
    if (didPop) _close();
  }

  void _retirePreview({bool rebuild = true}) {
    if (_retired) return;
    _retired = true;
    ++_generation;
    _cancelRequest();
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
    _evictRetiredImage();
    _paintRevocation.dispose();
    for (final node in [
      _imageFocus,
      _backFocus,
      _previousFocus,
      _nextFocus,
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
    child: Focus(autofocus: true, skipTraversal: true, child: _page(context)),
  );

  Widget _page(BuildContext context) {
    final canRender = !_closed && !_retired && _isCurrent(_generation);
    if (!canRender && !_closed && !_retired && !_handlingTerminalResult) {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted) _checkOwnership();
      });
    }
    final order = canRender ? _shownOrder(widget.order) : null;
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    return PopScope<void>(
      onPopInvokedWithResult: (didPop, _) => _onPopInvoked(didPop),
      child: Scaffold(
        appBar: AppBar(
          leading: _control(
            tokens,
            focusNode: _backFocus,
            tooltip: 'Back to Library',
            onPressed: _back,
            icon: const Icon(Icons.arrow_back),
          ),
          title: const Text('Still preview'),
        ),
        bottomNavigationBar: order == null
            ? null
            : PhotosLibraryPreviewPaintGate(
                revocation: _paintRevocation,
                child: _navigationBar(context, order),
              ),
        body: GestureDetector(
          behavior: HitTestBehavior.opaque,
          excludeFromSemantics: true,
          onHorizontalDragEnd: order == null ? null : _onSwipe,
          child: Center(
            child: PhotosLibraryPreviewPaintGate(
              revocation: _paintRevocation,
              child: !canRender
                  ? const SizedBox.shrink()
                  : _imageStop(
                      tokens,
                      _loading
                          ? const StubeLoading(label: 'Loading still preview')
                          : _image != null
                          ? Semantics(
                              image: true,
                              label: 'Photo preview',
                              child: Image(
                                image: _image!,
                                fit: BoxFit.contain,
                                errorBuilder: (context, error, stackTrace) {
                                  _showDecodeFailure(_image!);
                                  return const SizedBox.shrink();
                                },
                              ),
                            )
                          : _previewError(_problem!),
                    ),
            ),
          ),
        ),
      ),
    );
  }

  /// The viewer's one stop between Back and the controls.
  Widget _imageStop(StubeTokens tokens, Widget child) => Focus(
    key: const ValueKey('photos-library-still-image'),
    focusNode: _imageFocus,
    child: _focusRing(tokens, _imageFocus, tokens.radiusSm, child),
  );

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
    required VoidCallback onPressed,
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

  Widget _navigationBar(BuildContext context, PhotosLibraryStillOrder order) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final position = _positionOf(order)!;
    Widget slot(Widget? control) =>
        SizedBox.square(dimension: tokens.touchTarget, child: control);
    Widget button(PhotosLibraryStillDirection direction) {
      final next = direction == PhotosLibraryStillDirection.next;
      return _control(
        tokens,
        key: ValueKey('photos-library-still-${next ? 'next' : 'previous'}'),
        focusNode: next ? _nextFocus : _previousFocus,
        tooltip: next ? 'Next photo' : 'Previous photo',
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
                  label: '$position, ${widget.monthLabel}',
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
          ],
        ),
      ),
    );
  }

  void _showDecodeFailure(MemoryImage image) {
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted || !identical(_image, image)) return;
      PaintingBinding.instance.imageCache.evict(image);
      setState(() {
        _image = null;
        _problem = const StubeProblem(
          type: 'urn:stube:problem:internal',
          title: 'Could not display preview',
          status: 500,
        );
      });
    });
  }

  Widget _previewError(StubeProblem problem) => SingleChildScrollView(
    child: Semantics(
      liveRegion: true,
      container: true,
      child: ConstrainedBox(
        constraints: const BoxConstraints(maxWidth: 480),
        child: StubeProblemView(
          problem: problem,
          onRetry: _retry,
          now: widget.now,
        ),
      ),
    ),
  );
}
