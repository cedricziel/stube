import 'dart:async';

import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'texts/devices_texts.dart';
import 'texts/hub_texts.dart';

/// Review this account's sign-ins and end one other session.
class SessionsPage extends StatefulWidget {
  /// Creates the page for a single account.
  const SessionsPage({required this.client, super.key});

  /// Bound to this page's signed-in account.
  final MySessionsClient client;

  @override
  State<SessionsPage> createState() => _SessionsPageState();
}

class _SessionsPageState extends State<SessionsPage> {
  List<DeviceSession> _sessions = [];
  DeviceSession? _selected;
  String? _error;
  bool _busy = false;
  // Kept from an earlier read, because the latest one has not worked.
  bool _stale = false;
  // A sign-out got no clear answer.
  bool _unconfirmed = false;

  DevicesTexts get _says => HubTexts.of(context).devices;

  @override
  void initState() {
    super.initState();
    unawaited(_reload());
  }

  Future<void> _reload({DeviceSession? end}) async {
    if (_busy) return;
    setState(() {
      _busy = true;
      _selected = null;
      _error = null;
      _unconfirmed = false;
    });
    var ending = end != null;
    try {
      if (end != null) {
        await _end(end);
        ending = false;
        _sessions = [..._sessions.where((session) => session != end)];
      }
      if (!mounted) return;
      _sessions = await widget.client.list();
      _stale = false;
    } on Object catch (error) {
      if (!mounted) return;
      final status = error is StubeProblem ? error.status : null;
      if (_sessions.isNotEmpty && status != 403 && status != 404) {
        _stale = true;
        _unconfirmed = ending;
        return;
      }
      _sessions = [];
      _stale = false;
      _error = status == 403 ? _says.sessionsDenied : _says.sessionsNotLoaded;
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  Future<void> _end(DeviceSession session) async {
    try {
      await widget.client.end(session);
    } on StubeProblem catch (problem) {
      // Already over.
      if (problem.status != 404) rethrow;
    }
  }

  String _date(DateTime instant) {
    final local = instant.toLocal();
    final dates = MaterialLocalizations.of(context);
    return _says.moment(
      dates.formatShortDate(local),
      dates.formatTimeOfDay(TimeOfDay.fromDateTime(local)),
    );
  }

  String _target(DeviceSession session) =>
      _says.signOutOf(session.client, _date(session.createdAt));

  @override
  Widget build(BuildContext context) => Scaffold(
    appBar: StubeAppBar(title: _says.sessions),
    body: _busy && _sessions.isEmpty
        ? StubeLoading(label: _says.checkingSessions)
        : StubeActionPage(
            body: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                if (_busy)
                  StubeLoading(label: _says.checkingSessions)
                else if (_stale)
                  StubeStaleNotice(
                    message: _unconfirmed ? _says.sessionsNotLoaded : null,
                    onRetry: () => unawaited(_reload()),
                  ),
                if (_error case final message?)
                  StubeMessageBlock.error(message: message)
                else if (_sessions.isEmpty)
                  Text(_says.noSessions)
                else
                  for (final session in _sessions) ...[
                    StubeValueTile(
                      title: session.client,
                      value: [
                        if (session.current) _says.thisDevice,
                        ?session.household,
                        ?session.ip,
                        _says.signedIn(_date(session.createdAt)),
                        if (session.lastUsedAt case final last?)
                          _says.lastUsed(_date(last)),
                      ].join(' · '),
                    ),
                    if (session == _selected) ...[
                      Text(
                        _says.signOutQuestion(
                          session.client,
                          _date(session.createdAt),
                        ),
                        style: Theme.of(context).textTheme.bodyStrong,
                      ),
                      TextButton(
                        onPressed: () => setState(() => _selected = null),
                        style: touchTarget(),
                        child: Text(_says.cancel),
                      ),
                      FilledButton(
                        onPressed: () => unawaited(_reload(end: session)),
                        style: touchTarget(),
                        child: Text(
                          _says.confirmSignOut(),
                          semanticsLabel: _says.confirmSignOut(
                            _target(session),
                          ),
                        ),
                      ),
                    ] else if (!session.current)
                      TextButton(
                        onPressed: _busy || _stale
                            ? null
                            : () => setState(() => _selected = session),
                        style: touchTarget(),
                        child: Text(
                          _says.signOut,
                          semanticsLabel: _target(session),
                        ),
                      ),
                  ],
              ],
            ),
            actions: [
              TextButton(
                onPressed: () => unawaited(_reload()),
                child: Text(_says.reload),
              ),
            ],
          ),
  );
}
