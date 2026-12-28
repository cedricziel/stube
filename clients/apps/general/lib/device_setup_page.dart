import 'dart:async';

import 'package:flutter/foundation.dart' show defaultTargetPlatform;
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'modules_index.dart' show ModuleBrowserLauncher;
import 'step_up_message.dart';

bool get _android => defaultTargetPlatform == TargetPlatform.android;

/// Whether this device can take the setup itself.
bool get canSetUpThisDevice =>
    _android ||
    defaultTargetPlatform == TargetPlatform.iOS ||
    defaultTargetPlatform == TargetPlatform.macOS;

/// A module named by its [id], as on the web: `music` is Music.
String moduleLabel(String id) =>
    '${id.substring(0, 1).toUpperCase()}${id.substring(1)}';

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
      failure = problem.detail ?? problem.title;
    } on Object {
      failure = 'Could not load what this device can use.';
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
        failure = stepUpMessage(StepUpProblem.abandoned, household: '');
      } else if (await widget.openInBrowser(url)) {
        if (mounted) Navigator.of(context).pop(true);
        return;
      } else {
        failure = 'Could not open the browser. Try again.';
      }
    } on StepUpStopped catch (stop) {
      failure = stepUpMessage(stop.problem, household: 'this household');
    } on StubeProblem catch (problem) {
      failure = problem.detail ?? problem.title;
    } on Object {
      failure = 'The setup could not start. Try again.';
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
      Text(
        _android
            ? 'Android needs an extra app for this. Install the app DAVx5 '
                  'first. The setup continues in your browser, and the page '
                  'there opens DAVx5 with everything filled in.'
            : 'The setup continues in your default browser, which must be '
                  'Safari. The page there gives you a file for this device and '
                  'shows how to install it.',
      ),
      const Text(
        'If you added Calendar or Contacts to this device by hand before, '
        'remove those accounts from it first. Otherwise you see everything '
        'twice.',
      ),
      TextField(
        controller: _name,
        enabled: !_busy,
        decoration: const InputDecoration(labelText: 'Device name'),
        onChanged: (_) => setState(() {}),
      ),
      for (final app in setup.apps)
        CheckboxListTile(
          contentPadding: EdgeInsets.zero,
          controlAffinity: ListTileControlAffinity.leading,
          title: Text(moduleLabel(app)),
          value: _chosen.contains(app),
          onChanged: _busy
              ? null
              : (on) => setState(
                  () => on! ? _chosen.add(app) : _chosen.remove(app),
                ),
        ),
      if (connected.ends.isNotEmpty)
        Semantics(
          liveRegion: true,
          child: Text(
            '${connected.ends.first.name} is already connected. This setup '
            'replaces that connection once the device uses it. For another '
            'device, enter another name.',
          ),
        ),
      if (connected.stays)
        Semantics(
          liveRegion: true,
          child: Text(
            'A connection called $name opens an app that you did not choose '
            'here, so it stays. You can disconnect it in the list of '
            'connected phones.',
          ),
        ),
    ];
  }

  List<Widget> _actions(DeviceSetup? setup) {
    if (setup == null) {
      return [
        if (_failure != null)
          FilledButton(
            onPressed: () => unawaited(_load()),
            child: const Text('Try again'),
          ),
      ];
    }
    if (_busy) {
      return [
        StubeLoading(
          label: _signingIn ? 'Waiting for your sign-in' : 'Opening the setup',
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
          setup.connected(name, _chosen).ends.isEmpty
              ? 'Continue'
              : 'Replace and continue',
        ),
      ),
    ];
  }

  @override
  Widget build(BuildContext context) {
    final setup = _setup;
    return Scaffold(
      appBar: AppBar(title: const Text('Set up this device')),
      body: setup == null && _failure == null
          ? const StubeLoading(label: 'Loading')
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
