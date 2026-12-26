import 'dart:async';

import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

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
      _sessions = [];
      _error = null;
    });
    try {
      if (end != null) await widget.client.end(end);
      if (!mounted) return;
      _sessions = await widget.client.list();
    } on Object catch (error) {
      _error = error is StubeProblem && error.status == 403
          ? 'Access denied. Check your account and reload.'
          : 'Could not verify your sessions. Reload to check which are still signed in.';
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  String _date(DateTime instant) {
    final local = instant.toLocal();
    final dates = MaterialLocalizations.of(context);
    return '${dates.formatShortDate(local)} ${dates.formatTimeOfDay(TimeOfDay.fromDateTime(local))}';
  }

  String _target(DeviceSession session) =>
      'Sign out ${session.client} signed in ${_date(session.createdAt)}';

  @override
  Widget build(BuildContext context) => Scaffold(
    appBar: AppBar(title: const Text('Sessions and devices')),
    body: _busy
        ? const StubeLoading(label: 'Checking sessions')
        : StubeActionPage(
            body: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                if (_error case final message?)
                  StubeMessageBlock.error(message: message)
                else if (_sessions.isEmpty)
                  const Text('No active sessions found.')
                else
                  for (final session in _sessions) ...[
                    StubeValueTile(
                      title: session.client,
                      value: [
                        if (session.current) 'This device',
                        ?session.household,
                        ?session.ip,
                        'Signed in ${_date(session.createdAt)}',
                        if (session.lastUsedAt case final last?)
                          'Last used ${_date(last)}',
                      ].join(' · '),
                    ),
                    if (session == _selected) ...[
                      Text('${_target(session)}?'),
                      TextButton(
                        onPressed: () => setState(() => _selected = null),
                        style: touchTarget(),
                        child: const Text('Cancel'),
                      ),
                      FilledButton(
                        onPressed: () => unawaited(_reload(end: session)),
                        style: touchTarget(),
                        child: Text(
                          'Confirm sign out',
                          semanticsLabel: 'Confirm: ${_target(session)}',
                        ),
                      ),
                    ] else if (!session.current)
                      TextButton(
                        onPressed: () => setState(() => _selected = session),
                        style: touchTarget(),
                        child: Text(
                          'Sign out',
                          semanticsLabel: _target(session),
                        ),
                      ),
                  ],
              ],
            ),
            actions: [
              TextButton(
                onPressed: () => unawaited(_reload()),
                child: const Text('Reload'),
              ),
            ],
          ),
  );
}
