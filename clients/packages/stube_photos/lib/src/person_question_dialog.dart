import 'dart:async';

import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'texts/people_words.dart';

/// Asks before a correction of people and sends it. It pops with true once the server confirmed.
class PersonQuestionDialog extends StatefulWidget {
  /// Creates the question.
  const PersonQuestionDialog({
    required this.title,
    required this.about,
    required this.confirm,
    required this.gone,
    required this.send,
    required this.isCurrent,
    this.picture,
    this.refused,
    super.key,
  });

  /// The question.
  final String Function(PeopleWords says) title;

  /// What happens then.
  final String Function(PeopleWords says) about;

  /// What the button that does it says.
  final String Function(PeopleWords says) confirm;

  /// What a person who is gone means here.
  final String Function(PeopleWords says) gone;

  /// Sends the correction.
  final Future<void> Function() send;

  /// Whether the account that asked is still active.
  final bool Function() isCurrent;

  /// What it means that the account may not do it, where trying again is no help.
  final String Function(PeopleWords says)? refused;

  /// Above the words, such as who is meant.
  final Widget? picture;

  @override
  State<PersonQuestionDialog> createState() => _PersonQuestionDialogState();
}

class _PersonQuestionDialogState extends State<PersonQuestionDialog> {
  String Function(PeopleWords says)? _message;
  bool _sending = false;

  /// Whether the account may not do it, so that the question is over.
  bool _refused = false;

  Future<void> _send() async {
    if (_sending) return;
    setState(() {
      _sending = true;
      _message = null;
    });
    try {
      await widget.send();
      if (mounted && widget.isCurrent()) Navigator.pop(context, true);
    } on Object catch (error) {
      if (!mounted || !widget.isCurrent()) return;
      setState(() {
        _sending = false;
        final refused = widget.refused;
        _message = switch (error) {
          StubeProblem(status: 404) => widget.gone,
          StubeProblem(status: 403) when refused != null => refused,
          _ => (says) => says.failedAgain,
        };
        _refused = refused != null && _message == refused;
      });
    }
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final tokens = theme.extension<StubeTokens>()!;
    final says = PeopleWords.of(context);
    return PopScope(
      // The answer would be lost.
      canPop: !_sending,
      child: StubeConfirmDialog(
        title: widget.title(says),
        confirmLabel: widget.confirm(says),
        cancelLabel: says.cancel,
        onConfirm: _sending || _refused ? null : () => unawaited(_send()),
        onCancel: _sending ? null : () => Navigator.pop(context),
        body: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          spacing: tokens.space3,
          children: [
            ?widget.picture,
            Text(widget.about(says)),
            if (_message case final message?)
              Semantics(
                liveRegion: true,
                child: Text(
                  message(says),
                  style: TextStyle(color: theme.colorScheme.error),
                ),
              ),
          ],
        ),
      ),
    );
  }
}
