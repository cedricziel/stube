/// The sign-in half of `ModuleWebView` (mobile-apps task 24.2).
///
/// Not part of `stube_module.dart` on purpose: it establishes a web session in
/// a `WebViewController` but is not a module host. Loading the host page and
/// confining navigation (24.1, 24.3) come before anything renders a module.
library;

export 'package:stube_core/stube_core.dart'
    show
        HandoffCode,
        HandoffCodeSource,
        HandoffIssueException,
        HandoffIssueFailure,
        WebviewHandoffClient,
        handoffCodeHeader;

export 'src/module_web_view_handoff.dart';
