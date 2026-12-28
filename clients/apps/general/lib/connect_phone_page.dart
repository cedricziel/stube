import 'dart:async';

import 'package:flutter/foundation.dart' show defaultTargetPlatform;
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'copy_address_button.dart';
import 'device_setup_page.dart';
import 'modules_index.dart' show ModuleBrowserLauncher, openInPlatformBrowser;
import 'step_up_message.dart';

/// Connects a phone's own apps to one household app, and disconnects them.
class ConnectPhonePage extends StatefulWidget {
  /// Creates the page for the app called [appName].
  const ConnectPhonePage({
    required this.appName,
    required this.client,
    this.stepUp,
    this.openInBrowser = openInPlatformBrowser,
    super.key,
  });

  /// The app's name, such as `Calendar`.
  final String appName;

  /// Bound to the app, the account and the household.
  final AppPasswordsClient client;

  /// Asks for a fresh sign-in when the server wants one.
  final StepUp? stepUp;

  /// Opens the page that sets up this device.
  final ModuleBrowserLauncher openInBrowser;

  @override
  State<ConnectPhonePage> createState() => _ConnectPhonePageState();
}

enum _Device {
  iphone('iPhone'),
  android('Android'),
  mac('Mac');

  const _Device(this.label);

  final String label;

  /// The device Hub runs on, or the likeliest phone when it is none of them.
  static _Device get current => switch (defaultTargetPlatform) {
    TargetPlatform.android => android,
    TargetPlatform.macOS => mac,
    _ => iphone,
  };
}

class _ConnectPhonePageState extends State<ConnectPhonePage> {
  /// How long a creation without an answer keeps the page open.
  static const _answerTime = Duration(seconds: 30);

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

  /// Runs while the server has a creation to answer.
  Timer? _waiting;

  /// The answer took too long, so the person may leave.
  bool _slow = false;

  /// Changes when a creation starts or the person stops waiting for one.
  int _creation = 0;

  /// The name of a password that may exist although nobody saw its value.
  String? _unseen;

  ConnectedPhone? _chosen;
  bool _disconnecting = false;
  String? _disconnectFailure;
  String? _notice;

  /// The setup of this device went on in the browser.
  bool _continued = false;
  _Device _device = _Device.current;

  @override
  void initState() {
    super.initState();
    unawaited(_load());
  }

  @override
  void dispose() {
    _waiting?.cancel();
    _password = null;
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

  void _awaitAnswer() {
    _waiting?.cancel();
    _waiting = Timer(_answerTime, () => setState(() => _slow = true));
  }

  /// Says that [name] may have a password nobody saw, and lists it if the server has it.
  Future<void> _lost(String name) async {
    setState(() => _unseen = name);
    final setup = _setup;
    try {
      final phones = await widget.client.list();
      if (!mounted || setup == null || !identical(_setup, setup)) return;
      setState(
        () => setup.phones
          ..clear()
          ..addAll(phones),
      );
    } on Object {
      // The notice stays; the list is as old as before.
    }
  }

  void _stopWaiting() {
    final name = _attempt?.name ?? _name.text.trim();
    setState(() {
      _creation++;
      _creating = false;
      _naming = false;
      _slow = false;
    });
    unawaited(_lost(name));
  }

  Future<String> _createFresh(String name) {
    final stepUp = widget.stepUp;
    if (stepUp == null) throw const StepUpStopped(StepUpProblem.failed);
    _waiting?.cancel();
    setState(() {
      _signingIn = true;
      _slow = false;
    });
    // The refusal is stored under the first key.
    final key = newIdempotencyKey();
    return stepUp.run(
      household: widget.client.household,
      isCurrent: () => mounted && widget.client.isCurrent(),
      action: (token) {
        _attempt = (name: name, key: key);
        setState(() => _signingIn = false);
        _awaitAnswer();
        return widget.client.steppedUp(token).create(name, key: key);
      },
    );
  }

  Future<void> _create() async {
    final name = _name.text.trim();
    if (_creating || name.isEmpty) return;
    final creation = ++_creation;
    setState(() {
      _creating = true;
      _failure = null;
      _slow = false;
    });
    _awaitAnswer();
    if (_attempt?.name != name) {
      _attempt = (name: name, key: newIdempotencyKey());
    }
    String? password;
    String? failure;
    var unsure = false;
    try {
      try {
        password = await widget.client.create(name, key: _attempt!.key);
      } on StubeProblem catch (problem) {
        if (problem.type != stepUpRequired ||
            !mounted ||
            creation != _creation) {
          rethrow;
        }
        _attempt = null;
        password = await _createFresh(name);
      }
      if (creation == _creation) _attempt = null;
    } on StepUpStopped catch (stop) {
      failure = stepUpMessage(stop.problem, household: 'this household');
    } on StubeProblem catch (problem) {
      failure = problem.detail ?? problem.title;
      unsure = problem.status >= 500 || problem.status == 409;
      if (!unsure && creation == _creation) _attempt = null;
    } on Object {
      failure = 'There was no answer. Try again.';
      unsure = true;
    }
    if (!mounted) return;
    if (creation != _creation) {
      // The person stopped waiting, so nobody sees this value.
      if (password != null) unawaited(_lost(name));
      return;
    }
    _waiting?.cancel();
    if (unsure) unawaited(_lost(name));
    setState(() {
      _creating = false;
      _slow = false;
      _signingIn = false;
      _failure = failure;
      if (password != null) {
        _password = password;
        _naming = false;
        if (_unseen == name) _unseen = null;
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
        // A repeated creation would show the value of the password that is gone.
        _attempt = null;
        if (_unseen == phone.name) _unseen = null;
      }
    });
  }

  Future<void> _setUp() async {
    final opened = await Navigator.of(context).push<bool>(
      MaterialPageRoute(
        builder: (_) => DeviceSetupPage(
          client: widget.client,
          stepUp: widget.stepUp,
          openInBrowser: widget.openInBrowser,
        ),
      ),
    );
    if (mounted && opened == true) setState(() => _continued = true);
  }

  /// Whether this device can be set up without typing these values.
  bool _easy(PhoneSetup setup) =>
      canSetUpThisDevice && setup.isSecure && !setup.isLoopback;

  String _use(ConnectedPhone phone) {
    final used = phone.lastUsedAt?.toLocal();
    if (used == null) return 'Never used';
    final dates = MaterialLocalizations.of(context);
    return 'Last used ${dates.formatShortDate(used)} '
        '${dates.formatTimeOfDay(TimeOfDay.fromDateTime(used))}';
  }

  String _others(ConnectedPhone phone) =>
      [for (final id in phone.otherApps) moduleLabel(id)].join(', ');

  String _reach(PhoneSetup setup) {
    final reason = setup.isLoopback
        ? 'it only works on the server itself'
        : setup.isSecure
        ? null
        : 'it does not start with https';
    return reason == null
        ? 'The phone must be able to reach this address, also away from home.'
        : 'A phone cannot use this address, because $reason. The person who '
              'runs this server can change it.';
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
    // Apple names these steps differently in its two apps.
    final (accounts, other) = account == 'CardDAV'
        ? ('Contact Accounts', 'Other')
        : ('Calendar Accounts', 'Add Other Account');
    final use =
        'In $app, use Private for your own '
        '${account == 'CardDAV' ? 'contacts' : 'events'} and Household for '
        'shared ones. Decline any offer to merge or upload.';
    // A phone saves a new contact where it likes. Only a look in Stube shows where.
    const check =
        'Save a test contact on the device, then look in Stube whether it is '
        'in Private or in Household.';
    final apple = [
      use,
      if (account == 'CardDAV')
        '$check To change it, choose another Default Account in the settings '
            'of $app.',
    ];
    final steps = switch (_device) {
      _Device.android => [
        'Install an app that syncs $account from your app store.',
        'In that app, add an account with the server address, username and '
            'app password.',
        'Select Private and Household and let the app sync. They then appear '
            'in your phone’s ${app.toLowerCase()} app.',
        if (account == 'CardDAV') check,
      ],
      _Device.mac => [
        'Open System Settings on the Mac, then Internet Accounts.',
        'Click Add Account, then Add Other Account, then $account account.',
        'Enter the username, app password and server address. If the Mac '
            'asks for an account type, choose Manual.',
        ...apple,
      ],
      _Device.iphone => [
        'Open the iPhone’s Settings, then Apps, $app and $accounts.',
        'Tap Add Account, then $other, then Add $account Account.',
        'Enter the server address, username and app password, then save.',
        ...apple,
      ],
    };
    final first = _Device.current;
    return [
      SegmentedButton<_Device>(
        direction: stacked ? Axis.vertical : Axis.horizontal,
        showSelectedIcon: false,
        segments: [
          for (final device in [
            first,
            ..._Device.values.where((device) => device != first),
          ])
            ButtonSegment(value: device, label: Text(device.label)),
        ],
        selected: {_device},
        onSelectionChanged: (choice) => setState(() => _device = choice.single),
      ),
      if (_device == _Device.android)
        Text(
          'Android has no $account account of its own, so it needs an extra '
          'app.',
        ),
      for (final (at, step) in steps.indexed) Text('${at + 1}. $step'),
    ];
  }

  List<Widget> _phone(ConnectedPhone phone) => [
    StubeValueTile(
      title: phone.name,
      value: [
        if (phone.otherApps.isNotEmpty) 'Also opens ${_others(phone)}',
        _use(phone),
      ].join(' · '),
    ),
    if (_chosen?.id != phone.id)
      TextButton(
        onPressed: _disconnecting ? null : () => _choose(phone),
        style: touchTarget(),
        child: Text('Disconnect', semanticsLabel: 'Disconnect ${phone.name}'),
      )
    else ...[
      Text(
        'Disconnect ${phone.name}? It stops syncing. What it already '
        'downloaded can stay on it.'
        '${phone.otherApps.isEmpty ? '' : ' It also stops opening ${_others(phone)}.'}',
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
    if (_password == null && _easy(setup)) ...[
      const Text(
        'Set up this device adds your calendars and contacts to '
        'the apps that are already on it. You type no address and no password. '
        'Photos and Files have their own Stube apps.',
      ),
      if (_continued)
        Semantics(
          liveRegion: true,
          child: const Text(
            'The setup continues in your browser. Follow the steps there.',
          ),
        ),
      _heading('Connect by hand'),
    ],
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
    Text(_reach(setup)),
    _value('Username', setup.username),
    if (_password case final password?) _value('App password', password),
    ..._steps(setup),
    if (_password == null) ...[
      _heading('Connected phones'),
      if (_notice case final notice?)
        Semantics(liveRegion: true, child: Text(notice)),
      if (_unseen case final name?)
        Semantics(
          liveRegion: true,
          child: Text(
            'The server did not confirm the app password for $name. An unused '
            'one may exist. If it is in this list, choose Disconnect and '
            'create a new one.',
          ),
        ),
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
        if (_slow) ...[
          Semantics(
            liveRegion: true,
            child: const Text(
              'There is no answer yet. You can wait or stop. If you stop, an '
              'unused app password may exist. You can disconnect it here.',
            ),
          ),
          TextButton(
            onPressed: _stopWaiting,
            child: const Text('Stop waiting'),
          ),
        ],
      ];
    }
    if (!_naming) {
      final name = _disconnecting ? null : () => setState(() => _naming = true);
      const label = Text('Create app password');
      return [
        if (_easy(_setup!)) ...[
          FilledButton(
            onPressed: _disconnecting ? null : () => unawaited(_setUp()),
            child: const Text('Set up this device'),
          ),
          TextButton(onPressed: name, child: label),
        ] else
          FilledButton(onPressed: name, child: label),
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
    // Leaving during a creation would hide a password that works.
    return PopScope(
      canPop: !_creating || _signingIn || _slow,
      child: Scaffold(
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
      ),
    );
  }
}
