import 'dart:io';

import 'package:http/http.dart' as http;
import 'package:http/io_client.dart';

/// The `dart:io` client under [uploadHttpClient], with the connect timeout set.
///
/// Kept apart so that a test can look at the client it builds.
HttpClient createUploadIoClient({
  Duration connectTimeout = const Duration(seconds: 15),
}) => HttpClient()..connectionTimeout = connectTimeout;

/// The HTTP client an upload should run on.
///
/// `IOClient` honours an abort only once the connection is open, so the connect phase is
/// bounded here: [connectTimeout] is the `HttpClient.connectionTimeout`, and a connection
/// that does not open in time fails like any other connection error.
http.Client uploadHttpClient({
  Duration connectTimeout = const Duration(seconds: 15),
}) => IOClient(createUploadIoClient(connectTimeout: connectTimeout));
