import 'package:material_ui/material_ui.dart';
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

class _Tile extends StatelessWidget {
  const _Tile(this.tile);

  final HomeTile tile;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final tokens = theme.extension<StubeTokens>()!;
    final colors = tokens.colors;
    final color = switch (tile.id) {
      'files' => colors.appFiles,
      'photos' => colors.appPhotos,
      'music' => colors.appMusic,
      'tasks' => colors.appTasks,
      'search' => colors.appSearch,
      _ => colors.appSettings,
    };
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
