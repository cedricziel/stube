import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

import '../texts/share_words.dart';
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
    final says = ShareWords.of(context);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: <Widget>[
        if (offer == null && !broken) StubeLoading(label: says.readingAlbums),
        if (broken || offer?.listState == AlbumListState.unavailable)
          Padding(
            padding: EdgeInsets.all(tokens.space4),
            child: StubeMessageBlock.error(message: says.albumsUnavailable),
          ),
        if (offer?.listState == AlbumListState.denied)
          Padding(
            padding: EdgeInsets.all(tokens.space4),
            child: StubeMessageBlock.info(message: says.albumsDenied),
          ),
        for (final listing in offer?.albums ?? const <AlbumListing>[])
          if (listing.id != without) ...<Widget>[
            DestinationTile(
              key: ValueKey('share-album-${listing.id}'),
              title: listing.name ?? says.unnamedAlbum,
              note: listing.role == 'owner' ? null : says.sharedWithYou,
              chosen: destination.albumId == listing.id,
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
                        title: Text(says.understood),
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

/// A place the items can go: its name, a quieter note, and a check mark when it is chosen.
class DestinationTile extends StatelessWidget {
  /// The row of [title].
  const DestinationTile({
    required this.title,
    required this.chosen,
    required this.onTap,
    this.note,
    super.key,
  });

  /// The place's name.
  final String title;

  /// What more there is to say about it.
  final String? note;

  /// Whether the items go there.
  final bool chosen;

  /// The row was tapped.
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final note = this.note;
    return ListTile(
      title: Text(title, style: theme.textTheme.titleMedium),
      subtitle: note == null
          ? null
          : Text(
              note,
              style: theme.textTheme.bodySmall?.copyWith(
                color: theme.colorScheme.onSurfaceVariant,
              ),
            ),
      trailing: chosen
          ? const StubeIcon('check', key: ValueKey('share-chosen'))
          : null,
      selected: chosen,
      onTap: onTap,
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
  late final _viewers = widget.offer.viewers(widget.destination);

  @override
  Widget build(BuildContext context) {
    final says = ShareWords.of(context);
    final destination = widget.destination;
    final theirs = destination.albumRole == 'contributor';
    return FutureBuilder(
      future: _viewers,
      builder: (context, viewers) => StubeMessageBlock.info(
        message: switch (viewers.data) {
          final known? => says.audienceNamed(known, theirs: theirs),
          null when destination.warning.level == AudienceLevel.unverified =>
            says.audienceUnknown,
          null => says.audienceShared(theirs: theirs),
        },
      ),
    );
  }
}
