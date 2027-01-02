part of 'tables.dart';

const _publishIcons = [
  'grid',
  'folder',
  'list',
  'archive',
  'file-text',
  'check',
];

bool _unansweredProblem(StubeProblem problem) =>
    const {408, 409, 425, 429}.contains(problem.status) ||
    (problem.status >= 500 && problem.status != 507);

/// An entry behind "More actions", which shows words only.
StubeBarAction _menuEntry(String label, VoidCallback? onPressed) =>
    StubeBarAction(
      label: label,
      icon: const SizedBox.shrink(),
      onPressed: onPressed,
      menuOnly: true,
    );

/// A dialog's title. With large text it gets smaller rather than breaking a word, so that a name
/// keeps its quotes.
class _DialogTitle extends StatelessWidget {
  const _DialogTitle(this.text);

  final String text;

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final scaler = MediaQuery.textScalerOf(context);
    final painter = TextPainter(
      text: TextSpan(
        text: text.replaceAll(' ', '\n'),
        style: DefaultTextStyle.of(context).style,
      ),
      textDirection: Directionality.of(context),
      textScaler: scaler,
    )..layout();
    final longest = painter.width;
    painter.dispose();
    // What the dialog leaves clear outside and inside: 40 and 24 on each side.
    final room =
        MediaQuery.sizeOf(context).width - 2 * (tokens.space10 + tokens.space6);
    return Text(
      text,
      textScaler: longest <= room
          ? scaler
          // Never smaller than at the normal text size.
          : TextScaler.linear(max(1, scaler.scale(1) * room / longest)),
    );
  }
}

/// Matches the shared 32rem dialog width, using spacing tokens.
BoxConstraints _dialogConstraints(StubeTokens tokens) =>
    BoxConstraints(maxWidth: tokens.space16 * 8);

bool _hasControlCharacters(String value) {
  for (final rune in value.runes) {
    if (rune < 0x20 || (rune >= 0x7f && rune <= 0x9f)) return true;
  }
  return false;
}

enum _PublicationKind { unknown, failed, ready }

class _PublicationState {
  const _PublicationState._(this.kind, this.app, {this.stale = false});
  const _PublicationState.unknown() : this._(_PublicationKind.unknown, null);
  const _PublicationState.failed() : this._(_PublicationKind.failed, null);
  const _PublicationState.ready(HouseholdApp? app)
    : this._(_PublicationKind.ready, app);

  /// What was read before a refused sign-in. Nothing is changed on it.
  const _PublicationState.stale(HouseholdApp? app)
    : this._(_PublicationKind.ready, app, stale: true);

  final _PublicationKind kind;
  final HouseholdApp? app;
  final bool stale;
}

class _PublishAttempt {
  const _PublishAttempt({
    required this.started,
    required this.key,
    required this.body,
  });

  final DateTime started;
  final String key;
  final NewHouseholdApp body;
}

class _RemoveAttempt {
  const _RemoveAttempt({
    required this.appId,
    required this.started,
    required this.key,
  });

  final String appId;
  final DateTime started;
  final String key;
}

extension _TablesPublicationCopy on _TablesCopy {
  String get publishAsApp => german ? 'Als App anbieten' : 'Publish as app';
  String get publish => german ? 'Anbieten' : 'Publish';
  String get removeApp => german ? 'App entfernen' : 'Remove app';
  String removeTitle(String name) =>
      german ? 'App „$name“ entfernen?' : 'Remove app “$name”?';
  String get appName => german ? 'Name der App' : 'App name';
  String get icon => german ? 'Symbol' : 'Icon';
  String get checkingPublishedApps => german
      ? 'Es wird nachgesehen, ob es eine App gibt'
      : 'Checking published apps';
  String get checkPublishedAppsAgain =>
      german ? 'Noch einmal nach der App sehen' : 'Check published apps again';
  String get publishDescription => german
      ? 'Alle, die diese Tabelle schon sehen, finden die App bei ihren Apps. Wird die App später entfernt, bleibt die Tabelle geteilt, wie sie ist.'
      : 'Everyone who can already see this table will find the app in their '
            'launcher. Removing the app later keeps this table and its sharing '
            'unchanged.';
  String get removeDescription => german
      ? 'Die App verschwindet bei allen, und ihr Link führt nirgendwo mehr hin. Die Tabelle bleibt geteilt, wie sie ist.'
      : 'The app disappears from launchers and its link stops working. The '
            'table, its rows and its sharing stay unchanged.';
  String get enterAppName => german
      ? _you('Gib der App einen Namen.', 'Geben Sie der App einen Namen.')
      : 'Enter an app name.';
  String get appNameTooLong => german
      ? 'Der Name darf höchstens 80 Zeichen haben.'
      : 'Keep the app name to 80 characters or fewer.';
  String get appNameInvalid => german
      ? 'Der Name enthält Zeichen, die nicht erlaubt sind.'
      : 'The app name contains characters that cannot be used.';
  String get unansweredPublish => german
      ? _you(
          'Es ist nicht sicher, ob die App jetzt angeboten wird. Versuche es noch einmal: Sie wird nur einmal angelegt.',
          'Es ist nicht sicher, ob die App jetzt angeboten wird. Versuchen Sie es noch einmal: Sie wird nur einmal angelegt.',
        )
      : 'Could not confirm the app was published. Try again: it is made only '
            'once.';
  String get unansweredRemove => german
      ? _you(
          'Es ist nicht sicher, ob die App entfernt wurde. Versuche es noch einmal: Sie wird nur einmal entfernt.',
          'Es ist nicht sicher, ob die App entfernt wurde. Versuchen Sie es noch einmal: Sie wird nur einmal entfernt.',
        )
      : 'Could not confirm the removal. Try again. It is removed only once.';
  String get tooOldPublish => german
      ? _you(
          'Dieser Versuch ist zu lange her, um ihn zu wiederholen. Sieh erst bei den Apps nach, bevor du es noch einmal versuchst.',
          'Dieser Versuch ist zu lange her, um ihn zu wiederholen. Sehen Sie erst bei den Apps nach, bevor Sie es noch einmal versuchen.',
        )
      : 'This publish is too old to repeat. Check the apps before trying again.';
  String get tooOldRemove => german
      ? _you(
          'Dieser Versuch ist zu lange her, um ihn zu wiederholen. Sieh erst bei den Apps nach, bevor du es noch einmal versuchst.',
          'Dieser Versuch ist zu lange her, um ihn zu wiederholen. Sehen Sie erst bei den Apps nach, bevor Sie es noch einmal versuchen.',
        )
      : 'This removal is too old to repeat. Check the published apps before '
            'trying again.';
  String publishIconName(String value) => switch (value) {
    'folder' => german ? 'Ordner' : 'Folder',
    'list' => german ? 'Liste' : 'List',
    'archive' => german ? 'Archiv' : 'Archive',
    'file-text' => german ? 'Dokument' : 'Document',
    'check' => german ? 'Haken' : 'Check',
    _ => german ? 'Raster' : 'Grid',
  };
}

Future<_PublicationState?> _readPublication(
  TablesApi api,
  String tableId, {
  required bool Function() live,
}) async {
  final listing = await api.listTableApps();
  if (!live()) return null;
  var malformed = false;
  for (final entry in listing.items) {
    if (!live()) return null;
    if (!_isAppId(entry.id)) {
      malformed = true;
      continue;
    }
    final app = await api.getTableApp(id: _localAppId(entry.id));
    if (!live()) return null;
    if (!_isAppId(app.id) || app.id != entry.id || !_isTableUuid(app.tableId)) {
      return const _PublicationState.failed();
    }
    if (_localId(app.tableId).toLowerCase() == tableId.toLowerCase()) {
      return _PublicationState.ready(app);
    }
  }
  if (!live()) return null;
  return malformed
      ? const _PublicationState.failed()
      : const _PublicationState.ready(null);
}

extension _TablesPublicationFlow on _TablesState {
  Future<void> _loadPublication(String tableId) async {
    final run = ++_publicationRun;
    bool live() =>
        _alive() &&
        run == _publicationRun &&
        _routeAppId == null &&
        _routeTableId == tableId &&
        _table?.id == tableId &&
        _table?.role == TableRole.owner;
    if (!live()) return;
    if (_publication.kind != _PublicationKind.ready) {
      _updateTables(() => _publication = const _PublicationState.unknown());
    }
    try {
      final state = await _readPublication(_api, tableId, live: live);
      if (state == null) return;
      _updateTables(() => _publication = state);
    } on Object catch (error) {
      if (!live()) return;
      final kept =
          error is StubeProblem &&
          error.status == 401 &&
          _publication.kind == _PublicationKind.ready;
      _updateTables(
        () => _publication = kept
            ? _PublicationState.stale(_publication.app)
            : const _PublicationState.failed(),
      );
    }
  }

  void _publicationPublished(HouseholdApp app) {
    if (!_alive()) return;
    _publicationRun++;
    _updateTables(() => _publication = _PublicationState.ready(app));
  }

  void _publicationUnpublished(HouseholdApp app) {
    if (!_alive()) return;
    _publicationRun++;
    final wasAppRoute = _routeAppId != null && _routeTableId != null;
    if (wasAppRoute) _tableRun++;
    _updateTables(() {
      if (wasAppRoute) {
        _routeAppId = null;
        _routeKind = _RouteKind.table;
      }
      _publication = const _PublicationState.ready(null);
    });
  }

  /// [builder] with what an owner can do about the table's app.
  Widget _publicationControls(
    _TablesCopy copy,
    HouseholdTable table,
    Widget Function(StubeBarAction app) builder,
  ) => _PublicationControls(
    key: ValueKey('publication-${_localId(table.id)}'),
    client: widget.ctx.api,
    copy: copy,
    table: table,
    publication: _publication,
    isCurrent: () =>
        _alive() &&
        _problem == null &&
        _routeTableId != null &&
        _table?.id == table.id &&
        _table?.role == TableRole.owner,
    onRetry: () {
      final id = _routeTableId;
      if (id != null) unawaited(_loadPublication(id));
    },
    onPublished: _publicationPublished,
    onUnpublished: _publicationUnpublished,
    onLost: _lose,
    builder: builder,
  );
}

class _PublicationControls extends StatefulWidget {
  const _PublicationControls({
    required this.client,
    required this.copy,
    required this.table,
    required this.publication,
    required this.isCurrent,
    required this.onRetry,
    required this.onPublished,
    required this.onUnpublished,
    required this.onLost,
    required this.builder,
    super.key,
  });

  final StubeClient client;
  final _TablesCopy copy;
  final HouseholdTable table;
  final _PublicationState publication;
  final bool Function() isCurrent;
  final VoidCallback onRetry;
  final ValueChanged<HouseholdApp> onPublished;
  final ValueChanged<HouseholdApp> onUnpublished;
  final ValueChanged<StubeProblem> onLost;
  final Widget Function(StubeBarAction app) builder;

  @override
  State<_PublicationControls> createState() => _PublicationControlsState();
}

class _PublicationControlsState extends State<_PublicationControls> {
  Route<Object?>? _dialogRoute;
  NavigatorState? _dialogNavigator;
  _RemoveAttempt? _pendingRemove;

  @override
  void didUpdateWidget(_PublicationControls oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.table.id != widget.table.id) {
      _pendingRemove = null;
    }
    final appId = widget.publication.app?.id;
    if (_pendingRemove != null && _pendingRemove!.appId != appId) {
      _pendingRemove = null;
    }
  }

  @override
  void dispose() {
    final route = _dialogRoute;
    final navigator = _dialogNavigator;
    _dialogRoute = null;
    _dialogNavigator = null;
    if (route != null && route.isActive && navigator != null) {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (navigator.mounted && route.isActive) {
          navigator.removeRoute(route);
        }
      });
    }
    super.dispose();
  }

  Future<T?> _showDialog<T>({required WidgetBuilder builder}) async {
    final navigator = Navigator.of(context, rootNavigator: true);
    final route = DialogRoute<T>(
      context: context,
      builder: (_) => StubeTranslated(child: Builder(builder: builder)),
      barrierDismissible: false,
    );
    _dialogRoute = route;
    _dialogNavigator = navigator;
    try {
      return await navigator.push<T>(route);
    } finally {
      if (identical(_dialogRoute, route)) {
        _dialogRoute = null;
        _dialogNavigator = null;
      }
    }
  }

  Future<void> _openPublish() async {
    final app = await _showDialog<HouseholdApp>(
      builder: (_) => _PublishDialog(
        client: widget.client,
        copy: widget.copy,
        table: widget.table,
        isCurrent: widget.isCurrent,
        onLost: widget.onLost,
      ),
    );
    if (!mounted || app == null || !widget.isCurrent()) return;
    widget.onPublished(app);
  }

  Future<void> _openRemove() async {
    final app = widget.publication.app;
    if (app == null) return;
    final result = await _showDialog<HouseholdApp>(
      builder: (_) => _RemoveAppDialog(
        client: widget.client,
        copy: widget.copy,
        app: app,
        pending: _pendingRemove?.appId == app.id ? _pendingRemove : null,
        onPendingChanged: (pending) => _pendingRemove = pending,
        isCurrent: widget.isCurrent,
        onLost: widget.onLost,
      ),
    );
    if (!mounted || result == null) return;
    if (_pendingRemove?.appId == result.id) _pendingRemove = null;
    if (!widget.isCurrent()) return;
    widget.onUnpublished(result);
  }

  @override
  Widget build(BuildContext context) {
    final copy = widget.copy;
    final (label, VoidCallback? run) = switch (widget.publication.kind) {
      _PublicationKind.unknown => (copy.checkingPublishedApps, null),
      _PublicationKind.failed => (copy.checkPublishedAppsAgain, widget.onRetry),
      _PublicationKind.ready when widget.publication.app == null => (
        copy.publishAsApp,
        widget.publication.stale ? null : () => unawaited(_openPublish()),
      ),
      _PublicationKind.ready => (
        copy.removeApp,
        widget.publication.stale ? null : () => unawaited(_openRemove()),
      ),
    };
    return widget.builder(_menuEntry(label, run));
  }
}

class _PublishDialog extends StatefulWidget {
  const _PublishDialog({
    required this.client,
    required this.copy,
    required this.table,
    required this.isCurrent,
    required this.onLost,
  });

  final StubeClient client;
  final _TablesCopy copy;
  final HouseholdTable table;
  final bool Function() isCurrent;
  final ValueChanged<StubeProblem> onLost;

  @override
  State<_PublishDialog> createState() => _PublishDialogState();
}

class _PublishDialogState extends State<_PublishDialog> {
  late final TextEditingController _name = TextEditingController(
    text: widget.table.title,
  );
  String _icon = 'grid';
  bool _busy = false;
  _PublishAttempt? _pending;
  String? _failed;

  /// What is wrong with the typed name.
  String? _nameError;
  StubeProblem? _refused;

  @override
  void dispose() {
    _name.dispose();
    super.dispose();
  }

  Future<void> _publish() async {
    if (_busy) return;
    final copy = widget.copy;
    final existing = _pending;
    if (existing != null &&
        DateTime.now().difference(existing.started) >
            const Duration(hours: 23)) {
      setState(() {
        _pending = null;
        _failed = copy.tooOldPublish;
      });
      return;
    }
    var request = existing;
    if (request == null) {
      final name = _name.text.trim();
      final wrong = name.isEmpty
          ? copy.enterAppName
          : name.runes.length > 80
          ? copy.appNameTooLong
          : _hasControlCharacters(name)
          ? copy.appNameInvalid
          : null;
      if (wrong != null) {
        setState(() {
          _nameError = wrong;
          _failed = null;
        });
        return;
      }
      request = _PublishAttempt(
        started: DateTime.now(),
        key: newIdempotencyKey(),
        body: NewHouseholdApp(
          tableId: _localId(widget.table.id),
          name: name,
          icon: _icon,
        ),
      );
    }
    setState(() {
      _busy = true;
      _failed = null;
      _nameError = null;
      _refused = null;
      _pending = request;
    });
    try {
      final app = await TablesApi(
        widget.client.forMutation(request.key, retryConflict: false),
      ).publishTableApp(body: request.body);
      if (!mounted || !widget.isCurrent()) return;
      if (!_isAppId(app.id) ||
          !_isTableUuid(app.tableId) ||
          _localId(app.tableId) != _localId(widget.table.id)) {
        setState(() => _failed = copy.unansweredPublish);
        return;
      }
      setState(() {
        _busy = false;
        _pending = null;
      });
      Navigator.of(context).pop(app);
    } on StubeProblem catch (e) {
      if (!mounted || !widget.isCurrent()) return;
      if (_isDenied(e)) {
        setState(() {
          _busy = false;
          _pending = null;
        });
        widget.onLost(e);
        return;
      }
      if (e.status == 409) {
        await _reconcileConflict(copy, request);
        return;
      }
      if (_unansweredProblem(e)) {
        setState(() => _failed = copy.unansweredPublish);
      } else {
        setState(() {
          _pending = null;
          _refused = e;
          _failed = _problemText(copy, e);
        });
      }
    } on Object {
      if (!mounted || !widget.isCurrent()) return;
      setState(() => _failed = copy.unansweredPublish);
    } finally {
      if (mounted && _busy) setState(() => _busy = false);
    }
  }

  Future<void> _reconcileConflict(
    _TablesCopy copy,
    _PublishAttempt request,
  ) async {
    bool live() => mounted && widget.isCurrent();
    _PublicationState? state;
    try {
      final result = await _readPublication(
        TablesApi(widget.client),
        _localId(widget.table.id),
        live: live,
      );
      if (result == null || !live()) return;
      state = result;
    } on StubeProblem catch (e) {
      if (!live()) return;
      if (_isDenied(e)) {
        setState(() {
          _busy = false;
          _pending = null;
        });
        widget.onLost(e);
        return;
      }
      setState(() => _failed = copy.unansweredPublish);
      return;
    } on Object {
      if (!live()) return;
      setState(() => _failed = copy.unansweredPublish);
      return;
    }
    final app = state.kind == _PublicationKind.ready ? state.app : null;
    if (app == null) {
      setState(() {
        _pending = request;
        _failed = copy.unansweredPublish;
      });
      return;
    }
    setState(() {
      _busy = false;
      _pending = null;
    });
    Navigator.of(context).pop(app);
  }

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final copy = widget.copy;
    final locked = _busy || _pending != null;
    final fieldError = _nameError ?? _fieldErrorText(copy, _refused, 'name');
    return PopScope(
      canPop: !_busy,
      child: AlertDialog(
        scrollable: true,
        constraints: _dialogConstraints(tokens),
        title: Text(copy.publishAsApp),
        content: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Text(copy.publishDescription),
            SizedBox(height: tokens.space3),
            TextField(
              controller: _name,
              enabled: !locked,
              autofocus: true,
              decoration: InputDecoration(
                labelText: copy.appName,
                errorText: fieldError,
                errorMaxLines: 4,
              ),
              onChanged: (_) => setState(() {
                _nameError = null;
                _refused = null;
              }),
              onSubmitted: (_) {
                if (!_busy) unawaited(_publish());
              },
            ),
            SizedBox(height: tokens.space3),
            Text(copy.icon, style: Theme.of(context).textTheme.labelLarge),
            SizedBox(height: tokens.space2),
            Wrap(
              spacing: tokens.space2,
              runSpacing: tokens.space2,
              children: [
                for (final icon in _publishIcons)
                  ChoiceChip(
                    avatar: StubeIcon(icon),
                    label: ChipLabel(copy.publishIconName(icon)),
                    selected: _icon == icon,
                    onSelected: locked
                        ? null
                        : (_) => setState(() => _icon = icon),
                  ),
              ],
            ),
            if (_failed != null) ...[
              SizedBox(height: tokens.space3),
              Semantics(
                liveRegion: true,
                child: StubeMessageBlock.error(message: _failed!),
              ),
            ],
          ],
        ),
        actions: [
          TextButton(
            onPressed: _busy ? null : () => Navigator.of(context).pop(),
            style: touchTarget(),
            child: Text(copy.cancel),
          ),
          FilledButton(
            onPressed: _busy ? null : () => unawaited(_publish()),
            style: touchTarget(),
            child: Text(
              _pending != null && !_busy ? copy.tryAgain : copy.publish,
            ),
          ),
        ],
      ),
    );
  }
}

class _RemoveAppDialog extends StatefulWidget {
  const _RemoveAppDialog({
    required this.client,
    required this.copy,
    required this.app,
    required this.pending,
    required this.onPendingChanged,
    required this.isCurrent,
    required this.onLost,
  });

  final StubeClient client;
  final _TablesCopy copy;
  final HouseholdApp app;
  final _RemoveAttempt? pending;
  final ValueChanged<_RemoveAttempt?> onPendingChanged;
  final bool Function() isCurrent;
  final ValueChanged<StubeProblem> onLost;

  @override
  State<_RemoveAppDialog> createState() => _RemoveAppDialogState();
}

class _RemoveAppDialogState extends State<_RemoveAppDialog> {
  late _RemoveAttempt? _pending = widget.pending;
  bool _busy = false;
  String? _failed;

  Future<void> _confirm() async {
    if (_busy) return;
    final copy = widget.copy;
    var pending = _pending;
    if (pending != null && pending.appId != widget.app.id) pending = null;
    if (pending != null &&
        DateTime.now().difference(pending.started) >
            const Duration(hours: 23)) {
      _pending = null;
      widget.onPendingChanged(null);
      setState(() => _failed = copy.tooOldRemove);
      return;
    }
    final request =
        pending ??
        _RemoveAttempt(
          appId: widget.app.id,
          started: DateTime.now(),
          key: newIdempotencyKey(),
        );
    _pending = request;
    widget.onPendingChanged(request);
    setState(() {
      _busy = true;
      _failed = null;
    });
    try {
      final removed = await TablesApi(
        widget.client.forMutation(request.key, retryConflict: false),
      ).unpublishTableApp(id: _localAppId(request.appId));
      if (!mounted || !widget.isCurrent()) return;
      if (removed.id != request.appId) {
        setState(() => _failed = copy.unansweredRemove);
        return;
      }
      _pending = null;
      widget.onPendingChanged(null);
      setState(() => _busy = false);
      Navigator.of(context).pop(removed);
    } on StubeProblem catch (e) {
      if (!mounted || !widget.isCurrent()) return;
      if (_isDenied(e)) {
        _pending = null;
        widget.onPendingChanged(null);
        setState(() => _busy = false);
        widget.onLost(e);
        return;
      }
      if (_unansweredProblem(e)) {
        setState(() => _failed = copy.unansweredRemove);
      } else {
        _pending = null;
        widget.onPendingChanged(null);
        setState(() => _failed = _problemText(copy, e));
      }
    } on Object {
      if (!mounted || !widget.isCurrent()) return;
      setState(() => _failed = copy.unansweredRemove);
    } finally {
      if (mounted && _busy) setState(() => _busy = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final copy = widget.copy;
    return PopScope(
      canPop: !_busy,
      child: AlertDialog(
        scrollable: true,
        constraints: _dialogConstraints(tokens),
        title: _DialogTitle(copy.removeTitle(widget.app.name)),
        content: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Text(copy.removeDescription),
            if (_failed != null) ...[
              SizedBox(height: tokens.space3),
              Semantics(
                liveRegion: true,
                child: StubeMessageBlock.error(message: _failed!),
              ),
            ],
          ],
        ),
        actions: [
          TextButton(
            onPressed: _busy ? null : () => Navigator.of(context).pop(),
            style: touchTarget(),
            autofocus: true,
            child: Text(copy.cancel),
          ),
          FilledButton(
            onPressed: _busy ? null : () => unawaited(_confirm()),
            style: touchTarget(),
            child: Text(
              _pending != null && !_busy ? copy.tryAgain : copy.removeApp,
            ),
          ),
        ],
      ),
    );
  }
}
