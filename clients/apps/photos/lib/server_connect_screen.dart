import 'dart:async';
import 'dart:io' show TlsException;

import 'package:flutter/semantics.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'server_switch_dialog.dart';
import 'touch_target.dart';

/// The first screen: the person types the address of their Stube server and the app checks it
/// (mobile-apps group 17, "Find your Stube").
///
/// Everything it learns comes from the [ServerRegistry]; it handles no token and starts no
/// sign-in. A successful connect only says which server the app is talking to.
class ServerConnectScreen extends StatefulWidget {
  /// Creates the screen over [registry].
  const ServerConnectScreen({
    required this.registry,
    required this.signIn,
    this.notice,
    this.onAdded,
    this.onBack,
    this.holdBack = false,
    this.initialAddress = '',
    this.onAddressChanged,
    super.key,
  });

  /// Fetches and validates the server at the entered address.
  final ServerRegistry registry;

  /// The sign-in step for a server that was just connected, with its [title] and quiet [notice];
  /// [useAnotherAddress] goes back to the address form.
  final Widget Function(
    Server server,
    String title,
    String? notice,
    VoidCallback useAnotherAddress,
  )
  signIn;

  /// Why the person is here instead of signed in, when the app sent them back; null otherwise.
  final String? notice;

  /// Called with a server the registry saved, before the sign-in step shows. What it returns is
  /// said quietly on that step; null says nothing.
  final Future<String?> Function(Server server)? onAdded;

  /// Leaves for the page the person came from, without asking any server; null shows no back
  /// button (there is nowhere to go back to).
  ///
  /// While a server is being added, neither the button nor the system's back leaves: the save
  /// cannot be called off once it is sent, so leaving would drop its result.
  final VoidCallback? onBack;

  /// Whether something that cannot be called off is running on the page, such as a sign-in being
  /// kept: neither the button nor the system's back leaves until it is done.
  final bool holdBack;

  /// What the address field starts with, so what was typed survives a trip away and back.
  final String initialAddress;

  /// Told what the field holds as it changes, and an empty string once a server was saved.
  final ValueChanged<String>? onAddressChanged;

  @override
  State<ServerConnectScreen> createState() => _ServerConnectScreenState();
}

class _ServerConnectScreenState extends State<ServerConnectScreen> {
  late final _address = TextEditingController(text: widget.initialAddress);
  final _addressFocus = FocusNode();
  bool _busy = false;
  String? _error;
  Server? _connected;
  String? _addedNotice;

  @override
  void dispose() {
    _address.dispose();
    _addressFocus.dispose();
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
        String? said;
        try {
          said = await widget.onAdded?.call(server);
        } on Object {
          // What the caller does with a saved server must not undo the save.
          said = null;
        }
        if (mounted) {
          widget.onAddressChanged?.call('');
          _address.clear();
          setState(() {
            _connected = server;
            _addedNotice = said;
          });
        }
      case AddServerRejected(:final problem, :final origin):
        _fail(_messageFor(problem, origin));
      case ServerSwitchRequired():
        final confirmed = await showDialog<bool>(
          context: context,
          barrierDismissible: false,
          builder: (context) => ServerSwitchDialog(proposal: result),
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
    setState(() {
      _connected = null;
      _addedNotice = null;
    });
    _addressFocus.requestFocus();
  }

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final connected = _connected;
    final onBack = widget.onBack;
    return PopScope(
      canPop: onBack == null && !_busy && !widget.holdBack,
      onPopInvokedWithResult: (didPop, _) {
        if (!didPop && !_busy && !widget.holdBack) {
          onBack?.call();
        }
      },
      child: _scaffold(context, tokens, connected, onBack),
    );
  }

  Widget _scaffold(
    BuildContext context,
    StubeTokens tokens,
    Server? connected,
    VoidCallback? onBack,
  ) {
    return Scaffold(
      appBar: onBack == null
          ? null
          : AppBar(
              leading: IconButton(
                icon: const BackButtonIcon(),
                tooltip: MaterialLocalizations.of(context).backButtonTooltip,
                onPressed: _busy || widget.holdBack ? null : onBack,
                style: touchTarget(),
              ),
            ),
      body: SafeArea(
        child: connected == null
            ? _formPage(context, tokens)
            : Center(
                child: SingleChildScrollView(
                  padding: EdgeInsets.all(tokens.space6),
                  child: ConstrainedBox(
                    constraints: BoxConstraints(
                      maxWidth: tokens.breakpointCompact,
                    ),
                    child: widget.signIn(
                      connected,
                      'Connected to ${canonicalOrigin(connected.origin)}',
                      _addedNotice,
                      _useAnotherAddress,
                    ),
                  ),
                ),
              ),
      ),
    );
  }

  /// The address form: what the person reads and types scrolls, and Connect stays in an action
  /// region at the bottom of the screen. The scaffold lifts the region above the keyboard, so the
  /// action is never hidden by it.
  Widget _formPage(BuildContext context, StubeTokens tokens) {
    final text = Theme.of(context).textTheme;
    return Column(
      children: <Widget>[
        Expanded(
          child: SingleChildScrollView(
            padding: EdgeInsets.all(tokens.space6),
            child: Align(
              alignment: Alignment.topCenter,
              child: ConstrainedBox(
                constraints: BoxConstraints(maxWidth: tokens.breakpointCompact),
                child: _form(context, tokens, text),
              ),
            ),
          ),
        ),
        Padding(
          padding: EdgeInsets.fromLTRB(
            tokens.space6,
            tokens.space2,
            tokens.space6,
            tokens.space4,
          ),
          child: Center(
            child: ConstrainedBox(
              constraints: BoxConstraints(maxWidth: tokens.breakpointCompact),
              child: SizedBox(
                width: double.infinity,
                child: FilledButton(
                  onPressed: _canSubmit ? _connect : null,
                  style: touchTarget().merge(
                    ButtonStyle(
                      minimumSize: WidgetStatePropertyAll(
                        Size.fromHeight(tokens.controlLg),
                      ),
                    ),
                  ),
                  child: Text(_busy ? 'Connecting…' : 'Connect'),
                ),
              ),
            ),
          ),
        ),
      ],
    );
  }

  Widget _form(BuildContext context, StubeTokens tokens, TextTheme text) {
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
        if (widget.notice case final notice?) ...<Widget>[
          SizedBox(height: tokens.space4),
          Semantics(
            liveRegion: true,
            child: _MessageBlock(icon: 'info', message: notice),
          ),
        ],
        SizedBox(height: tokens.space6),
        Semantics(
          hint: _error,
          validationResult: _error == null
              ? SemanticsValidationResult.none
              : SemanticsValidationResult.invalid,
          child: TextField(
            controller: _address,
            focusNode: _addressFocus,
            readOnly: _busy,
            keyboardType: TextInputType.url,
            autofillHints: const [AutofillHints.url],
            autocorrect: false,
            textInputAction: TextInputAction.go,
            onChanged: (value) {
              widget.onAddressChanged?.call(value);
              setState(() => _error = null);
            },
            onSubmitted: (_) => _connect(),
            decoration: InputDecoration(
              labelText: 'Server address',
              hintText: 'home.example.org',
              prefix: _address.text.contains('://')
                  ? null
                  : Text(
                      'https://',
                      style: text.bodyLarge?.copyWith(
                        color: Theme.of(context).colorScheme.onSurfaceVariant,
                      ),
                    ),
              error: _error == null
                  ? null
                  // Visual only: the field itself carries the message as its hint and says it is
                  // invalid, so a screen reader reads it once, where focus lands.
                  : ExcludeSemantics(
                      child: _MessageBlock(
                        icon: 'error',
                        message: _error!,
                        isError: true,
                      ),
                    ),
            ),
          ),
        ),
      ],
    );
  }
}

/// A message under the field or the lead: an icon of the shared set and the words, so colour is
/// never the only thing that says what kind of message it is.
class _MessageBlock extends StatelessWidget {
  const _MessageBlock({
    required this.icon,
    required this.message,
    this.isError = false,
  });

  final String icon;
  final String message;
  final bool isError;

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final scheme = Theme.of(context).colorScheme;
    final color = isError ? scheme.error : scheme.onSurfaceVariant;
    final style = Theme.of(context).textTheme.bodyMedium
        ?.copyWith(color: color);
    return Row(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: <Widget>[
        StubeIcon(icon, size: tokens.iconSm, color: color),
        SizedBox(width: tokens.space2),
        Expanded(child: Text(message, style: style)),
      ],
    );
  }
}

/// What the person reads when something the registry does not map goes wrong; never the
/// exception's own text, which can name hosts and certificates.
String _unexpectedMessage(Object error) => error is TlsException
    ? 'This server\'s security certificate can\'t be trusted.'
    : 'Couldn\'t connect to this server. Try again.';

/// What the person reads for each reason the registry refused an address.
///
/// A server that could not be saved is named by its canonical origin, never by what was typed:
/// that can carry an invitation path, a query or a token.
String _messageFor(AddServerProblem problem, Uri? origin) => switch (problem) {
  AddServerProblem.storageFailed =>
    "Couldn't save ${origin == null ? 'this server' : canonicalOrigin(origin)} "
        'on this phone. Try again.',
  AddServerProblem.httpsRequired =>
    'This address is not secure. Use one that starts with https://.',
  AddServerProblem.notAStubeServer => 'No Stube server answered at this address. Check the spelling and try again.',
  AddServerProblem.signInConfigurationInvalid => 'This server answered, but its sign-in setup is not valid, so the app cannot trust it.',
  AddServerProblem.unreachable => 'The app could not reach this server. Check the address and your connection, then try again.',
};
