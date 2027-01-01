import 'dart:async';
import 'dart:math' show max;

import 'package:http/http.dart' as http;
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'person_face.dart';
import 'person_page.dart';
import 'person_question_dialog.dart';
import 'photo_faces.dart' show peopleCorrected;
import 'photos_kept_notice.dart';
import 'photos_send_copy.dart';
import 'texts/album_words.dart';
import 'texts/people_words.dart';
import 'texts/viewer_words.dart';

/// Makes [PeoplePage] a chooser for who is the same as somebody.
typedef PeopleChoice = ({
  /// The id of the person who is not offered.
  String except,

  /// Called with who was chosen.
  ValueChanged<PhotosPerson> onChosen,
});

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
    this.choice,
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

  /// Lets the person choose somebody instead of opening their photos.
  final PeopleChoice? choice;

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

  /// The question about face recognition.
  Route<Object?>? _question;

  /// How face recognition is. An older server does not say it.
  PhotosIntelligence? _recognition;

  /// Whether the server was asked that, and why it did not answer.
  bool _asked = false;
  bool _asking = false;
  Object? _unanswered;

  /// Counts the reads, so that a list from before a switch is not shown after it.
  int _reads = 0;

  /// Whether the account manages the household, as only then the server says what is stored.
  bool get _manages =>
      widget.choice == null && _recognition?.faces?.data != null;

  bool get _current => mounted && widget.isCurrent();

  late final _client = PhotosPeopleClient(
    session: widget.session,
    httpClient: widget.httpClient,
    isCurrent: () => _current,
    onAuthenticationFailure: widget.onAuthenticationFailure,
  );

  late final _faces = personFaceLoader(
    session: widget.session,
    httpClient: widget.httpClient,
    isCurrent: () => _current,
    now: widget.now,
  );

  /// Whether somebody was named or corrected in a photo above this page.
  bool _stale = false;

  @override
  void initState() {
    super.initState();
    peopleCorrected.addListener(_corrected);
    unawaited(_readAgain());
  }

  void _corrected() => _stale = true;

  @override
  void dispose() {
    peopleCorrected.removeListener(_corrected);
    _faces.dispose();
    for (final route in [?_question, ?_personRoute]) {
      // The tree is being torn down, so the route leaves after this frame.
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (route.isActive) route.navigator?.removeRoute(route);
      });
    }
    super.dispose();
  }

  /// Asks how face recognition is. A failure shows only while there is nobody to show: without
  /// the answer, the page cannot say why.
  Future<void> _ask() async {
    if (_asking || _asked || widget.choice != null) return;
    final reads = _reads;
    setState(() {
      _asking = true;
      _unanswered = null;
    });
    try {
      final now = await _client.recognition();
      if (!_current || reads != _reads) return;
      setState(() {
        _recognition = now;
        _asked = true;
        _asking = false;
      });
    } on Object catch (error) {
      if (!_current || reads != _reads) return;
      setState(() {
        _unanswered = error;
        _asking = false;
      });
    }
  }

  /// Reads everything anew, as what was read before can be old by now.
  Future<void> _readAgain() {
    setState(() {
      _reads++;
      _people.clear();
      _next = null;
      _read = _loading = false;
      _recognition = null;
      _asked = _asking = false;
    });
    return Future.wait([_ask(), _load()]);
  }

  /// Switches face recognition on or off after a question.
  Future<void> _switch({required bool on}) async {
    if (!_current || _question != null) return;
    var sent = false;
    var open = true;
    await showStubeDialog<bool>(
      context: context,
      builder: (dialog) {
        // Built again while it closes, which must not hold the next one back.
        if (open) _question = ModalRoute.of(dialog);
        return PersonQuestionDialog(
          title: (says) => on ? says.facesOnQuestion : says.facesOffQuestion,
          about: (says) => on ? says.facesOnDetail : says.facesOffDetail,
          confirm: (says) => on ? says.facesOn : says.facesOffConfirm,
          gone: (says) => says.failedAgain,
          refused: (says) => says.facesRefused,
          isCurrent: () => _current,
          send: () {
            sent = true;
            return _client.recognise(on: on);
          },
        );
      },
    );
    open = false;
    _question = null;
    if (!sent || !_current) return;
    // Also without an answer: it may have been done.
    await _readAgain();
  }

  /// Reads the first page, or the one after the last that was read.
  Future<void> _load() async {
    if (_loading || (_read && _next == null)) return;
    final reads = _reads;
    setState(() {
      _loading = true;
      _failure = null;
    });
    try {
      final page = await _client.list(cursor: _next);
      if (!_current || reads != _reads) return;
      final known = {
        for (final person in _people) person.id,
        ?widget.choice?.except,
      };
      setState(() {
        _people.addAll(
          page.items.where((person) => !known.contains(person.id)),
        );
        _next = page.nextCursor;
        _read = true;
        _loading = false;
      });
      // A page that held nobody to show has no end to scroll to.
      if (_people.isEmpty && _next != null) unawaited(_load());
    } on Object catch (error) {
      if (!_current || reads != _reads) return;
      setState(() {
        _failure = error;
        _loading = false;
      });
    }
  }

  Future<void> _open(PhotosPerson person) async {
    if (_personRoute != null || !_current) return;
    if (widget.choice case final choice?) return choice.onChosen(person);
    final route = _personRoute = MaterialPageRoute<void>(
      builder: (_) => PersonPage(
        person: person,
        session: widget.session,
        httpClient: widget.httpClient,
        isCurrent: () => _current,
        onAuthenticationFailure: widget.onAuthenticationFailure,
        onSignInAgain: widget.onSignInAgain,
        onChanged: _changed,
        onGone: _gone,
        copies: widget.copies,
        now: widget.now,
      ),
    );
    await Navigator.of(context).push(route);
    _personRoute = null;
    if (!_stale || !_current) return;
    _stale = false;
    await _readAgain();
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
    final failure = _failure ?? _unanswered;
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
          : (
              label: PeopleWords.of(context).tryAgain,
              onPressed: _people.isEmpty ? _readAgain : _load,
            ),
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
        backLabel: widget.choice == null
            ? AlbumWords.of(context).backToAlbums
            : says.backToPhotos,
        autofocusBack: true,
        onBack: () => Navigator.pop(context),
        actions: [
          if (_manages && _recognition!.faces!.enabled)
            StubeBarAction(
              label: says.facesOff,
              icon: const Icon(Icons.person_off_outlined),
              onPressed: () => unawaited(_switch(on: false)),
              menuOnly: true,
            ),
        ],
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
    return switch (_failure ?? _unanswered) {
      final StubeProblem problem => StubeScrollWhenTall(
        child: StubeProblemView(
          problem: problem,
          unanswered: says.failed,
          onRetry: _readAgain,
          now: widget.now ?? DateTime.now,
        ),
      ),
      final _? => StubeEmptyState(
        icon: 'error',
        title: says.failed,
        action: OutlinedButton(
          onPressed: _readAgain,
          child: Text(says.tryAgain),
        ),
      ),
      null when !_read || _next != null || (widget.choice == null && !_asked) =>
        Center(child: StubeLoading(label: says.loading)),
      null when widget.choice != null => StubeEmptyState(
        icon: 'user',
        title: says.sameNobody,
      ),
      null when _manages => _managed(says),
      null => StubeEmptyState(
        icon: 'user',
        title: says.none,
        description: says.noneMeaning,
      ),
    };
  }

  /// Nobody to show, for somebody who can change that.
  Widget _managed(PeopleWords says) {
    final PhotosIntelligence(:faces, :worker) = _recognition!;
    if (faces!.enabled) {
      return StubeEmptyState(
        icon: 'user',
        title: says.none,
        description: switch (worker?.state) {
          PhotosWorkerState.notConfigured => says.facesNoWorker,
          PhotosWorkerState.unreachable => says.facesWorkerGone,
          _ => says.noneMeaning,
        },
      );
    }
    final hasWorker = worker?.state != PhotosWorkerState.notConfigured;
    return StubeEmptyState(
      icon: 'user',
      title: says.facesTitle,
      description: [
        hasWorker ? says.facesAbout : says.facesNoWorker,
        if (faces.data == PhotosFaceData.stored) says.facesKept,
        if (faces.data == PhotosFaceData.deleting) says.facesDeleting,
      ].join('\n\n'),
      action: hasWorker
          ? FilledButton(
              onPressed: () => unawaited(_switch(on: true)),
              child: Text(says.facesOn),
            )
          : null,
    );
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
            if (widget.choice != null)
              SliverToBoxAdapter(
                child: Padding(
                  padding: EdgeInsets.symmetric(horizontal: tokens.space5),
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    spacing: tokens.space1,
                    children: [
                      Semantics(
                        header: true,
                        child: Text(
                          says.sameTitle,
                          style: theme.textTheme.titleMedium,
                        ),
                      ),
                      Text(
                        says.sameAbout,
                        style: theme.textTheme.bodyMedium?.copyWith(
                          color: theme.colorScheme.onSurfaceVariant,
                        ),
                      ),
                    ],
                  ),
                ),
              ),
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
                  return _tile(_people[at], picture, tokens);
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

  Widget _tile(PhotosPerson person, double picture, StubeTokens tokens) =>
      MergeSemantics(
        key: ValueKey(person.id),
        child: Semantics(
          button: true,
          child: InkWell(
            onTap: () => unawaited(_open(person)),
            borderRadius: BorderRadius.circular(tokens.radiusMd),
            child: PersonFace(person: person, loader: _faces, size: picture),
          ),
        ),
      );
}
