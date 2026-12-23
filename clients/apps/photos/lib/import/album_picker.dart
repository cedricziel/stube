import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

import 'album_guard.dart';
import 'destination_rules.dart';

/// The own albums the person may add to, with the audience warning and the acknowledgement of
/// the chosen one (design D7). The confirmation sheet and the held-share decision both show it, so
/// the album words, the warning and the "I understand" box are one thing.
///
/// It reads nothing: [offer] is what the own-albums list said (null while it is being read),
/// [broken] says the read failed. A chosen album shows its warning and asks for the acknowledgement
/// again, whichever album it is.
class AlbumPicker extends StatelessWidget {
  /// A picker over [offer], with [destination] chosen now.
  const AlbumPicker({
    required this.offer,
    required this.broken,
    required this.destination,
    required this.acknowledged,
    required this.onChoose,
    required this.onAcknowledged,
    this.without,
    super.key,
  });

  /// What the list offered, or null while it is read.
  final DestinationOffer? offer;

  /// The list could not be read at all.
  final bool broken;

  /// What is chosen now.
  final Destination destination;

  /// Whether the warning of [destination] was acknowledged.
  final bool acknowledged;

  /// An album was tapped.
  final ValueChanged<AlbumDestination> onChoose;

  /// The acknowledgement box was changed.
  final ValueChanged<bool> onAcknowledged;

  /// An album that is not on offer here (the one that just failed).
  final String? without;

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final offer = this.offer;
    final destination = this.destination;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: <Widget>[
        if (offer == null && !broken)
          const StubeLoading(label: 'Reading your albums'),
        if (broken || offer?.listState == AlbumListState.unavailable)
          Padding(
            padding: EdgeInsets.all(tokens.space4),
            child: const StubeMessageBlock.error(
              message: "Albums can't be listed right now.",
            ),
          ),
        if (offer?.listState == AlbumListState.denied)
          Padding(
            padding: EdgeInsets.all(tokens.space4),
            child: const StubeMessageBlock.info(
              message: "Albums can't be listed for this account.",
            ),
          ),
        for (final listing in offer?.albums ?? const <AlbumListing>[])
          if (listing.id != without)
            ListTile(
              key: ValueKey('share-album-${listing.id}'),
              title: Text(listing.name ?? 'Album'),
              selected: destination.albumId == listing.id,
              onTap: () => onChoose(offer!.choose(listing.id)!),
            ),
        if (destination is AlbumDestination)
          Padding(
            padding: EdgeInsets.symmetric(horizontal: tokens.space4),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: <Widget>[
                StubeMessageBlock.info(message: destination.warning.text),
                CheckboxListTile(
                  key: const ValueKey('share-ack'),
                  contentPadding: EdgeInsets.zero,
                  controlAffinity: ListTileControlAffinity.leading,
                  title: const Text('I understand'),
                  value: acknowledged,
                  onChanged: (v) => onAcknowledged(v ?? false),
                ),
              ],
            ),
          ),
      ],
    );
  }
}
