import 'package:material_ui/material_ui.dart';
import 'package:stube_core/desktop_folder.dart';
import 'package:stube_ui/stube_ui.dart';

import 'mac_enrollment.dart';

/// Asks which Mac this is before another device may stop its folder. Nothing is
/// preselected, and leaving changes nothing.
class MacRemoteStopPage extends StatefulWidget {
  /// Open after the server listed [others].
  const MacRemoteStopPage({
    required this.folder,
    required this.others,
    required this.allow,
    required this.cancel,
    super.key,
  });

  /// Name of the paired folder in Home.
  final String folder;

  /// The member's Macs that already report for this folder.
  final List<ReportedPairing> others;

  /// The member confirmed this description.
  final ValueChanged<MacLabel> allow;

  /// Keep syncing as before.
  final VoidCallback cancel;

  @override
  State<MacRemoteStopPage> createState() => _MacRemoteStopState();
}

class _MacRemoteStopState extends State<MacRemoteStopPage> {
  MacLabel? _label;

  // A short code that two Macs share would not tell them apart.
  String _describe(ReportedPairing mac) {
    final code = pairingCode(mac.id);
    final shared = widget.others
        .where((other) => pairingCode(other.id) == code)
        .length;
    final label = MacLabel.values.asNameMap()[mac.label] ?? MacLabel.other;
    return [
      label.title,
      shared > 1 ? mac.id : code,
      if (mac.state == PairingState.stopRequested) 'Stop requested',
    ].join(' · ');
  }

  @override
  Widget build(BuildContext context) {
    final others = widget.others.where(
      (mac) => mac.state != PairingState.stopped,
    );
    final heading = Theme.of(context).textTheme.titleMedium;
    Widget header(String text) =>
        Semantics(header: true, child: Text(text, style: heading));
    final page = Scaffold(
      appBar: AppBar(title: const Text('Stop from another device')),
      body: StubeActionPage(
        body: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          spacing: Theme.of(context).extension<StubeTokens>()!.space4,
          children: [
            Text('Home / ${widget.folder}'),
            const Text(
              'Allow your other devices to ask this Mac to stop syncing this folder. '
              'Your files and unsent edits stay on this Mac.\n\n'
              'Hub then asks your server before every transfer, and syncing waits when the server does not answer. '
              'To turn this off, stop the folder and create a new private copy.',
            ),
            if (others.isNotEmpty) ...[
              header('Already set up for this folder'),
              for (final mac in others) Text(_describe(mac)),
            ],
            header('Which Mac is this?'),
            const Text(
              'Your server stores this choice, a random code and when this Mac last checked, never the name of your computer.',
            ),
            RadioGroup<MacLabel>(
              groupValue: _label,
              onChanged: (label) => setState(() => _label = label),
              child: Column(
                children: [
                  for (final label in MacLabel.values)
                    RadioListTile<MacLabel>(
                      value: label,
                      title: Text(label.title),
                    ),
                ],
              ),
            ),
          ],
        ),
        actions: [
          FilledButton(
            onPressed: switch (_label) {
              null => null,
              final label => () => widget.allow(label),
            },
            child: const Text('Allow remote stop'),
          ),
          TextButton(onPressed: widget.cancel, child: const Text('Cancel')),
        ],
      ),
    );
    // Back returns to the folder, as Cancel does.
    return PopScope(
      canPop: false,
      onPopInvokedWithResult: (popped, _) {
        if (!popped) widget.cancel();
      },
      child: page,
    );
  }
}
