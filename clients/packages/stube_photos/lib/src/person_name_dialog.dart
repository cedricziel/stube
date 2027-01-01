import 'dart:async';

import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'texts/people_words.dart';

/// What the dialog says, in the language it is shown in.
typedef _Words = String Function(PeopleWords says);

/// Asks for the name of a person and saves it. It pops once the server confirmed the name.
class PersonNameDialog extends StatefulWidget {
  /// Creates the question about [person].
  const PersonNameDialog({
    required this.person,
    required this.client,
    required this.onChanged,
    required this.onGone,
    super.key,
  });

  /// The person as last read.
  final PhotosPerson person;

  /// Sends the name.
  final PhotosPeopleClient client;

  /// Called with the person each time the server told how they are now.
  final ValueChanged<PhotosPerson> onChanged;

  /// Called when the person is in no photo the account sees any more.
  final VoidCallback onGone;

  /// The most characters a name has.
  static const maxName = 100;

  @override
  State<PersonNameDialog> createState() => _PersonNameDialogState();
}

class _PersonNameDialogState extends State<PersonNameDialog> {
  late PhotosPerson _person = widget.person;
  late final _name = TextEditingController(text: _person.name);
  final _focus = FocusNode();

  /// The request whose answer is missing; sent again as it was.
  PersonNaming? _unanswered;
  _Words? _fault;
  _Words? _message;
  bool _saving = false;

  @override
  void dispose() {
    _name.dispose();
    _focus.dispose();
    super.dispose();
  }

  void _refuse(_Words why) {
    setState(() => _fault = why);
    _focus.requestFocus();
  }

  Future<void> _save() async {
    if (_saving) return;
    final wanted = _name.text.trim();
    // Only a name that is there can be taken away.
    if (wanted.isEmpty && _person.name == null) {
      return _refuse((says) => says.nameMissing);
    }
    if (wanted.runes.length > PersonNameDialog.maxName) {
      return _refuse((says) => says.nameLong(PersonNameDialog.maxName));
    }
    final name = wanted.isEmpty ? null : wanted;
    // While an answer is missing, nobody knows which name is there.
    if (name == _person.name && _unanswered == null) {
      return Navigator.pop(context);
    }
    var naming = _unanswered;
    if (naming == null ||
        naming.name != name ||
        naming.person.revision != _person.revision) {
      naming = _unanswered = PersonNaming(_person, name);
    }
    setState(() {
      _saving = true;
      _fault = _message = null;
    });
    try {
      final saved = await widget.client.rename(naming);
      if (!mounted || !widget.client.isCurrent()) return;
      widget.onChanged(saved);
      Navigator.pop(context);
    } on Object catch (error) {
      if (!mounted || !widget.client.isCurrent()) return;
      // A refusal was an answer, so the next attempt is a new one.
      if (!PhotosPeopleClient.mayBeDone(error)) _unanswered = null;
      final status = error is StubeProblem ? error.status : 0;
      final message = status == 412 ? await _readAgain() : null;
      if (!mounted) return;
      setState(() => _saving = false);
      if (status == 404) widget.onGone();
      if (status == 400) return _refuse((says) => says.nameUnusable);
      setState(
        () => _message =
            message ??
            (status == 404
                ? (says) => says.nameGone
                : (says) => says.nameFailed),
      );
    }
  }

  /// Reads the person that somebody else changed, and says what to do now.
  Future<_Words> _readAgain() async {
    try {
      final now = await widget.client.read(_person.id);
      if (mounted && widget.client.isCurrent()) {
        _person = now;
        widget.onChanged(now);
      }
      return (PeopleWords says) => says.nameChanged(now.name);
    } on StubeProblem catch (problem) {
      if (problem.status != 404) return (PeopleWords says) => says.nameFailed;
      if (mounted && widget.client.isCurrent()) widget.onGone();
      return (PeopleWords says) => says.nameGone;
    } on Object {
      return (PeopleWords says) => says.nameFailed;
    }
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final tokens = theme.extension<StubeTokens>()!;
    final says = PeopleWords.of(context);
    return PopScope(
      // The answer would be lost.
      canPop: !_saving,
      child: AlertDialog(
        scrollable: true,
        insetPadding: stubeLargeText(context)
            ? EdgeInsets.all(tokens.space4)
            : null,
        title: Text(widget.person.name == null ? says.addName : says.rename),
        content: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          spacing: tokens.space3,
          children: [
            TextField(
              controller: _name,
              focusNode: _focus,
              autofocus: true,
              readOnly: _saving,
              textCapitalization: TextCapitalization.words,
              textInputAction: TextInputAction.done,
              decoration: InputDecoration(
                labelText: says.name,
                errorText: _fault?.call(says),
                errorMaxLines: 3,
              ),
              onChanged: (_) {
                if (_fault != null) setState(() => _fault = null);
              },
              onSubmitted: (_) => unawaited(_save()),
            ),
            Text(
              says.nameAudience,
              style: theme.textTheme.bodyMedium?.copyWith(
                color: theme.colorScheme.onSurfaceVariant,
              ),
            ),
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
          ],
        ),
        actions: [
          TextButton(
            onPressed: _saving ? null : () => Navigator.pop(context),
            child: Text(says.cancel),
          ),
          FilledButton(
            onPressed: _saving ? null : _save,
            child: Text(says.save),
          ),
        ],
      ),
    );
  }
}
