import 'dart:async';

import 'package:material_ui/material_ui.dart';
import 'package:stube_core/reviewed_edit.dart';
import 'package:stube_ui/stube_ui.dart';

import 'sharing/share_upload.dart' show ShareProblem;
import 'texts/hub_texts.dart';

/// One account-scoped review.
/// The sender must compare the approved review with the controller's fresh
/// review, including the folder ID, before accepting consent.
class MacEditPage extends StatefulWidget {
  /// Show a single reviewed document from the selected Home folder.
  const MacEditPage({
    required this.consent,
    required this.send,
    required this.stop,
    required this.close,
    this.showSibling,
    this.fullScope,
    this.canSend = true,
    super.key,
  });

  /// The destination, account scope and exact document shown for approval.
  final EditConsent consent;

  /// Start one foreground attempt and report server-confirmed offsets.
  final Future<EditOutcome> Function(EditConsent, ValueChanged<int>) send;

  /// Which storage the last attempt found full, when the server said.
  final String? Function()? fullScope;

  /// Cancel the current attempt, keeping any uncertain draft.
  final VoidCallback stop;

  /// Receive-only sessions may still inspect the two saved copies.
  final bool canSend;

  /// Reveal the saved server version outside the paired directory.
  final Future<void> Function()? showSibling;

  /// Dismiss without starting another attempt.
  final VoidCallback close;

  @override
  State<MacEditPage> createState() => _MacEditPageState();
}

class _MacEditPageState extends State<MacEditPage> {
  int _generation = 0;
  int _revision = 0;
  VoidCallback? _cancel;
  EditOutcome? _outcome;
  bool _showFailed = false;
  int _bytes = 0;

  void _invalidate() {
    _generation++;
    final cancel = _cancel;
    _cancel = null;
    cancel?.call();
  }

  @override
  void didUpdateWidget(MacEditPage oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (widget.consent != oldWidget.consent) {
      _invalidate();
      _revision++;
      _bytes = 0;
      _showFailed = false;
      _outcome = null;
    }
  }

  @override
  void dispose() {
    _invalidate();
    super.dispose();
  }

  Future<void> _send() async {
    if (_showFailed || _cancel != null || _outcome != null) return;
    final attempt = ++_generation;
    setState(() => _cancel = widget.stop);
    var outcome = EditOutcome.retained;
    try {
      outcome = await widget.send(widget.consent, (bytes) {
        if (attempt == _generation && _cancel != null) {
          setState(() => _bytes = bytes);
        }
      });
    } on Exception {
      // A missing reply cannot tell us whether the replacement committed.
    }
    if (attempt != _generation) return;
    setState(() {
      _cancel = null;
      _outcome = outcome;
    });
  }

  void _stop() {
    if (_cancel == null) return;
    _invalidate();
    setState(() => _outcome = EditOutcome.retained);
  }

  String _message(HubTexts hub) {
    final says = hub.mac;
    return switch (_outcome) {
      // Why, in the words of every other upload that found no room.
      EditOutcome.noSpace =>
        '${says.outcome(EditOutcome.noSpace)} '
            '${hub.transfers.shareProblem(ShareProblem.quota, scope: widget.fullScope?.call())}',
      final outcome? => says.outcome(outcome),
      null when _cancel == null => says.replaces,
      null when _bytes == 0 => says.preparing,
      null => says.sending(_bytes),
    };
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final hub = HubTexts.ofScreen(context);
    final says = hub.mac;
    return Scaffold(
      body: StubeActionPage(
        key: ValueKey(_revision),
        body: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          spacing: theme.extension<StubeTokens>()!.space4,
          children: [
            Semantics(
              header: true,
              child: Text(
                widget.consent.review.document.name,
                style: theme.textTheme.titleLarge,
              ),
            ),
            Text(
              says.inHome(widget.consent.destination),
              style: theme.textTheme.titleMedium,
            ),
            if (widget.showSibling case final show?) ...[
              Text(says.bothChanged),
              StubeValueTile(
                title: says.filesVersion(
                  widget.consent.review.document.version,
                ),
                value: says.showCopy,
                onTap: () async {
                  final generation = _generation;
                  try {
                    await show();
                  } on Exception {
                    if (generation == _generation) {
                      setState(() => _showFailed = true);
                    }
                  }
                },
              ),
            ],
            if (_showFailed)
              Semantics(liveRegion: true, child: Text(says.copyNotShown)),
            if (widget.canSend &&
                (!_showFailed || _cancel != null || _outcome != null))
              Semantics(liveRegion: true, child: Text(_message(hub))),
          ],
        ),
        actions: [
          if (_cancel != null)
            TextButton(
              autofocus: true,
              onPressed: _stop,
              child: Text(says.stopSending),
            )
          else if (_showFailed || _outcome != null)
            TextButton(
              autofocus: true,
              onPressed: widget.close,
              child: Text(says.close),
            )
          else ...[
            TextButton(
              autofocus: true,
              onPressed: widget.close,
              child: Text(
                widget.showSibling == null ? says.cancel : says.keepBoth,
              ),
            ),
            if (widget.canSend)
              FilledButton(
                onPressed: () => unawaited(_send()),
                child: Text(
                  widget.showSibling == null ? says.send : says.sendMac,
                ),
              ),
          ],
        ],
      ),
    );
  }
}
