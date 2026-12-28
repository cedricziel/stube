import 'package:flutter/foundation.dart' show ValueListenable;
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

/// One tile of Home: an app of the household, or Search.
@immutable
class HomeTile {
  /// Creates the tile [id], which [onTap] opens.
  const HomeTile({
    required this.id,
    required this.label,
    required this.icon,
    required this.onTap,
  });

  /// The module's id, or `search`; it picks the tile's colour.
  final String id;

  /// The name under the tile.
  final String label;

  /// The icon name from the shared set.
  final String icon;

  /// Opens what the tile stands for.
  final VoidCallback onTap;
}

/// Hub's first tab: the household on top, a greeting with the date, and the apps.
class HomePage extends StatelessWidget {
  /// Creates the page; [now] is read on each build, so the greeting follows the clock.
  const HomePage({
    required this.name,
    required this.now,
    required this.household,
    required this.actions,
    required this.tiles,
    required this.recent,
    required this.openFile,
    this.empty,
    super.key,
  });

  /// The person's name, empty when the server sent none.
  final String name;

  /// The clock.
  final DateTime Function() now;

  /// The household's name and its switcher.
  final Widget household;

  /// What sits at the end of the top line, such as the bell and the account.
  final List<Widget> actions;

  /// The apps of the household and Search.
  final List<HomeTile> tiles;

  /// The files changed last; empty hides that part.
  final ValueListenable<List<RecentFile>> recent;

  /// Opens one of them.
  final ValueChanged<RecentFile> openFile;

  /// What to say when the household has no apps.
  final String? empty;

  String _greeting(DateTime at) {
    final part = switch (at.hour) {
      < 12 => 'morning',
      < 18 => 'afternoon',
      _ => 'evening',
    };
    return name.isEmpty ? 'Good $part' : 'Good $part, $name';
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final tokens = theme.extension<StubeTokens>()!;
    final at = now();
    return Material(
      color: theme.colorScheme.surface,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: <Widget>[
          Material(
            color: theme.colorScheme.surfaceContainerLow,
            child: SafeArea(
              bottom: false,
              child: Padding(
                padding: EdgeInsets.symmetric(
                  horizontal: tokens.space4,
                  vertical: tokens.space2,
                ),
                child: Row(
                  children: <Widget>[
                    const StubeIcon('household'),
                    SizedBox(width: tokens.space2),
                    Expanded(child: household),
                    ...actions,
                  ],
                ),
              ),
            ),
          ),
          Expanded(
            child: ListView(
              padding: EdgeInsets.all(tokens.space4),
              children: <Widget>[
                Align(
                  alignment: AlignmentDirectional.topStart,
                  child: ConstrainedBox(
                    constraints: BoxConstraints(
                      maxWidth: tokens.breakpointCompact,
                    ),
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.stretch,
                      children: <Widget>[
                        Semantics(
                          header: true,
                          child: Text(
                            _greeting(at),
                            style: theme.textTheme.displaySmall,
                          ),
                        ),
                        SizedBox(height: tokens.space1),
                        Text(
                          MaterialLocalizations.of(context).formatFullDate(at),
                          style: theme.textTheme.labelMedium?.copyWith(
                            color: theme.colorScheme.onSurfaceVariant,
                          ),
                        ),
                        SizedBox(height: tokens.space6),
                        if (empty case final empty?) ...<Widget>[
                          Text(empty, style: theme.textTheme.bodyMedium),
                          SizedBox(height: tokens.space4),
                        ],
                        _Tiles(tiles),
                        ValueListenableBuilder(
                          valueListenable: recent,
                          builder: (context, files, _) => files.isEmpty
                              ? const SizedBox.shrink()
                              : _PickUp(files, now: at, open: openFile),
                        ),
                      ],
                    ),
                  ),
                ),
              ],
            ),
          ),
        ],
      ),
    );
  }
}

/// "Changed", and how long ago; the date for one a week old or, by a wrong clock, still to come.
String _changed(BuildContext context, DateTime at, DateTime now) {
  final gap = now.difference(at);
  if (!gap.isNegative && gap < const Duration(days: 7)) {
    if (gap.inMinutes < 1) return 'Changed \u00b7 just now';
    if (gap.inHours < 1) return 'Changed \u00b7 ${gap.inMinutes} min ago';
    if (gap.inDays < 1) return 'Changed \u00b7 ${gap.inHours} h ago';
    final days = gap.inDays;
    return 'Changed \u00b7 $days ${days == 1 ? 'day' : 'days'} ago';
  }
  final date = MaterialLocalizations.of(context).formatMediumDate(at);
  return 'Changed \u00b7 $date${at.year == now.year ? '' : ', ${at.year}'}';
}

class _PickUp extends StatelessWidget {
  const _PickUp(this.files, {required this.now, required this.open});

  final List<RecentFile> files;
  final DateTime now;
  final ValueChanged<RecentFile> open;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final tokens = theme.extension<StubeTokens>()!;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: <Widget>[
        SizedBox(height: tokens.space6),
        Semantics(
          header: true,
          child: Text(
            'Pick up where you left off',
            style: theme.textTheme.titleMedium,
          ),
        ),
        for (final file in files)
          ListTile(
            contentPadding: EdgeInsets.zero,
            leading: StubeIcon(file.icon),
            title: Text(
              file.name,
              maxLines: 2,
              overflow: TextOverflow.ellipsis,
            ),
            subtitle: Text(
              [
                _changed(context, file.changedAt, now),
                ?file.folder,
              ].join(' \u00b7 '),
            ),
            onTap: () => open(file),
          ),
      ],
    );
  }
}

class _Tiles extends StatelessWidget {
  const _Tiles(this.tiles);

  final List<HomeTile> tiles;

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    // Four to a row, fewer where large text would not fit under a tile.
    final room = MediaQuery.textScalerOf(context).scale(tokens.space16 + 8);
    return LayoutBuilder(
      builder: (context, bounds) {
        final perRow = (bounds.maxWidth / room).floor().clamp(2, 4);
        return Wrap(
          runSpacing: tokens.space4,
          children: <Widget>[
            for (final tile in tiles)
              SizedBox(
                width: (bounds.maxWidth / perRow).floorToDouble(),
                child: _Tile(tile),
              ),
          ],
        );
      },
    );
  }
}

/// The colour the web gives the app [id] (`web/shell/src/apps/colour.ts`), so it looks the
/// same in both. An app without one of its own keeps a spare colour, picked by its name.
int _appColour(String id, StubeTokens tokens) {
  final colors = tokens.colors;
  return switch (id) {
    'files' => colors.appFiles,
    'photos' => colors.appPhotos,
    'music' => colors.appMusic,
    'tasks' => colors.appTasks,
    'search' => colors.appSearch,
    'settings' || 'admin' => colors.appSettings,
    _ => [
      colors.appFiles,
      colors.appPhotos,
      colors.appMusic,
      colors.appSearch,
      colors.appTasks,
    ][id.runes.fold(0, (sum, rune) => sum + rune) % 5],
  };
}

class _Tile extends StatelessWidget {
  const _Tile(this.tile);

  final HomeTile tile;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final tokens = theme.extension<StubeTokens>()!;
    final colors = tokens.colors;
    final color = _appColour(tile.id, tokens);
    final corner = BorderRadius.circular(tokens.radiusLg + tokens.radiusXs);
    return MergeSemantics(
      key: ValueKey('home-tile-${tile.id}'),
      child: Semantics(
        button: true,
        child: InkWell(
          onTap: tile.onTap,
          borderRadius: corner,
          child: Column(
            children: <Widget>[
              Container(
                width: tokens.space12 + tokens.space3,
                height: tokens.space12 + tokens.space3,
                decoration: BoxDecoration(
                  color: Color(color),
                  borderRadius: corner,
                ),
                alignment: Alignment.center,
                child: StubeIcon(
                  tile.icon,
                  size: tokens.iconLg + tokens.space1,
                  color: Color(colors.onMedia),
                ),
              ),
              SizedBox(height: tokens.space1),
              Text(
                tile.label,
                maxLines: 2,
                textAlign: TextAlign.center,
                overflow: TextOverflow.ellipsis,
                style: theme.textTheme.labelMedium,
              ),
            ],
          ),
        ),
      ),
    );
  }
}
