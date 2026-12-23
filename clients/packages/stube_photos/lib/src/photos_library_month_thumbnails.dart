import 'dart:async';

import 'package:flutter/scheduler.dart';
import 'package:flutter/widgets.dart';
import 'package:stube_core/stube_core.dart';

import 'photos_library_month_grid.dart';
import 'photos_library_month_loader.dart';
import 'photos_library_thumbnail_loader.dart';
import 'photos_library_tile_return.dart';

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
    this.acceptedMonth,
    this.ownerGeneration = 0,
    this.scrollIdentity = 0,
    this.headingFocus,
    this.semanticsEpoch = 0,
    this.tileReturn,
    this.onRemoved,
    this.onReauthenticate,
    this.onLoadOlder,
    this.onLoadNewer,
    this.onSelect,
    this.selectedIds,
    this.onOpen,
    this.onOpenVideo,
    this.isVisible = true,
    this.now,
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
  final void Function(PhotosTimelineBucketItem item)? onRemoved;

  /// Called when a thumbnail request needs a new sign-in.
  final VoidCallback? onReauthenticate;

  /// Exact accepted server month body that owns visible tile requests.
  final PhotosLibraryAcceptedMonth? acceptedMonth;

  /// Screen refresh generation that owns those requests.
  final int ownerGeneration;

  /// Changes only when the selected month changes, so same-month refreshes
  /// restore their viewport while a dense-to-dense month move starts at top.
  final int scrollIdentity;

  /// The month heading's focus node, owned by the screen.
  final FocusNode? headingFocus;

  /// See [PhotosLibraryMonthGrid.semanticsEpoch].
  final int semanticsEpoch;

  /// See [PhotosLibraryMonthGrid.tileReturn].
  final PhotosLibraryTileReturn? tileReturn;

  /// Asks the screen to load the next older month. The screen owns cursor and
  /// session state; this binding forwards the stable callback through loader
  /// notifications without wrapping it.
  final VoidCallback? onLoadOlder;

  /// Asks the screen to open the next newer month; null in the newest one.
  final VoidCallback? onLoadNewer;

  /// Starts selection from the month heading.
  final VoidCallback? onSelect;

  /// Checked photos, or null outside selection mode.
  final Set<String>? selectedIds;

  /// Opens or selects a still.
  final ValueChanged<PhotosTimelineBucketItem>? onOpen;

  /// Plays a video; without it a video tile is not a button.
  final ValueChanged<PhotosTimelineBucketItem>? onOpenVideo;

  /// Whether this retained destination may request visible thumbnail bytes.
  final bool isVisible;

  /// The clock Retry-After is judged by; defaults to [DateTime.now]. Pass the
  /// loader's clock.
  final DateTime Function()? now;

  @override
  State<PhotosLibraryMonthThumbnails> createState() =>
      _PhotosLibraryMonthThumbnailsState();
}

class _PhotosLibraryMonthThumbnailsState
    extends State<PhotosLibraryMonthThumbnails> {
  final _reportedRemovals = <String>{};
  var _reauthenticationReported = false;
  var _inspectionScheduled = false;
  Timer? _retryTimer;

  DateTime _now() => (widget.now ?? DateTime.now)();

  @override
  void initState() {
    super.initState();
    widget.loader.addListener(_scheduleInspection);
    _scheduleInspection();
  }

  @override
  void didUpdateWidget(PhotosLibraryMonthThumbnails oldWidget) {
    super.didUpdateWidget(oldWidget);
    final bodyChanged =
        !identical(oldWidget.acceptedMonth, widget.acceptedMonth) ||
        oldWidget.ownerGeneration != widget.ownerGeneration ||
        oldWidget.bucketKey != widget.bucketKey;
    if (!identical(oldWidget.loader, widget.loader)) {
      oldWidget.loader.removeListener(_scheduleInspection);
      widget.loader.addListener(_scheduleInspection);
      // What was reported belongs to the old loader's outcomes.
      _reportedRemovals.clear();
      _reauthenticationReported = false;
    } else if (bodyChanged) {
      _reportedRemovals.clear();
      _reauthenticationReported = false;
    }
    _scheduleInspection();
  }

  @override
  void dispose() {
    _retryTimer?.cancel();
    widget.loader.removeListener(_scheduleInspection);
    super.dispose();
  }

  /// Asks for one inspection after the next frame. Loader notifications only
  /// schedule: a callback may have asked the parent to swap the loader, and
  /// that rebuild must land before any further event is chosen.
  void _scheduleInspection() {
    if (_inspectionScheduled) return;
    _inspectionScheduled = true;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      _inspectionScheduled = false;
      if (mounted) _inspectFailures();
    });
    SchedulerBinding.instance.ensureVisualUpdate();
  }

  /// Forwards one failure event to the screen, from a post-frame callback.
  ///
  /// The loader and items are read live. At most one event goes out per run,
  /// and the rest is looked at again after the next frame, once the parent has
  /// applied whatever the callback asked for.
  void _inspectFailures() {
    _armRetryTimer();
    PhotosTimelineBucketItem? removal;
    var reauthenticate = false;
    for (final item in widget.items) {
      final key = '${item.id}|${item.thumbV}';
      final failure = _failureFor(item);
      if (failure is PhotosThumbnailRemoved) {
        if (!_reportedRemovals.contains(key)) removal ??= item;
      } else {
        _reportedRemovals.remove(key);
        if (failure is PhotosThumbnailReauthenticate) reauthenticate = true;
      }
    }
    if (!reauthenticate) _reauthenticationReported = false;
    if (reauthenticate &&
        widget.onReauthenticate != null &&
        !_reauthenticationReported) {
      _reauthenticationReported = true;
      widget.onReauthenticate!();
    } else if (removal != null && widget.onRemoved != null) {
      _reportedRemovals.add('${removal.id}|${removal.thumbV}');
      widget.onRemoved!(removal);
    } else {
      return;
    }
    if (mounted) _scheduleInspection();
  }

  /// One timer for the earliest Retry-After still ahead, so a disabled Retry
  /// button enables itself without another loader notification.
  void _armRetryTimer() {
    _retryTimer?.cancel();
    _retryTimer = null;
    final now = _now();
    DateTime? earliest;
    for (final item in widget.items) {
      final failure = _failureFor(item);
      final at = failure is PhotosThumbnailRetryable ? failure.retryAt : null;
      if (at != null && at.isAfter(now)) {
        if (earliest == null || at.isBefore(earliest)) earliest = at;
      }
    }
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
    final acceptedMonth = widget.acceptedMonth;
    final ownerGeneration = widget.ownerGeneration;
    return ListenableBuilder(
      listenable: loader,
      builder: (context, _) {
        // A new callback on every notification makes mounted tiles demand
        // again, which is how visible tiles refill after `reset` cleared the
        // loader. The loader ignores demand it already holds.
        void demand(PhotosTimelineBucketItem item) {
          if (!mounted ||
              !widget.isVisible ||
              !identical(widget.loader, loader) ||
              !identical(widget.acceptedMonth, acceptedMonth) ||
              widget.ownerGeneration != ownerGeneration) {
            return;
          }
          loader.demand(
            item,
            scope: acceptedMonth,
            ownerGeneration: ownerGeneration,
          );
        }

        return PhotosLibraryMonthGrid(
          bucketKey: widget.bucketKey,
          scrollIdentity: widget.scrollIdentity,
          headingFocus: widget.headingFocus,
          semanticsEpoch: widget.semanticsEpoch,
          tileReturn: widget.tileReturn,
          items: [
            for (final item in widget.items)
              if (_failureFor(item) is! PhotosThumbnailRemoved) item,
          ],
          imageForAsset: (item) => loader.imageFor(
            item,
            scope: acceptedMonth,
            ownerGeneration: ownerGeneration,
          ),
          onThumbnailDemand: demand,
          onThumbnailRelease: (item) => loader.release(
            item,
            scope: acceptedMonth,
            ownerGeneration: ownerGeneration,
          ),
          onLoadOlder: widget.onLoadOlder,
          onLoadNewer: widget.onLoadNewer,
          onSelect: widget.onSelect,
          selectedIds: widget.selectedIds,
          onOpen: widget.onOpen,
          onOpenVideo: widget.onOpenVideo,
          retryForAsset: (item) {
            final failure = _failureFor(item);
            if (failure is! PhotosThumbnailRetryable) return null;
            final retryAt = failure.retryAt;
            final ready = retryAt == null || !_now().isBefore(retryAt);
            final scope = acceptedMonth;
            return PhotosLibraryTileRetry(
              onRetry: ready
                  ? () {
                      if (!mounted ||
                          !identical(widget.loader, loader) ||
                          !identical(widget.acceptedMonth, scope) ||
                          widget.ownerGeneration != ownerGeneration) {
                        return;
                      }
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

  PhotosThumbnailFailure? _failureFor(PhotosTimelineBucketItem item) =>
      widget.loader.failureFor(
        item,
        scope: widget.acceptedMonth,
        ownerGeneration: widget.ownerGeneration,
      );
}
