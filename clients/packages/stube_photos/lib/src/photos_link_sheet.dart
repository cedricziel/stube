import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';
import 'package:share_plus/share_plus.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'photos_link_problem.dart';
import 'texts/viewer_words.dart';

/// The system share sheet, for the address of a link.
abstract interface class PhotosLinkSharer {
  /// Whether this device has one.
  bool get available;

  /// Offers [url] and nothing else, and says whether it was handed to somewhere.
  Future<bool> share(String url, {Rect? origin});
}

/// The share sheets of Android and iOS, through `share_plus`.
class SharePlusLinkSharer implements PhotosLinkSharer {
  /// Creates the platform sharer.
  const SharePlusLinkSharer();

  @override
  bool get available =>
      !kIsWeb &&
      (defaultTargetPlatform == TargetPlatform.android ||
          defaultTargetPlatform == TargetPlatform.iOS);

  @override
  Future<bool> share(String url, {Rect? origin}) async {
    final result = await SharePlus.instance.share(
      ShareParams(text: url, sharePositionOrigin: origin),
    );
    return result.status == ShareResultStatus.success;
  }
}

/// How long a request to make a link may take before its answer counts as lost.
const _createTimeout = Duration(seconds: 30);

/// The shortest link password the server takes, in characters.
const _minPasswordChars = 12;

/// Makes a public link to one photo, and lists and ends those made before. The address and the
/// password live in this state alone.
class PhotosLinkSheet extends StatefulWidget {
  /// Creates the sheet for the photo [object].
  const PhotosLinkSheet({
    required this.sharing,
    required this.object,
    required this.motion,
    required this.sharer,
    required this.says,
    required this.onHeld,
    required this.onClose,
    this.now = DateTime.now,
    super.key,
  });

  /// The account's share routes.
  final SharingClient sharing;

  /// The global id of the photo.
  final String object;

  /// A Live Photo: the link shows its still alone.
  final bool motion;

  /// The system share sheet.
  final PhotosLinkSharer sharer;

  /// The words of the viewer.
  final ViewerWords says;

  /// Told whether leaving by accident would lose something.
  final ValueChanged<bool> onHeld;

  /// Leaves the sheet.
  final VoidCallback onClose;

  /// Where the time is read; a test passes a fake.
  final DateTime Function() now;

  @override
  State<PhotosLinkSheet> createState() => _PhotosLinkSheetState();
}

class _PhotosLinkSheetState extends State<PhotosLinkSheet> {
  final _password = TextEditingController();
  List<PublicLink>? _links;
  Object? _loadFailure;
  ({String id, String url})? _made;
  var _handedOn = false;
  var _formAsked = false;
  var _days = 7;
  var _busy = false;
  var _tooShort = false;
  String? _notice;

  ViewerWords get _says => widget.says;

  @override
  void initState() {
    super.initState();
    unawaited(_load());
  }

  @override
  void dispose() {
    _password.dispose();
    super.dispose();
  }

  /// Whether the fields for a new link are on screen.
  bool get _form {
    final links = _links;
    return _loadFailure == null &&
        _made == null &&
        links != null &&
        (links.isEmpty || _formAsked);
  }

  void _change(VoidCallback change) {
    if (!mounted) return;
    setState(change);
    widget.onHeld(
      _busy ||
          (_made != null && !_handedOn) ||
          (_form && _password.text.isNotEmpty),
    );
  }

  Future<void> _load() async {
    _change(() => _loadFailure = null);
    try {
      final links = await widget.sharing.myLinks(widget.object);
      _change(() => _links = links);
    } on Object catch (error) {
      _change(() => _loadFailure = error);
    }
  }

  Future<void> _create() async {
    if (_busy) return;
    final password = _password.text;
    if (password.isNotEmpty && password.runes.length < _minPasswordChars) {
      _change(() {
        _tooShort = true;
        _notice = null;
      });
      return;
    }
    _change(() {
      _busy = true;
      _notice = null;
    });
    try {
      final made = await widget.sharing
          .createLink(
            widget.object,
            expiresAt: widget
                .now()
                .add(Duration(days: _days))
                .toUtc()
                .toIso8601String(),
            password: password.isEmpty ? null : password,
          )
          .timeout(_createTimeout);
      if (!mounted) return;
      _password.clear();
      _change(() {
        _busy = false;
        _made = made;
        _handedOn = false;
        _formAsked = false;
      });
    } on Object catch (error) {
      // Only a refusal says that nothing was made.
      final refused = error is StubeProblem && error.status < 500;
      _change(() {
        _busy = false;
        _notice = refused ? _says.linkNotMade : _says.linkMayExist;
        // After a refusal the form stays, to try again from.
        _formAsked = refused;
      });
      if (!refused) await _load();
    }
  }

  Future<void> _send(BuildContext button) async {
    final box = button.findRenderObject()! as RenderBox;
    final made = _made!;
    final bool sent;
    try {
      sent = await widget.sharer.share(
        made.url,
        origin: box.localToGlobal(Offset.zero) & box.size,
      );
    } on Object catch (error) {
      // "Copy link" is still there.
      debugPrint('The share sheet did not open: ${error.runtimeType}');
      return;
    }
    if (sent && identical(made, _made)) _change(() => _handedOn = true);
  }

  Future<void> _copy() async {
    final made = _made!;
    await Clipboard.setData(ClipboardData(text: made.url));
    if (!identical(made, _made)) return;
    _change(() {
      _handedOn = true;
      _notice = _says.linkCopied;
    });
  }

  /// From the link just made back to the form.
  void _another() {
    _change(() {
      _made = null;
      _formAsked = true;
      _notice = null;
    });
    unawaited(_load());
  }

  Future<void> _end(String id) async {
    if (_busy) return;
    _change(() {
      _busy = true;
      _notice = null;
    });
    try {
      await widget.sharing.endLink(id);
      _change(() {
        _busy = false;
        _notice = _says.linkEnded;
        if (_made?.id == id) _made = null;
        _links = [
          for (final link in _links ?? const <PublicLink>[])
            if (link.id != id) link,
        ];
      });
      await _load();
    } on Object {
      _change(() {
        _busy = false;
        _notice = _says.linkNotEnded;
      });
    }
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final tokens = theme.extension<StubeTokens>()!;
    return SafeArea(
      top: false,
      child: SingleChildScrollView(
        padding:
            EdgeInsets.all(tokens.space4) +
            EdgeInsets.only(bottom: MediaQuery.viewInsetsOf(context).bottom),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          spacing: tokens.space3,
          children: [
            Semantics(
              header: true,
              child: Text(_says.shareLink, style: theme.textTheme.titleLarge),
            ),
            ..._content(context, tokens),
            if (_notice case final notice?)
              Semantics(liveRegion: true, child: Text(notice)),
            TextButton(
              onPressed: _busy ? null : widget.onClose,
              child: Text(_says.close),
            ),
          ],
        ),
      ),
    );
  }

  List<Widget> _content(BuildContext context, StubeTokens tokens) {
    final failure = _loadFailure;
    if (failure is StubeProblem) {
      return [
        ViewerProblemView(problem: failure, onRetry: _load, now: widget.now),
      ];
    }
    if (failure != null) {
      return [
        Semantics(liveRegion: true, child: Text(_says.linkOffline)),
        OutlinedButton(onPressed: _load, child: Text(_says.tryAgain)),
      ];
    }
    final links = _links;
    if (links == null) return [StubeLoading(label: _says.shareLink)];
    final made = _made;
    final form = _form;
    final words = [
      Text(_says.linkGives),
      if (widget.motion) Text(_says.linkNoMotion),
    ];
    if (made != null) {
      final send = widget.sharer.available;
      final copy = Text(_says.copyLink);
      return [
        ...words,
        InputDecorator(
          decoration: InputDecoration(labelText: _says.link),
          child: Text(made.url),
        ),
        if (send)
          Builder(
            builder: (button) => FilledButton(
              onPressed: () => _send(button),
              child: Text(_says.sendLink),
            ),
          ),
        send
            ? OutlinedButton(onPressed: _copy, child: copy)
            : FilledButton(onPressed: _copy, child: copy),
        TextButton(
          onPressed: _busy ? null : _another,
          child: Text(_says.newLink),
        ),
        TextButton(
          onPressed: _busy ? null : () => _end(made.id),
          child: Text(_says.endLink),
        ),
      ];
    }
    final localizations = MaterialLocalizations.of(context);
    return [
      ...words,
      if (links.isNotEmpty) ...[
        if (!form) Text(_says.linkExists),
        for (final link in links)
          Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Text(
                _says.linkExpires(
                  localizations.formatShortDate(
                    DateTime.parse(link.expiresAt).toLocal(),
                  ),
                  password: link.hasPassword,
                ),
              ),
              TextButton(
                onPressed: _busy ? null : () => _end(link.id),
                child: Text(_says.endLink),
              ),
            ],
          ),
      ],
      if (form) ...[
        Semantics(header: true, child: Text(_says.linkLasts)),
        Wrap(
          spacing: tokens.space2,
          children: [
            for (final days in const [1, 7, 30])
              ChoiceChip(
                label: Text(_says.linkDays(days)),
                selected: _days == days,
                onSelected: _busy ? null : (_) => _change(() => _days = days),
              ),
          ],
        ),
        TextField(
          controller: _password,
          enabled: !_busy,
          obscureText: true,
          enableSuggestions: false,
          autocorrect: false,
          autofillHints: const [AutofillHints.newPassword],
          onChanged: (_) => _change(() => _tooShort = false),
          decoration: InputDecoration(
            labelText: _says.linkPassword,
            helperText: _says.linkPasswordRule,
            errorText: _tooShort ? _says.linkPasswordRule : null,
          ),
        ),
        if (_busy)
          StubeLoading(label: _says.createLink)
        else
          FilledButton(onPressed: _create, child: Text(_says.createLink)),
      ] else
        TextButton(
          onPressed: _busy
              ? null
              : () => _change(() {
                  _formAsked = true;
                  _notice = null;
                }),
          child: Text(_says.newLink),
        ),
    ];
  }
}
