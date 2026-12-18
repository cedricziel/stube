import 'dart:async';

import 'package:flutter/scheduler.dart' show SchedulerBinding, SchedulerPhase;
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'photos_library_thumbnail_loader.dart';
import 'photos_search_controller.dart';
import 'photos_search_retry_after.dart';

/// Builds the account-bound client for one screen, reading [generation] as its search generation.
typedef PhotosSearchClientFactory = PhotosSearchClient Function(
  int Function() generation,
);

/// The statement shown for an empty first page, whatever the cause of the emptiness.
const photosSearchEmptyTitle = 'No photos found in these search results.';

/// The owner line of [photosSearchEmptyTitle].
const photosSearchEmptyHint =
    'If photos you expect are missing, a household owner or admin can rebuild the search index.';

/// The Library's search screen (photos-online-search group 7).
///
/// It sends a query only when a person submits one with Enter, shows the results in the shared
/// media grid and pages on scroll. Results, queries and decoded images live in memory only and end
/// with this screen.
class PhotosSearchScreen extends StatefulWidget {
  /// Creates the screen for the account whose thumbnails are keyed by [accountKey].
  const PhotosSearchScreen({
    required this.accountKey,
    required this.createClient,
    required this.identity,
    required this.snapshot,
    required this.snapshots,
    required this.onRetryAvailability,
    required this.onReauthenticate,
    this.now,
    this.foregroundConfirmed,
    super.key,
  });

  /// Keys the thumbnail cache; changes only with the account.
  final String accountKey;

  /// Builds the client the controller and the thumbnails read through.
  final PhotosSearchClientFactory createClient;

  /// The (origin, account) this screen searches as.
  final DiscoveryIdentity identity;

  /// The coordinator's current snapshot.
  final DiscoverySnapshot Function() snapshot;

  /// One event for every change of [snapshot].
  final Stream<DiscoverySnapshot> snapshots;

  /// Runs a discovery refresh as a manual retry; the screen reads the outcome from [snapshot].
  final Future<void> Function() onRetryAvailability;

  /// Opens sign-in again without ending the account's session.
  final VoidCallback onReauthenticate;

  /// The clock a Retry-After is judged by; defaults to [DateTime.now].
  final DateTime Function()? now;

  /// One event each time a foreground return confirmed this identity and still lists
  /// `photos/asset`; null when the app sends none. The retained query is asked again, once.
  final Stream<void>? foregroundConfirmed;

  @override
  State<PhotosSearchScreen> createState() => _PhotosSearchScreenState();
}

class _PhotosSearchScreenState extends State<PhotosSearchScreen> {
  late final PhotosSearchController _controller;
  late final PhotosLibraryThumbnailLoader _thumbnails;
  late final StreamSubscription<DiscoverySnapshot> _availability;
  final _field = TextEditingController();
  final _fieldFocus = FocusNode(debugLabel: 'photos-search-field');
  var _retryingAvailability = false;

  DateTime _now() => (widget.now ?? DateTime.now)();

  @override
  void initState() {
    super.initState();
    late final PhotosSearchController controller;
    final client = widget.createClient(() => controller.generation);
    controller = _controller = PhotosSearchController(
      client: client,
      now: _now,
    );
    _thumbnails = PhotosLibraryThumbnailLoader(
      accountKey: widget.accountKey,
      retryAfterCap: photosSearchRetryAfterCap,
      fetch:
          ({
            required assetId,
            required thumbV,
            required transfer,
            required canSendRequest,
          }) => client.getThumbnail(
            assetId: assetId,
            transfer: transfer,
            canSendRequest: canSendRequest,
          ),
      now: widget.now,
    );
    _controller.addListener(_changed);
    _wasReady = _availabilityNow == _Availability.ready;
    _availability = widget.snapshots.listen((_) => _availabilityChanged());
    _foreground = widget.foregroundConfirmed?.listen((_) => _rerun());
  }

  late bool _wasReady;
  StreamSubscription<void>? _foreground;

  /// Losing the server's confirmation (a foreground return asking again, a failed refresh, a
  /// source that is no longer listed) drops every result, image and page at once and keeps only
  /// the query text; nothing of them returns when the server confirms again.
  void _availabilityChanged() {
    if (!mounted) return;
    final ready = _availabilityNow == _Availability.ready;
    if (_wasReady && !ready) {
      _controller.clearResults();
      _thumbnails.clear();
    }
    _wasReady = ready;
    setState(() {});
  }

  /// The retained query again, from the first page, once, after a confirming foreground return.
  void _rerun() {
    if (!mounted || _availabilityNow != _Availability.ready) return;
    final before = _controller.generation;
    _controller.rerun();
    if (_controller.generation != before) _thumbnails.clear();
  }

  @override
  void dispose() {
    unawaited(_availability.cancel());
    unawaited(_foreground?.cancel());
    _controller
      ..removeListener(_changed)
      ..dispose();
    _thumbnails.dispose();
    _field.dispose();
    _fieldFocus.dispose();
    super.dispose();
  }

  /// Rebuilds, and drops every image of results that are gone.
  void _changed() {
    if (_controller.phase != PhotosSearchPhase.results &&
        _controller.phase != PhotosSearchPhase.loading) {
      _thumbnails.clear();
    }
    if (!mounted) return;
    if (SchedulerBinding.instance.schedulerPhase ==
        SchedulerPhase.persistentCallbacks) {
      return;
    }
    setState(() {});
  }

  _Availability get _availabilityNow {
    final snapshot = widget.snapshot();
    if (snapshot.identity != widget.identity) return _Availability.unavailable;
    return switch (snapshot.status) {
      DiscoveryStatus.pending => _Availability.checking,
      DiscoveryStatus.failed => _Availability.cannotConfirm,
      DiscoveryStatus.idle => _Availability.unavailable,
      DiscoveryStatus.succeeded =>
        photosSearchSupported(snapshot, widget.identity)
            ? _Availability.ready
            : _Availability.unlisted,
    };
  }

  void _submit(String text) {
    if (_availabilityNow != _Availability.ready) return;
    final before = _controller.generation;
    _controller.submit(text);
    if (_controller.generation != before) _thumbnails.clear();
  }

  Future<void> _retryAvailability() async {
    if (_retryingAvailability) return;
    setState(() => _retryingAvailability = true);
    try {
      await widget.onRetryAvailability();
    } finally {
      if (mounted) setState(() => _retryingAvailability = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final availability = _availabilityNow;
    final ready = availability == _Availability.ready;
    return Scaffold(
      appBar: AppBar(title: const Text('Search')),
      body: SafeArea(
        child: Column(
          children: <Widget>[
            Padding(
              padding: EdgeInsets.all(tokens.space4),
              child: TextField(
                controller: _field,
                focusNode: _fieldFocus,
                enabled: ready,
                textInputAction: TextInputAction.search,
                onSubmitted: _submit,
                decoration: const InputDecoration(
                  labelText: 'Search photos',
                  prefixIcon: StubeIcon('search'),
                ),
              ),
            ),
            Expanded(
              child: Semantics(
                container: true,
                child: ready ? _body(context) : _unavailable(availability),
              ),
            ),
          ],
        ),
      ),
    );
  }

  Widget _unavailable(_Availability availability) => switch (availability) {
    _Availability.checking => const _Live(
      child: StubeLoading(label: 'Checking search'),
    ),
    _Availability.unlisted => const _Live(
      child: StubeEmptyState(
        icon: 'search',
        title: "Search isn't available on this server right now",
      ),
    ),
    _Availability.unavailable => const _Live(
      child: StubeEmptyState(
        icon: 'search',
        title: "Search isn't available right now",
      ),
    ),
    _ => _Live(
      child: StubeEmptyState(
        icon: 'warning',
        title: "Can't check whether search is available",
        description: _retryingAvailability
            ? 'Checking again.'
            : 'Search sends nothing until the server confirms it.',
        action: FilledButton.tonal(
          onPressed: _retryingAvailability ? null : _retryAvailability,
          child: const Text('Retry'),
        ),
      ),
    ),
  };

  Widget _body(BuildContext context) {
    final controller = _controller;
    return switch (controller.phase) {
      PhotosSearchPhase.idle => const StubeEmptyState(
        icon: 'search',
        title: 'Search your photos',
        description: 'Type a word and press Enter.',
      ),
      PhotosSearchPhase.loading => const _Live(
        child: StubeLoading(label: 'Searching'),
      ),
      PhotosSearchPhase.noMatches => const _Live(child: _EmptyStatement()),
      PhotosSearchPhase.disabled => const _Live(
        child: StubeEmptyState(
          title: 'Photos is turned off',
          icon: 'lock',
          description: 'Photos is turned off for this household.',
        ),
      ),
      PhotosSearchPhase.denied => _Live(
        child: StubeProblemView(
          problem: _problemOf(controller.failure!),
          now: _now,
        ),
      ),
      PhotosSearchPhase.reauthenticate => _Live(
        child: StubeEmptyState(
          icon: 'lock',
          title: 'Sign in again to search',
          description: 'Your account stays signed in on this device.',
          action: FilledButton.tonal(
            onPressed: widget.onReauthenticate,
            child: const Text('Sign in again'),
          ),
        ),
      ),
      PhotosSearchPhase.failed => _Live(
        child: _retryView(controller.failure!, controller.retry),
      ),
      PhotosSearchPhase.results => _results(context),
    };
  }

  Widget _retryView(PhotosSearchFailure failure, VoidCallback retry) =>
      StubeProblemView(
        key: ObjectKey(failure),
        problem: _problemOf(failure),
        onRetry: failure.retryable ? retry : null,
        now: _now,
      );

  Widget _results(BuildContext context) {
    final controller = _controller;
    final generation = controller.generation;
    final hits = controller.hits;
    final byId = {for (final hit in hits) hit.assetId: hit};
    return ListenableBuilder(
      listenable: _thumbnails,
      builder: (context, _) {
        final items = <StubeMediaItem>[];
        for (final hit in hits) {
          final item = _bucketItem(hit);
          final failure = _thumbnails.failureFor(item);
          if (failure is PhotosThumbnailRemoved) continue;
          items.add(
            StubeMediaItem(
              id: hit.assetId,
              caption: hit.title,
              thumb: _thumbnails.imageFor(item),
              video: _isVideo(hit),
              failed: failure is PhotosThumbnailRetryable,
            ),
          );
        }
        return Column(
          children: <Widget>[
            Expanded(
              child: NotificationListener<ScrollMetricsNotification>(
                onNotification: (notification) {
                  _maybeLoadMore(notification.metrics);
                  return false;
                },
                child: NotificationListener<ScrollNotification>(
                  onNotification: (notification) {
                    _maybeLoadMore(notification.metrics);
                    return false;
                  },
                  child: StubeMediaGrid(
                    sections: <StubeMediaSection>[
                      StubeMediaSection(title: '', items: items),
                    ],
                    canOpen: (item) => _isImage(byId[item.id]),
                    onOpen: (item) {
                      final hit = byId[item.id];
                      if (hit == null) return;
                      // A failed tile asks again; opening a result is group 8's.
                      _thumbnails.retry(_bucketItem(hit));
                    },
                    // A failed video or unknown-type tile cannot open, so its retry is its own
                    // action; only a failure that can pass has one.
                    onRetry: (item) {
                      final hit = byId[item.id];
                      if (hit == null) return;
                      _thumbnails.retry(_bucketItem(hit));
                    },
                    onItemShown: (item) {
                      // The tile was built for these results; a callback that outlives them
                      // asks for nothing.
                      final hit = byId[item.id];
                      if (hit == null ||
                          !mounted ||
                          generation != _controller.generation) {
                        return;
                      }
                      _thumbnails.demand(_bucketItem(hit));
                    },
                  ),
                ),
              ),
            ),
            if (controller.loadingMore)
              const StubeLoading(label: 'Loading more results'),
            if (controller.pageFailure case final failure?)
              _retryView(failure, controller.retry),
            if (controller.invalidCursor)
              Padding(
                padding: EdgeInsets.all(
                  Theme.of(context).extension<StubeTokens>()!.space2,
                ),
                child: Column(
                  mainAxisSize: MainAxisSize.min,
                  children: <Widget>[
                    const StubeMessageBlock.info(
                      message: 'More results are no longer available for this search.',
                    ),
                    TextButton(
                      onPressed: () {
                        _field.selection = TextSelection(
                          baseOffset: 0,
                          extentOffset: _field.text.length,
                        );
                        _fieldFocus.requestFocus();
                      },
                      child: const Text('Start a new search'),
                    ),
                  ],
                ),
              ),
          ],
        );
      },
    );
  }

  void _maybeLoadMore(ScrollMetrics metrics) {
    if (metrics.extentAfter < _pagingDistance) {
      // Never while building: the controller's notification rebuilds this screen.
      SchedulerBinding.instance.addPostFrameCallback((_) {
        if (mounted) _controller.loadMore();
      });
    }
  }

  /// How far from the end, in logical pixels, the next page is asked for.
  static const _pagingDistance = 600.0;

  /// The loader keys by asset and thumbnail version; a hit has no version.
  static PhotosTimelineBucketItem _bucketItem(PhotosSearchHit hit) =>
      PhotosTimelineBucketItem(
        archived: false,
        favourite: false,
        hasMotion: false,
        id: hit.assetId,
        kind: _isVideo(hit) ? 'video' : 'image',
        takenLocal: '',
        thumbV: '',
      );

  static bool _isImage(PhotosSearchHit? hit) =>
      hit?.mime?.toLowerCase().startsWith('image/') ?? false;

  static bool _isVideo(PhotosSearchHit hit) =>
      hit.mime?.toLowerCase().startsWith('video/') ?? false;

  /// The server's problem for the failure, or a stand-in for a transport or decoding failure,
  /// with its Retry-After clamped so no wait outlives [photosSearchRetryAfterCap].
  static StubeProblem _problemOf(PhotosSearchFailure failure) {
    final cause = failure.cause;
    final problem = cause is StubeProblem
        ? cause
        : StubeProblem(
            type: failure.kind == PhotosSearchFailureKind.unavailable
                ? 'urn:stube:problem:unavailable'
                : 'about:blank',
            title: failure.kind == PhotosSearchFailureKind.unavailable
                ? 'Search is unavailable'
                : 'Something went wrong',
            status: failure.kind == PhotosSearchFailureKind.unavailable
                ? 503
                : 500,
          );
    return StubeProblem(
      type: problem.type,
      title: problem.title,
      status: problem.status,
      detail: problem.detail,
      extensions: problem.extensions,
      retryAfter: clampRetryAfter(failure.retryAfter ?? problem.retryAfter),
    );
  }
}

enum _Availability { ready, checking, cannotConfirm, unlisted, unavailable }

/// Announces what it shows once it appears.
class _Live extends StatelessWidget {
  const _Live({required this.child});

  final Widget child;

  @override
  Widget build(BuildContext context) =>
      Semantics(liveRegion: true, container: true, child: child);
}

class _EmptyStatement extends StatelessWidget {
  const _EmptyStatement();

  @override
  Widget build(BuildContext context) => const StubeEmptyState(
    icon: 'search',
    title: photosSearchEmptyTitle,
    description: photosSearchEmptyHint,
  );
}
