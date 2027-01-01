import 'dart:async';

import 'package:http/http.dart' as http;
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'person_page.dart';
import 'photos_send_copy.dart';
import 'texts/people_words.dart';

/// The photos of the one person a link names.
///
/// The person is read first, so somebody this account may not see is not named.
class PhotosLinkedPerson extends StatefulWidget {
  /// Creates the page for [id].
  const PhotosLinkedPerson({
    required this.id,
    required this.session,
    required this.httpClient,
    required this.isCurrent,
    required this.onAuthenticationFailure,
    this.onSignInAgain,
    this.copies,
    this.onChanged,
    super.key,
  });

  /// The person's global id.
  final String id;

  /// The account that opened the link.
  final AccountSession session;

  /// Shared HTTP transport.
  final http.Client httpClient;

  /// Confirms that the page still belongs to the account.
  final bool Function() isCurrent;

  /// Called when the server refuses the account.
  final Future<void> Function(AccountSession session) onAuthenticationFailure;

  /// See [PersonPage.onSignInAgain].
  final Future<void> Function(AccountSession session)? onSignInAgain;

  /// Sends and saves copies of the photos; null where the app cannot.
  final PhotosSendCopyService? copies;

  /// Called when the person, or one joined to them, may not be as they were.
  final VoidCallback? onChanged;

  @override
  State<PhotosLinkedPerson> createState() => _PhotosLinkedPersonState();
}

class _PhotosLinkedPersonState extends State<PhotosLinkedPerson> {
  PhotosPerson? _person;
  Object? _problem;

  bool get _current => mounted && widget.isCurrent();

  late final _client = PhotosPeopleClient(
    session: widget.session,
    httpClient: widget.httpClient,
    isCurrent: () => _current,
    onAuthenticationFailure: widget.onAuthenticationFailure,
  );

  @override
  void initState() {
    super.initState();
    unawaited(_load());
  }

  Future<void> _load() async {
    if (_problem != null) setState(() => _problem = null);
    try {
      final person = await _client.read(widget.id);
      if (_current) setState(() => _person = person);
    } on Object catch (error) {
      if (!_current) return;
      setState(() => _problem = error);
    }
  }

  @override
  Widget build(BuildContext context) {
    if (_person case final person?) {
      return PersonPage(
        person: person,
        session: widget.session,
        httpClient: widget.httpClient,
        isCurrent: () => _current,
        onAuthenticationFailure: widget.onAuthenticationFailure,
        onSignInAgain: widget.onSignInAgain,
        onChanged: (_) => widget.onChanged?.call(),
        onGone: (_) => widget.onChanged?.call(),
        copies: widget.copies,
        fromPeople: false,
      );
    }
    return StubeTranslated(child: Builder(builder: _waiting));
  }

  Widget _waiting(BuildContext context) {
    final says = PeopleWords.of(context);
    return Scaffold(
      appBar: StubePageBar(
        title: says.title,
        backLabel: says.backToPhotos,
        autofocusBack: true,
        onBack: () => Navigator.pop(context),
      ),
      body: switch (_problem) {
        null => Center(child: StubeLoading(label: says.loading)),
        // The server answers alike for nobody and for somebody this account may not see.
        StubeProblem(status: 403 || 404) => StubeEmptyState(
          icon: 'user',
          title: says.nameGone,
        ),
        final StubeProblem problem => StubeScrollWhenTall(
          child: StubeProblemView(
            problem: problem,
            unanswered: says.failed,
            onRetry: _load,
          ),
        ),
        _ => StubeEmptyState(
          icon: 'error',
          title: says.failed,
          action: OutlinedButton(onPressed: _load, child: Text(says.tryAgain)),
        ),
      },
    );
  }
}
