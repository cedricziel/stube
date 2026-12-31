import 'dart:async';

import 'package:http/http.dart' as http;
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'album_contributions.dart';
import 'photos_library_month_loader.dart';
import 'photos_library_screen.dart';
import 'photos_library_thumbnail_loader.dart';
import 'texts/album_words.dart';

/// [count] things in words: items once a video is among them.
String albumItemWords(int count, {required bool video}) => count == 1
    ? '1 ${video ? 'video' : 'photo'}'
    : '$count ${video ? 'items' : 'photos'}';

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
  final AlbumText? notice;

  @override
  State<AlbumAddConfirm> createState() => _AlbumAddConfirmState();
}

class _AlbumAddConfirmState extends State<AlbumAddConfirm> {
  /// Who sees the album, and the names of the household.
  ({AlbumAudience audience, Map<String, String> names})? _audience;
  AlbumText? _problem;
  bool _canRetry = false;

  /// What adding means for who sees the photos.
  List<String> _consequences(AlbumWords says) {
    final known = _audience;
    if (known == null) return const [];
    final (:audience, :names) = known;
    final alone = !audience.everyone && audience.accounts.isEmpty;
    return [
      says.whoSees(audience, [
        for (final id in audience.accounts) says.person(names, id),
      ]),
      if (_contributes) says.ownerMayShare(names[widget.album.owner]),
      if (!alone) says.originalsSayWhere(video: widget.video),
    ];
  }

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
      final client = OwnerAlbumContentsClient(
        session: widget.session,
        httpClient: widget.httpClient,
        isCurrent: () => _current,
        onAuthenticationFailure: widget.onAuthenticationFailure,
      );
      final (audience, members) = await (
        widget.contributions.audience(() => client.album(widget.album.id)),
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
          _problem = (says) => says.mayNotAdd;
          _canRetry = false;
        });
        return;
      }
      final names = {
        for (final member in members) member.id: member.displayName,
      };
      setState(() => _audience = (audience: audience, names: names));
    } on Object {
      if (!_current) return;
      setState(() {
        _problem = (says) => says.audienceNotRead;
        _canRetry = true;
      });
    }
  }

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final says = AlbumWords.of(context);
    final ready = _audience != null;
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
            says.addQuestion(
              widget.count,
              widget.album.title,
              video: widget.video,
            ),
            style: Theme.of(context).textTheme.titleMedium,
          ),
          for (final line in _consequences(says)) Text(line),
          if (_problem case final problem?)
            Semantics(liveRegion: true, child: Text(problem(says)))
          else if (!ready)
            StubeLoading(label: says.checkingAudience),
          if (widget.notice case final notice?)
            Semantics(liveRegion: true, child: Text(notice(says))),
          if (widget.busy) StubeLoading(label: says.adding(widget.count)),
          Wrap(
            alignment: WrapAlignment.end,
            spacing: tokens.space2,
            runSpacing: tokens.space2,
            children: [
              TextButton(
                onPressed: widget.busy ? null : widget.onCancel,
                child: Text(says.cancel),
              ),
              if (_problem != null && _canRetry)
                TextButton(onPressed: _read, child: Text(says.tryAgain))
              else if (_problem == null)
                FilledButton(
                  style: FilledButton.styleFrom(
                    minimumSize: const Size.square(kMinInteractiveDimension),
                  ),
                  onPressed: ready && !widget.busy ? widget.onAdd : null,
                  child: Text(says.addCount(widget.count, video: widget.video)),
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
    this.onSignInAgain,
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

  /// Asks the person to sign in again from the Library here; see
  /// [OwnerAlbumContentsView.onSignInAgain].
  final Future<void> Function(AccountSession session)? onSignInAgain;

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
  AlbumText? _notice;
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
      setState(() => _notice = (says) => says.tryLater);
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
      final (title, video) = (widget.album.title, _video);
      Navigator.pop<AlbumText>(
        context,
        (says) => says.added(result, title, video: video),
      );
    } on Object catch (error) {
      if (!_current) return;
      final problem = error is StubeProblem ? error : null;
      if (problem?.retryAfter case final delay? when delay > Duration.zero) {
        widget.onRetryAfter(widget.now().add(delay));
      }
      setState(() {
        _busy = false;
        _notice = (says) =>
            says.notAdded(problem, assets.length, video: _video);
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
    onReauthenticate: () => unawaited(
      (widget.onSignInAgain ?? widget.onAuthenticationFailure)(widget.session),
    ),
    onPick: (assets, {required video}) => setState(() {
      _chosen = assets;
      _video = video;
    }),
  );

  @override
  Widget build(BuildContext context) =>
      StubeTranslated(child: Builder(builder: _page));

  Widget _page(BuildContext context) {
    final chosen = _chosen;
    return PopScope<AlbumText>(
      canPop: chosen == null,
      onPopInvokedWithResult: (didPop, _) {
        if (!didPop) _back();
      },
      child: Scaffold(
        appBar: AppBar(
          title: Text(AlbumWords.of(context).addPhotos),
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
