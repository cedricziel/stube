import 'dart:convert';

import 'package:crypto/crypto.dart';
import 'package:flutter/foundation.dart' show FlutterError;
import 'package:flutter/services.dart';

import 'contract.dart';

/// The asset folder of the host page, as `rootBundle` names it.
const _assetFolder = 'packages/stube_module/assets/host';

/// The shell's `Content-Security-Policy` (`stube-web`'s
/// `content_security_policy`) without a development origin, with `{scripts}`
/// where its `script-src` sources go.
///
/// A test reads the Rust source and fails when the two differ, so a change to
/// the shell's header fails CI until this follows (mobile-apps design D9.3).
/// `frame-ancestors` is absent because a meta policy ignores it.
const hostPolicyTemplate =
    "default-src 'none'; script-src {scripts}; style-src 'self'; "
    "style-src-attr 'unsafe-inline'; img-src 'self' blob: data:; "
    "media-src 'self' blob:; font-src 'self'; connect-src 'self'; "
    "worker-src 'self'; manifest-src 'self'; frame-src 'none'; "
    "base-uri 'none'; form-action 'self'; object-src 'none'";

/// What the page's `ctx.theme` shows.
final class HostTheme {
  /// Creates a theme.
  const HostTheme({
    this.scheme = 'light',
    this.contrast = 'normal',
    this.reducedMotion = false,
    this.textScale = 1,
  });

  /// `light` or `dark`.
  final String scheme;

  /// `normal` or `more`.
  final String contrast;

  /// Whether the person asked for less motion.
  final bool reducedMotion;

  /// How large the person wants text, 1 being normal. The page holds back what does not fit it.
  final double textScale;

  /// The JSON the page reads and the bridge pushes.
  Map<String, Object?> toJson() => {
    'scheme': scheme,
    'contrast': contrast,
    'reducedMotion': reducedMotion,
    if (textScale != 1) 'textScale': textScale,
  };
}

/// What the page needs to mount one module bundle.
final class HostPageConfig {
  /// Describes the mount of the bundle of [moduleId].
  const HostPageConfig({
    required this.moduleId,
    required this.moduleVersion,
    required this.bundleEntry,
    required this.bundleCss,
    required this.bundleContract,
    this.route = '/',
    this.theme = const HostTheme(),
    this.locale,
    this.uploadsPending = false,
    this.folderArchives = false,
    this.saveText = false,
    this.linkKey,
  });

  /// The module id, such as `files`.
  final String moduleId;

  /// The module's version on the server.
  final String moduleVersion;

  /// The absolute path of the bundle's entry module.
  final String bundleEntry;

  /// The absolute paths of the bundle's stylesheets.
  final List<String> bundleCss;

  /// The web contract range the bundle supports.
  final String bundleContract;

  /// The module-relative route to open.
  final String route;

  /// The theme to start with.
  final HostTheme theme;

  /// The page's `session.locale`, a BCP 47 tag; null leaves it to the webview.
  final String? locale;

  /// Whether completed uploads wait for the page to take over the bridge
  /// (`uploads.take`). Only this marker is in the page; the claims never are.
  final bool uploadsPending;

  /// Whether this mount can save folder ZIPs in the platform dialog.
  final bool folderArchives;

  /// Whether this mount offers `ctx.objects.saveText` for a page-made table.
  final bool saveText;

  /// Proves to the bridge that the page's own script, and not the module, asks
  /// for a call or a mail (`links.open`). The script takes it out of the page
  /// before it loads the bundle.
  final String? linkKey;

  /// The JSON the page reads. Nothing in it but [linkKey] is a secret.
  Map<String, Object?> toJson() => {
    'contractVersion': webContractVersion,
    if (folderArchives) 'folderArchives': true,
    if (saveText) 'saveText': true,
    'linkKey': ?linkKey,
    'module': {'id': moduleId, 'version': moduleVersion},
    'bundle': {
      'entry': bundleEntry,
      'css': bundleCss,
      'contract': bundleContract,
    },
    'route': route,
    'theme': theme.toJson(),
    'locale': ?locale,
    if (uploadsPending) 'intent': {'kind': 'share', 'uploads': 'pending'},
  };
}

/// The host page, rendered for one mount.
final class HostPage {
  const HostPage._(this.html, this.policy);

  /// The document to load with the server's origin as its base URL.
  final String html;

  /// The page's `Content-Security-Policy` meta policy.
  final String policy;

  /// Fills [template] (`host.html`) with [bridge] (`host.js`), the server's
  /// [importMap] and [config].
  ///
  /// The import map and the bridge are the page's two inline scripts; their
  /// SHA-256 hashes are the only script sources besides `'self'`, so a script a
  /// bundle inserts does not run.
  factory HostPage.render({
    required String template,
    required String bridge,
    required Map<String, String> importMap,
    required HostPageConfig config,
  }) {
    if (bridge.contains('</script')) {
      throw ArgumentError.value(bridge, 'bridge', 'closes its own script');
    }
    for (final target in importMap.values) {
      if (!target.startsWith('/') || target.startsWith('//')) {
        throw FormatException('Import map target is not a same-origin path');
      }
    }
    final map = _inline(jsonEncode({'imports': importMap}));
    final policy = hostPolicyTemplate.replaceFirst(
      '{scripts}',
      "'self' ${_hash(map)} ${_hash(bridge)}",
    );
    final parts = {
      'csp': policy,
      'importMap': map,
      'config': _inline(jsonEncode(config.toJson())),
      'bridge': bridge,
    };
    // One pass, so a value is never searched for placeholders.
    final html = template.replaceAllMapped(
      RegExp(r'\{\{(\w+)\}\}'),
      (m) => parts[m[1]] ?? m[0]!,
    );
    return HostPage._(html, policy);
  }

  static String _hash(String script) =>
      "'sha256-${base64.encode(sha256.convert(utf8.encode(script)).bytes)}'";

  /// The JSON escape for `<`: the same string to a JSON reader.
  static final _escapedLessThan = '${String.fromCharCode(0x5c)}u003c';

  /// JSON that cannot close or open a tag inside the element holding it.
  static String _inline(String json) => json.replaceAll('<', _escapedLessThan);
}

/// The bundled host page files.
final class HostPageAssets {
  /// Wraps the loaded [template] and [bridge].
  const HostPageAssets({required this.template, required this.bridge});

  /// Reads the files `stube_module` ships.
  ///
  /// An app finds them under `packages/stube_module/`; the package's own tests
  /// find them without the prefix.
  static Future<HostPageAssets> load([AssetBundle? bundle]) async {
    final from = bundle ?? rootBundle;
    Future<String> read(String file) async {
      try {
        return await from.loadString('$_assetFolder/$file');
      } on FlutterError {
        return from.loadString('assets/host/$file');
      }
    }

    return HostPageAssets(
      template: await read('host.html'),
      bridge: await read('host.js'),
    );
  }

  /// `host.html` with its `{{…}}` placeholders.
  final String template;

  /// `host.js`, inlined into the page.
  final String bridge;

  /// Renders the page for [config] and the server's [importMap].
  HostPage render({
    required Map<String, String> importMap,
    required HostPageConfig config,
  }) => HostPage.render(
    template: template,
    bridge: bridge,
    importMap: importMap,
    config: config,
  );
}
