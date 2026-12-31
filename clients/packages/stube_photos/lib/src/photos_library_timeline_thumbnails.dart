import 'dart:async';

import 'package:flutter/widgets.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'photos_library_month_loader.dart';
import 'photos_library_thumbnail_loader.dart';
import 'photos_library_tile_return.dart';
import 'photos_library_timeline_grid.dart';

/// Binds the one list to the screen's thumbnail loader.
///
/// Images, failures and request limits all come from [loader]; this widget
/// keeps no copy of them. It never disposes or resets [loader].
class PhotosLibraryTimelineThumbnails extends StatefulWidget {
  /// Creates the binding for [months].
  const PhotosLibraryTimelineThumbnails({
    required this.months,
    required this.loader,
    this.scopeOf,
    this.ownerGeneration = 0,
    this.onMonthsInView,
    this.onHandleMoving,
    this.selectedIds,
    this.onSelect,
    this.onLongPress,
    this.menuOf,
    this.onOpen,
    this.onOpenVideo,
    this.semanticsEpoch = 0,
    this.tileReturn,
    this.headingFocus,
    this.headingMonth,
    this.isVisible = true,
    this.now,
    this.header,
    super.key,
  });

  /// See [PhotosLibraryTimelineGrid.header].
  final Widget? header;

  /// All months, newest first.
  final List<PhotosLibraryTimelineMonth> months;

  /// The loader owned by the screen.
  final PhotosLibraryThumbnailLoader loader;

  /// The accepted month body that owns an item's request; an item without one
  /// is not requested. Null requests every item without a body.
  final PhotosLibraryAcceptedMonth? Function(PhotosTimelineBucketItem item)?
  scopeOf;

  /// Screen refresh generation that owns the requests.
  final int ownerGeneration;

  /// See [PhotosLibraryTimelineGrid.onMonthsInView].
  final void Function(String newest, String oldest)? onMonthsInView;

  /// See [PhotosLibraryTimelineGrid.onHandleMoving].
  final ValueChanged<bool>? onHandleMoving;

  /// Checked photos, or null outside selection mode.
  final Set<String>? selectedIds;

  /// See [PhotosLibraryTimelineGrid.onSelect].
  final ValueChanged<String>? onSelect;

  /// See [PhotosLibraryTimelineGrid.onLongPress].
  final ValueChanged<PhotosTimelineBucketItem>? onLongPress;

  /// See [PhotosLibraryTimelineGrid.menuOf].
  final StubeMenu Function(
    PhotosTimelineBucketItem item, {
    required bool selectable,
  })?
  menuOf;

  /// Opens or selects a still.
  final ValueChanged<PhotosTimelineBucketItem>? onOpen;

  /// Plays a video; without it a video tile is not a button.
  final ValueChanged<PhotosTimelineBucketItem>? onOpenVideo;

  /// See [PhotosLibraryTimelineGrid.semanticsEpoch].
  final int semanticsEpoch;

  /// See [PhotosLibraryTimelineGrid.tileReturn].
  final PhotosLibraryTileReturn? tileReturn;

  /// See [PhotosLibraryTimelineGrid.headingFocus].
  final FocusNode? headingFocus;

  /// See [PhotosLibraryTimelineGrid.headingMonth].
  final String? headingMonth;

  /// Whether this retained destination may request visible thumbnail bytes.
  final bool isVisible;

  /// The clock Retry-After is judged by; defaults to [DateTime.now]. Pass the
  /// loader's clock.
  final DateTime Function()? now;

  @override
  State<PhotosLibraryTimelineThumbnails> createState() =>
      _PhotosLibraryTimelineThumbnailsState();
}

class _PhotosLibraryTimelineThumbnailsState
    extends State<PhotosLibraryTimelineThumbnails> {
  Timer? _retryTimer;

  DateTime _now() => (widget.now ?? DateTime.now)();

  @override
  void initState() {
    super.initState();
    widget.loader.addListener(_armRetryTimer);
    _armRetryTimer();
  }

  @override
  void didUpdateWidget(PhotosLibraryTimelineThumbnails oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (identical(oldWidget.loader, widget.loader)) return;
    oldWidget.loader.removeListener(_armRetryTimer);
    widget.loader.addListener(_armRetryTimer);
    _armRetryTimer();
  }

  @override
  void dispose() {
    _retryTimer?.cancel();
    widget.loader.removeListener(_armRetryTimer);
    super.dispose();
  }

  /// One timer for the earliest Retry-After still ahead, so a disabled Retry
  /// button enables itself without another loader notification.
  void _armRetryTimer() {
    _retryTimer?.cancel();
    _retryTimer = null;
    final now = _now();
    final earliest = widget.loader.nextRetryAt(now);
    if (earliest == null) return;
    _retryTimer = Timer(earliest.difference(now), () {
      if (!mounted) return;
      setState(() {});
      _armRetryTimer();
    });
  }

  @override
  Widget build(BuildContext context) {
    final loader = widget.loader;
    final ownerGeneration = widget.ownerGeneration;
    return ListenableBuilder(
      listenable: loader,
      builder: (context, _) {
        bool current() =>
            mounted &&
            identical(widget.loader, loader) &&
            widget.ownerGeneration == ownerGeneration;
        // A new callback on every notification makes mounted tiles demand
        // again, which is how visible tiles refill after `reset` cleared the
        // loader. The loader ignores demand it already holds.
        void demand(PhotosTimelineBucketItem item) {
          if (!current() || !widget.isVisible) return;
          final scope = widget.scopeOf?.call(item);
          if (widget.scopeOf != null && scope == null) return;
          loader.demand(item, scope: scope, ownerGeneration: ownerGeneration);
        }

        return PhotosLibraryTimelineGrid(
          months: widget.months,
          onMonthsInView: widget.onMonthsInView,
          onHandleMoving: widget.onHandleMoving,
          selectedIds: widget.selectedIds,
          onSelect: widget.onSelect,
          onLongPress: widget.onLongPress,
          menuOf: widget.menuOf,
          onOpen: widget.onOpen,
          onOpenVideo: widget.onOpenVideo,
          semanticsEpoch: widget.semanticsEpoch,
          tileReturn: widget.tileReturn,
          headingFocus: widget.headingFocus,
          headingMonth: widget.headingMonth,
          header: widget.header,
          imageForAsset: (item) => loader.imageFor(
            item,
            scope: widget.scopeOf?.call(item),
            ownerGeneration: ownerGeneration,
          ),
          onThumbnailDemand: demand,
          onThumbnailRelease: (item) => loader.release(
            item,
            scope: widget.scopeOf?.call(item),
            ownerGeneration: ownerGeneration,
          ),
          retryForAsset: (item) {
            final scope = widget.scopeOf?.call(item);
            final failure = loader.failureFor(
              item,
              scope: scope,
              ownerGeneration: ownerGeneration,
            );
            if (failure is! PhotosThumbnailRetryable) return null;
            final retryAt = failure.retryAt;
            final ready = retryAt == null || !_now().isBefore(retryAt);
            return PhotosLibraryTileRetry(
              onRetry: ready
                  ? () {
                      if (!current()) return;
                      loader.retry(
                        item,
                        scope: scope,
                        ownerGeneration: ownerGeneration,
                      );
                    }
                  : null,
            );
          },
        );
      },
    );
  }
}
