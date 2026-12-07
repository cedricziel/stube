import 'dart:async';

import 'package:material_ui/material_ui.dart';
import 'package:stube_api/stube_api.dart';

import '../stube_icon.dart';
import '../theme/tokens.dart';

/// A server problem as a screen state: its title, its detail, an icon and the actions that fit
/// its `type` (mobile-apps design D6), never its status alone.
///
/// A forbidden or missing object offers no retry — the answer would not change. A rate-limited
/// problem offers one only when its `Retry-After` has passed, counted down on the button.
class StubeProblemView extends StatefulWidget {
  /// Creates the view; [onRetry] is offered for the problem types that can succeed later.
  const StubeProblemView({required this.problem, this.onRetry, super.key});

  /// The problem the server answered.
  final StubeProblem problem;

  /// Runs the request again; without it no retry is offered.
  final VoidCallback? onRetry;

  @override
  State<StubeProblemView> createState() => _StubeProblemViewState();
}

class _StubeProblemViewState extends State<StubeProblemView> {
  Timer? _retryAfter;
  Duration _wait = Duration.zero;

  @override
  void initState() {
    super.initState();
    _startWait();
  }

  @override
  void didUpdateWidget(StubeProblemView oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.problem.retryAfter != widget.problem.retryAfter) _startWait();
  }

  @override
  void dispose() {
    _retryAfter?.cancel();
    super.dispose();
  }

  void _startWait() {
    _retryAfter?.cancel();
    _wait = widget.problem.retryAfter ?? Duration.zero;
    if (_wait <= Duration.zero) return;
    _retryAfter = Timer.periodic(const Duration(seconds: 1), (timer) {
      setState(() {
        _wait -= const Duration(seconds: 1);
        if (_wait <= Duration.zero) {
          _wait = Duration.zero;
          timer.cancel();
        }
      });
    });
  }

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>();
    final scheme = Theme.of(context).colorScheme;
    final style = Theme.of(context).textTheme;
    final problem = widget.problem;
    final trace = problem.extensions['trace_id'];
    final canRetry = _canRetry(problem.type) && widget.onRetry != null;
    return Padding(
      padding: EdgeInsets.all(tokens?.space6 ?? 0),
      child: Column(
        mainAxisAlignment: MainAxisAlignment.center,
        crossAxisAlignment: CrossAxisAlignment.center,
        children: <Widget>[
          StubeIcon(
            _iconFor(problem.type),
            size: tokens?.iconLg,
            color: scheme.onSurfaceVariant,
          ),
          SizedBox(height: tokens?.space3 ?? 0),
          Text(
            problem.title,
            style: style.titleMedium,
            textAlign: TextAlign.center,
          ),
          if (problem.detail != null) ...<Widget>[
            SizedBox(height: tokens?.space2 ?? 0),
            Text(
              problem.detail!,
              style: style.bodyMedium?.copyWith(color: scheme.onSurfaceVariant),
              textAlign: TextAlign.center,
            ),
          ],
          if (trace != null) ...<Widget>[
            SizedBox(height: tokens?.space2 ?? 0),
            SelectableText(
              'Trace ID: $trace',
              style: style.bodySmall?.copyWith(color: scheme.onSurfaceVariant),
              textAlign: TextAlign.center,
            ),
          ],
          if (canRetry) ...<Widget>[
            SizedBox(height: tokens?.space4 ?? 0),
            FilledButton.tonal(
              onPressed: _wait == Duration.zero ? widget.onRetry : null,
              child: Text(
                _wait == Duration.zero
                    ? 'Retry'
                    : 'Retry in ${_wait.inSeconds.toString()} s',
              ),
            ),
          ],
        ],
      ),
    );
  }

  /// The icon and the retry answer for a type, from the problem catalogue.
  static bool _canRetry(String type) => switch (type) {
    'urn:stube:problem:forbidden' => false,
    'urn:stube:problem:not-found' => false,
    'urn:stube:problem:conflict' => false,
    _ => true,
  };

  static String _iconFor(String type) => switch (type) {
    'urn:stube:problem:forbidden' => 'lock',
    'urn:stube:problem:not-found' => 'search',
    'urn:stube:problem:rate-limited' => 'warning',
    'urn:stube:problem:internal' => 'error',
    _ => 'warning',
  };
}
