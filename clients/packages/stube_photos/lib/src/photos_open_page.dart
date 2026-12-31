import 'package:flutter/widgets.dart';

/// Tells the app which album or photo is open, as the path of its link inside Photos.
///
/// A photo opened from an album lies over it, so the page opened last is the one that counts and
/// closing it brings the one below back.
class PhotosOpenPages {
  /// Creates the list; [onChanged] gets `/` while neither an album nor a photo is open.
  PhotosOpenPages(this.onChanged);

  /// Receives the path of the page that is open now.
  final ValueChanged<String> onChanged;

  final _open = <Object, String>{};

  void _show(Object page, String path) {
    if (_open[page] == path) return;
    _open[page] = path;
    onChanged(_open.values.last);
  }

  void _close(Object page) {
    if (_open.remove(page) != null) onChanged(_open.values.lastOrNull ?? '/');
  }
}

/// Reports [path] to [pages] for as long as [child] is on a page.
class PhotosOpenPage extends StatefulWidget {
  /// Marks [child] as the page at [path]; reports nothing when [pages] is null.
  const PhotosOpenPage({
    required this.pages,
    required this.path,
    required this.child,
    super.key,
  });

  /// Where the page is reported.
  final PhotosOpenPages? pages;

  /// The path of the page's link, such as `/asset/<global id>`.
  final String path;

  /// The page.
  final Widget child;

  @override
  State<PhotosOpenPage> createState() => _PhotosOpenPageState();
}

class _PhotosOpenPageState extends State<PhotosOpenPage> {
  void _report() => WidgetsBinding.instance.addPostFrameCallback((_) {
    if (mounted) widget.pages?._show(this, widget.path);
  });

  @override
  void initState() {
    super.initState();
    _report();
  }

  @override
  void didUpdateWidget(PhotosOpenPage oldWidget) {
    super.didUpdateWidget(oldWidget);
    _report();
  }

  @override
  void dispose() {
    final pages = widget.pages;
    WidgetsBinding.instance.addPostFrameCallback((_) => pages?._close(this));
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => widget.child;
}
