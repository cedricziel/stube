import 'dart:async';

import 'package:flutter/semantics.dart';
import 'package:flutter/services.dart' show LogicalKeyboardKey;
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'copy_address_button.dart';
import 'files_link.dart';
import 'private_link.dart';
import 'share_address_button.dart';
import 'shared_link.dart';
import 'texts/hub_texts.dart';

/// Settings → Open a link (mobile-apps task 26.1a): the person pastes an app address
/// or a Files folder or file link from their own server.
///
/// The page reads nothing the person did not type or paste into its field: no clipboard read, no
/// automatic paste. [open] decides everything and returns null when the link was shown, in which
/// case the page closes, or the words that say why not, which stay beside the field with the
/// text still there to correct. Needs the Stube theme above it.
class OpenLinkPage extends StatefulWidget {
  /// Creates the page for the server at [serverOrigin]; [sharedText] is a text another app shared,
  /// put in the field for the person to check, never opened by itself.
  const OpenLinkPage({
    required this.serverOrigin,
    required this.hostsFiles,
    required this.open,
    required this.appNameForAddress,
    this.hostsPhotos = false,
    this.hostsMusic = false,
    this.namesItem,
    this.sharedText,
    super.key,
  });

  /// Whether this household can open Files object links in Hub.
  final bool hostsFiles;

  /// Whether this household can open Photos links in Hub.
  final bool hostsPhotos;

  /// Whether this household can open track links in Music.
  final bool hostsMusic;

  /// Whether a text is the address of a task list or an appointment that Hub can open.
  final bool Function(String text)? namesItem;

  /// The enabled tab matching this exact address on the signed-in server.
  final String? Function(String text) appNameForAddress;

  /// The signed-in server's origin for checking the link before copying.
  final Uri serverOrigin;

  /// Text another app shared to Hub; the field starts with it and nothing opens until Open.
  final String? sharedText;

  /// Opens the pasted text; null on success, else the message to show.
  final Future<String?> Function(String text) open;

  @override
  State<OpenLinkPage> createState() => _OpenLinkPageState();
}

class _OpenLinkPageState extends State<OpenLinkPage> with AddressSharing {
  // Android reserves an empty delivery for a share too large to send to Dart.
  late final bool _tooLong =
      widget.sharedText == '' || (widget.sharedText?.length ?? 0) > 2048;
  late final _link = TextEditingController(
    text: _tooLong ? null : widget.sharedText,
  );
  final _focus = FocusNode();
  late String? _error = _tooLong ? HubTexts.of(context).sharedTooLong : null;
  bool _busy = false;
  bool _edited = false;

  @override
  void dispose() {
    _link.dispose();
    _focus.dispose();
    super.dispose();
  }

  void _clearLink() {
    _link.clear();
    setState(() => _error = null);
    _focus.requestFocus();
  }

  // Only edits come from the person. The platform already decoded the initial share.
  bool get _shortcut => _edited && PrivateLink.startsLikeWrapper(_link.text);

  Widget? _addressActions(TargetPlatform platform) {
    if (_busy ||
        _error != null ||
        (platform != TargetPlatform.iOS &&
            platform != TargetPlatform.android)) {
      return null;
    }
    final app = widget.appNameForAddress(_link.text);
    final Uri address;
    final String name;
    if (app != null) {
      address = Uri.parse(_link.text.trim());
      name = app;
    } else {
      if (!widget.hostsFiles) return null;
      final (file, _) = FilesLink.parse(_link.text, widget.serverOrigin);
      if (file == null) return null;
      address = canonicalOrigin(widget.serverOrigin)
          .replace(path: '/app${file.route}');
      name = HubTexts.of(context).fileOrFolder(folder: file.kind == 'folder');
    }
    final shortcut = PrivateLink.shortcut(address);
    if (shortcut == null) return null;
    final web = address.toString();
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Wrap(
          crossAxisAlignment: WrapCrossAlignment.center,
          children: [
            CopyAddressButton(address: web, appName: name),
            shareAddressButton(web, appName: name),
            CopyAddressButton.shortcut(address: shortcut, appName: name),
          ],
        ),
        ?shareError(web),
      ],
    );
  }

  void _reviewShortcut() {
    final web = PrivateLink.webUrl(_link.text);
    final uri = web == null ? null : Uri.tryParse(web);
    if (web == null ||
        uri == null ||
        (uri.scheme != 'https' && uri.scheme != 'http') ||
        uri.host.isEmpty) {
      setState(() => _error = HubTexts.of(context).linkNotForHub);
      _focus.requestFocus();
      return;
    }
    _showAddress(web);
  }

  String? _addressInMessage() {
    if (_busy) return null;
    final address = addressInMessage(_link.text);
    if (address == null) return null;
    if (widget.appNameForAddress(address) != null) return address;
    if (widget.hostsMusic &&
        musicTrackPath(address, widget.serverOrigin) != null) {
      return address;
    }
    if (widget.hostsPhotos &&
        photosLinkPath(address, widget.serverOrigin) != null) {
      return address;
    }
    if (widget.namesItem?.call(address) ?? false) return address;
    if (!widget.hostsFiles) return null;
    final (file, _) = FilesLink.parse(address, widget.serverOrigin);
    return file == null ? null : address;
  }

  void _showAddress(String web) {
    // Keep the origin visible even for a long Files path.
    _link.value = TextEditingValue(
      text: web,
      selection: const TextSelection.collapsed(offset: 0),
    );
    setState(() => _error = null);
    _focus.requestFocus();
  }

  Future<void> _submit() async {
    if (_busy) return;
    if (_shortcut) {
      _reviewShortcut();
      return;
    }
    setState(() {
      _busy = true;
      _error = null;
    });
    final failure = HubTexts.of(context).linkNotOpened;
    String? message;
    try {
      message = await widget.open(_link.text);
    } on Object {
      message = failure;
    }
    if (!mounted) return;
    if (message == null) {
      Navigator.of(context).pop();
      return;
    }
    setState(() {
      _busy = false;
      _error = message;
    });
    _focus.requestFocus();
  }

  @override
  Widget build(BuildContext context) {
    return StubeTranslated(
      child: Scaffold(
        appBar: AppBar(title: Text(HubTexts.of(context).openLink)),
        body: CallbackShortcuts(
          bindings: {
            if (!_busy && _link.text.isNotEmpty)
              const SingleActivator(LogicalKeyboardKey.escape): _clearLink,
          },
          child: Builder(builder: _reviewForm),
        ),
      ),
    );
  }

  Widget _reviewForm(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final text = Theme.of(context).textTheme;
    final says = HubTexts.of(context);
    final error = _error;
    return StubeActionPage(
      body: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: <Widget>[
          Text(
            says.linkIntro(
              host: widget.serverOrigin.host,
              shared: widget.sharedText != null,
              files: widget.hostsFiles,
              photos: widget.hostsPhotos,
              music: widget.hostsMusic,
            ),
            style: text.bodyLarge,
          ),
          SizedBox(height: tokens.space6),
          Semantics(
            hint: error,
            validationResult: error == null
                ? SemanticsValidationResult.none
                : SemanticsValidationResult.invalid,
            child: TextField(
              controller: _link,
              focusNode: _focus,
              readOnly: _busy,
              keyboardType: TextInputType.url,
              // A single-line field silently joins pasted URL fragments.
              maxLines: 4,
              minLines: 1,
              autocorrect: false,
              enableSuggestions: false,
              textInputAction: TextInputAction.go,
              onChanged: (_) => setState(() {
                _edited = true;
                _error = null;
              }),
              onSubmitted: (_) => unawaited(_submit()),
              decoration: InputDecoration(
                labelText: says.link,
                suffixIcon: _link.text.isEmpty
                    ? null
                    : IconButton(
                        tooltip: says.clearLink,
                        onPressed: _busy ? null : _clearLink,
                        icon: const StubeIcon('close'),
                      ),
                hintText: 'https://${widget.serverOrigin.host}/app/…',
                error: error == null
                    ? null
                    // Visual only: the field carries the message as its hint and says it is
                    // invalid, so a screen reader reads it once, where focus lands.
                    : ExcludeSemantics(
                        child: StubeMessageBlock.error(message: error),
                      ),
              ),
            ),
          ),
          if (_addressInMessage() case final address?)
            TextButton(
              onPressed: () => _showAddress(address),
              child: Text(says.useLinkOnly),
            ),
          ?_addressActions(Theme.of(context).platform),
        ],
      ),
      actions: <Widget>[
        FilledButton(
          onPressed: _busy ? null : () => unawaited(_submit()),
          child: Text(
            _busy
                ? says.opening
                : _shortcut
                ? says.reviewShortcut
                : says.open,
          ),
        ),
      ],
    );
  }
}
