import 'dart:async';

import 'package:flutter/foundation.dart' show defaultTargetPlatform;
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'copy_address_button.dart';
import 'step_up_message.dart';

/// Connects a phone's own apps to one household app, and disconnects them.
class ConnectPhonePage extends StatefulWidget {
  /// Creates the page for the app called [appName].
  const ConnectPhonePage({
    required this.appName,
    required this.client,
    this.stepUp,
    super.key,
  });

  /// The app's name, such as `Calendar`.
  final String appName;

  /// Bound to the app, the account and the household.
  final AppPasswordsClient client;

  /// Asks for a fresh sign-in when the server wants one.
  final StepUp? stepUp;

  @override
  State<ConnectPhonePage> createState() => _ConnectPhonePageState();
}

class _ConnectPhonePageState extends State<ConnectPhonePage> {
  final _name = TextEditingController();
  PhoneSetup? _setup;
  String? _error;
  bool _naming = false;
  bool _creating = false;
  bool _signingIn = false;
  String? _failure;

  /// The new password, until the person is done with it.
  String? _password;

  /// Kept while a creation got no answer, so a retry cannot make a second password.
  ({String name, String key})? _attempt;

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

  @override
  void dispose() {
    _name.dispose();
    super.dispose();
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

  Future<String> _createFresh(String name) {
    final stepUp = widget.stepUp;
    if (stepUp == null) throw const StepUpStopped(StepUpProblem.failed);
    setState(() => _signingIn = true);
    // The refusal is stored under the first key.
    final key = newIdempotencyKey();
    return stepUp.run(
      household: widget.client.household,
      isCurrent: () => mounted && widget.client.isCurrent(),
      action: (token) {
        _attempt = (name: name, key: key);
        setState(() => _signingIn = false);
        return widget.client.steppedUp(token).create(name, key: key);
      },
    );
  }

  Future<void> _create() async {
    final name = _name.text.trim();
    if (_creating || name.isEmpty) return;
    setState(() {
      _creating = true;
      _failure = null;
    });
    if (_attempt?.name != name) {
      _attempt = (name: name, key: newIdempotencyKey());
    }
    String? password;
    String? failure;
    try {
      try {
        password = await widget.client.create(name, key: _attempt!.key);
      } on StubeProblem catch (problem) {
        if (problem.type != stepUpRequired || !mounted) rethrow;
        _attempt = null;
        password = await _createFresh(name);
      }
      _attempt = null;
    } on StepUpStopped catch (stop) {
      failure = stepUpMessage(stop.problem, household: 'this household');
    } on StubeProblem catch (problem) {
      failure = problem.detail ?? problem.title;
      if (problem.status < 500 && problem.status != 409) _attempt = null;
    } on Object {
      failure = 'The server did not confirm this. Try again.';
    }
    if (!mounted) return;
    setState(() {
      _creating = false;
      _signingIn = false;
      _failure = failure;
      if (password != null) {
        _password = password;
        _naming = false;
        _notice = null;
        _chosen = null;
        _name.clear();
      }
    });
  }

  void _done() {
    setState(() => _password = null);
    unawaited(_load());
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
    if (_password == null)
      const Text(
        'Create an app password for the phone. Then enter it there with these '
        'values.',
      )
    else
      const Text(
        'The app password is shown only now. Enter it on the phone with the '
        'other values.',
      ),
    _value('Server address', setup.address),
    _value('Username', setup.username),
    if (_password case final password?) _value('App password', password),
    ..._steps(setup),
    if (_password == null) ...[
      _heading('Connected phones'),
      if (_notice case final notice?)
        Semantics(liveRegion: true, child: Text(notice)),
      if (setup.phones.isEmpty) const Text('No phone connected yet.'),
      for (final phone in setup.phones) ..._phone(phone),
    ],
  ];

  List<Widget> _actions() {
    if (_setup == null) {
      return [
        if (_error != null)
          TextButton(
            onPressed: () => unawaited(_load()),
            child: const Text('Try again'),
          ),
      ];
    }
    if (_password != null) {
      return [FilledButton(onPressed: _done, child: const Text('Done'))];
    }
    if (_creating) {
      return [
        StubeLoading(
          label: _signingIn
              ? 'Waiting for your sign-in'
              : 'Creating app password',
        ),
      ];
    }
    if (!_naming) {
      return [
        FilledButton(
          onPressed: _disconnecting
              ? null
              : () => setState(() => _naming = true),
          child: const Text('Create app password'),
        ),
      ];
    }
    return [
      TextField(
        controller: _name,
        autofocus: true,
        decoration: const InputDecoration(labelText: 'Phone name'),
        onSubmitted: (_) => unawaited(_create()),
      ),
      if (_failure case final message?)
        Semantics(
          liveRegion: true,
          child: StubeMessageBlock.error(message: message),
        ),
      ListenableBuilder(
        listenable: _name,
        builder: (context, _) => FilledButton(
          onPressed: _name.text.trim().isEmpty
              ? null
              : () => unawaited(_create()),
          child: const Text('Create'),
        ),
      ),
      TextButton(
        onPressed: () => setState(() {
          _naming = false;
          _failure = null;
        }),
        child: const Text('Cancel'),
      ),
    ];
  }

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
              actions: _actions(),
            ),
    );
  }
}
