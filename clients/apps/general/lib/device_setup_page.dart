import 'dart:async';

import 'package:flutter/foundation.dart' show defaultTargetPlatform;
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'modules_index.dart' show ModuleBrowserLauncher;
import 'texts/devices_texts.dart';
import 'texts/hub_texts.dart';
import 'texts/problem_words.dart';

bool get _android => defaultTargetPlatform == TargetPlatform.android;

/// Whether this device can take the setup itself.
bool get canSetUpThisDevice =>
    _android ||
    defaultTargetPlatform == TargetPlatform.iOS ||
    defaultTargetPlatform == TargetPlatform.macOS;

/// Names this device, makes its setup link and opens that in the browser. Pops with true then.
class DeviceSetupPage extends StatefulWidget {
  /// Creates the page.
  const DeviceSetupPage({
    required this.client,
    required this.openInBrowser,
    this.stepUp,
    super.key,
  });

  /// Bound to the account and the household.
  final AppPasswordsClient client;

  /// Opens the link outside Hub, where the device can take the file.
  final ModuleBrowserLauncher openInBrowser;

  /// Asks for a fresh sign-in when the server wants one.
  final StepUp? stepUp;

  @override
  State<DeviceSetupPage> createState() => _DeviceSetupPageState();
}

class _DeviceSetupPageState extends State<DeviceSetupPage> {
  final _name = TextEditingController();
  final _chosen = <String>{};
  DeviceSetup? _setup;
  bool _busy = false;
  bool _signingIn = false;
  String? _failure;

  DevicesTexts get _says => HubTexts.of(context).devices;

  @override
  void initState() {
    super.initState();
    unawaited(_load());
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (_setup != null || _name.text.isNotEmpty) return;
    _name.text = defaultTargetPlatform == TargetPlatform.macOS
        ? 'Mac'
        : _android
        ? 'Android'
        : MediaQuery.sizeOf(context).shortestSide < 600
        ? 'iPhone'
        : 'iPad';
  }

  @override
  void dispose() {
    _name.dispose();
    super.dispose();
  }

  Future<void> _load() async {
    setState(() => _failure = null);
    DeviceSetup? setup;
    String? failure;
    try {
      setup = await widget.client.readDeviceSetup();
    } on StubeProblem catch (problem) {
      if (!mounted) return;
      failure = problemWords(context, problem);
    } on Object {
      if (!mounted) return;
      failure = _says.setUpNotLoaded;
    }
    if (!mounted) return;
    setState(() {
      _setup = setup;
      _failure = failure;
      if (setup != null) _chosen.addAll(setup.apps);
    });
  }

  Future<Uri> _link(AppPasswordsClient client, DeviceSetup setup) {
    final name = _name.text.trim();
    return client.setUpDevice(
      name,
      apps: [
        for (final app in setup.apps)
          if (_chosen.contains(app)) app,
      ],
      replaces: [for (final one in setup.connected(name, _chosen).ends) one.id],
    );
  }

  Future<Uri> _linkFresh(DeviceSetup setup) {
    final stepUp = widget.stepUp;
    if (stepUp == null) throw const StepUpStopped(StepUpProblem.failed);
    setState(() => _signingIn = true);
    return stepUp.run(
      household: widget.client.household,
      isCurrent: () => mounted && widget.client.isCurrent(),
      action: (token) {
        setState(() => _signingIn = false);
        return _link(widget.client.steppedUp(token), setup);
      },
    );
  }

  Future<void> _continue(DeviceSetup setup) async {
    if (_busy) return;
    setState(() {
      _busy = true;
      _failure = null;
    });
    String? failure;
    try {
      Uri url;
      try {
        url = await _link(widget.client, setup);
      } on StubeProblem catch (problem) {
        if (problem.type != stepUpRequired || !mounted) rethrow;
        url = await _linkFresh(setup);
      }
      if (!mounted) return;
      if (!widget.client.isCurrent()) {
        failure = _says.stepUp(StepUpProblem.abandoned);
      } else if (await widget.openInBrowser(url)) {
        if (mounted) Navigator.of(context).pop(true);
        return;
      } else {
        failure = _says.browserNotOpened;
      }
    } on StepUpStopped catch (stop) {
      if (!mounted) return;
      failure = _says.stepUp(stop.problem);
    } on StubeProblem catch (problem) {
      if (!mounted) return;
      failure = problemWords(context, problem);
    } on Object {
      if (!mounted) return;
      failure = _says.setUpNotStarted;
    }
    if (!mounted) return;
    setState(() {
      _busy = false;
      _signingIn = false;
      _failure = failure;
    });
  }

  List<Widget> _form(DeviceSetup setup) {
    final name = _name.text.trim();
    final connected = setup.connected(name, _chosen);
    return [
      Text(_says.setUpHow(android: _android)),
      Text(_says.removeOld),
      TextField(
        controller: _name,
        enabled: !_busy,
        decoration: InputDecoration(labelText: _says.deviceName),
        onChanged: (_) => setState(() {}),
      ),
      for (final app in setup.apps)
        CheckboxListTile(
          contentPadding: EdgeInsets.zero,
          controlAffinity: ListTileControlAffinity.leading,
          title: Text(_says.app(app)),
          value: _chosen.contains(app),
          onChanged: _busy
              ? null
              : (on) => setState(
                  () => on! ? _chosen.add(app) : _chosen.remove(app),
                ),
        ),
      if (!_android && _chosen.length < setup.apps.length)
        Semantics(liveRegion: true, child: Text(_says.leftOut)),
      if (connected.ends.isNotEmpty)
        Semantics(
          liveRegion: true,
          child: Text(_says.replaces(connected.ends.first.name)),
        ),
      if (connected.stays)
        Semantics(liveRegion: true, child: Text(_says.keeps(name))),
    ];
  }

  List<Widget> _actions(DeviceSetup? setup) {
    if (setup == null) {
      return [
        if (_failure != null)
          FilledButton(
            onPressed: () => unawaited(_load()),
            child: Text(_says.tryAgain),
          ),
      ];
    }
    if (_busy) {
      return [
        StubeLoading(
          label: _signingIn ? _says.waitingForSignIn : _says.openingSetUp,
        ),
      ];
    }
    final name = _name.text.trim();
    return [
      FilledButton(
        onPressed: name.isEmpty || _chosen.isEmpty
            ? null
            : () => unawaited(_continue(setup)),
        child: Text(
          _says.goOn(replaces: setup.connected(name, _chosen).ends.isNotEmpty),
        ),
      ),
    ];
  }

  @override
  Widget build(BuildContext context) {
    final setup = _setup;
    return Scaffold(
      appBar: AppBar(title: Text(_says.setUpTitle)),
      body: setup == null && _failure == null
          ? StubeLoading(label: _says.loading)
          : StubeActionPage(
              body: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                spacing: Theme.of(context).extension<StubeTokens>()!.space3,
                children: [
                  if (setup != null) ..._form(setup),
                  if (_failure case final message?)
                    Semantics(
                      liveRegion: true,
                      child: StubeMessageBlock.error(message: message),
                    ),
                ],
              ),
              actions: _actions(setup),
            ),
    );
  }
}
