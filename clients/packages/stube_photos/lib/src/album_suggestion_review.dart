import 'dart:async';

import 'package:http/http.dart' as http;
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'album_page.dart';
import 'texts/album_page_words.dart';
import 'texts/album_words.dart';

/// A single, member-initiated review in Hub's existing Albums route.
class AlbumSuggestionReview extends StatefulWidget {
  /// Reads a suggestion only while this review is active.
  const AlbumSuggestionReview({
    required this.session,
    required this.httpClient,
    required this.active,
    required this.cancel,
    required this.open,
    super.key,
  });

  /// The account that requested the review.
  final AccountSession session;

  /// Shared transport for authenticated Photos requests.
  final http.Client httpClient;

  /// Whether the same account still owns the screen.
  final bool Function(AccountSession) active;

  /// Returns to Albums without opening the suggestion.
  final VoidCallback cancel;

  /// Opens the authorized album after confirmation.
  final ValueChanged<PhotosAlbumSummary> open;

  @override
  State<AlbumSuggestionReview> createState() => _AlbumSuggestionReviewState();
}

class _AlbumSuggestionReviewState extends State<AlbumSuggestionReview> {
  late final _session = widget.session;
  late final _household = _session.tokens.household;
  ({String album, DateTime expiresAt})? _choice;
  String? _title;
  bool _busy = false;
  bool _ended = false;
  Timer? _timer;

  bool get _current =>
      mounted &&
      !_ended &&
      identical(widget.session, _session) &&
      _household != null &&
      _session.tokens.household == _household &&
      widget.active(_session);

  @override
  void initState() {
    super.initState();
    unawaited(_read());
  }

  @override
  void dispose() {
    _timer?.cancel();
    super.dispose();
  }

  void _finish() {
    _timer?.cancel();
    _ended = true;
    widget.cancel();
  }

  void _unavailable() {
    if (!mounted || _ended) return;
    _timer?.cancel();
    setState(() {
      _ended = true;
      _choice = null;
      _title = null;
    });
  }

  Future<void> _read() async {
    if (!_current || _busy) return;
    final previous = _choice;
    setState(() => _busy = true);
    final client = OwnerAlbumContentsClient(
      session: _session,
      httpClient: widget.httpClient,
      isCurrent: () => _current,
      onAuthenticationFailure: (_) async {},
      endSessionOnAuthenticationFailure: false,
    );
    try {
      final next = await client.albumSuggestion();
      if (!_current ||
          !next.expiresAt.isAfter(DateTime.now()) ||
          (previous != null && previous != next)) {
        return _unavailable();
      }
      _timer ??= Timer(next.expiresAt.difference(DateTime.now()), _unavailable);
      final album = await client.albumForOpening(next.album);
      if (!_current || !next.expiresAt.isAfter(DateTime.now())) {
        return _unavailable();
      }
      if (previous != null) {
        _timer?.cancel();
        _ended = true;
        widget.open(album);
        return;
      }
      setState(() {
        _choice = next;
        _title = album.title;
        _busy = false;
      });
    } on Object {
      _unavailable();
    }
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final tokens = theme.extension<StubeTokens>()!;
    final says = AlbumPageWords.of(context);
    final list = AlbumWords.of(context);
    return AlbumPage(
      fills: true,
      bar: StubePageBar(
        title: says.review,
        backLabel: list.backToAlbums,
        onBack: _finish,
        autofocusBack: true,
      ),
      children: [
        Padding(
          padding: AlbumPage.inset(context),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            spacing: tokens.space3,
            children: [
              if (_ended || !_current)
                Semantics(liveRegion: true, child: Text(says.noSuggestion))
              else if (_choice case final choice?) ...[
                Text(_title!, style: theme.textTheme.titleLarge),
                Text('${says.albumId}\n${choice.album}'),
                AddressText(
                  '${says.server}\n${shownAddress(_session.server.origin)}',
                ),
                Text(
                  '${says.account}\n${_session.record.name ?? _session.record.email ?? _session.record.accountId}',
                ),
                if (_session.record.name != null ||
                    _session.record.email != null)
                  Text(_session.record.accountId),
                Text('${says.household}\n$_household'),
                FilledButton(
                  onPressed: _busy ? null : _read,
                  child: Text(says.openAlbum),
                ),
              ] else
                StubeLoading(label: says.checkingSuggestion),
              TextButton(onPressed: _finish, child: Text(list.cancel)),
            ],
          ),
        ),
      ],
    );
  }
}
