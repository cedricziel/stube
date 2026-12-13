import 'dart:async';

import 'package:flutter/semantics.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

/// The first screen: the person types the address of their Stube server and the app checks it
/// (mobile-apps group 17, "Find your Stube").
///
/// Everything it learns comes from the [ServerRegistry]; it handles no token and starts no
/// sign-in. A successful connect only says which server the app is talking to.
class ServerConnectScreen extends StatefulWidget {
  /// Creates the screen over [registry].
  const ServerConnectScreen({required this.registry, super.key});

  /// Fetches and validates the server at the entered address.
  final ServerRegistry registry;

  @override
  State<ServerConnectScreen> createState() => _ServerConnectScreenState();
}

class _ServerConnectScreenState extends State<ServerConnectScreen> {
  final _address = TextEditingController();
  final _addressFocus = FocusNode();
  bool _busy = false;
  String? _error;

  @override
  void dispose() {
    _address.dispose();
    _addressFocus.dispose();
    super.dispose();
  }

  bool get _canSubmit => !_busy && _address.text.trim().isNotEmpty;

  /// One request at a time: a second tap, or the keyboard's action, while one runs does nothing.
  Future<void> _connect() async {
    if (!_canSubmit) {
      return;
    }
    setState(() {
      _busy = true;
      _error = null;
    });
    _handle(await widget.registry.add(_address.text.trim()));
  }

  void _handle(AddServerResult result) {
    if (!mounted) {
      return;
    }
    switch (result) {
      case AddServerRejected(:final problem):
        _fail(_messageFor(problem));
      case ServerAdded() || ServerSwitchRequired():
        setState(() => _busy = false);
    }
  }

  void _fail(String message) {
    setState(() {
      _busy = false;
      _error = message;
    });
    _addressFocus.requestFocus();
    unawaited(
      SemanticsService.sendAnnouncement(
        View.of(context),
        message,
        Directionality.of(context),
        assertiveness: Assertiveness.assertive,
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    return Scaffold(
      body: SafeArea(
        child: Center(
          child: SingleChildScrollView(
            padding: EdgeInsets.all(tokens.space6),
            child: ConstrainedBox(
              constraints: BoxConstraints(maxWidth: tokens.breakpointCompact),
              child: _form(context, tokens),
            ),
          ),
        ),
      ),
    );
  }

  Widget _form(BuildContext context, StubeTokens tokens) {
    final text = Theme.of(context).textTheme;
    return Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.start,
      children: <Widget>[
        Semantics(
          header: true,
          child: Text('Find your Stube', style: text.titleLarge),
        ),
        SizedBox(height: tokens.space2),
        Text(
          'Enter the address of your Stube server. Your photos stay on it.',
          style: text.bodyLarge,
        ),
        SizedBox(height: tokens.space6),
        TextField(
          controller: _address,
          focusNode: _addressFocus,
          readOnly: _busy,
          keyboardType: TextInputType.url,
          autofillHints: const [AutofillHints.url],
          autocorrect: false,
          textInputAction: TextInputAction.go,
          onChanged: (_) => setState(() => _error = null),
          onSubmitted: (_) => _connect(),
          decoration: InputDecoration(
            labelText: 'Server address',
            hintText: 'home.example.org',
            errorText: _error,
            errorMaxLines: 4,
          ),
        ),
        SizedBox(height: tokens.space4),
        FilledButton(
          onPressed: _canSubmit ? _connect : null,
          style: _target(),
          child: Text(_busy ? 'Connecting…' : 'Connect'),
        ),
      ],
    );
  }
}

/// A button at least as large as the platform's minimum touch target.
ButtonStyle _target() => ButtonStyle(
  minimumSize: const WidgetStatePropertyAll(
    Size(kMinInteractiveDimension, kMinInteractiveDimension),
  ),
  tapTargetSize: MaterialTapTargetSize.padded,
);

/// What the person reads for each reason the registry refused an address.
String _messageFor(AddServerProblem problem) => switch (problem) {
  AddServerProblem.httpsRequired =>
    'This address is not secure. Use one that starts with https://.',
  AddServerProblem.notAStubeServer => 'No Stube server answered at this address. Check the spelling and try again.',
  AddServerProblem.signInConfigurationInvalid => 'This server answered, but its sign-in setup is not valid, so the app cannot trust it.',
  AddServerProblem.unreachable => 'The app could not reach this server. Check the address and your connection, then try again.',
};
