import 'dart:async';

import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

import 'photos_pending_continue.dart';

/// The last question before a saved, pending Continue is bound and started (mobile-apps 17.2):
/// the exact saved folder, network, power and video choices and start day, under the library
/// access that was just read. The person consents with one press; nothing here edits what was
/// saved.
///
/// [onStart] binds and starts. It runs once per press and a second press while it is out does
/// nothing; a thrown error is said here and the person can press again. When it returns the flow
/// has moved on and this is gone, or it changed what is shown (consent asked again).
class PhotosPendingConsent extends StatefulWidget {
  /// Asks consent for [confirmation].
  const PhotosPendingConsent({
    required this.confirmation,
    required this.onStart,
    required this.onLeave,
    this.autoStart = false,
    this.automaticPhone,
    this.automaticOn = true,
    this.onAutomaticChanged,
    super.key,
  });

  /// How the phone is named when the person is asked "Keep backing up automatically", or null
  /// when the saved choice stays as it is and nothing is asked.
  final String? automaticPhone;

  /// What the switch shows. It is the parent's choice, so a consent built again keeps it; it is on
  /// in a new setup.
  final bool automaticOn;

  /// The switch changed; the parent keeps the value and passes it back as [automaticOn].
  final ValueChanged<bool>? onAutomaticChanged;

  /// Starts at once: the person confirmed this setup and can read no more than then.
  final bool autoStart;

  /// What the person confirmed after the restart.
  final PendingContinueConfirmation confirmation;

  /// Binds and starts the Continue.
  final Future<void> Function() onStart;

  /// The person leaves; the setup stays pending.
  final VoidCallback onLeave;

  @override
  State<PhotosPendingConsent> createState() => _PhotosPendingConsentState();
}

class _PhotosPendingConsentState extends State<PhotosPendingConsent> {
  var _busy = false;
  var _failed = false;

  @override
  void initState() {
    super.initState();
    if (widget.autoStart) {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted) unawaited(_start());
      });
    }
  }

  Future<void> _start() async {
    if (_busy) return;
    setState(() {
      _busy = true;
      _failed = false;
    });
    var failed = false;
    try {
      await widget.onStart();
    } on Object {
      failed = true;
    }
    if (!mounted) return;
    setState(() {
      _busy = false;
      _failed = failed;
    });
  }

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final text = Theme.of(context).textTheme;
    final folder = widget.confirmation.folder;
    final choice = widget.confirmation.choice;
    return StubeActionPage(
      body: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: <Widget>[
          Text('Back up to “${folder.name}”?', style: text.headlineSmall),
          SizedBox(height: tokens.space4),
          const Text(
            'Your earlier backup is continued with the settings you saved. '
            'Nothing starts until you press the button.',
          ),
          SizedBox(height: tokens.space4),
          Text('Photos/${folder.name}', style: text.bodyLarge),
          SizedBox(height: tokens.space4),
          for (final line in pendingContinueLines(choice.policy, choice.since))
            Text(line),
          if (widget.automaticPhone case final phone?) ...<Widget>[
            SizedBox(height: tokens.space4),
            StubeSwitchTile(
              key: const ValueKey('photos-pending-consent-automatic'),
              title: 'Keep backing up automatically',
              subtitle: 'Your $phone decides when; it can take hours.',
              value: widget.automaticOn,
              onChanged: _busy ? null : widget.onAutomaticChanged,
            ),
          ],
          if (_failed) ...<Widget>[
            SizedBox(height: tokens.space4),
            const StubeMessageBlock.error(
              message:
                  'Your backup could not be set up. Nothing is being backed '
                  'up yet. Try again.',
            ),
          ],
        ],
      ),
      actions: <Widget>[
        FilledButton(
          key: const ValueKey('photos-pending-consent-start'),
          onPressed: _busy ? null : () => unawaited(_start()),
          child: Text(_busy ? 'Starting…' : 'Back up with this access'),
        ),
        TextButton(
          key: const ValueKey('photos-pending-consent-leave'),
          onPressed: widget.onLeave,
          child: const Text('Not now'),
        ),
      ],
    );
  }
}
