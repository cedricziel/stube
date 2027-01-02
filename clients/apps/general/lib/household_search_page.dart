import 'dart:async';

import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'texts/hub_texts.dart';

/// One query across the viewers hosted by this household.
class HouseholdSearchPage extends StatefulWidget {
  /// Creates the search view for one signed-in household.
  const HouseholdSearchPage({
    required this.initialQuery,
    required this.search,
    required this.source,
    required this.open,
    required this.remember,
    required this.mayKeep,
    super.key,
  });

  /// The last submission, reloaded on entry.
  final String initialQuery;

  /// Loads a page while this request remains current.
  final Future<SearchResponse> Function(String, String?, bool Function())
  search;

  /// The row's label, starting with the local viewer's name, and its icon, or
  /// null for objects Hub cannot open. The context gives the language of this page.
  final ({String title, String label, String icon})? Function(
    SearchItem,
    BuildContext,
  )
  source;

  /// Opens a verified object and closes this page on success.
  final Future<bool> Function(SearchItem, bool Function()) open;

  /// Saves only the submitted words until the household changes.
  final ValueChanged<String> remember;

  /// Whether the sign-in has not ended and the household is still the searched one.
  final bool Function() mayKeep;

  @override
  State<HouseholdSearchPage> createState() => _HouseholdSearchPageState();
}

class _HouseholdSearchPageState extends State<HouseholdSearchPage>
    with WidgetsBindingObserver {
  late final _field = TextEditingController(text: widget.initialQuery);
  int _run = 0;
  bool _busy = false;
  bool _opening = false;
  StubeProblem? _problem;
  late String _submitted = widget.initialQuery;
  bool _visible = false;
  bool _foreground = true;
  SearchResponse? _page;

  /// The last page read and its words, which a refused search for the same words shows again.
  ({String words, SearchResponse page})? _held;

  /// Whether [_page] is that older page.
  bool _stale = false;

  /// The page the refused search asked for.
  String? _refusedCursor;

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final visible = ModalRoute.isCurrentOf(context) == true;
    if (visible == _visible) return;
    _visible = visible;
    _refreshVisibility();
  }

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    _field.dispose();
    super.dispose();
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    _foreground = state == AppLifecycleState.resumed;
    _refreshVisibility();
  }

  void _refreshVisibility() {
    if (_submitted.isEmpty) return;
    if (_visible && _foreground) {
      unawaited(_search());
    } else {
      setState(_reset);
    }
  }

  void _reset() {
    _run++;
    _busy = _opening = false;
    _problem = null;
    _page = null;
    _stale = false;
  }

  Future<void> _search([String? cursor]) async {
    _submitted = _field.text.trim();
    widget.remember(_submitted);
    setState(() {
      _reset();
      if (_held?.words != _submitted) _held = null;
      _busy = _submitted.isNotEmpty;
    });
    if (!_busy) return;
    final run = _run;
    bool current() =>
        mounted && run == _run && ModalRoute.of(context)!.isCurrent;
    try {
      final page = await widget.search(_submitted, cursor, current);
      if (current()) {
        _held = (words: _submitted, page: page);
        setState(() => _page = page);
      }
    } on Object catch (error) {
      if (current()) {
        final problem = error is StubeProblem
            ? error
            : const StubeProblem(
                type: 'urn:stube:problem:unavailable',
                status: 503,
                title: "Couldn't search this household",
              );
        setState(() {
          if (_held case final held?
              when problem.status == 401 && widget.mayKeep()) {
            _page = held.page;
            _stale = true;
            _refusedCursor = cursor;
          } else {
            _held = null;
            _problem = problem;
          }
        });
      }
    } finally {
      if (current()) setState(() => _busy = false);
    }
  }

  Future<void> _open(SearchItem item) async {
    if (_opening) return;
    final run = ++_run;
    bool current() =>
        mounted && run == _run && ModalRoute.of(context)!.isCurrent;
    setState(() => _opening = true);
    if (!await widget.open(item, current) && current()) {
      ScaffoldMessenger.of(context).showSnackBar(
        SnackBar(content: Text(HubTexts.of(context).resultNotOpened)),
      );
      await _search();
    }
  }

  @override
  Widget build(BuildContext context) =>
      StubeTranslated(child: Builder(builder: _results));

  Widget _results(BuildContext context) {
    final says = HubTexts.of(context);
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final rows = [
      for (final item in _page?.items ?? const <SearchItem>[])
        if (widget.source(item, context) case final source?)
          StubeValueTile(
            title: source.title,
            value: source.label,
            icon: source.icon,
            onTap: _opening ? null : () => unawaited(_open(item)),
          ),
    ];
    return Scaffold(
      appBar: StubeAppBar(title: says.searchHousehold),
      body: SafeArea(
        child: StubeReadableList(
          padding: EdgeInsets.all(tokens.space4),
          children: [
            TextField(
              controller: _field,
              readOnly: _opening,
              autofocus: widget.initialQuery.isEmpty,
              textInputAction: TextInputAction.search,
              onChanged: (_) {
                widget.remember('');
                _submitted = '';
                _held = null;
                setState(_reset);
              },
              onSubmitted: (_) => unawaited(_search()),
              decoration: InputDecoration(
                labelText: says.searchWords,
                border: const UnderlineInputBorder(),
                suffixIcon: IconButton(
                  tooltip: says.startSearch,
                  icon: const StubeIcon('search'),
                  onPressed: _opening || _busy
                      ? null
                      : () => unawaited(_search()),
                ),
              ),
            ),
            SizedBox(height: tokens.space3),
            if (_busy || _opening) StubeLoading(label: says.loading),
            if (_problem case final problem?)
              StubeProblemView(
                problem: problem,
                unanswered: says.notSearched,
                onRetry: _search,
              ),
            if (_stale)
              StubeStaleNotice(
                onRetry: () => unawaited(_search(_refusedCursor)),
              ),
            ...rows,
            if (rows.length < (_page?.items.length ?? 0))
              StubeMessageBlock.info(message: says.someResultsElsewhere),
            // An older page gets no further one until it has been read again.
            if (_stale ? null : _page?.nextCursor case final cursor?)
              TextButton(
                onPressed: _opening ? null : () => unawaited(_search(cursor)),
                child: Text(says.nextResults),
              )
            else if (_page?.items.isEmpty ?? false)
              StubeEmptyState(icon: 'search', title: says.noMatches),
          ],
        ),
      ),
    );
  }
}
