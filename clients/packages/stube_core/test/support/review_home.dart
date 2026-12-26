import 'dart:convert';

import 'package:http/http.dart' as http;

/// A direct managed destination for the controller and Hub harnesses.
http.Response? reviewHome(String path, String folder, String name) {
  const root = 'stube:files:folder:00000000-0000-4000-8000-000000000099';
  final spaces = path == '/api/files/v1/spaces';
  if (!spaces &&
      path != '/api/files/v1/folders/${root.split(':').last}/children') {
    return null;
  }
  return http.Response(
    jsonEncode({
      'items': [
        if (spaces)
          {'kind': 'home', 'root': root}
        else
          {
            'kind': 'folder',
            'parent': root,
            'id': folder,
            'name': name,
            'origin': 'managed',
          },
      ],
      'next_cursor': null,
    }),
    200,
    headers: {'content-type': 'application/json'},
  );
}
