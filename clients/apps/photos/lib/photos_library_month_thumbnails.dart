import 'package:flutter/widgets.dart';
import 'package:stube_core/stube_core.dart';

import 'photos_library_month_grid.dart';
import 'photos_library_thumbnail_loader.dart';

/// Binds one loaded Library month to the screen's thumbnail loader.
///
/// Images, failures and request limits all come from [loader]; this widget
/// keeps no copy of them. It never disposes or resets [loader].
class PhotosLibraryMonthThumbnails extends StatefulWidget {
  /// Creates the binding for the month identified by [bucketKey].
  const PhotosLibraryMonthThumbnails({
    required this.bucketKey,
    required this.items,
    required this.loader,
    required this.onRemoved,
    required this.onReauthenticate,
    super.key,
  });

  /// The server key identifying the month, formatted as `YYYY-MM`.
  final String bucketKey;

  /// The month's items in server order.
  final List<PhotosTimelineBucketItem> items;

  /// The loader owned by the screen.
  final PhotosLibraryThumbnailLoader loader;

  /// Called once per item version the server reports forbidden or not found;
  /// the screen drops the item from its month.
  final void Function(PhotosTimelineBucketItem item) onRemoved;

  /// Called when a thumbnail request needs a new sign-in.
  final VoidCallback onReauthenticate;

  @override
  State<PhotosLibraryMonthThumbnails> createState() =>
      _PhotosLibraryMonthThumbnailsState();
}

class _PhotosLibraryMonthThumbnailsState
    extends State<PhotosLibraryMonthThumbnails> {
  final _reportedRemovals = <String>{};
  var _reauthenticationReported = false;

  @override
  void initState() {
    super.initState();
    widget.loader.addListener(_inspectFailures);
    _inspectAfterFrame();
  }

  @override
  void didUpdateWidget(PhotosLibraryMonthThumbnails oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.loader != widget.loader) {
      oldWidget.loader.removeListener(_inspectFailures);
      widget.loader.addListener(_inspectFailures);
    }
    _inspectAfterFrame();
  }

  @override
  void dispose() {
    widget.loader.removeListener(_inspectFailures);
    super.dispose();
  }

  void _inspectAfterFrame() {
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) _inspectFailures();
    });
  }

  /// Forwards failures to the screen. Runs from loader notifications and after
  /// frames, never during build.
  void _inspectFailures() {
    final loader = widget.loader;
    final removed = <PhotosTimelineBucketItem>[];
    var reauthenticate = false;
    for (final item in widget.items) {
      final key = '${item.id}|${item.thumbV}';
      final failure = loader.failureFor(item);
      if (failure is PhotosThumbnailRemoved) {
        if (_reportedRemovals.add(key)) removed.add(item);
      } else {
        _reportedRemovals.remove(key);
        if (failure is PhotosThumbnailReauthenticate) reauthenticate = true;
      }
    }
    final report = reauthenticate && !_reauthenticationReported;
    _reauthenticationReported = reauthenticate;
    removed.forEach(widget.onRemoved);
    if (report) widget.onReauthenticate();
  }

  @override
  Widget build(BuildContext context) {
    final loader = widget.loader;
    return ListenableBuilder(
      listenable: loader,
      builder: (context, _) {
        // A new callback on every notification makes mounted tiles demand
        // again, which is how visible tiles refill after `reset` cleared the
        // loader. The loader ignores demand it already holds.
        void demand(PhotosTimelineBucketItem item) => loader.demand(item);
        return PhotosLibraryMonthGrid(
          bucketKey: widget.bucketKey,
          items: [
            for (final item in widget.items)
              if (loader.failureFor(item) is! PhotosThumbnailRemoved) item,
          ],
          imageForAsset: loader.imageFor,
          onThumbnailDemand: demand,
        );
      },
    );
  }
}
