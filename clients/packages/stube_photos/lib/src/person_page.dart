import 'dart:async';

import 'package:http/http.dart' as http;
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'person_name_dialog.dart';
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
    super.key,
  });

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

  /// Called when the person is in no photo the account sees any more.
  final VoidCallback onGone;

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

  /// How many parts of the page show a selection; its bar then takes the place of this one's.
  int _selecting = 0;
  int _generation = 0;
  bool _gone = false;

  bool get _current => mounted && widget.isCurrent();

  late final _photos = _client(() => _current);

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
    if (_question case final question?) {
      // The tree is being torn down, so the route leaves after this frame.
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (question.isActive) question.navigator?.removeRoute(question);
      });
    }
    super.dispose();
  }

  Future<void> _name() async {
    if (!_current || _question != null) return;
    await showStubeDialog<void>(
      context: context,
      builder: (dialog) {
        _question = ModalRoute.of(dialog);
        return PersonNameDialog(
          person: _person,
          client: PhotosPeopleClient(
            session: widget.session,
            httpClient: widget.httpClient,
            isCurrent: () => _current,
            onAuthenticationFailure: widget.onAuthenticationFailure,
          ),
          onChanged: (person) {
            if (!_current) return;
            setState(() => _person = person);
            widget.onChanged(person);
          },
          onGone: _leave,
        );
      },
    );
    _question = null;
  }

  /// The server knows nobody here any more, so there is nothing to show or to name.
  void _leave() {
    if (!_current || _gone) return;
    setState(() => _gone = true);
    widget.onGone();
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
    keepsContent: widget.onSignInAgain != null,
    now: widget.now,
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
                backLabel: says.back,
                autofocusBack: true,
                onBack: () => Navigator.pop(context),
                actions: [
                  if (_person.name != null && !_gone)
                    StubeBarAction(
                      label: says.rename,
                      icon: const Icon(Icons.edit_outlined),
                      onPressed: _name,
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
