import 'dart:async';

import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'person_face.dart';
import 'person_name_dialog.dart';
import 'photos_library_thumbnail_loader.dart';
import 'texts/people_words.dart';

/// What the dialog says, in the language it is shown in.
typedef _Words = String Function(PeopleWords says);

/// How [WhoIsThisDialog] ended: with what was saved, or, without [said], with the wish to see
/// the photos of the person.
typedef WhoAnswer = ({String Function(PeopleWords says)? said});

/// Somebody else named the person since the photo was read.
class _NamedMeanwhile implements Exception {}

/// Who a face in a photo is: opens their photos, names them, or says that it is somebody else.
///
/// Somebody whom Stube found but nobody named gets the name on all their photos. Any other answer
/// is about this face alone. It pops with a [WhoAnswer], or null when it was closed.
class WhoIsThisDialog extends StatefulWidget {
  /// Creates the question about [face].
  const WhoIsThisDialog({
    required this.face,
    required this.client,
    required this.pictures,
    required this.onStale,
    super.key,
  });

  /// The face as last read.
  final PhotosAssetFace face;

  /// Sends the answer.
  final PhotosPeopleClient client;

  /// Reads the pictures of the faces.
  final PhotosLibraryThumbnailLoader pictures;

  /// Called when the faces as last read may be old: before an answer goes out, and when the
  /// server says so.
  final VoidCallback onStale;

  @override
  State<WhoIsThisDialog> createState() => _WhoIsThisDialogState();
}

class _WhoIsThisDialogState extends State<WhoIsThisDialog> {
  /// The most people offered at once.
  static const _offeredAtOnce = 8;
  static const _typingPause = Duration(milliseconds: 250);

  final _name = TextEditingController();
  final _focus = FocusNode();
  late bool _asking = _named == null;
  List<PhotosPerson> _offered = const [];
  PhotosPerson? _chosen;
  _Words? _fault;
  _Words? _message;
  bool _saving = false;

  /// The account may look and not change.
  bool _denied = false;
  Timer? _typing;
  int _searches = 0;
  ModalRoute<Object?>? _confirmation;

  /// The name of which the member was told that somebody has it already.
  String? _warned;

  /// The request whose answer is missing; sent again as it was.
  ({String wanted, Future<void> Function() send})? _unanswered;

  String? get _named => widget.face.person?.name;

  /// Somebody without a name yet, whose other photos the answer is about too.
  String? get _group => _named == null ? widget.face.person?.id : null;

  bool get _current => mounted && widget.client.isCurrent();

  @override
  void initState() {
    super.initState();
    if (_asking) unawaited(_search());
  }

  @override
  void dispose() {
    _typing?.cancel();
    _name.dispose();
    _focus.dispose();
    if (_confirmation case final question?) {
      // The tree is being torn down, so the question leaves after this frame.
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (question.isActive) question.navigator?.removeRoute(question);
      });
    }
    super.dispose();
  }

  static String _fold(String? name) => (name ?? '').trim().toLowerCase();

  Future<List<PhotosPerson>> _find(String beginning) async {
    final page = await widget.client.list(
      name: beginning.isEmpty ? null : beginning,
      hidden: true,
      limit: 200,
    );
    return [
      for (final person in page.items)
        if (person.name?.isNotEmpty ?? false) person,
    ];
  }

  List<PhotosPerson> _others(Iterable<PhotosPerson> found) => [
    ...found
        .where((person) => person.id != widget.face.person?.id)
        .take(_offeredAtOnce),
  ];

  /// Offers whoever is called so already, and those in the most photos before a name is typed.
  Future<void> _search() async {
    final search = ++_searches;
    final beginning = _name.text.trim();
    try {
      final found = await _find(beginning);
      if (!_current || search != _searches || _chosen != null) return;
      setState(() {
        _offered = _others(
          found.where((person) => !person.hidden || beginning.isNotEmpty),
        );
      });
    } on Object {
      // The name can be typed without them, and is looked up again before it is saved.
    }
  }

  void _typed(String _) {
    setState(() {
      _fault = _message = null;
      _chosen = null;
    });
    _typing?.cancel();
    _typing = Timer(_typingPause, () => unawaited(_search()));
  }

  void _choose(PhotosPerson person) {
    _typing?.cancel();
    _searches++;
    _name.text = person.name!;
    setState(() {
      _chosen = person;
      _fault = _message = null;
    });
  }

  void _ask() {
    setState(() => _asking = true);
    unawaited(_search());
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) _focus.requestFocus();
    });
  }

  void _refuse(_Words why) {
    setState(() => _fault = why);
    _focus.requestFocus();
  }

  Future<void> _save() async {
    if (_saving) return;
    if (_chosen case final person?) return _sendKnown(person);
    final wanted = _name.text.trim();
    if (wanted.isEmpty) return _refuse((says) => says.nameMissing);
    if (wanted.runes.length > PersonNameDialog.maxName) {
      return _refuse((says) => says.nameLong(PersonNameDialog.maxName));
    }
    // Sent again after a lost answer, somebody of this name may be the one it made.
    final repeated = _unanswered?.wanted == 'new $wanted';
    if (!repeated && _warned != _fold(wanted)) {
      _typing?.cancel();
      _searches++;
      setState(() {
        _saving = true;
        _fault = _message = null;
      });
      try {
        final same = (await _find(wanted))
            .where((person) => _fold(person.name) == _fold(wanted))
            .toList();
        if (!_current) return;
        setState(() => _saving = false);
        if (same.isNotEmpty) {
          final others = _others(same);
          setState(() {
            _warned = _fold(wanted);
            _offered = others;
            _message = others.isEmpty
                ? (says) => says.alreadyIs(wanted)
                : (says) => says.nameExists(wanted);
          });
          return;
        }
      } on Object catch (error) {
        if (!_current) return;
        setState(() => _saving = false);
        return _explain(error);
      }
    }
    final group = _group;
    final face = widget.face.id;
    return _send('new $wanted', (says) => says.savedAs(wanted), () async {
      if (group == null) {
        final answer = FaceAnswer.somebodyNew(face, wanted);
        return () => widget.client.assign(answer);
      }
      final naming = PersonNaming(await _unnamed(group), wanted);
      return () => widget.client.rename(naming);
    });
  }

  /// Reads the person [group], who must still have no name: the answer was given about somebody
  /// without one.
  Future<PhotosPerson> _unnamed(String group) async {
    final person = await widget.client.read(group);
    if (person.name != null) throw _NamedMeanwhile();
    return person;
  }

  /// Asks before somebody becomes one with [person], which cannot be undone.
  Future<bool> _sure(PhotosPerson person) async {
    if (_confirmation != null) return false;
    _focus.unfocus();
    var open = true;
    final sure = await showStubeDialog<bool>(
      context: context,
      builder: (dialog) {
        // Built again while it closes, which must not hold the next one back.
        if (open) _confirmation = ModalRoute.of(dialog);
        final says = PeopleWords.of(dialog);
        return StubeConfirmDialog(
          title: says.sameQuestion,
          body: Text(says.joinsInto(person.name!)),
          confirmLabel: says.sameConfirm,
          cancelLabel: says.cancel,
          onConfirm: () => Navigator.pop(dialog, true),
          onCancel: () => Navigator.pop(dialog),
        );
      },
    );
    open = false;
    _confirmation = null;
    return sure ?? false;
  }

  Future<void> _sendKnown(PhotosPerson person) async {
    final group = _group;
    final wanted = 'known ${person.id}';
    if (group != null && _unanswered?.wanted != wanted) {
      if (!await _sure(person) || !_current) return;
    }
    return _send(wanted, (says) => says.savedAs(person.name!), () async {
      if (group == null) {
        final answer = FaceAnswer.known(widget.face.id, person.id);
        return () => widget.client.assign(answer);
      }
      final join = PersonJoin(person, await _unnamed(group));
      return () => widget.client.join(join);
    });
  }

  Future<void> _sendNobody(String name) =>
      _send('nobody', (says) => says.takenFrom(name), () async {
        final answer = FaceAnswer.nobody(widget.face.id);
        return () => widget.client.assign(answer);
      });

  /// Sends the answer that [prepare] makes, or the one for [wanted] that got no answer.
  Future<void> _send(
    String wanted,
    _Words said,
    Future<Future<void> Function()> Function() prepare,
  ) async {
    if (_saving) return;
    setState(() {
      _saving = true;
      _fault = _message = null;
    });
    try {
      if (_unanswered?.wanted != wanted) {
        _unanswered = null;
        _unanswered = (wanted: wanted, send: await prepare());
      }
      if (!_current) return;
      widget.onStale();
      await _unanswered!.send();
      if (_current) Navigator.pop<WhoAnswer>(context, (said: said));
    } on Object catch (error) {
      if (!_current) return;
      if (!PhotosPeopleClient.mayBeDone(error)) _unanswered = null;
      setState(() => _saving = false);
      if (error is StubeProblem && error.status == 400) {
        return _refuse((says) => says.nameUnusable);
      }
      _explain(error);
    }
  }

  void _explain(Object error) => setState(() {
    final status = switch (error) {
      _NamedMeanwhile() => 409,
      StubeProblem() when !PhotosPeopleClient.mayBeDone(error) => error.status,
      _ => 0,
    };
    _denied = status == 403;
    if (const {404, 409, 412}.contains(status)) widget.onStale();
    _message = switch (status) {
      403 => (says) => says.faceRefused,
      404 || 409 || 412 => (says) => says.faceChanged,
      _ => (says) => says.failedAgain,
    };
  });

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final tokens = theme.extension<StubeTokens>()!;
    final says = PeopleWords.of(context);
    final asking = _asking && !_denied;
    return PopScope(
      // The answer would be lost.
      canPop: !_saving,
      child: AlertDialog(
        scrollable: true,
        insetPadding: stubeLargeText(context)
            ? EdgeInsets.all(tokens.space4)
            : null,
        title: Text(asking ? says.unnamed : _named ?? says.unnamed),
        content: SizedBox(
          width: double.maxFinite,
          child: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.stretch,
            spacing: tokens.space3,
            children: [
              Center(
                child: FacePicture(
                  face: widget.face.id,
                  loader: widget.pictures,
                  size: tokens.touchTarget * 2,
                ),
              ),
              if (asking) ..._question(theme, tokens, says),
              if (_message case final message?)
                Semantics(
                  liveRegion: true,
                  child: Text(
                    message(says),
                    style: theme.textTheme.bodyMedium?.copyWith(
                      color: theme.colorScheme.error,
                    ),
                  ),
                ),
              if (asking && _offered.isNotEmpty) _known(theme, says),
              _more(says, asking: asking),
            ],
          ),
        ),
        actions: [
          TextButton(
            onPressed: _saving ? null : () => Navigator.pop(context),
            child: Text(asking ? says.cancel : says.close),
          ),
          if (asking)
            FilledButton(
              onPressed: _saving ? null : _save,
              child: Text(says.save),
            ),
        ],
      ),
    );
  }

  List<Widget> _question(
    ThemeData theme,
    StubeTokens tokens,
    PeopleWords says,
  ) => [
    TextField(
      controller: _name,
      focusNode: _focus,
      readOnly: _saving,
      textCapitalization: TextCapitalization.words,
      textInputAction: TextInputAction.done,
      decoration: InputDecoration(
        labelText: says.name,
        errorText: _fault?.call(says),
        errorMaxLines: 3,
      ),
      onChanged: _typed,
      onSubmitted: (_) => unawaited(_save()),
    ),
    Text(
      _group == null ? says.onlyThisFace : says.nameEverywhere,
      style: theme.textTheme.bodyMedium?.copyWith(
        color: theme.colorScheme.onSurfaceVariant,
      ),
    ),
  ];

  Widget _known(ThemeData theme, PeopleWords says) => Column(
    crossAxisAlignment: CrossAxisAlignment.stretch,
    children: [
      Semantics(
        header: true,
        child: Text(says.known, style: theme.textTheme.titleSmall),
      ),
      for (final person in _offered)
        ListTile(
          key: ValueKey(person.id),
          contentPadding: EdgeInsets.zero,
          leading: FacePicture(
            face: person.cover.face,
            loader: widget.pictures,
            size: theme.extension<StubeTokens>()!.touchTarget,
          ),
          title: Text(person.name!),
          subtitle: person.hidden ? Text(says.hidden) : null,
          selected: _chosen?.id == person.id,
          trailing: _chosen?.id == person.id ? const Icon(Icons.check) : null,
          enabled: !_saving,
          onTap: () => _choose(person),
        ),
    ],
  );

  /// What can be done besides naming.
  Widget _more(PeopleWords says, {required bool asking}) => Column(
    crossAxisAlignment: CrossAxisAlignment.stretch,
    children: [
      if (widget.face.person != null && (!asking || _group != null))
        ListTile(
          contentPadding: EdgeInsets.zero,
          leading: const Icon(Icons.photo_library_outlined),
          title: Text(says.showPhotos),
          enabled: !_saving,
          onTap: () => Navigator.pop<WhoAnswer>(context, (said: null)),
        ),
      if (!asking && !_denied)
        ListTile(
          contentPadding: EdgeInsets.zero,
          leading: const Icon(Icons.edit_outlined),
          title: Text(says.somebodyElse),
          onTap: _ask,
        ),
      if (asking)
        if (_named case final name?)
          ListTile(
            contentPadding: EdgeInsets.zero,
            leading: const Icon(Icons.person_off_outlined),
            title: Text(says.notKnown(name)),
            enabled: !_saving,
            onTap: () => unawaited(_sendNobody(name)),
          ),
    ],
  );
}
