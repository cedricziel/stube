import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

import 'album_guard.dart';
import 'destination_rules.dart';

/// The own albums the person may add to, with the audience warning and the acknowledgement of
/// the chosen one (design D7). The confirmation sheet and the held-share decision both show it, so
/// the album words, the warning and the "I understand" box are one thing.
///
/// It reads nothing but the names in the warning of a shared album: [offer] is what the own-albums list said (null while it is being read),
/// [broken] says the read failed. A chosen album shows its warning directly under itself, scrolled
/// into view, and asks for the acknowledgement again, whichever album it is.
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
          if (listing.id != without) ...<Widget>[
            ListTile(
              key: ValueKey('share-album-${listing.id}'),
              title: Text(listing.name ?? 'Album'),
              subtitle: listing.role == 'owner'
                  ? null
                  : const Text('Shared with you'),
              selected: destination.albumId == listing.id,
              onTap: () => onChoose(offer!.choose(listing.id)!),
            ),
            if (destination is AlbumDestination &&
                destination.albumId == listing.id)
              _InView(
                key: ValueKey('share-warning-${listing.id}'),
                child: Padding(
                  padding: EdgeInsets.symmetric(horizontal: tokens.space4),
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.stretch,
                    children: <Widget>[
                      AudienceMessage(
                        key: ValueKey('share-audience-${destination.albumId}'),
                        offer: offer!,
                        destination: destination,
                      ),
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
              ),
          ],
      ],
    );
  }
}

/// Scrolls its [child] into view when it appears, and again when it grows, as a warning does
/// once its names are read. One taller than the view shows its end, where the box is.
class _InView extends StatefulWidget {
  const _InView({required this.child, super.key});

  final Widget child;

  @override
  State<_InView> createState() => _InViewState();
}

class _InViewState extends State<_InView> {
  @override
  void initState() {
    super.initState();
    _show();
  }

  void _show() => WidgetsBinding.instance.addPostFrameCallback((_) async {
    // The start first: the warning of an album chosen before may have moved this one up.
    for (final policy in const [
      ScrollPositionAlignmentPolicy.keepVisibleAtStart,
      ScrollPositionAlignmentPolicy.keepVisibleAtEnd,
    ]) {
      if (!mounted) return;
      await Scrollable.ensureVisible(context, alignmentPolicy: policy);
    }
  });

  @override
  Widget build(BuildContext context) =>
      NotificationListener<SizeChangedLayoutNotification>(
        onNotification: (_) {
          _show();
          return true;
        },
        child: SizeChangedLayoutNotifier(child: widget.child),
      );
}

/// The audience warning of a chosen album. For a shared one it starts with the plain words and
/// names the people once they are read; when they cannot be read, the plain words stay.
class AudienceMessage extends StatefulWidget {
  /// The warning of [destination], which [offer] offered. Key it by the album.
  const AudienceMessage({
    required this.offer,
    required this.destination,
    super.key,
  });

  /// The offer the album was chosen from.
  final DestinationOffer offer;

  /// The chosen album.
  final AlbumDestination destination;

  @override
  State<AudienceMessage> createState() => _AudienceMessageState();
}

class _AudienceMessageState extends State<AudienceMessage> {
  late final _named = widget.offer.namedWarning(widget.destination);

  @override
  Widget build(BuildContext context) => FutureBuilder(
    future: _named,
    builder: (context, named) => StubeMessageBlock.info(
      message: named.data ?? widget.destination.warning.text,
    ),
  );
}
