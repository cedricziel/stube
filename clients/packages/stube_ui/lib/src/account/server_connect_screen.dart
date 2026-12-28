import 'dart:async';
import 'dart:io' show TlsException;

import 'package:flutter/semantics.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';

import '../layout/stube_action_page.dart';
import '../layout/stube_choice_sheet.dart';
import '../layout/touch_target.dart';
import '../states/stube_message_block.dart';
import '../theme/tokens.dart';
import 'found_server_scope.dart';
import 'invitation_link.dart';
import 'server_switch_dialog.dart';
import 'welcome_page.dart';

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
    this.intro =
        'Type the address you use at home. Whoever set up Stube can tell you.',
    this.notice,
    this.welcome,
    this.openLink,
    this.onAdded,
    this.onBack,
    this.onGuestUpload,
    this.holdBack = false,
    this.showSavedServers = false,
    this.onCopySavedServer,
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

  /// What the page says under its heading.
  final String intro;

  /// Why the person is here instead of signed in, when the app sent them back; null otherwise.
  final String? notice;

  /// What a first launch says before the address form, which then has a Back to it; null opens
  /// the form at once. The app decides: only someone with nothing set up and no [notice] or
  /// [onBack] is new.
  final ({String title, String line})? welcome;

  /// Opens a pasted invitation in the person's browser; true when the browser took it. The
  /// welcome offers the invitation link only with one. The link is a secret: it goes to this
  /// and nowhere else.
  final Future<bool> Function(Uri link)? openLink;

  /// Called with a server the registry saved, before the sign-in step shows. What it returns is
  /// said quietly on that step; null says nothing.
  final Future<String?> Function(Server server)? onAdded;

  /// Leaves for the page the person came from, without asking any server; null shows no back
  /// button (there is nowhere to go back to).
  ///
  /// While a server is being added, neither the button nor the system's back leaves: the save
  /// cannot be called off once it is sent, so leaving would drop its result.
  final VoidCallback? onBack;

  /// Opens a guest request without registering a server.
  final VoidCallback? onGuestUpload;

  /// Whether something that cannot be called off is running on the page, such as a sign-in being
  /// kept: neither the button nor the system's back leaves until it is done.
  final bool holdBack;

  /// Offer the registry's saved origins as editable suggestions.
  final bool showSavedServers;

  /// Copies a saved origin after the picker closes, leaving the field alone.
  final void Function(BuildContext context, String origin)? onCopySavedServer;

  /// What the address field starts with, so what was typed survives a trip away and back.
  final String initialAddress;

  /// Told what the field holds as it changes, and an empty string once a server was saved.
  final ValueChanged<String>? onAddressChanged;

  @override
  State<ServerConnectScreen> createState() => _ServerConnectScreenState();
}

/// Where somebody who is not yet at a server is.
enum _Step { welcome, address, invitation }

class _ServerConnectScreenState extends State<ServerConnectScreen> {
  late final _address = TextEditingController(text: widget.initialAddress);
  final _addressFocus = FocusNode();
  final _invitation = TextEditingController();
  final _welcomeFocus = FocusNode();
  final _headingFocus = FocusNode();

  /// The welcome is skipped when the app gives none.
  _Step _step = _Step.welcome;
  bool _busy = false;
  String? _error;
  Server? _connected;
  String? _addedNotice;

  @override
  void dispose() {
    _address.dispose();
    _addressFocus.dispose();
    _invitation.dispose();
    _welcomeFocus.dispose();
    _headingFocus.dispose();
    super.dispose();
  }

  bool get _inviting => _step == _Step.invitation;

  TextEditingController get _entry => _inviting ? _invitation : _address;

  bool get _canSubmit => !_busy && _entry.text.trim().isNotEmpty;

  /// One request at a time: a second tap, or the keyboard's action, while one runs does nothing.
  ///
  /// However the request ends, busy is released and the field is editable again; a completion
  /// that arrives after the screen is gone is ignored.
  Future<void> _connect() async {
    if (!_canSubmit) {
      return;
    }
    Uri? link;
    var address = _address.text.trim();
    if (_inviting) {
      link = invitationLink(_invitation.text, widget.registry.allowsOrigin);
      if (link == null) {
        _fail("That isn't an invitation link. Paste the whole link.");
        return;
      }
      // Only the origin: the rest of the link is the secret.
      address = link.origin;
    }
    setState(() {
      _busy = true;
      _error = null;
    });
    try {
      final AddServerResult result;
      try {
        result = await widget.registry.add(address);
      } on Object catch (error) {
        if (mounted) {
          _fail(_unexpectedMessage(error));
        }
        return;
      }
      if (mounted) {
        await _handle(result, link);
      }
    } finally {
      if (mounted && _busy) {
        setState(() => _busy = false);
      }
    }
  }

  Future<void> _handle(AddServerResult result, Uri? link) async {
    switch (result) {
      case ServerAdded(:final server):
        // Only at the server that was saved: a confirmed move leaves the pasted origin declined.
        if (link != null &&
            !await _open(
              server.origin.replace(pathSegments: link.pathSegments),
            )) {
          if (mounted) {
            _fail("Couldn't open your browser. Try again.");
          }
          return;
        }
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
          _invitation.clear();
          setState(() {
            _connected = server;
            _addedNotice = link == null
                ? said
                : "When you've joined, come back here and sign in.";
            _step = _Step.address;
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
            await _handle(switched, link);
          }
        } else {
          _addressFocus.requestFocus();
        }
    }
  }

  Future<bool> _open(Uri link) async {
    try {
      return await widget.openLink!(link);
    } on Object {
      // A platform error can quote the link, so none of it is shown or logged.
      return false;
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

  Future<void> _chooseServer() async {
    final origins = [
      for (final server in widget.registry.servers)
        canonicalOrigin(server.origin).toString(),
    ];
    final choice =
        await showStubeChoiceSheet<String, ({String address, bool copy})>(
          context: context,
          title: 'Saved servers',
          choices: origins,
          labelOf: (origin) => origin,
          filterLabel: 'Filter servers',
          clearTooltip: 'Clear server filter',
          emptyMessage: 'No matching servers',
          row: (context, origin) => ListTile(
            title: Text(origin),
            onTap: () =>
                Navigator.of(context).pop((address: origin, copy: false)),
            trailing: widget.onCopySavedServer == null
                ? null
                : IconButton(
                    tooltip: 'Copy $origin',
                    icon: const Icon(Icons.copy),
                    onPressed: () =>
                        Navigator.of(context)
                            .pop((address: origin, copy: true)),
                  ),
          ),
        );
    if (!mounted || choice == null || _busy) return;
    final address = choice.address;
    if (choice.copy) {
      widget.onCopySavedServer?.call(context, address);
      return;
    }
    _address.value = TextEditingValue(
      text: address,
      selection: TextSelection.collapsed(offset: address.length),
    );
    setState(() => _error = null);
    widget.onAddressChanged?.call(address);
  }

  void _go(_Step step) {
    _invitation.clear();
    setState(() {
      _step = step;
      _error = null;
    });
    // Once the page it belongs to is built.
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) {
        (step == _Step.welcome ? _welcomeFocus : _headingFocus).requestFocus();
      }
    });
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
    final welcome = widget.welcome;
    if (welcome != null && _step == _Step.welcome && connected == null) {
      return Scaffold(
        body: WelcomePage(
          title: welcome.title,
          line: welcome.line,
          headingFocus: _welcomeFocus,
          onConnect: () => _go(_Step.address),
          onInvitation: widget.openLink == null
              ? null
              : () => _go(_Step.invitation),
          onGuestUpload: widget.holdBack ? null : widget.onGuestUpload,
        ),
      );
    }
    final onBack = _inviting
        ? () => _go(_Step.welcome)
        : widget.onBack ??
              (welcome != null &&
                      connected == null &&
                      widget.registry.servers.isEmpty
                  ? () => _go(_Step.welcome)
                  : null);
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
      body: connected == null
          ? _inviting
                ? _invitationPage(context, tokens)
                : _formPage(context, tokens)
          : FoundServerScope(
              child: widget.signIn(
                connected,
                'Find your Stube',
                _addedNotice,
                _useAnotherAddress,
              ),
            ),
    );
  }

  /// The address form: what the person reads and types scrolls, and Connect stays in an action
  /// region at the bottom of the screen that the keyboard lifts rather than covers.
  Widget _formPage(BuildContext context, StubeTokens tokens) {
    final text = Theme.of(context).textTheme;
    return StubeActionPage(
      body: _form(context, tokens, text),
      actions: <Widget>[
        FilledButton(
          onPressed: _canSubmit ? _connect : null,
          child: Text(_busy ? 'Connecting…' : 'Connect'),
        ),
        if (widget.onGuestUpload case final open?)
          TextButton(
            onPressed: _busy || widget.holdBack ? null : open,
            child: const Text('Send a file as a guest'),
          ),
      ],
    );
  }

  /// The invitation link: pasted by the person, never filled in for them.
  Widget _invitationPage(BuildContext context, StubeTokens tokens) {
    final theme = Theme.of(context);
    final text = theme.textTheme;
    return StubeActionPage(
      body: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.start,
        children: <Widget>[
          _heading(tokens, text, 'Use your invitation'),
          Text(
            'Paste the link you were sent. You join in your browser.',
            style: text.bodyLarge,
          ),
          SizedBox(height: tokens.space6),
          _field(
            context,
            controller: _invitation,
            label: 'Invitation link',
            // The keyboard must not learn or suggest a secret.
            secret: true,
            onChanged: (_) {},
          ),
        ],
      ),
      actions: <Widget>[
        FilledButton(
          onPressed: _canSubmit ? _connect : null,
          child: Text(_busy ? 'Opening…' : 'Open invitation'),
        ),
      ],
    );
  }

  Widget _heading(StubeTokens tokens, TextTheme text, String title) => Padding(
    padding: EdgeInsets.only(bottom: tokens.space2),
    child: Focus(
      focusNode: _headingFocus,
      child: Semantics(
        header: true,
        child: Text(title, style: text.titleLarge),
      ),
    ),
  );

  /// One line of typed input, with the error where a screen reader lands.
  Widget _field(
    BuildContext context, {
    required TextEditingController controller,
    required String label,
    required ValueChanged<String> onChanged,
    String? hint,
    Widget? prefix,
    bool secret = false,
    Iterable<String>? autofillHints,
  }) => Semantics(
    hint: _error,
    validationResult: _error == null
        ? SemanticsValidationResult.none
        : SemanticsValidationResult.invalid,
    child: TextField(
      // A field of its own, so the keyboard never carries one page's text to the other.
      key: ValueKey(label),
      controller: controller,
      focusNode: _addressFocus,
      readOnly: _busy,
      keyboardType: TextInputType.url,
      autofillHints: autofillHints,
      autocorrect: false,
      enableSuggestions: !secret,
      enableIMEPersonalizedLearning: !secret,
      textInputAction: TextInputAction.go,
      onChanged: (value) {
        onChanged(value);
        setState(() => _error = null);
      },
      onSubmitted: (_) => _connect(),
      decoration: InputDecoration(
        labelText: label,
        hintText: hint,
        prefix: prefix,
        error: _error == null
            ? null
            // Visual only: the field itself carries the message as its hint and says it is
            // invalid, so a screen reader reads it once, where focus lands.
            : ExcludeSemantics(
                child: StubeMessageBlock.error(message: _error!),
              ),
      ),
    ),
  );

  Widget _form(BuildContext context, StubeTokens tokens, TextTheme text) {
    return Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.start,
      children: <Widget>[
        _heading(tokens, text, 'Find your Stube'),
        Text(widget.intro, style: text.bodyLarge),
        if (widget.notice case final notice?) ...<Widget>[
          SizedBox(height: tokens.space4),
          Semantics(
            liveRegion: true,
            child: StubeMessageBlock.info(message: notice),
          ),
        ],
        SizedBox(height: tokens.space6),
        _field(
          context,
          controller: _address,
          label: 'Server address',
          hint: 'home.example.org',
          autofillHints: const [AutofillHints.url],
          prefix: _address.text.contains('://')
              ? null
              : Text(
                  'https://',
                  style: text.bodyLarge?.copyWith(
                    color: Theme.of(context).colorScheme.onSurfaceVariant,
                  ),
                ),
          onChanged: (value) => widget.onAddressChanged?.call(value),
        ),
        if (widget.showSavedServers && widget.registry.servers.isNotEmpty)
          TextButton(
            onPressed: _busy ? null : _chooseServer,
            child: const Text('Saved servers'),
          ),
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
