import 'package:stube_api/stube_api.dart';

import 'server_info.dart';

/// Reads the server's discovery document through the generated operation.
Future<ServerInfo> discover(StubeClient client) async {
  final discovery = await CoreApi(client).getDiscovery();
  return ServerInfo.fromDiscovery(discovery);
}
