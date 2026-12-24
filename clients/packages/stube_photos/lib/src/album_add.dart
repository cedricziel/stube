import 'dart:async';

import 'package:http/http.dart' as http;
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'album_contributions.dart';
import 'photos_library_month_loader.dart';
import 'photos_library_screen.dart';
import 'photos_library_thumbnail_loader.dart';

/// [count] things in words: items once a video is among them.
String albumItemWords(int count, {required bool video}) => count == 1
    ? '1 ${video ? 'video' : 'photo'}'
    : '$count ${video ? 'items' : 'photos'}';

/// What adding to the album [title] answered, in words.
String albumAddNotice(
  List<AlbumAddResult> result,
  String title, {
  bool video = false,
}) {
  final unavailable = result
      .where((r) => r == AlbumAddResult.unavailable)
      .length;
  if (result.length > 1) {
    final there = result.length - unavailable;
    final all = albumItemWords(result.length, video: video);
    if (there == 0) return albumAddFailure(null, result.length, video: video);
    final count = unavailable == 0 ? all : '$there of $all';
    final said = result.contains(AlbumAddResult.alreadyPresent)
        ? '$count ${there == 1 ? 'is' : 'are'} now in $title'
        : 'Added $count to $title';
    return unavailable == 0 ? said : '$said. $unavailable unavailable.';
  }
  return switch (result.single) {
    AlbumAddResult.added => 'Added to $title',
    AlbumAddResult.alreadyPresent => 'Already in $title',
    AlbumAddResult.unavailable =>
      'Could not add this ${video ? 'video' : 'photo'}.',
  };
}

/// Why adding [count] things failed, in words.
String albumAddFailure(
  StubeProblem? problem,
  int count, {
  bool video = false,
}) =>
    problem?.title ??
    (count > 1
        ? 'Could not add these ${video ? 'items' : 'photos'}.'
        : 'Could not add this ${video ? 'video' : 'photo'}.');

/// Asks before photos go into a shared album. It first says who will see them, and nothing can
/// be added while that cannot be said.
class AlbumAddConfirm extends StatefulWidget {
  /// Creates the question for [count] photos.
  const AlbumAddConfirm({
    required this.album,
    required this.count,
    required this.session,
    required this.httpClient,
    required this.isCurrent,
    required this.onAuthenticationFailure,
    required this.contributions,
    required this.onAdd,
    required this.onCancel,
    this.video = false,
    this.busy = false,
    this.notice,
    super.key,
  });

  /// The album to add to.
  final PhotosAlbumSummary album;

  /// How many were chosen.
  final int count;

  /// Whether a video is among them.
  final bool video;

  /// The account that adds.
  final AccountSession session;

  /// Shared HTTP transport.
  final http.Client httpClient;

  /// Confirms requests still belong to this session.
  final bool Function() isCurrent;

  /// Ends the expired account through its account-scoped sign-out path.
  final Future<void> Function(AccountSession session) onAuthenticationFailure;

  /// Says who can see the album.
  final AlbumContributions contributions;

  /// Adds the photos.
  final VoidCallback onAdd;

  /// Leaves the album as it is.
  final VoidCallback onCancel;

  /// Whether the photos are being added now.
  final bool busy;

  /// Why they were not added.
  final String? notice;

  @override
  State<AlbumAddConfirm> createState() => _AlbumAddConfirmState();
}

class _AlbumAddConfirmState extends State<AlbumAddConfirm> {
  List<String>? _audience;
  String? _problem;
  bool _canRetry = false;

  bool get _contributes => widget.album.role != 'owner';

  bool get _current => mounted && widget.isCurrent();

  @override
  void initState() {
    super.initState();
    unawaited(_read());
  }

  Future<void> _read() async {
    setState(() => _problem = null);
    try {
      final (audience, members) = await (
        widget.contributions.audience(
          OwnerAlbumContentsClient(
            session: widget.session,
            httpClient: widget.httpClient,
            isCurrent: () => _current,
            onAuthenticationFailure: widget.onAuthenticationFailure,
          ),
          widget.album.id,
        ),
        HouseholdMembersClient(
          session: widget.session,
          httpClient: widget.httpClient,
          isCurrent: () => _current,
          onAuthenticationFailure: widget.onAuthenticationFailure,
        ).listMembers(),
      ).wait;
      if (!_current) return;
      if (audience == null) {
        setState(() {
          _problem = 'You can’t add to this album.';
          _canRetry = false;
        });
        return;
      }
      final names = {
        for (final member in members) member.id: member.displayName,
      };
      final owner = names[widget.album.owner] ?? 'Its owner';
      final alone = !audience.everyone && audience.accounts.isEmpty;
      setState(
        () => _audience = [
          _whoSees(audience, names),
          if (_contributes) '$owner can share it with more people later.',
          if (!alone)
            'People who see the album can download the originals, which '
                'include where each ${widget.video ? '' : 'photo '}was taken.',
        ],
      );
    } on Object {
      if (!_current) return;
      setState(() {
        _problem = 'Could not read who can see this album.';
        _canRetry = true;
      });
    }
  }

  static String _whoSees(AlbumAudience audience, Map<String, String> names) {
    if (audience.everyone) {
      return 'Everyone in the household can see this album.';
    }
    if (audience.accounts.isEmpty) return 'Nobody else can see this album now.';
    final people = [
      for (final id in audience.accounts) albumPersonName(names, id),
    ];
    final last = people.removeLast();
    return people.isEmpty
        ? '$last can see this album.'
        : '${people.join(', ')} and $last can see this album.';
  }

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final audience = _audience;
    final photos = albumItemWords(widget.count, video: widget.video);
    final ready = audience != null;
    return Padding(
      padding: EdgeInsets.symmetric(
        horizontal: tokens.space5,
        vertical: tokens.space4,
      ),
      child: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        spacing: tokens.space3,
        children: [
          Text(
            'Add $photos to “${widget.album.title}”?',
            style: Theme.of(context).textTheme.titleMedium,
          ),
          for (final line in audience ?? const <String>[]) Text(line),
          if (_problem case final problem?)
            Semantics(liveRegion: true, child: Text(problem))
          else if (!ready)
            const StubeLoading(label: 'Checking who can see it'),
          if (widget.notice case final notice?)
            Semantics(liveRegion: true, child: Text(notice)),
          if (widget.busy) const StubeLoading(label: 'Adding photos'),
          Wrap(
            alignment: WrapAlignment.end,
            spacing: tokens.space2,
            runSpacing: tokens.space2,
            children: [
              TextButton(
                onPressed: widget.busy ? null : widget.onCancel,
                child: const Text('Cancel'),
              ),
              if (_problem != null && _canRetry)
                TextButton(onPressed: _read, child: const Text('Try again'))
              else if (_problem == null)
                FilledButton(
                  style: FilledButton.styleFrom(
                    minimumSize: const Size.square(kMinInteractiveDimension),
                  ),
                  onPressed: ready && !widget.busy ? widget.onAdd : null,
                  child: Text('Add $photos'),
                ),
            ],
          ),
        ],
      ),
    );
  }
}

/// The page that puts photos from the library into [album]: choose them, then confirm. It pops
/// with what the server answered.
class AlbumAddPage extends StatefulWidget {
  /// Creates the page.
  const AlbumAddPage({
    required this.album,
    required this.session,
    required this.httpClient,
    required this.isCurrent,
    required this.onAuthenticationFailure,
    required this.retryDeadline,
    required this.onRetryAfter,
    required this.contributions,
    required this.onSent,
    this.now = DateTime.now,
    super.key,
  });

  /// The album to add to.
  final PhotosAlbumSummary album;

  /// The account that adds.
  final AccountSession session;

  /// Shared HTTP transport.
  final http.Client httpClient;

  /// Confirms requests still belong to this session.
  final bool Function() isCurrent;

  /// Ends the expired account through its account-scoped sign-out path.
  final Future<void> Function(AccountSession session) onAuthenticationFailure;

  /// The time until which the server asked this account to wait.
  final DateTime? Function() retryDeadline;

  /// Remembers a server Retry-After.
  final ValueChanged<DateTime> onRetryAfter;

  /// Says who can see the album.
  final AlbumContributions contributions;

  /// Called when photos were sent, whatever came of it.
  final VoidCallback onSent;

  /// Where the page reads the time.
  final DateTime Function() now;

  @override
  State<AlbumAddPage> createState() => _AlbumAddPageState();
}

class _AlbumAddPageState extends State<AlbumAddPage> {
  /// What was chosen, while the person is asked about it.
  List<String>? _chosen;
  bool _video = false;
  String? _notice;
  bool _busy = false;

  bool get _current => mounted && widget.isCurrent();

  late final _client = OwnerAlbumContentsClient(
    session: widget.session,
    httpClient: widget.httpClient,
    isCurrent: () => _current,
    onAuthenticationFailure: widget.onAuthenticationFailure,
  );

  void _back() {
    if (_busy) return;
    setState(() {
      _chosen = null;
      _notice = null;
    });
  }

  Future<void> _add(List<String> assets) async {
    if (_busy) return;
    if (widget.retryDeadline()?.isAfter(widget.now()) ?? false) {
      setState(() => _notice = 'Try again later');
      return;
    }
    setState(() {
      _busy = true;
      _notice = null;
    });
    try {
      widget.onSent();
      final result = await _client.addPhotosToAlbum(widget.album.id, assets);
      if (!_current) return;
      Navigator.pop(
        context,
        albumAddNotice(result, widget.album.title, video: _video),
      );
    } on Object catch (error) {
      if (!_current) return;
      final problem = error is StubeProblem ? error : null;
      if (problem?.retryAfter case final delay? when delay > Duration.zero) {
        widget.onRetryAfter(widget.now().add(delay));
      }
      setState(() {
        _busy = false;
        _notice = albumAddFailure(problem, assets.length, video: _video);
      });
    }
  }

  Widget _library() => PhotosLibraryScreen(
    session: widget.session,
    createLoader: (_) => PhotosLibraryMonthLoader(
      readBuckets: _client.listTimelineBuckets,
      readMonth: (key) => _client.getTimelineBucket(key: key),
      isSessionCurrent: () => _current,
      refreshGeneration: () => 0,
    ),
    isSessionActive: (_) => _current,
    createThumbnailLoader: (active, _) => PhotosLibraryThumbnailLoader(
      accountKey: active.record.accountId,
      fetch:
          ({
            required assetId,
            required thumbV,
            required transfer,
            required canSendRequest,
          }) => _client.getAssetThumbnail(
            assetId: assetId,
            variant: 'thumb',
            version: thumbV,
            transfer: transfer,
            canSendRequest: canSendRequest,
          ),
    ),
    onReauthenticate: () =>
        unawaited(widget.onAuthenticationFailure(widget.session)),
    onPick: (assets, {required video}) => setState(() {
      _chosen = assets;
      _video = video;
    }),
  );

  @override
  Widget build(BuildContext context) {
    final chosen = _chosen;
    return PopScope<String>(
      canPop: chosen == null,
      onPopInvokedWithResult: (didPop, _) {
        if (!didPop) _back();
      },
      child: Scaffold(
        appBar: AppBar(
          title: const Text('Add photos'),
          leading: BackButton(
            onPressed: chosen == null ? () => Navigator.pop(context) : _back,
          ),
        ),
        body: SafeArea(
          child: Stack(
            fit: StackFit.expand,
            children: [
              // The list stays, and with it the selection's place.
              ExcludeFocus(
                excluding: chosen != null,
                child: Offstage(offstage: chosen != null, child: _library()),
              ),
              if (chosen != null)
                SingleChildScrollView(
                  child: AlbumAddConfirm(
                    album: widget.album,
                    count: chosen.length,
                    video: _video,
                    session: widget.session,
                    httpClient: widget.httpClient,
                    isCurrent: () => _current,
                    onAuthenticationFailure: widget.onAuthenticationFailure,
                    contributions: widget.contributions,
                    busy: _busy,
                    notice: _notice,
                    onAdd: () => _add(chosen),
                    onCancel: () => Navigator.pop(context),
                  ),
                ),
            ],
          ),
        ),
      ),
    );
  }
}
