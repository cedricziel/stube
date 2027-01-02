import 'dart:convert';
import 'dart:io';

import 'package:crypto/crypto.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:stube_module/src/host_page.dart';

const _config = HostPageConfig(
  moduleId: 'files',
  moduleVersion: '0.1.0',
  bundleEntry: '/ui/modules/files/index.js',
  bundleCss: ['/ui/modules/files/index.css'],
  bundleContract: '^1.1',
);

const _importMap = {
  'svelte': '/assets/rt/svelte-abc.js',
  '@stube/sdk': '/assets/rt/stube-sdk-abc.js',
};

HostPage _render({
  Map<String, String> importMap = _importMap,
  HostPageConfig config = _config,
  String? bridge,
}) {
  final assets = HostPageAssets(
    template: File('assets/host/host.html').readAsStringSync(),
    bridge: bridge ?? File('assets/host/host.js').readAsStringSync(),
  );
  return assets.render(importMap: importMap, config: config);
}

String _hash(String text) =>
    "'sha256-${base64.encode(sha256.convert(utf8.encode(text)).bytes)}'";

/// The shell's policy, read from the Rust source that builds its header.
String _shellPolicy({required String scripts}) {
  final source = File('../../../server/crates/stube-web/src/serve.rs')
      .readAsStringSync();
  final body = RegExp(
    r'fn content_security_policy.*?format!\(\s*("default-src.*?)scripts\.join',
    dotAll: true,
  ).firstMatch(source)![1]!;
  final template = RegExp(r'"((?:[^"\\]|\\.)*)"', dotAll: true)
      .allMatches(body)
      .map((m) => m[1]!.replaceAll(RegExp(r'\\\n\s*'), ''))
      .join();
  return template.replaceFirst('{}', scripts).replaceFirst('{}', "'self'");
}

List<RegExpMatch> _scripts(String html) => RegExp(
  r'<script([^>]*)>(.*?)</script>',
  dotAll: true,
).allMatches(html).toList();

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();

  test('host_page_matches_the_golden_the_browser_tests_render', () {
    // `web/e2e/golden.test.ts` renders the same inputs in TypeScript, so the two
    // renderers cannot drift apart. `UPDATE_GOLDEN=1` rewrites the file.
    final html = _render(
      bridge: '/*bridge*/',
      importMap: {'svelte': '/assets/rt/svelte-abc.js'},
    ).html;
    final golden = File('test/fixtures/host_page.golden.html');
    if (Platform.environment['UPDATE_GOLDEN'] == '1') {
      golden.writeAsStringSync(html);
    }
    expect(html, golden.readAsStringSync());
  });

  test('the_bundled_assets_load_as_the_files_on_disk', () async {
    final assets = await HostPageAssets.load();
    expect(assets.template, File('assets/host/host.html').readAsStringSync());
    expect(assets.bridge, File('assets/host/host.js').readAsStringSync());
  });

  test('host_page_csp_matches_shell_policy', () {
    final page = _render();
    final scripts = [
      for (final s in _scripts(page.html))
        if (!s[1]!.contains('application/json')) s[2]!,
    ];
    final hashes = scripts.map(_hash).join(' ');

    // The shell's policy with its import-map hash swapped for the page's own
    // two inline scripts, and the directive a meta policy ignores dropped.
    final expected = _shellPolicy(scripts: "'self' $hashes")
        .replaceFirst("frame-ancestors 'none'; ", '');
    expect(page.policy, expected);
    expect(
      page.html,
      contains(
        '<meta http-equiv="Content-Security-Policy" content="$expected" />',
      ),
    );
    expect(page.policy, isNot(contains('unsafe-eval')));
    expect(page.policy, isNot(contains("script-src 'self' 'unsafe-inline'")));
  });

  test('host_page_policy_lists_exactly_its_executable_inline_scripts', () {
    final page = _render();
    final inline = _scripts(page.html).where((s) => !s[1]!.contains('src='));
    final executable = inline
        .where((s) => !s[1]!.contains('application/json'))
        .map((s) => s[2]!)
        .toList();

    expect(executable, hasLength(2));
    for (final text in executable) {
      expect(page.policy, contains(_hash(text)));
    }
    expect(RegExp("'sha256-").allMatches(page.policy), hasLength(2));
    // The configuration is data, not script: the policy does not vouch for it.
    expect(page.policy, isNot(contains(_hash(_config.toJson().toString()))));
  });

  test('host_page_has_no_external_script_or_stylesheet', () {
    final html = _render().html;
    expect(html, isNot(contains(RegExp(r'<script[^>]*\ssrc='))));
    expect(html, isNot(contains('<link')));
    expect(html, isNot(contains('<style')));
    expect(html, isNot(contains('<base')));
  });

  test('host_page_config_and_import_map_cannot_close_their_element', () {
    final page = _render(
      importMap: {'x': '/a</script><script>alert(1)</script>'},
      config: const HostPageConfig(
        moduleId: 'files',
        moduleVersion: '</script><img src=x>',
        bundleEntry: '/e.js',
        bundleCss: [],
        bundleContract: '^1',
      ),
    );
    expect(_scripts(page.html), hasLength(3));
    expect(page.html, isNot(contains('<img')));
    // `<` is still the same JSON string for the page.
    final config = _scripts(page.html)
        .firstWhere((s) => s[1]!.contains('application/json'))[2]!;
    expect(
      (jsonDecode(config) as Map)['module'],
      containsPair('version', '</script><img src=x>'),
    );
  });

  test('import_map_outside_the_server_is_refused', () {
    for (final target in [
      'https://elsewhere.example/svelte.js',
      '//elsewhere.example/svelte.js',
      'svelte.js',
    ]) {
      expect(
        () => _render(importMap: {'svelte': target}),
        throwsFormatException,
        reason: target,
      );
    }
  });

  test('bridge_that_closes_its_own_script_is_refused', () {
    expect(() => _render(bridge: 'x</script>y'), throwsArgumentError);
  });

  test('host_page_config_carries_no_secret', () {
    final json = jsonEncode(_config.toJson());
    expect(
      json,
      isNot(matches(RegExp('token|secret|cookie|csrf', caseSensitive: false))),
    );
    expect(_config.toJson()['contractVersion'], '1.7.0');
  });

  test('save_text_is_a_marker_in_the_config_only_when_offered', () {
    expect(_config.toJson().containsKey('saveText'), isFalse);
    const offered = HostPageConfig(
      moduleId: 'files',
      moduleVersion: '0.1.0',
      bundleEntry: '/ui/modules/files/index.js',
      bundleCss: [],
      bundleContract: '^1.3',
      saveText: true,
    );
    expect(offered.toJson()['saveText'], isTrue);
  });

  test('pending_uploads_are_a_marker_in_the_config_and_nothing_more', () {
    const pending = HostPageConfig(
      moduleId: 'files',
      moduleVersion: '0.1.0',
      bundleEntry: '/ui/modules/files/index.js',
      bundleCss: [],
      bundleContract: '^1.3',
      route: '/save',
      uploadsPending: true,
    );

    expect(pending.toJson()['intent'], {'kind': 'share', 'uploads': 'pending'});
    expect(_config.toJson().containsKey('intent'), isFalse);
  });

  test('the_shipped_bridge_file_has_no_closing_script_tag', () {
    expect(
      File('assets/host/host.js').readAsStringSync(),
      isNot(contains('</script')),
    );
  });
}
