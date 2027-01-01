part of 'work_node.dart';

// Match rpi-extcore workspace::download_at. Verify even for chunked responses.
const _projectDownloadLimit = 40 * 1024 * 1024;
const _projectImageLimit = 20 * 1024 * 1024;
// Allow room for JSON escaping around the native 1 MiB file and 2 MiB Git caps.
const _projectJsonLimit = 16 * 1024 * 1024;
const _projectErrorLimit = 4096;

/// Validates a decoded path against the project browser's private-path policy.
bool isProjectRelativePath(String path) {
  if (path.contains('\\') ||
      path.contains(':') ||
      _controlPattern.hasMatch(path)) {
    return false;
  }
  return path.split('/').every((part) {
    final name = part.toLowerCase();
    return name.isNotEmpty &&
        !const {
          '.',
          '..',
          '.git',
          '.rpi',
          'node_modules',
          'target',
          '.deploy',
        }.contains(name) &&
        !name.startsWith('.env');
  });
}

typedef ProjectEntry = ({String name, String path, bool isDirectory});
typedef ProjectDirectoryPage = ({
  List<ProjectEntry> entries,
  String? nextCursor,
});
typedef ProjectChange = ({
  String path,
  String? originalPath,
  String status,
  bool staged,
  bool unstaged,
});
typedef ProjectGitStatus = ({
  bool isRepository,
  String? branch,
  List<ProjectChange> files,
});

/// Wire modes for GET projects/{id}/search.
enum ProjectSearchMode { fileName, text }

/// Text hits carry a one-based line number. File hits carry only a path.
typedef ProjectSearchHit = ({String path, int? line, String preview});
typedef ProjectSearchResults = ({List<ProjectSearchHit> hits, bool truncated});

// Mirror workspace/project_search.rs. Bound the JSON body even without a
// Content-Length header, allowing for escaping and UTF-8 previews.
const _searchHitLimit = 100;

const _searchPathBytes = 4096;
const _searchPreviewChars = 240;
const _searchFileBytes = 1024 * 1024;
const _searchBodyLimit = 2 * 1024 * 1024;

final _invalidSearchText = RegExp(
  r'[\u2028\u2029\uD800-\uDFFF]',
  unicode: true,
);

/// Maximum UTF-8 query length accepted by workspace/project_search.rs.
const projectSearchQueryBytes = 256;

/// Validate committed search text before sending it to the node.
bool validProjectQuery(String query) =>
    query.isNotEmpty &&
    query.length <= projectSearchQueryBytes &&
    !_controlPattern.hasMatch(query) &&
    !_invalidSearchText.hasMatch(query) &&
    utf8.encode(query).length <= projectSearchQueryBytes;

/// Safe for insertion as a single project-relative reference in a draft.
bool validProjectReference(String path) =>
    path.length <= _searchPathBytes &&
    isProjectRelativePath(path) &&
    !_invalidSearchText.hasMatch(path) &&
    utf8.encode(path).length <= _searchPathBytes;

ProjectSearchResults _decodeSearch(Json data, ProjectSearchMode mode) {
  final values = data['hits'];
  if (values is! List || values.length > _searchHitLimit) {
    throw const FormatException();
  }
  final hits = _array(values, (value) {
    final item = _object(value);
    final path = _string(item['path']);
    final preview = _string(item['preview']);
    final line = item['line'] == null ? null : _integer(item['line']);
    if (!validProjectReference(path) ||
        (mode == ProjectSearchMode.fileName
            ? line != null || preview.isNotEmpty
            : line == null ||
                  line < 1 ||
                  line > _searchFileBytes ||
                  preview.runes.length > _searchPreviewChars ||
                  preview.contains('\n') ||
                  preview.contains('\x00'))) {
      throw const FormatException();
    }
    return (path: path, line: line, preview: preview);
  });
  return (hits: hits, truncated: _boolean(data['truncated']));
}

extension ProjectReads on WorkNode {
  /// Scope temporary search results to the current verified login and link.
  Object? get projectSearchGeneration {
    if (recovery._reset == null ||
        _closed ||
        !_confirmed ||
        needsAuthorization ||
        _cookie == null ||
        _cookieExpiresAt?.isAfter(DateTime.now()) == false ||
        _history?.revoked == true ||
        !recovery.available ||
        recovery.blocked != null ||
        recovery.recovering) {
      return null;
    }
    return (_grant, _generation, _transport, recovery.revision);
  }

  /// Search the entire selected project. Never emulate search with file reads
  /// on older nodes. Callers may invalidate an outstanding query or session.
  Future<ProjectSearchResults> projectSearch(
    String projectId,
    String query, {
    required ProjectSearchMode mode,
    bool Function()? isCurrent,
  }) async {
    if (mode == ProjectSearchMode.fileName) query = query.trim();
    if (!validProjectQuery(query)) throw const NodeException(_invalidResponse);
    final generation = projectSearchGeneration;
    bool current() =>
        generation != null &&
        generation == projectSearchGeneration &&
        (isCurrent?.call() ?? true);
    final result = await _projectResponse(
      projectId,
      ['search'],
      query: {'mode': mode.name, 'query': query},
      accept: 'application/json',
      isCurrent: current,
      read: (response, mime) async {
        if (mime != 'application/json' ||
            response.statusCode != HttpStatus.ok) {
          await response.listen(null).cancel();
          throw const NodeException(_invalidResponse);
        }
        final bytes = await _readProjectBody(response, _searchBodyLimit);
        return _decodeSearch(_object(_strictJson(utf8.decode(bytes))), mode);
      },
    );
    if (!current()) throw const NodeException(_invalidResponse);
    return result;
  }

  Future<ProjectDirectoryPage> projectDirectory(
    String projectId,
    String path, {
    String? cursor,
  }) => _projectJson(
    projectId,
    ['files'],
    path: path,
    allowRoot: true,
    query: {'page': '1', 'cursor': ?cursor},
    decode: (data) {
      if (data['path'] != path) throw const FormatException();
      final entries = _array(data['entries'], (value) {
        final entry = _object(value);
        final name = _string(entry['name']);
        final child = _string(entry['path']);
        final kind = _string(entry['kind']);
        if (name.contains('/') ||
            child != (path.isEmpty ? name : '$path/$name') ||
            (kind != 'directory' && kind != 'file') ||
            _integer(entry['size']) < 0) {
          throw const FormatException();
        }
        return (name: name, path: child, isDirectory: kind == 'directory');
      });
      final pagination = data['pagination'];
      String? nextCursor;
      if (pagination == null) {
        if (cursor != null) throw const FormatException();
      } else {
        final page = _object(pagination);
        final complete = _boolean(page['complete']);
        nextCursor = _optionalString(page['nextCursor']);
        if (entries.length > 200 ||
            (complete && nextCursor != null) ||
            (!complete &&
                (entries.isEmpty ||
                    nextCursor == null ||
                    nextCursor.isEmpty ||
                    nextCursor.length > 128 ||
                    _controlPattern.hasMatch(nextCursor) ||
                    nextCursor == cursor))) {
          throw const FormatException();
        }
      }
      return (
        entries: entries
            .where((entry) => isProjectRelativePath(entry.path))
            .toList(growable: false),
        nextCursor: nextCursor,
      );
    },
  );

  Future<String> projectFile(String projectId, String path) => _projectJson(
    projectId,
    ['file'],
    path: path,
    decode: (data) {
      if (data['path'] != path) throw const FormatException();
      return _string(data['content']);
    },
  );

  /// Copy a regular file to the caller's private staging file. The node's
  /// project download endpoint and this client both enforce the 40 MiB limit.
  Future<void> downloadProjectFile(
    String projectId,
    String path,
    File target,
  ) => _projectResponse(
    projectId,
    ['download'],
    path: path,
    accept: 'application/octet-stream',
    read: (response, mime) async {
      if (response.statusCode != HttpStatus.ok ||
          mime != 'application/octet-stream') {
        await response.listen(null).cancel();
        throw const NodeException(_invalidResponse);
      }
      final size = response.contentLength;
      if (size > _projectDownloadLimit) {
        await response.listen(null).cancel();
        throw const NodeException('File download limit exceeded.', status: 413);
      }
      final transport = _transport;
      final revision = recovery.revision;
      final output = await target
          .open(mode: FileMode.write)
          .onError<FileSystemException>((error, stack) async {
            await response.listen(null).cancel();
            Error.throwWithStackTrace(error, stack);
          });
      var received = 0;
      try {
        await for (final chunk in response.timeout(_timeout)) {
          _requireTransport(transport, revision: revision);
          if (needsAuthorization) throw _httpError(401);
          received += chunk.length;
          if (received > _projectDownloadLimit) {
            throw const NodeException(
              'File download limit exceeded.',
              status: 413,
            );
          }
          await output.writeFrom(chunk);
        }
        _requireTransport(transport, revision: revision);
        if (needsAuthorization) throw _httpError(401);
        if (size >= 0 && received != size) {
          throw const NodeException(_invalidResponse);
        }
      } finally {
        await output.close();
      }
    },
  );

  /// Retrieve only the named content-addressed copy for the selected session.
  /// Absolute paths from conversation text never reach the filesystem API.
  Future<Uint8List> sessionAttachmentImage(
    String projectId,
    String sessionId,
    String digest,
    String name,
  ) async {
    if (!_validRealtimeId(sessionId) ||
        !_secretPattern.hasMatch(digest) ||
        name.isEmpty ||
        name.contains(RegExp(r'[\\/:<>"|?*]')) ||
        _controlPattern.hasMatch(name) ||
        name.startsWith('.') ||
        utf8.encode(name).length > 240) {
      throw const NodeException(_invalidResponse);
    }
    final generation = _generation;
    final transport = _transport;
    final revision = recovery.revision;
    final bytes = await _projectGet(
      projectId,
      ['attachment-image'],
      query: {'sessionId': sessionId, 'sha256': digest, 'name': name},
      accept: 'image/png, image/jpeg',
      mediaTypes: const {'image/png', 'image/jpeg'},
      limit: _projectImageLimit,
      decode: (bytes, mime) {
        if (RasterImageFormat.detect(bytes)?.mime != mime ||
            sha256.convert(bytes).toString() != digest) {
          throw const NodeException(_invalidResponse);
        }
        return bytes;
      },
    );
    _requireTransport(transport, revision: revision);
    if (generation != _generation || needsAuthorization) throw _httpError(401);
    return bytes;
  }

  Future<Uint8List> projectImage(String projectId, String path) => _projectGet(
    projectId,
    ['image'],
    path: path,
    accept: RasterImageFormat.mediaTypes.join(', '),
    limit: _projectImageLimit,
    mediaTypes: RasterImageFormat.mediaTypes,
    decode: (bytes, mime) {
      if (RasterImageFormat.detect(bytes)?.mime != mime) {
        throw const NodeException('图片格式与内容不符。', status: 415);
      }
      return bytes;
    },
  );

  /// Read Git changes. Optional suggestions can be invalidated before a
  /// delayed response affects the active session.
  Future<ProjectGitStatus> projectGitStatus(
    String projectId, {
    bool Function()? isCurrent,
  }) => _projectJson(
    projectId,
    ['git', 'status'],
    isCurrent: isCurrent,
    decode: (data) {
      final files = _array(data['files'], (value) {
        final file = _object(value);
        final original = _optionalString(file['originalPath']);
        return (
          path: _string(file['path']),
          originalPath: original != null && isProjectRelativePath(original)
              ? original
              : null,
          status: _string(file['status']),
          staged: _boolean(file['staged']),
          unstaged: _boolean(file['unstaged']),
        );
      });
      return (
        isRepository: _boolean(data['isRepository']),
        branch: _optionalString(data['branch']),
        files: files
            .where((file) => isProjectRelativePath(file.path))
            .toList(growable: false),
      );
    },
  );

  Future<String> projectDiff(
    String projectId,
    String path, {
    required bool staged,
  }) => _projectJson(
    projectId,
    ['git', 'diff'],
    path: path,
    query: {'staged': '$staged'},
    decode: (data) {
      if (data['path'] != path ||
          (data['staged'] != null && data['staged'] != staged)) {
        throw const FormatException();
      }
      return _string(data['patch']);
    },
  );

  Future<T> _projectJson<T>(
    String projectId,
    List<String> endpoint, {
    String? path,
    bool allowRoot = false,
    Map<String, String> query = const {},
    bool Function()? isCurrent,
    required T Function(Json) decode,
  }) => _projectGet(
    projectId,
    endpoint,
    path: path,
    allowRoot: allowRoot,
    isCurrent: isCurrent,
    query: query,
    accept: 'application/json',
    limit: _projectJsonLimit,
    decode: (bytes, _) => decode(_object(jsonDecode(utf8.decode(bytes)))),
  );

  // The shared JSON request helper collects its response before decoding. These
  // reads need a streaming limit and, for raster previews, raw bytes.
  Future<T> _projectGet<T>(
    String projectId,
    List<String> endpoint, {
    String? path,
    bool allowRoot = false,
    Map<String, String> query = const {},
    bool Function()? isCurrent,
    required String accept,
    required int limit,
    Set<String>? mediaTypes,
    required T Function(Uint8List, String?) decode,
  }) => _projectResponse(
    projectId,
    endpoint,
    path: path,
    allowRoot: allowRoot,
    isCurrent: isCurrent,
    query: query,
    accept: accept,
    mediaTypes: mediaTypes,
    read: (response, mime) async =>
        decode(await _readProjectBody(response, limit), mime),
  );

  Future<T> _projectResponse<T>(
    String projectId,
    List<String> endpoint, {
    String? path,
    bool allowRoot = false,
    Map<String, String> query = const {},
    bool Function()? isCurrent,
    required String accept,
    Set<String>? mediaTypes,
    bool recoverCookie = true,
    required Future<T> Function(HttpClientResponse, String?) read,
  }) async {
    if (!_validRealtimeId(projectId) ||
        const {'.', '..'}.contains(projectId) ||
        projectId.contains('/') ||
        projectId.contains('\\')) {
      throw const NodeException('无效的项目 ID。');
    }
    if (path != null &&
        !(allowRoot && path.isEmpty) &&
        !isProjectRelativePath(path)) {
      throw const NodeException('无效的项目路径。');
    }
    if (isCurrent?.call() == false) throw const NodeException(_invalidResponse);
    if (keepsHistory || _device != null) await _ensureConnection();
    final transport = _transport;
    final cookie = _sessionCookie();
    final url = _url(
      ['projects', projectId, ...endpoint],
      {'path': ?path, ...query},
    );
    HttpClientRequest? pending;
    try {
      final request = await _openRequest('GET', url);
      pending = request;
      if (isCurrent?.call() == false) {
        request.abort();
        throw const NodeException(_invalidResponse);
      }
      request
        ..followRedirects = false
        ..headers.set('x-rpi-web', '1')
        ..headers.set(HttpHeaders.acceptHeader, accept)
        ..headers.set(HttpHeaders.cookieHeader, cookie);
      final response = await request.close().timeout(_timeout);
      if (isCurrent?.call() == false) {
        await response.listen(null).cancel();
        throw const NodeException(_invalidResponse);
      }
      _requireTransport(transport);
      final status = response.statusCode;
      if (status == 401 && _device != null && recoverCookie) {
        await response.listen(null).cancel();
        await _recoverCookie(cookie);
        return await _projectResponse(
          projectId,
          endpoint,
          path: path,
          allowRoot: allowRoot,
          query: query,
          accept: accept,
          mediaTypes: mediaTypes,
          read: read,
          recoverCookie: false,
          isCurrent: isCurrent,
        );
      }
      if (status == 401) await _rejectLogin();
      if (status == 400) {
        final reason = await _projectErrorField(response, 'error');
        if (reason == 'select a regular file' &&
            (endpoint.first == 'file' || endpoint.first == 'image')) {
          throw const ProjectNotFile();
        }
        if (endpoint.first == 'git' &&
            (reason == 'select a changed file' ||
                reason == 'project is not a Git repository')) {
          throw NodeException(reason!, status: 400);
        }
        throw _httpError(status);
      }
      if (status == 403) {
        // A project path can be denied while the node session is still valid.
        await _checkProjectForbidden(response);
      }
      final mime = response.headers.contentType?.mimeType.toLowerCase();
      if (status < 200 ||
          status >= 300 ||
          (mediaTypes != null && !mediaTypes.contains(mime))) {
        await response.listen(null).cancel();
        if (status < 200 || status >= 300) throw _httpError(status);
        throw const NodeException('此图片格式无法预览。', status: 415);
      }
      final result = await read(response, mime);
      _requireTransport(transport);
      return result;
    } on FormatException {
      throw const NodeException(_invalidResponse);
    } on TimeoutException {
      pending?.abort();
      throw const NodeException('The node did not respond in time.');
    } on IOException {
      throw const NodeException('The connection to the node failed.');
    }
  }
}

/// The project entry may be a directory. Only a directory read can confirm it.
class ProjectNotFile extends NodeException {
  const ProjectNotFile() : super('select a regular file', status: 400);
}

class _ProjectPathDenied extends NodeException {
  const _ProjectPathDenied() : super('无法访问此项目路径。', status: 403);

  @override
  bool get authorizationLost => false;
}

Future<String?> _projectErrorField(
  HttpClientResponse response,
  String key,
) async {
  try {
    final bytes = await _readProjectBody(response, _projectErrorLimit);
    final data = _object(jsonDecode(utf8.decode(bytes)));
    return _optionalString(data[key]);
  } on FormatException {
    // Some intermediaries return a plain-text or empty denial.
  } on NodeException {
    // The error body can be discarded once it exceeds the read limit.
  }
  return null;
}

Future<Never> _checkProjectForbidden(HttpClientResponse response) async {
  if (await _projectErrorField(response, 'code') == 'sharing_disabled') {
    throw _httpError(403);
  }
  throw const _ProjectPathDenied();
}

Future<Uint8List> _readProjectBody(
  HttpClientResponse response,
  int limit,
) async {
  const tooLarge = NodeException('内容过大，无法预览。', status: 413);
  if (response.contentLength > limit) {
    await response.listen(null).cancel();
    throw tooLarge;
  }
  final chunks = StreamIterator(response);
  final bytes = BytesBuilder(copy: false);
  Future<Uint8List> collect() async {
    while (await chunks.moveNext()) {
      final chunk = chunks.current;
      if (chunk.length > limit - bytes.length) throw tooLarge;
      bytes.add(chunk);
    }
    return bytes.takeBytes();
  }

  try {
    return await collect().timeout(_timeout);
  } finally {
    await chunks.cancel();
  }
}
