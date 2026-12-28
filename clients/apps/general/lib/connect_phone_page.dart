import 'dart:async';

import 'package:flutter/foundation.dart' show defaultTargetPlatform;
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'copy_address_button.dart';

/// Connects a phone's own apps to one household app, and disconnects them.
class ConnectPhonePage extends StatefulWidget {
  /// Creates the page for the app called [appName].
  const ConnectPhonePage({
    required this.appName,
    required this.client,
    super.key,
  });

  /// The app's name, such as `Calendar`.
  final String appName;

  /// Bound to the app, the account and the household.
  final AppPasswordsClient client;

  @override
  State<ConnectPhonePage> createState() => _ConnectPhonePageState();
}

class _ConnectPhonePageState extends State<ConnectPhonePage> {
  PhoneSetup? _setup;
  String? _error;
  ConnectedPhone? _chosen;
  bool _disconnecting = false;
  String? _disconnectFailure;
  String? _notice;
  bool _android = defaultTargetPlatform == TargetPlatform.android;

  @override
  void initState() {
    super.initState();
    unawaited(_load());
  }

  Future<void> _load() async {
    setState(() {
      _setup = null;
      _error = null;
    });
    PhoneSetup? setup;
    String? error;
    try {
      setup = await widget.client.read();
    } on StubeProblem catch (problem) {
      error = problem.detail ?? problem.title;
    } on Object {
      error = 'Could not load what your phone needs.';
    }
    if (!mounted) return;
    setState(() {
      _setup = setup;
      _error = error;
    });
  }

  void _choose(ConnectedPhone? phone) => setState(() {
    _chosen = phone;
    _disconnectFailure = null;
    _notice = null;
  });

  Future<void> _disconnect(ConnectedPhone phone) async {
    setState(() {
      _disconnecting = true;
      _disconnectFailure = null;
    });
    String? failure;
    try {
      await widget.client.revoke(phone);
    } on StubeProblem catch (problem) {
      failure = problem.detail ?? problem.title;
    } on Object {
      failure = 'The server did not confirm this. Try again.';
    }
    if (!mounted) return;
    setState(() {
      _disconnecting = false;
      _disconnectFailure = failure;
      if (failure == null) {
        _chosen = null;
        _setup!.phones.removeWhere((other) => other.id == phone.id);
        _notice = '${phone.name} can no longer sign in.';
      }
    });
  }

  String _use(ConnectedPhone phone) {
    final used = phone.lastUsedAt?.toLocal();
    if (used == null) return 'Never used';
    final dates = MaterialLocalizations.of(context);
    return 'Last used ${dates.formatShortDate(used)} '
        '${dates.formatTimeOfDay(TimeOfDay.fromDateTime(used))}';
  }

  Widget _heading(String text) => Semantics(
    header: true,
    child: Text(text, style: Theme.of(context).textTheme.titleMedium),
  );

  Widget _value(String label, String value) => Row(
    children: [
      Expanded(
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Text(label, style: Theme.of(context).textTheme.labelMedium),
            SelectableText(value),
          ],
        ),
      ),
      CopyAddressButton.value(value: value, label: label),
    ],
  );

  List<Widget> _steps(PhoneSetup setup) {
    final app = widget.appName;
    final account = setup.account;
    final stacked = MediaQuery.textScalerOf(context).scale(1) > 1.3;
    final steps = _android
        ? [
            'Install an app that syncs $account from your app store.',
            'In that app, add an account with the server address, username and '
                'app password.',
            'Select Household and let the app sync. It then appears in your '
                'phone’s ${app.toLowerCase()} app.',
          ]
        : [
            'Open the iPhone’s Settings, then Apps, $app and $app Accounts.',
            'Tap Add Account, then Add Other Account, then Add $account '
                'Account.',
            'Enter the server address, username and app password, then save.',
            'In $app, use Household. Decline any offer to merge or upload.',
          ];
    return [
      SegmentedButton<bool>(
        direction: stacked ? Axis.vertical : Axis.horizontal,
        showSelectedIcon: false,
        segments: const [
          ButtonSegment(value: false, label: Text('iPhone')),
          ButtonSegment(value: true, label: Text('Android')),
        ],
        selected: {_android},
        onSelectionChanged: (choice) =>
            setState(() => _android = choice.single),
      ),
      if (_android)
        Text(
          'Android has no $account account of its own, so it needs an extra '
          'app.',
        ),
      for (final (at, step) in steps.indexed) Text('${at + 1}. $step'),
    ];
  }

  List<Widget> _phone(ConnectedPhone phone) => [
    StubeValueTile(title: phone.name, value: _use(phone)),
    if (_chosen?.id != phone.id)
      TextButton(
        onPressed: _disconnecting ? null : () => _choose(phone),
        style: touchTarget(),
        child: Text('Disconnect', semanticsLabel: 'Disconnect ${phone.name}'),
      )
    else ...[
      Text(
        'Disconnect ${phone.name}? It stops syncing. What it already '
        'downloaded can stay on it.',
      ),
      if (_disconnectFailure case final message?)
        StubeMessageBlock.error(message: message),
      if (_disconnecting)
        const StubeLoading(label: 'Disconnecting')
      else ...[
        TextButton(
          onPressed: () => _choose(null),
          style: touchTarget(),
          child: const Text('Cancel'),
        ),
        FilledButton(
          onPressed: () => unawaited(_disconnect(phone)),
          style: touchTarget(),
          child: const Text('Disconnect phone'),
        ),
      ],
    ],
  ];

  List<Widget> _body(PhoneSetup setup) => [
    const Text('Enter these values and an app password on the phone.'),
    _value('Server address', setup.address),
    _value('Username', setup.username),
    ..._steps(setup),
    _heading('Connected phones'),
    if (_notice case final notice?)
      Semantics(liveRegion: true, child: Text(notice)),
    if (setup.phones.isEmpty) const Text('No phone connected yet.'),
    for (final phone in setup.phones) ..._phone(phone),
  ];

  @override
  Widget build(BuildContext context) {
    final space = Theme.of(context).extension<StubeTokens>()!.space3;
    return Scaffold(
      appBar: AppBar(title: Text('Connect a phone to ${widget.appName}')),
      body: _setup == null && _error == null
          ? const StubeLoading(label: 'Loading')
          : StubeActionPage(
              body: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                spacing: space,
                children: [
                  if (_error case final message?)
                    StubeMessageBlock.error(message: message),
                  if (_setup case final setup?) ..._body(setup),
                ],
              ),
              actions: [
                if (_error != null)
                  TextButton(
                    onPressed: () => unawaited(_load()),
                    child: const Text('Try again'),
                  ),
              ],
            ),
    );
  }
}
