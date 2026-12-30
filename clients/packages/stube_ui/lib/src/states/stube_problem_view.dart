import 'dart:async';

import 'package:material_ui/material_ui.dart';
import 'package:stube_api/stube_api.dart';

import '../stube_icon.dart';
import '../texts/stube_texts.dart';
import '../theme/tokens.dart';

/// A server problem as a screen state: its title, its detail, an icon and the actions that fit
/// its `type` (mobile-apps design D6), never its status alone.
///
/// A forbidden or missing object offers no retry — the answer would not change. A rate-limited
/// problem offers one only when its `Retry-After` has passed, counted down on the button.
///
/// Its words are in the language of the screen around it, like every shared part.
class StubeProblemView extends StatefulWidget {
  /// Creates the view; [onRetry] is offered for the problem types that can succeed later.
  const StubeProblemView({
    required this.problem,
    this.unanswered,
    this.words,
    this.onRetry,
    this.now = DateTime.now,
    super.key,
  });

  /// The problem the server answered.
  final StubeProblem problem;

  /// What the screen could not do, said when no server answered and the app made the problem
  /// itself (`unavailable`). Without it, the problem's own title is shown.
  final String? unanswered;

  /// What the app says itself about a problem that no server reported. It is shown as it is,
  /// so it comes in the language of the screen.
  final ({String title, String? detail})? words;

  /// Runs the request again; without it no retry is offered.
  final VoidCallback? onRetry;

  /// Where the countdown reads the time; a test passes a fake.
  final DateTime Function() now;

  @override
  State<StubeProblemView> createState() => _StubeProblemViewState();
}

class _StubeProblemViewState extends State<StubeProblemView> {
  Timer? _retryAfter;

  /// When the server's `Retry-After` runs out, so a late timer callback cannot stretch it.
  DateTime? _until;

  /// What is left of the wait.
  Duration _wait = Duration.zero;

  @override
  void initState() {
    super.initState();
    _startWait();
  }

  @override
  void didUpdateWidget(StubeProblemView oldWidget) {
    super.didUpdateWidget(oldWidget);
    // A new problem starts its own wait, even when it names the same delay.
    if (!identical(oldWidget.problem, widget.problem)) _startWait();
  }

  @override
  void dispose() {
    _retryAfter?.cancel();
    super.dispose();
  }

  void _startWait() {
    _retryAfter?.cancel();
    _retryAfter = null;
    final wait = widget.problem.retryAfter ?? Duration.zero;
    if (wait <= Duration.zero) {
      // A wait that has already passed, or a nonsensical one, offers the retry at once.
      _until = null;
      _wait = Duration.zero;
      return;
    }
    _until = widget.now().add(wait);
    _wait = wait;
    _retryAfter = Timer.periodic(const Duration(seconds: 1), (timer) {
      // Read the clock rather than counting ticks: a late callback must not extend the wait.
      final left = _until!.difference(widget.now());
      setState(() => _wait = left.isNegative ? Duration.zero : left);
      if (left <= Duration.zero) {
        _retryAfter = null;
        timer.cancel();
      }
    });
  }

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>();
    final scheme = Theme.of(context).colorScheme;
    final style = Theme.of(context).textTheme;
    final problem = widget.problem;
    final says = StubeTexts.ofScreen(context);
    final unanswered = problem.type == 'urn:stube:problem:unavailable'
        ? widget.unanswered
        : null;
    final (:title, :detail) =
        widget.words ??
        (unanswered == null
            ? says.problem(
                problem.type,
                title: problem.title,
                detail: problem.detail,
              )
            : (title: unanswered, detail: null));
    final trace = problem.extensions['trace_id'];
    final canRetry = _canRetry(problem.type) && widget.onRetry != null;
    final message = Padding(
      padding: EdgeInsets.all(tokens?.space6 ?? 0),
      child: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.center,
        children: <Widget>[
          StubeIcon(
            _iconFor(problem.type),
            size: tokens?.iconLg,
            color: scheme.onSurfaceVariant,
          ),
          SizedBox(height: tokens?.space3 ?? 0),
          Text(title, style: style.titleMedium, textAlign: TextAlign.center),
          if (detail != null) ...<Widget>[
            SizedBox(height: tokens?.space2 ?? 0),
            Text(
              detail,
              style: style.bodyMedium?.copyWith(color: scheme.onSurfaceVariant),
              textAlign: TextAlign.center,
            ),
          ],
          if (trace != null) ...<Widget>[
            SizedBox(height: tokens?.space2 ?? 0),
            SelectableText(
              says.traceId('$trace'),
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
                    ? says.retry
                    : says.retryIn(_wait.inSeconds),
              ),
            ),
          ],
        ],
      ),
    );
    // Centred while it fits; a short region or large text scrolls it.
    return Center(child: SingleChildScrollView(child: message));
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
