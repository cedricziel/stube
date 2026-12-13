import 'dart:async';
import 'dart:io' show TlsException;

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
  final _resultFocus = FocusNode();
  bool _busy = false;
  String? _error;
  Server? _connected;

  @override
  void dispose() {
    _address.dispose();
    _addressFocus.dispose();
    _resultFocus.dispose();
    super.dispose();
  }

  bool get _canSubmit => !_busy && _address.text.trim().isNotEmpty;

  /// One request at a time: a second tap, or the keyboard's action, while one runs does nothing.
  ///
  /// However the request ends, busy is released and the field is editable again; a completion
  /// that arrives after the screen is gone is ignored.
  Future<void> _connect() async {
    if (!_canSubmit) {
      return;
    }
    setState(() {
      _busy = true;
      _error = null;
    });
    try {
      final AddServerResult result;
      try {
        result = await widget.registry.add(_address.text.trim());
      } on Object catch (error) {
        if (mounted) {
          _fail(_unexpectedMessage(error));
        }
        return;
      }
      if (mounted) {
        await _handle(result);
      }
    } finally {
      if (mounted && _busy) {
        setState(() => _busy = false);
      }
    }
  }

  Future<void> _handle(AddServerResult result) async {
    switch (result) {
      case ServerAdded(:final server):
        setState(() => _connected = server);
        _resultFocus.requestFocus();
      case AddServerRejected(:final problem):
        _fail(_messageFor(problem));
      case ServerSwitchRequired():
        final confirmed = await showDialog<bool>(
          context: context,
          barrierDismissible: false,
          builder: (context) => _SwitchDialog(proposal: result),
        );
        if (!mounted) {
          return;
        }
        if (confirmed ?? false) {
          final AddServerResult switched;
          try {
            switched = await widget.registry.confirmSwitch(result);
          } on Object catch (error) {
            if (mounted) {
              _fail(_unexpectedMessage(error));
            }
            return;
          }
          if (mounted) {
            await _handle(switched);
          }
        } else {
          _addressFocus.requestFocus();
        }
    }
  }

  void _fail(String message) {
    setState(() => _error = message);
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

  void _useAnotherAddress() {
    setState(() => _connected = null);
    _addressFocus.requestFocus();
  }

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final connected = _connected;
    return Scaffold(
      body: SafeArea(
        child: Center(
          child: SingleChildScrollView(
            padding: EdgeInsets.all(tokens.space6),
            child: ConstrainedBox(
              constraints: BoxConstraints(maxWidth: tokens.breakpointCompact),
              child: connected == null
                  ? _form(context, tokens)
                  : _result(context, tokens, connected),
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

  Widget _result(BuildContext context, StubeTokens tokens, Server server) {
    final text = Theme.of(context).textTheme;
    final name = server.info.name.trim();
    return Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.start,
      children: <Widget>[
        Focus(
          focusNode: _resultFocus,
          child: Semantics(
            header: true,
            liveRegion: true,
            child: Text(
              'Connected to ${canonicalOrigin(server.origin)}',
              style: text.titleLarge,
            ),
          ),
        ),
        if (name.isNotEmpty) ...<Widget>[
          SizedBox(height: tokens.space2),
          Text(name, style: text.bodyLarge),
        ],
        SizedBox(height: tokens.space6),
        FilledButton(
          onPressed: null,
          style: _target(),
          child: const Text('Sign in'),
        ),
        SizedBox(height: tokens.space2),
        Text('Sign-in comes in the next update.', style: text.bodyMedium),
        SizedBox(height: tokens.space4),
        TextButton(
          onPressed: _useAnotherAddress,
          style: _target(),
          child: const Text('Use a different address'),
        ),
      ],
    );
  }
}

/// The server asked to be reached at another public address; the person decides.
class _SwitchDialog extends StatelessWidget {
  const _SwitchDialog({required this.proposal});

  final ServerSwitchRequired proposal;

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final entered = canonicalOrigin(proposal.enteredOrigin);
    final public = canonicalOrigin(proposal.publicUrl);
    return AlertDialog(
      title: const Text('Use the server’s public address?'),
      scrollable: true,
      // The choices live in the scrolling content: at large text sizes a long origin makes the
      // "Use" label taller than the screen, and fixed actions could not scroll.
      content: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: <Widget>[
          Text('You entered:', style: Theme.of(context).textTheme.bodySmall),
          Text('$entered'),
          SizedBox(height: tokens.space3),
          Text(
            'The server says its public address is:',
            style: Theme.of(context).textTheme.bodySmall,
          ),
          Text('$public'),
          SizedBox(height: tokens.space6),
          FilledButton(
            onPressed: () => Navigator.of(context).pop(true),
            style: _target(),
            child: Text('Use $public'),
          ),
          SizedBox(height: tokens.space2),
          TextButton(
            onPressed: () => Navigator.of(context).pop(false),
            style: _target(),
            child: const Text('Cancel'),
          ),
        ],
      ),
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

/// What the person reads when something the registry does not map goes wrong; never the
/// exception's own text, which can name hosts and certificates.
String _unexpectedMessage(Object error) => error is TlsException
    ? 'This server\'s security certificate can\'t be trusted.'
    : 'Couldn\'t connect to this server. Try again.';

/// What the person reads for each reason the registry refused an address.
String _messageFor(AddServerProblem problem) => switch (problem) {
  AddServerProblem.httpsRequired =>
    'This address is not secure. Use one that starts with https://.',
  AddServerProblem.notAStubeServer => 'No Stube server answered at this address. Check the spelling and try again.',
  AddServerProblem.signInConfigurationInvalid => 'This server answered, but its sign-in setup is not valid, so the app cannot trust it.',
  AddServerProblem.unreachable => 'The app could not reach this server. Check the address and your connection, then try again.',
};
