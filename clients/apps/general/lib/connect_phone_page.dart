import 'dart:async';

import 'package:flutter/foundation.dart' show defaultTargetPlatform;
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'copy_address_button.dart';
import 'device_setup_page.dart';
import 'modules_index.dart' show ModuleBrowserLauncher, openInPlatformBrowser;
import 'texts/devices_texts.dart';
import 'texts/hub_texts.dart';
import 'texts/problem_words.dart';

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

/// The device Hub runs on, or the likeliest phone when it is none of them.
PhoneSystem get _thisSystem => switch (defaultTargetPlatform) {
  TargetPlatform.android => PhoneSystem.android,
  TargetPlatform.macOS => PhoneSystem.mac,
  _ => PhoneSystem.iphone,
};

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

  /// A later read was refused, so the setup shown may be old and nothing is changed.
  bool _stale = false;
  PhoneSystem _device = _thisSystem;

  DevicesTexts get _says => HubTexts.of(context).devices;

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

  static bool _signInRefused(Object error) =>
      error is StubeProblem && error.status == 401;

  Future<void> _load() async {
    final held = _setup;
    setState(() {
      _setup = null;
      _error = null;
    });
    PhoneSetup? setup;
    String? error;
    var stale = false;
    try {
      setup = await widget.client.read();
    } on StubeProblem catch (problem) {
      if (!mounted) return;
      if (held != null && _signInRefused(problem)) {
        // The sign-in has not ended, so what was read stays.
        setup = held;
        stale = true;
      } else {
        error = problemWords(context, problem);
      }
    } on Object {
      if (!mounted) return;
      error = _says.phoneNotLoaded;
    }
    if (!mounted) return;
    setState(() {
      _setup = setup;
      _error = error;
      _stale = stale;
      if (stale) _chosen = null;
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
      setState(() {
        setup.phones
          ..clear()
          ..addAll(phones);
        _stale = false;
      });
    } on Object catch (error) {
      if (!mounted || setup == null || !identical(_setup, setup)) return;
      setState(() {
        if (_signInRefused(error)) {
          _stale = true;
          _chosen = null;
        } else if (error
            case StubeProblem(status: 403 || 404) && final problem) {
          _setup = null;
          _stale = false;
          _error = problemWords(context, problem);
        }
        // Otherwise the notice stays; the list is as old as before.
      });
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
    if (_creating || _stale || name.isEmpty) return;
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
      if (!mounted) return;
      failure = _says.stepUp(stop.problem);
    } on StubeProblem catch (problem) {
      if (!mounted) return;
      failure = problemWords(context, problem);
      unsure = problem.status >= 500 || problem.status == 409;
      if (!unsure && creation == _creation) _attempt = null;
    } on Object {
      if (!mounted) return;
      failure = _says.noAnswer;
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
      if (!mounted) return;
      failure = problemWords(context, problem);
    } on Object {
      if (!mounted) return;
      failure = _says.notConfirmed;
    }
    if (!mounted) return;
    setState(() {
      _disconnecting = false;
      _disconnectFailure = failure;
      if (failure == null) {
        _chosen = null;
        _setup!.phones.removeWhere((other) => other.id == phone.id);
        _notice = _says.disconnected(phone.name);
        // A repeated creation would show the value of the password that is gone.
        _attempt = null;
        if (_unseen == phone.name) _unseen = null;
      }
    });
  }

  Future<void> _setUp() async {
    final opened = await Navigator.of(context).push<bool>(
      MaterialPageRoute(
        builder: (_) => StubeTranslated(
          child: DeviceSetupPage(
            client: widget.client,
            stepUp: widget.stepUp,
            openInBrowser: widget.openInBrowser,
          ),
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
    if (used == null) return _says.neverUsed;
    final dates = MaterialLocalizations.of(context);
    return _says.lastUsed(
      '${dates.formatShortDate(used)} '
      '${dates.formatTimeOfDay(TimeOfDay.fromDateTime(used))}',
    );
  }

  String _others(ConnectedPhone phone) =>
      [for (final id in phone.otherApps) _says.app(id)].join(', ');

  String _reach(PhoneSetup setup) => setup.isLoopback || !setup.isSecure
      ? _says.unreachable(secure: setup.isLoopback)
      : _says.reachable;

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
    final steps = _says.steps(
      _device,
      app,
      account,
      reminders: widget.client.app == 'tasks',
    );
    final first = _thisSystem;
    return [
      SegmentedButton<PhoneSystem>(
        direction: stacked ? Axis.vertical : Axis.horizontal,
        showSelectedIcon: false,
        segments: [
          for (final device in [
            first,
            ...PhoneSystem.values.where((device) => device != first),
          ])
            ButtonSegment(value: device, label: Text(device.label)),
        ],
        selected: {_device},
        onSelectionChanged: (choice) => setState(() => _device = choice.single),
      ),
      if (_device == PhoneSystem.android) Text(_says.androidNeeds(account)),
      for (final (at, step) in steps.indexed) Text('${at + 1}. $step'),
    ];
  }

  List<Widget> _phone(ConnectedPhone phone) => [
    StubeValueTile(
      title: phone.name,
      value: [
        if (phone.otherApps.isNotEmpty) _says.alsoOpens(_others(phone)),
        _use(phone),
      ].join(' · '),
    ),
    if (_chosen?.id != phone.id)
      TextButton(
        onPressed: _disconnecting || _stale ? null : () => _choose(phone),
        style: touchTarget(),
        child: Text(
          _says.disconnect(),
          semanticsLabel: _says.disconnect(phone.name),
        ),
      )
    else ...[
      Text(
        _says.disconnectQuestion(phone.name, _others(phone)),
        style: Theme.of(context).textTheme.bodyStrong,
      ),
      if (_disconnectFailure case final message?)
        StubeMessageBlock.error(message: message),
      if (_disconnecting)
        StubeLoading(label: _says.disconnecting)
      else ...[
        TextButton(
          onPressed: () => _choose(null),
          style: touchTarget(),
          child: Text(_says.cancel),
        ),
        FilledButton(
          onPressed: () => unawaited(_disconnect(phone)),
          style: touchTarget(),
          child: Text(_says.disconnectPhone),
        ),
      ],
    ],
  ];

  List<Widget> _body(PhoneSetup setup) => [
    if (_says.connectIntro(widget.appName) case final intro?) Text(intro),
    if (_password == null && _easy(setup)) ...[
      Text(_says.setUpAdvice),
      if (_continued)
        Semantics(liveRegion: true, child: Text(_says.setUpContinues)),
      _heading(_says.byHand),
    ],
    if (_password == null)
      Text(_says.byHandAdvice)
    else
      Text(_says.passwordOnce),
    _value(_says.server, setup.address),
    Text(_reach(setup)),
    _value(_says.username, setup.username),
    if (_password case final password?) _value(_says.password, password),
    ..._steps(setup),
    if (_password == null) ...[
      _heading(_says.phones),
      if (_notice case final notice?)
        Semantics(liveRegion: true, child: Text(notice)),
      if (_unseen case final name?)
        Semantics(liveRegion: true, child: Text(_says.unconfirmed(name))),
      if (setup.phones.isEmpty) Text(_says.noPhones),
      for (final phone in setup.phones) ..._phone(phone),
    ],
  ];

  List<Widget> _actions() {
    if (_setup == null) {
      return [
        if (_error != null)
          TextButton(
            onPressed: () => unawaited(_load()),
            child: Text(_says.tryAgain),
          ),
      ];
    }
    if (_password != null) {
      return [FilledButton(onPressed: _done, child: Text(_says.done))];
    }
    if (_creating) {
      return [
        StubeLoading(
          label: _signingIn ? _says.waitingForSignIn : _says.creatingPassword,
        ),
        if (_slow) ...[
          Semantics(liveRegion: true, child: Text(_says.slow)),
          TextButton(onPressed: _stopWaiting, child: Text(_says.stopWaiting)),
        ],
      ];
    }
    if (!_naming) {
      final off = _disconnecting || _stale;
      final name = off ? null : () => setState(() => _naming = true);
      final label = Text(_says.createPassword);
      return [
        if (_easy(_setup!)) ...[
          FilledButton(
            onPressed: off ? null : () => unawaited(_setUp()),
            child: Text(_says.setUpTitle),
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
        decoration: InputDecoration(labelText: _says.phoneName),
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
          onPressed: _stale || _name.text.trim().isEmpty
              ? null
              : () => unawaited(_create()),
          child: Text(_says.create),
        ),
      ),
      TextButton(
        onPressed: () => setState(() {
          _naming = false;
          _failure = null;
        }),
        child: Text(_says.cancel),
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
        appBar: StubeAppBar(title: _says.connectTitle(widget.appName)),
        body: _setup == null && _error == null
            ? StubeLoading(label: _says.loading)
            : StubeActionPage(
                body: Column(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  spacing: space,
                  children: [
                    if (_error case final message?)
                      StubeMessageBlock.error(message: message),
                    if (_stale)
                      StubeStaleNotice(onRetry: () => unawaited(_load())),
                    if (_setup case final setup?) ..._body(setup),
                  ],
                ),
                actions: _actions(),
              ),
      ),
    );
  }
}
