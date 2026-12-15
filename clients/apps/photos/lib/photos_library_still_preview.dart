import 'dart:async';
import 'dart:typed_data';

import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

/// Creates the account-bound client used to read a Library still preview.
typedef PhotosLibraryPreviewClientFactory = OwnerAlbumContentsClient Function({
  required AccountSession session,
  required bool Function() isCurrent,
});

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
  final Listenable ownershipChanges;

  /// Builds the session-scoped owner client with Library auth policy.
  final PhotosLibraryPreviewClientFactory createClient;

  /// Removes only this exact item from its still-current accepted month.
  final VoidCallback onAssetDenied;

  /// Clears the Library into its scoped reauthentication state.
  final VoidCallback onReauthenticationRequired;

  @override
  State<PhotosLibraryStillPreview> createState() =>
      _PhotosLibraryStillPreviewState();
}

class _PhotosLibraryStillPreviewState extends State<PhotosLibraryStillPreview> {
  ThumbnailTransfer? _transfer;
  StreamIterator<List<int>>? _iterator;
  MemoryImage? _image;
  StubeProblem? _problem;
  var _generation = 0;
  var _loading = true;
  var _closed = false;
  var _retired = false;
  var _handlingTerminalResult = false;
  var _popScheduled = false;
  ModalRoute<dynamic>? _route;
  NavigatorState? _navigator;

  @override
  void initState() {
    super.initState();
    widget.ownershipChanges.addListener(_onOwnershipInvalidated);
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
      oldWidget.ownershipChanges.removeListener(_onOwnershipInvalidated);
      widget.ownershipChanges.addListener(_onOwnershipInvalidated);
    }
    _checkOwnership();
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
        _retirePreview();
        widget.onReauthenticationRequired();
        _handlingTerminalResult = false;
        _dismissOwnedRoute();
        return;
      }
      final derivativeUnavailable =
          problem.status == 404 &&
          problem.type == 'urn:stube:problem:derivative-unavailable';
      if (!derivativeUnavailable &&
          (problem.status == 403 ||
              problem.type == 'urn:stube:problem:forbidden' ||
              problem.status == 404 ||
              problem.type == 'urn:stube:problem:not-found')) {
        _handlingTerminalResult = true;
        _retirePreview();
        widget.onAssetDenied();
        _handlingTerminalResult = false;
        _dismissOwnedRoute();
        return;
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
    if (image != null) await image.evict();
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

  void _onOwnershipInvalidated() {
    if (_closed || _retired || _handlingTerminalResult) return;
    _retireAndDismiss();
  }

  void _retireAndDismiss() {
    _retirePreview();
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

  void _retirePreview() {
    if (_retired) return;
    _retired = true;
    ++_generation;
    _transfer?.cancel();
    _transfer = null;
    final iterator = _iterator;
    _iterator = null;
    if (iterator != null) unawaited(_cancelIterator(iterator));
    final image = _image;
    _image = null;
    if (image != null) unawaited(image.evict());
  }

  @override
  void dispose() {
    widget.ownershipChanges.removeListener(_onOwnershipInvalidated);
    _retirePreview();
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
  Widget build(BuildContext context) => PopScope<void>(
    onPopInvokedWithResult: (didPop, _) => _onPopInvoked(didPop),
    child: Scaffold(
      appBar: AppBar(
        leading: IconButton(
          tooltip: 'Back to Library',
          onPressed: () => Navigator.of(context).maybePop(),
          icon: const Icon(Icons.arrow_back),
        ),
        title: const Text('Still preview'),
      ),
      body: Center(
        child: _closed
            ? const SizedBox.shrink()
            : _loading
            ? const StubeLoading(label: 'Loading still preview')
            : _image != null
            ? Semantics(
                image: true,
                label: 'Photo preview',
                child: Image(
                  image: _image!,
                  fit: BoxFit.contain,
                  errorBuilder: (context, error, stackTrace) => _previewError(
                    const StubeProblem(
                      type: 'urn:stube:problem:internal',
                      title: 'Could not display preview',
                      status: 500,
                    ),
                  ),
                ),
              )
            : _previewError(_problem!),
      ),
    ),
  );

  Widget _previewError(StubeProblem problem) => ConstrainedBox(
    constraints: const BoxConstraints(maxWidth: 480),
    child: StubeProblemView(
      problem: problem,
      onRetry: _retry,
      now: DateTime.now,
    ),
  );
}
