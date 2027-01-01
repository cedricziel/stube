import 'dart:async';

import 'package:http/http.dart' as http;
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'people_page.dart';
import 'person_face.dart';
import 'person_name_dialog.dart';
import 'person_question_dialog.dart';
import 'photos_library_month_loader.dart';
import 'photos_library_screen.dart';
import 'photos_library_thumbnail_loader.dart';
import 'photos_send_copy.dart';
import 'texts/people_words.dart';

/// The photos of one person, by month, where a member can name them.
class PersonPage extends StatefulWidget {
  /// Creates the page.
  const PersonPage({
    required this.person,
    required this.session,
    required this.httpClient,
    required this.isCurrent,
    required this.onAuthenticationFailure,
    required this.onChanged,
    required this.onGone,
    this.onSignInAgain,
    this.copies,
    this.now,
    this.fromPeople = true,
    super.key,
  });

  /// Whether Back leads to the list of people, or else to the photos.
  final bool fromPeople;

  /// The person as last read.
  final PhotosPerson person;

  /// The account that looks.
  final AccountSession session;

  /// Shared HTTP transport.
  final http.Client httpClient;

  /// Confirms requests still belong to this session.
  final bool Function() isCurrent;

  /// Ends the expired account through its account-scoped sign-out path.
  final Future<void> Function(AccountSession session) onAuthenticationFailure;

  /// Called with the person each time the server told how they are now.
  final ValueChanged<PhotosPerson> onChanged;

  /// Called with the id of a person who is not there any more: this one or one joined to them.
  final ValueChanged<String> onGone;

  /// Asks the person to sign in again from the photos here.
  final Future<void> Function(AccountSession session)? onSignInAgain;

  /// Sends and saves copies of the photos; null where the app cannot.
  final PhotosSendCopyService? copies;

  /// Where the page reads the time.
  final DateTime Function()? now;

  @override
  State<PersonPage> createState() => _PersonPageState();
}

class _PersonPageState extends State<PersonPage> {
  late PhotosPerson _person = widget.person;
  ModalRoute<Object?>? _question;
  Route<void>? _chooser;

  /// What was sent without an answer, by who was chosen; the same one is sent again.
  final _joins = <String, PersonJoin>{};
  int _refreshes = 0;

  /// How many parts of the page show a selection; its bar then takes the place of this one's.
  int _selecting = 0;
  int _generation = 0;
  bool _gone = false;

  bool get _current => mounted && widget.isCurrent();

  late final _photos = _client(() => _current);

  late final _people = PhotosPeopleClient(
    session: widget.session,
    httpClient: widget.httpClient,
    isCurrent: () => _current,
    onAuthenticationFailure: widget.onAuthenticationFailure,
  );

  /// The photos end no session by themselves: the page offers to sign in again.
  OwnerAlbumContentsClient _client(bool Function() isCurrent) =>
      OwnerAlbumContentsClient(
        session: widget.session,
        httpClient: widget.httpClient,
        isCurrent: isCurrent,
        onAuthenticationFailure: widget.onAuthenticationFailure,
        endSessionOnAuthenticationFailure: false,
      );

  @override
  void dispose() {
    final open = [?_question, ?_chooser];
    if (open.isNotEmpty) {
      // The tree is being torn down, so the routes leave after this frame.
      WidgetsBinding.instance.addPostFrameCallback((_) {
        for (final route in open) {
          if (route.isActive) route.navigator?.removeRoute(route);
        }
      });
    }
    super.dispose();
  }

  /// Shows one question at a time and closes it with this page.
  Future<T?> _ask<T>(WidgetBuilder builder) async {
    if (!_current || _question != null) return null;
    final answer = await showStubeDialog<T>(
      context: context,
      builder: (dialog) {
        _question = ModalRoute.of(dialog);
        return builder(dialog);
      },
    );
    _question = null;
    return answer;
  }

  void _now(PhotosPerson person) {
    // An answer that was asked for before the last change is older than what is shown.
    if (!_current || person.revision < _person.revision) return;
    setState(() => _person = person);
    widget.onChanged(person);
  }

  Future<void> _name() => _ask<void>(
    (_) => PersonNameDialog(
      person: _person,
      client: _people,
      onChanged: _now,
      onGone: _leave,
    ),
  );

  /// Takes this person off [assets] after a question, and answers whether it did.
  Future<bool> _notThem(List<String> assets) async {
    PersonTakeOff? sent;
    var gone = false;
    final done = await _ask<bool>(
      (_) => PersonQuestionDialog(
        title: (says) => says.notThemTitle(assets.length),
        about: (says) => says.notThemAbout(assets.length),
        confirm: (says) => says.notThemConfirm,
        gone: (says) => says.nameGone,
        isCurrent: () => _current,
        send: () async {
          final request = sent ??= PersonTakeOff(_person, assets);
          try {
            await _people.takeOff(request);
          } on Object catch (error) {
            if (!PhotosPeopleClient.mayBeDone(error)) sent = null;
            gone = _isGone(error);
            rethrow;
          }
        },
      ),
    );
    if (!_current) return false;
    if (gone) {
      _leave();
      return false;
    }
    if (done ?? false) {
      showStubeToast(
        ScaffoldMessenger.of(context),
        PeopleWords.of(context).notThemDone(assets.length),
        says: StubeTexts.of(context),
      );
    } else if (sent == null) {
      return false;
    }
    // Also without an answer: the photos may be gone.
    setState(() => _refreshes++);
    unawaited(_readAgain());
    return done ?? false;
  }

  /// Reads the person after photos left. Without one that the account sees, the page closes.
  Future<void> _readAgain() async {
    try {
      _now(await _people.read(_person.id));
    } on StubeProblem catch (problem) {
      if (problem.status != 404 || !_current) return;
      _leave();
      final page = ModalRoute.of(context);
      if (page != null && page.isActive) page.navigator?.removeRoute(page);
    } on Object {
      // The photos are read anyway, and the name is as it was.
    }
  }

  /// Chooses who else is this person.
  Future<void> _same() async {
    if (!_current || _chooser != null) return;
    final route = _chooser = MaterialPageRoute<void>(
      builder: (_) => PeoplePage(
        session: widget.session,
        httpClient: widget.httpClient,
        isCurrent: () => _current,
        onAuthenticationFailure: widget.onAuthenticationFailure,
        onSignInAgain: widget.onSignInAgain,
        now: widget.now,
        choice: (
          except: _person.id,
          onChosen: (other) => unawaited(_join(other)),
        ),
      ),
    );
    await Navigator.of(context).push(route);
    _chooser = null;
  }

  Future<void> _join(PhotosPerson other) async {
    PhotosPerson? joined;
    var gone = false;
    await _ask<bool>(
      (_) => PersonQuestionDialog(
        title: (says) => says.sameQuestion,
        about: (says) => says.sameDetail(_person.name, other.name),
        confirm: (says) => says.sameConfirm,
        gone: (says) => says.sameGone,
        isCurrent: () => _current,
        picture: _Both(
          people: [_person, other],
          session: widget.session,
          httpClient: widget.httpClient,
          isCurrent: () => _current,
          now: widget.now,
        ),
        send: () async {
          final request = _joins[other.id] ??= PersonJoin(_person, other);
          try {
            joined = await _people.join(request);
          } on Object catch (error) {
            if (!PhotosPeopleClient.mayBeDone(error)) _joins.remove(other.id);
            gone = _isGone(error);
            rethrow;
          }
        },
      ),
    );
    if (!_current) return;
    if (joined case final person?) {
      _now(person);
      _without(other);
    } else if (gone || _joins.containsKey(other.id)) {
      // One of them is gone, or both may be one person already.
      unawaited(_readAgain());
      try {
        await _people.read(other.id);
      } on Object catch (error) {
        if (_current && _isGone(error)) _without(other);
      }
    }
  }

  /// Ends the choice after [other] went away, here and in the list.
  void _without(PhotosPerson other) {
    _joins.remove(other.id);
    if (_chooser case final chooser? when chooser.isActive) {
      chooser.navigator?.removeRoute(chooser);
    }
    widget.onGone(other.id);
    setState(() => _refreshes++);
  }

  static bool _isGone(Object error) =>
      error is StubeProblem && error.status == 404;

  /// The server knows nobody here any more, so there is nothing to show or to name.
  void _leave() {
    if (!_current || _gone) return;
    setState(() => _gone = true);
    widget.onGone(_person.id);
  }

  Future<PhotosTimelineBucketList> _readMonths() async {
    try {
      return await _photos.listTimelineBuckets(person: _person.id);
    } on StubeProblem catch (problem) {
      if (problem.status == 404) _leave();
      rethrow;
    }
  }

  Widget _library() => PhotosLibraryScreen(
    session: widget.session,
    createLoader: (_) => PhotosLibraryMonthLoader(
      readBuckets: _readMonths,
      readMonth: (key) =>
          _photos.getTimelineBucket(key: key, person: _person.id),
      isSessionCurrent: () => _current,
      refreshGeneration: () => _generation,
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
          }) => _photos.getAssetThumbnail(
            assetId: assetId,
            variant: 'thumb',
            version: thumbV,
            transfer: transfer,
            canSendRequest: canSendRequest,
          ),
      now: widget.now,
    ),
    createPreviewClient: ({required session, required isCurrent}) =>
        _client(() => _current && isCurrent()),
    sendCopy: widget.copies,
    keepsContent: true,
    now: widget.now,
    onNotThisPerson: _notThem,
    refreshRequest: _refreshes,
    onRefreshStarted: () => _generation++,
    onDestinationVisibilityChanged: (visible) {
      if (!visible) _generation++;
    },
    onReauthenticate: () => unawaited(
      (widget.onSignInAgain ?? widget.onAuthenticationFailure)(widget.session),
    ),
  );

  @override
  Widget build(BuildContext context) =>
      StubeTranslated(child: Builder(builder: _page));

  Widget _page(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final says = PeopleWords.of(context);
    final selecting = _selecting > 0;
    return StubeSelectionHost(
      changed: (change) {
        if (mounted) setState(() => _selecting += change);
      },
      child: Scaffold(
        appBar: selecting
            ? null
            : StubePageBar(
                title: _person.name ?? says.unnamed,
                backLabel: widget.fromPeople ? says.back : says.backToPhotos,
                autofocusBack: true,
                onBack: () => Navigator.pop(context),
                actions: [
                  if (_person.name != null && !_gone)
                    StubeBarAction(
                      label: says.rename,
                      icon: const Icon(Icons.edit_outlined),
                      onPressed: _name,
                    ),
                  if (!_gone)
                    StubeBarAction(
                      label: says.same,
                      icon: const Icon(Icons.people_outline),
                      onPressed: _same,
                      menuOnly: true,
                    ),
                ],
              ),
        body: SafeArea(
          top: false,
          bottom: false,
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              if (_person.name == null && !selecting && !_gone)
                Padding(
                  padding: EdgeInsets.symmetric(
                    horizontal: tokens.space5,
                    vertical: tokens.space2,
                  ),
                  child: Align(
                    alignment: AlignmentDirectional.centerStart,
                    child: FilledButton(
                      onPressed: _name,
                      child: Text(says.addName),
                    ),
                  ),
                ),
              Expanded(
                key: const ValueKey('person-photos'),
                child: _gone
                    ? StubeEmptyState(icon: 'user', title: says.nameGone)
                    : _library(),
              ),
            ],
          ),
        ),
      ),
    );
  }
}

/// The pictures of two people side by side.
class _Both extends StatefulWidget {
  const _Both({
    required this.people,
    required this.session,
    required this.httpClient,
    required this.isCurrent,
    required this.now,
  });

  final List<PhotosPerson> people;
  final AccountSession session;
  final http.Client httpClient;
  final bool Function() isCurrent;
  final DateTime Function()? now;

  @override
  State<_Both> createState() => _BothState();
}

class _BothState extends State<_Both> {
  late final _faces = personFaceLoader(
    session: widget.session,
    httpClient: widget.httpClient,
    isCurrent: () => mounted && widget.isCurrent(),
    now: widget.now,
  );

  @override
  void dispose() {
    _faces.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final faces = [
      for (final person in widget.people)
        PersonFace(
          person: person,
          loader: _faces,
          size: tokens.touchTarget * 2,
          lines: null,
        ),
    ];
    // Side by side, large text would break the names.
    return stubeLargeText(context)
        ? Column(spacing: tokens.space4, children: faces)
        : Row(
            crossAxisAlignment: CrossAxisAlignment.start,
            spacing: tokens.space4,
            children: [for (final face in faces) Expanded(child: face)],
          );
  }
}
