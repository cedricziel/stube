import 'package:material_ui/material_ui.dart';
import 'package:stube_core/desktop_folder.dart';
import 'package:stube_ui/stube_ui.dart';

import 'mac_enrollment.dart';
import 'texts/hub_texts.dart';
import 'texts/mac_texts.dart';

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
  String _describe(ReportedPairing mac, MacTexts says) {
    final code = pairingCode(mac.id);
    final shared = widget.others
        .where((other) => pairingCode(other.id) == code)
        .length;
    final label = MacLabel.values.asNameMap()[mac.label] ?? MacLabel.other;
    return [
      says.label(label),
      shared > 1 ? mac.id : code,
      if (mac.state == PairingState.stopRequested) says.stopRequested,
    ].join(' · ');
  }

  @override
  Widget build(BuildContext context) {
    final says = HubTexts.ofScreen(context).mac;
    final others = widget.others.where(
      (mac) => mac.state != PairingState.stopped,
    );
    final heading = Theme.of(context).textTheme.titleMedium;
    Widget header(String text) =>
        Semantics(header: true, child: Text(text, style: heading));
    final page = Scaffold(
      appBar: AppBar(title: Text(says.remoteStop)),
      body: StubeActionPage(
        body: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          spacing: Theme.of(context).extension<StubeTokens>()!.space4,
          children: [
            Text(says.inHome(widget.folder)),
            Text(says.remoteStopAbout),
            if (others.isNotEmpty) ...[
              header(says.otherMacs),
              for (final mac in others) Text(_describe(mac, says)),
            ],
            header(says.whichMac),
            Text(says.whichMacAbout),
            RadioGroup<MacLabel>(
              groupValue: _label,
              onChanged: (label) => setState(() => _label = label),
              child: Column(
                children: [
                  for (final label in MacLabel.values)
                    RadioListTile<MacLabel>(
                      value: label,
                      title: Text(says.label(label)),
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
            child: Text(says.allowRemoteStop),
          ),
          TextButton(onPressed: widget.cancel, child: Text(says.cancel)),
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
