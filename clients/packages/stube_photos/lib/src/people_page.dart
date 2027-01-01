import 'dart:async';
import 'dart:math' show max;

import 'package:http/http.dart' as http;
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'person_page.dart';
import 'photos_album_cover.dart';
import 'photos_album_cover_slot.dart';
import 'photos_kept_notice.dart';
import 'photos_library_thumbnail_loader.dart';
import 'photos_send_copy.dart';
import 'texts/album_words.dart';
import 'texts/people_words.dart';
import 'texts/viewer_words.dart';

/// The people that Stube recognised in photos the account sees, those in the most photos first.
/// Each opens their photos.
class PeoplePage extends StatefulWidget {
  /// Creates the page.
  const PeoplePage({
    required this.session,
    required this.httpClient,
    required this.isCurrent,
    required this.onAuthenticationFailure,
    this.onSignInAgain,
    this.copies,
    this.now,
    super.key,
  });

  /// The account that looks.
  final AccountSession session;

  /// Shared HTTP transport.
  final http.Client httpClient;

  /// Confirms requests still belong to this session.
  final bool Function() isCurrent;

  /// Ends the expired account through its account-scoped sign-out path.
  final Future<void> Function(AccountSession session) onAuthenticationFailure;

  /// Asks the person to sign in again from the photos of somebody.
  final Future<void> Function(AccountSession session)? onSignInAgain;

  /// Sends and saves copies of the photos; null where the app cannot.
  final PhotosSendCopyService? copies;

  /// Where the page reads the time.
  final DateTime Function()? now;

  @override
  State<PeoplePage> createState() => _PeoplePageState();
}

class _PeoplePageState extends State<PeoplePage> {
  final _people = <PhotosPerson>[];
  String? _next;
  bool _read = false;
  bool _loading = false;
  Object? _failure;
  Route<void>? _personRoute;

  bool get _current => mounted && widget.isCurrent();

  late final _client = PhotosPeopleClient(
    session: widget.session,
    httpClient: widget.httpClient,
    isCurrent: () => _current,
    onAuthenticationFailure: widget.onAuthenticationFailure,
  );

  late final _faces = PhotosLibraryThumbnailLoader(
    accountKey: widget.session.record.accountId,
    fetch:
        ({
          required assetId,
          required thumbV,
          required transfer,
          required canSendRequest,
        }) => _pictures.getFaceThumbnail(
          faceId: assetId,
          transfer: transfer,
          canSendRequest: canSendRequest,
          isFresh: () => _current,
        ),
    now: widget.now,
  );

  late final _pictures = OwnerAlbumContentsClient(
    session: widget.session,
    httpClient: widget.httpClient,
    isCurrent: () => _current,
    // Nobody asked for a picture, so it never ends the session.
    onAuthenticationFailure: (_) async {},
  );

  @override
  void initState() {
    super.initState();
    unawaited(_load());
  }

  @override
  void dispose() {
    _faces.dispose();
    if (_personRoute case final route?) {
      // The tree is being torn down, so the route leaves after this frame.
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (route.isActive) route.navigator?.removeRoute(route);
      });
    }
    super.dispose();
  }

  /// Reads the first page, or the one after the last that was read.
  Future<void> _load() async {
    if (_loading || (_read && _next == null)) return;
    setState(() {
      _loading = true;
      _failure = null;
    });
    try {
      final page = await _client.list(cursor: _next);
      if (!_current) return;
      final known = {for (final person in _people) person.id};
      setState(() {
        _people.addAll(
          page.items.where((person) => !known.contains(person.id)),
        );
        _next = page.nextCursor;
        _read = true;
        _loading = false;
      });
    } on Object catch (error) {
      if (!_current) return;
      setState(() {
        _failure = error;
        _loading = false;
      });
    }
  }

  Future<void> _open(PhotosPerson person) async {
    if (_personRoute != null || !_current) return;
    final route = _personRoute = MaterialPageRoute<void>(
      builder: (_) => PersonPage(
        person: person,
        session: widget.session,
        httpClient: widget.httpClient,
        isCurrent: () => _current,
        onAuthenticationFailure: widget.onAuthenticationFailure,
        onSignInAgain: widget.onSignInAgain,
        onChanged: _changed,
        onGone: () => _gone(person.id),
        copies: widget.copies,
        now: widget.now,
      ),
    );
    await Navigator.of(context).push(route);
    _personRoute = null;
  }

  void _changed(PhotosPerson person) {
    final at = _people.indexWhere((other) => other.id == person.id);
    if (_current && at >= 0) setState(() => _people[at] = person);
  }

  void _gone(String id) {
    if (_current) {
      setState(() => _people.removeWhere((person) => person.id == id));
    }
  }

  /// Offers to sign in again where the server refused the account and the app can ask.
  Widget? _signIn(BuildContext context) {
    final again = widget.onSignInAgain;
    final failure = _failure;
    if (again == null || failure is! StubeProblem || failure.status != 401) {
      return null;
    }
    return PhotosKeptNotice(
      message: ViewerWords.of(context).signInToGoOn,
      signIn: (
        label: AlbumWords.of(context).signInAgain,
        onPressed: () => unawaited(again(widget.session)),
      ),
      tryAgain: photosSignInEnded(widget.session)
          ? null
          : (label: PeopleWords.of(context).tryAgain, onPressed: _load),
    );
  }

  @override
  Widget build(BuildContext context) =>
      StubeTranslated(child: Builder(builder: _page));

  Widget _page(BuildContext context) {
    final says = PeopleWords.of(context);
    return Scaffold(
      appBar: StubePageBar(
        title: says.title,
        backLabel: AlbumWords.of(context).backToAlbums,
        autofocusBack: true,
        onBack: () => Navigator.pop(context),
      ),
      body: SafeArea(child: _content(context, says)),
    );
  }

  Widget _content(BuildContext context, PeopleWords says) {
    if (_people.isNotEmpty) return _grid(context, says);
    if (_signIn(context) case final notice?) {
      return StubeScrollWhenTall(
        child: Padding(
          padding: EdgeInsets.all(
            Theme.of(context).extension<StubeTokens>()!.space5,
          ),
          child: notice,
        ),
      );
    }
    return switch (_failure) {
      final StubeProblem problem => StubeScrollWhenTall(
        child: StubeProblemView(
          problem: problem,
          unanswered: says.failed,
          onRetry: _load,
          now: widget.now ?? DateTime.now,
        ),
      ),
      final _? => StubeEmptyState(
        icon: 'error',
        title: says.failed,
        action: OutlinedButton(onPressed: _load, child: Text(says.tryAgain)),
      ),
      null when !_read => Center(child: StubeLoading(label: says.loading)),
      null => StubeEmptyState(
        icon: 'user',
        title: says.none,
        description: says.noneMeaning,
      ),
    };
  }

  Widget _grid(BuildContext context, PeopleWords says) {
    final theme = Theme.of(context);
    final tokens = theme.extension<StubeTokens>()!;
    final scaler = MediaQuery.textScalerOf(context);
    final style = theme.textTheme.titleSmall!;
    final line = scaler.scale(style.fontSize!) * (style.height ?? 1.4);
    // Larger text gets fewer and wider tiles.
    final least = tokens.touchTarget * 2 * max(1, scaler.scale(1));
    return LayoutBuilder(
      builder: (context, constraints) {
        final room = constraints.maxWidth - 2 * tokens.space5;
        final columns = max(
          1,
          ((room + tokens.space4) / (least + tokens.space4)).floor(),
        );
        final width = (room - (columns - 1) * tokens.space4) / columns;
        final picture = width > 2 * least ? 2 * least : width;
        return CustomScrollView(
          slivers: [
            SliverPadding(
              padding: EdgeInsets.symmetric(
                horizontal: tokens.space5,
                vertical: tokens.space4,
              ),
              sliver: SliverGrid.builder(
                gridDelegate: SliverGridDelegateWithFixedCrossAxisCount(
                  crossAxisCount: columns,
                  crossAxisSpacing: tokens.space4,
                  mainAxisSpacing: tokens.space4,
                  mainAxisExtent: picture + tokens.space2 + 2 * line.ceil(),
                ),
                itemCount: _people.length,
                itemBuilder: (context, at) {
                  if (at == _people.length - 1 &&
                      _next != null &&
                      _failure == null &&
                      !_loading) {
                    // The end of the list is near.
                    WidgetsBinding.instance.addPostFrameCallback((_) {
                      if (_current) unawaited(_load());
                    });
                  }
                  return _tile(_people[at], picture, style, tokens, says);
                },
              ),
            ),
            SliverToBoxAdapter(
              child: Padding(
                padding: EdgeInsets.symmetric(horizontal: tokens.space5),
                child: _foot(context, says),
              ),
            ),
          ],
        );
      },
    );
  }

  Widget _foot(BuildContext context, PeopleWords says) {
    if (_loading) return StubeLoading(label: says.loading);
    if (_failure == null) return const SizedBox.shrink();
    if (_signIn(context) case final notice?) return notice;
    return Column(
      children: [
        Semantics(liveRegion: true, child: Text(says.moreFailed)),
        TextButton(onPressed: _load, child: Text(says.tryAgain)),
      ],
    );
  }

  Widget _tile(
    PhotosPerson person,
    double picture,
    TextStyle style,
    StubeTokens tokens,
    PeopleWords says,
  ) => MergeSemantics(
    key: ValueKey(person.id),
    child: Semantics(
      button: true,
      child: InkWell(
        onTap: () => unawaited(_open(person)),
        borderRadius: BorderRadius.circular(tokens.radiusMd),
        child: Column(
          children: [
            SizedBox.square(
              dimension: picture,
              child: PhotosAlbumCoverSlot(
                loader: _faces,
                item: PhotosTimelineBucketItem(
                  archived: false,
                  favourite: false,
                  hasMotion: false,
                  id: person.cover.face,
                  kind: 'image',
                  takenLocal: '',
                  thumbV: '',
                ),
                waiting: false,
                builder: (_, image) =>
                    ClipOval(child: PhotosAlbumCover.fill(image: image)),
              ),
            ),
            SizedBox(height: tokens.space2),
            Text(
              person.name ?? says.unnamed,
              maxLines: 2,
              overflow: TextOverflow.ellipsis,
              textAlign: TextAlign.center,
              style: style,
            ),
          ],
        ),
      ),
    ),
  );
}
