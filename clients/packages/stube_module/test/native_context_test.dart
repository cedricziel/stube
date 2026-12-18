import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:stube_module/stube_module.dart';

/// Each member of the web `BaseContext` and `ModuleContext`, read off the Dart
/// context. A member the Dart interface lacks does not compile here; a member
/// the web contract adds fails the comparison with `contract.ts` below.
final Map<String, Object? Function(NativeModuleContext)> _dartMembers = {
  'contractVersion': (c) => c.contractVersion,
  'module': (c) => c.module,
  'basePath': (c) => c.basePath,
  'session': (c) => c.session,
  'api': (c) => c.api,
  'theme': (c) => c.theme,
  'events': (c) => c.events,
  'objects': (c) => c.objects,
  'dnd': (c) => c.dnd,
  'background': (c) => c.background,
  'progress': (c) => c.progress,
  'toast': (c) => c.toast,
  'openModule': (c) => c.openModule,
  'signal': (c) => c.disposed,
  'window': (c) => c.window,
  'route': (c) => c.route,
  'onRouteChange': (c) => c.routeChanges,
  'navigate': (c) => c.navigate,
  'intent': (c) => c.intent,
};

/// The member names of the exported interface [name] in the web contract.
Set<String> _webMembers(String source, String name) {
  final body = RegExp(
    'export interface $name[^{]*\\{\\n(.*?)\\n\\}',
    dotAll: true,
  ).firstMatch(source)!.group(1)!;
  return RegExp(
    r'^  (?:readonly )?([A-Za-z_]\w*)[?(:<]',
    multiLine: true,
  ).allMatches(body).map((m) => m.group(1)!).toSet();
}

void main() {
  test('native_context_covers_module_context_members', () {
    final source = File('../../../web/packages/sdk/src/contract.ts')
        .readAsStringSync();
    final web = {
      ..._webMembers(source, 'BaseContext'),
      ..._webMembers(source, 'ModuleContext'),
    };

    expect(web, hasLength(19));
    expect(_dartMembers.keys.toSet(), web);
  });

  test('web_contract_version_matches_the_sdk', () {
    final sdk = File('../../../web/packages/sdk/src/index.ts')
        .readAsStringSync();
    final version = RegExp(r'CONTRACT_VERSION = "([^"]+)"')
        .firstMatch(sdk)!
        .group(1);

    expect(webContractVersion, version);
  });
}
