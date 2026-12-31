part of 'work_node.dart';

class RecentNode {
  const RecentNode._(
    this.origin,
    this.nodeId,
    this._pin,
    this._usesPairing, {
    this.hasSavedBinding = false,
    this.bindingProblem,
  });

  factory RecentNode._fromJson(Json json) {
    final id = _string(json['nodeId']);
    if (!_validRealtimeId(id)) throw const FormatException();
    final pin = _optionalString(json['pin']);
    if (pin != null && !_secretPattern.hasMatch(pin)) {
      throw const FormatException();
    }
    return RecentNode._(
      _normalizeNodeOrigin(_string(json['origin'])),
      id,
      pin,
      pin != null && json['passwordLogin'] != true,
    );
  }

  final Uri origin;
  final String nodeId;
  final String? _pin;
  final bool _usesPairing;

  /// Null when secure storage could not be read.
  final bool? hasSavedBinding;
  final String? bindingProblem;
  bool get usesPairing => _usesPairing;

  String get key => sha256.convert(utf8.encode('$origin\n$nodeId')).toString();

  Json toJson() => {
    'origin': '$origin',
    'nodeId': nodeId,
    'pin': ?_pin,
    if (_pin != null && !_usesPairing) 'passwordLogin': true,
  };
}

// A catalog can be handed to prefetch after a clear, even by another handle.
final _catalogGenerations = Expando<Object>();

class _NodeHistory {
  Object? generation = Object();
  final deleted = <String>{};
  Object? catalogRequest;
  Map<String, String?>? projects;
  Future<(_DevicePairing?, EasyTierProfile?)>? preparing;
  Future<void>? catalogWrite;
  String snapshot(String id) => _snapshotName(
    id,
    projects?[id],
    unlisted: projects != null && !projects!.containsKey(id),
  );
  final readingWrites = <String, Future<void>>{};

  Json filtered(Json data) => deleted.isEmpty || data['sessions'] is! List
      ? data
      : {
          ...data,
          'sessions': [
            for (final item in data['sessions'] as List)
              if (!deleted.contains(_object(item)['sessionId'])) item,
          ],
        };
}

class OfflineStorageInfo {
  const OfflineStorageInfo(this.node, this.catalogBytes, this.snapshots);
  final RecentNode node;
  final int? catalogBytes;
  final List<({String? title, int bytes})> snapshots;
  int get bytes =>
      snapshots.fold(catalogBytes ?? 0, (sum, item) => sum + item.bytes);
}

class RecentNodes {
  RecentNodes({
    Future<Directory> Function()? directory,
    FlutterSecureStorage? credentials,
  }) : _directory = directory ?? getApplicationSupportDirectory,
       _credentials = credentials ?? const FlutterSecureStorage();

  static const _maxRecent = 12;
  final Future<Directory> Function() _directory;
  final FlutterSecureStorage _credentials;
  Future<void> _updates = Future.value();
  Future<void> _cacheWrites = Future.value();

  final _histories = <String, _NodeHistory>{};

  void _attach(WorkNode node) {
    node._recent = this;
    node._history = _histories.putIfAbsent(
      node.recentNode.key,
      _NodeHistory.new,
    );
  }

  void _replaceGrant(WorkNode node) {
    final entry = node.recentNode;
    _histories.remove(entry.key)?.generation = null;
    node._cache = null;
    node._restoreCredential = null;
    _attach(node);
    node._history!.preparing = _save(() async {
      // A login-only QR can retain the device binding, never the history key.
      try {
        if (entry._usesPairing &&
            node._device == null &&
            (await _load(strict: true)).any(
              (e) =>
                  e.key == entry.key && e._usesPairing && e._pin == entry._pin,
            )) {
          return await _savedPairing(entry);
        }
        return (null, null);
      } finally {
        await _HistoryCache.purge(this, entry);
      }
    });
  }

  // Background saves are best effort. Explicit operations await the original
  // future so storage errors reach the caller without poisoning the queue.
  Future<T> _save<T>(Future<T> Function() write) {
    final pending = _cacheWrites.then((_) => write());
    _cacheWrites = pending.then<void>((_) {}, onError: (Object _) {});
    return pending;
  }

  Future<void> forget(RecentNode entry) {
    final pending = _updates.then((_) async {
      final nodes = await _load(strict: true);
      _histories.remove(entry.key)?.generation = null;
      await Future.wait([
        _credentials.delete(key: 'work-node-${entry.key}'),
        _save(() async {
          final folder = Directory('${(await _folder()).path}/${entry.key}');
          if (await folder.exists()) await folder.delete(recursive: true);
        }),
      ]);
      await _writeConnections({
        'nodes': [
          for (final item in nodes)
            if (item.key != entry.key) item.toJson(),
        ],
      });
    });
    _updates = pending.catchError((Object _) {});
    return pending;
  }

  Future<void> clearOfflineStorage(RecentNode entry) {
    _histories[entry.key]?.generation = Object();
    return _save(() => _HistoryCache.purge(this, entry, keepGrants: true));
  }

  Future<OfflineStorageInfo> inspectOfflineStorage(RecentNode entry) =>
      _save(() async {
        final cache = await _HistoryCache.saved(this, entry);
        if (cache == null) return OfflineStorageInfo(entry, null, const []);
        final folder = await cache.folder;
        final snapshots = <({String? title, int bytes})>[];
        int? catalogBytes;
        if (await folder.exists()) {
          final catalog = await cache.read(_HistoryCache.catalog);
          final sessions = catalog?['sessions'];
          final titles = <String, String>{};
          if (sessions is List) {
            for (final item in sessions) {
              if (item case {'sessionId': String id}) {
                titles[_snapshotName(id, _optionalString(item['projectId']))] =
                    item['title'] is String ? item['title'] as String : id;
              }
            }
          }
          await for (final file in folder.list(followLinks: false)) {
            if (file is! File) continue;
            final name = file.uri.pathSegments.last;
            if (name == 'catalog.json') {
              catalogBytes = await file.length();
            } else if (name.endsWith('.snapshot.json')) {
              snapshots.add((title: titles[name], bytes: await file.length()));
            }
          }
          snapshots.sort((a, b) => b.bytes.compareTo(a.bytes));
        }
        if (!await cache.current()) {
          return OfflineStorageInfo(entry, null, const []);
        }
        return OfflineStorageInfo(entry, catalogBytes, snapshots);
      });

  Future<List<RecentNode>> load() async {
    await _updates;
    final entries = await _load();
    // Pre-encryption caches lack proof of ownership. Remove only known
    // rebuildable records, leaving the sibling drafts directory untouched.
    for (final entry in entries) {
      try {
        await _HistoryCache.purge(this, entry, legacyOnly: true);
      } on FileSystemException {
        // Legacy files are never read. Retry cleanup on next launch.
      }
    }
    // Only the secure record can establish that this phone has a binding.
    return Future.wait(
      entries.map((entry) async {
        if (!entry._usesPairing) return entry;
        try {
          final (device, profile) = await _savedPairing(entry);
          if (device != null || profile != null) {
            return RecentNode._(
              entry.origin,
              entry.nodeId,
              entry._pin,
              true,
              hasSavedBinding: true,
              bindingProblem: device == null ? profile?.bindingProblem : null,
            );
          }
        } on Exception {
          // Show the connection with an unknown binding while the keychain is locked.
          return RecentNode._(
            entry.origin,
            entry.nodeId,
            entry._pin,
            true,
            hasSavedBinding: null,
          );
        }
        return entry;
      }),
    );
  }

  (_DevicePairing?, EasyTierProfile?) _pairing(Json data, RecentNode entry) {
    if (!entry._usesPairing ||
        (data['pin'] != null && data['pin'] != entry._pin)) {
      return (null, null);
    }
    final device =
        data['device'] != null &&
            data['pin'] == entry._pin &&
            entry._pin != null
        ? _DevicePairing.restore(data['device'], entry.nodeId)
        : null;
    return (device, _decode(() => EasyTierProfile.parse(data['easyTier'])));
  }

  Future<(_DevicePairing?, EasyTierProfile?)> _savedPairing(
    RecentNode entry,
  ) async {
    final value = await _credentials.read(key: 'work-node-${entry.key}');
    if (value == null) return (null, null);
    try {
      final data = _object(jsonDecode(value));
      if (!_secretPattern.hasMatch(_string(data['token']))) return (null, null);
      final cache = _HistoryCache.fromRecord(this, entry, data);
      if (data.containsKey('cacheKey') &&
          (cache == null || !await (await cache.folder).exists())) {
        return (null, null);
      }
      return _pairing(data, entry);
    } on FormatException {
      return (null, null);
    }
  }

  // A late renewal or revocation cannot overwrite a newer pairing or undo forget.
  Future<void> _updateDevice(
    WorkNode node,
    _DevicePairing device, {
    bool revoked = false,
  }) {
    final history = node._history!;
    final entry = node.recentNode;
    if (history.generation == null || _histories[entry.key] != history) {
      return Future.value();
    }
    final key = 'work-node-${entry.key}';
    final cache = node._cache;
    Future<void>? cleanup;
    if (revoked) {
      history.generation = null;
      _histories.remove(entry.key);
      node._cache = null;
      cleanup = _save(() async {
        if (cache != null) {
          final folder = await cache.folder;
          if (await folder.exists()) await folder.delete(recursive: true);
        }
        await _HistoryCache.purge(this, entry, legacyOnly: true);
      });
    }
    final pending = _updates.then((_) async {
      final value = await _credentials.read(key: key);
      if (value == null) return;
      final data = _object(jsonDecode(value));
      if (data['pin'] != entry._pin ||
          _object(data['device'])['deviceId'] != device.id ||
          _HistoryCache.fromRecord(this, entry, data)?.id != cache?.id) {
        return;
      }
      if (revoked) {
        await _credentials.delete(key: key);
      } else if (history.generation != null &&
          !node._closed &&
          identical(node._device, device)) {
        await _credentials.write(
          key: key,
          value: jsonEncode({
            ...data,
            'token': node._cookie!.value,
            'expiresAt': node._cookieExpiresAt?.millisecondsSinceEpoch,
            'easyTier': ?node._relay?.profile.toJson(),
          }),
        );
        if (identical(node._device, device)) node._bindingSaved = true;
      }
    });
    _updates = pending.catchError((Object _) {
      if (identical(node._device, device)) node._bindingSaved = false;
    });
    return Future.wait<void>([
      _updates,
      if (cleanup != null) cleanup.catchError((Object _) {}),
    ]).then((_) {});
  }

  Future<List<RecentNode>> _load({bool strict = false}) async {
    final data = await _readConnections(strict: strict);
    final entries = data?['nodes'];
    if (entries is! List) {
      if (strict && data != null) throw const FormatException();
      return const [];
    }
    return [
      for (final entry in entries.take(_maxRecent))
        ?_decode(() => RecentNode._fromJson(_object(entry))),
    ];
  }

  Future<void> remember(WorkNode node) {
    if (node._recent == this && node._generation == null) return Future.value();
    if (node._recent != this) _replaceGrant(node);
    final history = node._history!;
    final selected = node.recentNode;
    final token = node._cookie?.value;
    final expiry = node._cookieExpiresAt?.millisecondsSinceEpoch;
    final profile = node._relay?.profile;
    final pairing = node._device;
    final pending = _updates.then((_) async {
      final retained = await history.preparing;
      if (history.generation == null) return;
      final previous = await _load(strict: true);
      var binding = profile;
      var device = pairing;
      if (token != null && device == null && retained != null) {
        final (savedDevice, savedProfile) = retained;
        device = savedDevice;
        binding ??= savedProfile;
        if ((device != null || (binding != null && node._relay == null)) &&
            !node._closed &&
            node._device == null &&
            node._certificatePin == selected._pin &&
            node._cookie?.value == token) {
          node._device = device;
          node._bridge = device?.bridge;
          node._setRelay(binding);
        }
      }
      final entries = [
        selected,
        ...previous.where((item) => item.key != selected.key),
      ];
      if (token != null) {
        final cache = node._cache;
        if (cache != null && !await cache.current()) return;
        final record = <String, Object?>{
          'token': token,
          'expiresAt': expiry,
          'pin': ?selected._pin,
          'easyTier': ?binding?.toJson(),
          'device': ?device?.toJson(selected.nodeId),
          'cacheKey': cache == null
              ? await _HistoryCache.newKey()
              : base64Encode(await cache._key.extractBytes()),
        };
        final saved = _HistoryCache.fromRecord(this, selected, record)!;
        if (history.generation == null) return;
        await _credentials.write(
          key: 'work-node-${selected.key}',
          value: jsonEncode(record),
        );
        if (history.generation == null) return;
        if (cache == null) await (await saved.folder).create(recursive: true);
        if (!await saved.current() || history.generation == null) return;
        history.preparing = null;
        node._cache = saved;
      }
      await _writeConnections({
        'nodes': entries.take(_maxRecent).map((item) => item.toJson()).toList(),
      });
      if ((device != null || binding != null) &&
          node._device == device &&
          node._relay?.profile == binding &&
          token != null) {
        node._bindingSaved = true;
      }
      for (final removed in entries.skip(_maxRecent)) {
        await _credentials
            .delete(key: 'work-node-${removed.key}')
            .catchError((Object _) {});
        _histories.remove(removed.key)?.generation = null;
        _save(() => _HistoryCache.purge(this, removed));
      }
    });
    _updates = pending.catchError((Object _) {});
    node._restoreCredential = _updates;
    return _updates;
  }

  // Serialize with forget and sign-in. A delayed check must not resurrect a
  // removed record or replace a newer session with an older cookie.
  Future<void> _saveRoutes(WorkNode node, EasyTierProfile binding) {
    final key = 'work-node-${node.recentNode.key}';
    final history = node._history!;
    final pending = _updates.then((_) async {
      if (history.generation == null || node._closed) return;
      final stored = await _credentials.read(key: key);
      if (stored == null ||
          history.generation == null ||
          node._closed ||
          !identical(node._relay?.profile, binding)) {
        return;
      }
      final data = _object(jsonDecode(stored));
      if (data['pin'] != node._certificatePin ||
          data['token'] != node._cookie?.value) {
        return;
      }
      final previous = EasyTierProfile.parse(data['easyTier']);
      if (previous.id != binding.id ||
          previous.credential != binding.credential ||
          previous.network != binding.network ||
          previous.bindingProblem != null) {
        return;
      }
      if (previous.port != binding.port ||
          previous.expiresAt != binding.expiresAt) {
        return;
      }
      await _credentials.write(
        key: key,
        value: jsonEncode({...data, 'easyTier': binding.toJson()}),
      );
      if (identical(node._relay?.profile, binding)) node._bindingSaved = true;
    });
    _updates = pending.catchError((Object _) {
      // Retry on the next authenticated check without losing the live session.
      if (identical(node._relay?.profile, binding)) node._bindingSaved = false;
    });
    return _updates;
  }

  WorkNode open(RecentNode entry) {
    final node = WorkNode._(
      entry.origin,
      entry.nodeId,
      certificatePin: entry._pin,
      usesPairing: entry._usesPairing,
    );
    _attach(node);
    node._restoreCredential = _restore(node);
    return node;
  }

  Future<void> _restore(WorkNode node) async {
    final history = node._history!;
    final generation = history.generation;
    try {
      await _updates;
      if (history.preparing != null) return;
      final value = await _credentials.read(
        key: 'work-node-${node.recentNode.key}',
      );
      if (value == null ||
          generation == null ||
          generation != history.generation ||
          node._closed ||
          node._cookie != null) {
        return;
      }
      final data = _object(jsonDecode(value));
      if (data['pin'] != null && data['pin'] != node._certificatePin) return;
      final token = _string(data['token']);
      if (!_secretPattern.hasMatch(token)) return;
      final expiresAt = data['expiresAt'];
      final (device, profile) = _pairing(data, node.recentNode);
      final cache = _HistoryCache.fromRecord(this, node.recentNode, data);
      if (data.containsKey('cacheKey') && cache == null) return;
      if (cache != null) {
        if (history.projects == null) {
          final catalog = await cache.read(_HistoryCache.catalog);
          if (catalog != null && history.generation == generation) {
            history.projects ??= _catalogProjects(catalog);
          }
        }
        if (!await cache.current()) return;
      }
      if (history.generation != generation ||
          node._closed ||
          node._cookie != null) {
        return;
      }
      node._cache = cache;
      if (device != null || profile != null) {
        node._device = device;
        node._bridge = device?.bridge;
        node._setRelay(profile);
        node._bindingSaved = true;
      }
      node._cookie = Cookie(node._cookieName, token);
      node._cookieExpiresAt = expiresAt is int
          ? DateTime.fromMillisecondsSinceEpoch(expiresAt)
          : null;
    } on Exception {
      // A locked or invalid credential cannot unlock the cache.
    }
  }

  Future<Directory> _folder() async =>
      Directory('${(await _directory()).path}/node-history-v1');

  Future<Directory> draftDirectory(RecentNode node) async =>
      Directory('${(await _folder()).path}/${node.key}/drafts-v1');

  Future<Json?> _readConnections({bool strict = false}) async {
    try {
      final file = File('${(await _folder()).path}/connections.json');
      if (await file.length() > _maxRecordBytes) throw const FormatException();
      return _object(jsonDecode(await file.readAsString()));
    } on PathNotFoundException {
      return null;
    } on Exception {
      if (strict) rethrow;
      return null;
    }
  }

  static const _maxRecordBytes = 8 * 1024 * 1024;

  Future<void> _writeConnections(Json data) async {
    File? staging;
    try {
      final bytes = utf8.encode(jsonEncode(data));
      if (bytes.length > _maxRecordBytes) {
        throw const FileSystemException('Record too large');
      }
      final output = File('${(await _folder()).path}/connections.json');
      await output.parent.create(recursive: true);
      staging = File('${output.path}.tmp');
      await staging.writeAsBytes(bytes, flush: true);
      await staging.rename(output.path);
    } on Exception {
      if (staging != null) {
        try {
          await staging.delete();
        } on FileSystemException {
          // A future update can replace an abandoned staging file.
        }
      }
      rethrow;
    }
  }

  Future<void> _trimSnapshots(Directory folder, {Set<String>? keep}) async {
    try {
      final records = <(File, FileStat)>[];
      await for (final file in folder.list(followLinks: false)) {
        if (file is File &&
            keep != null &&
            (file.path.endsWith('.snapshot.json') ||
                file.path.endsWith('.snapshot.json.reading')) &&
            !keep.contains(file.uri.pathSegments.last)) {
          await file.delete();
          continue;
        }
        if (file is File && file.path.endsWith('.snapshot.json')) {
          records.add((file, await file.stat()));
        }
      }
      records.sort((a, b) => b.$2.modified.compareTo(a.$2.modified));
      var size = 0;
      for (final (file, stat) in records) {
        size += stat.size;
        if (size > 48 * 1024 * 1024) await file.delete();
      }
    } on FileSystemException {
      // Reading existing records works even if eviction fails.
    }
  }
}

T? _decode<T>(T Function() parse) {
  try {
    return parse();
  } on FormatException {
    return null;
  }
}

String _snapshotName(String id, String? project, {bool unlisted = false}) =>
    '${sha256.convert(utf8.encode(jsonEncode([project, id, if (unlisted) false])))}.snapshot.json';

Map<String, String?> _catalogProjects(Json data) => {
  for (final item in data['sessions'] as List)
    _string(_object(item)['sessionId']): _optionalString(
      _object(item)['projectId'],
    ),
};

// Legacy cache files have no local sync time. The server's updatedAt
// describes edits to a session, not the time this device read it.
DateTime? _cachedSyncTime(Json data) {
  final value = data['syncedAt'];
  if (value is! int || value <= 0 || value > 8640000000000000) return null;
  return DateTime.fromMillisecondsSinceEpoch(value);
}

/// Local reading metadata is never included in an RPC or a draft.
typedef ReadingPosition = ({String role, String id, double top, int limit});

extension WorkNodeHistoryCache on WorkNode {
  Future<_HistoryCache?> _readyCache(Object? generation) async {
    if (generation == null || generation != _generation) return null;
    await _restoreCredential;
    return generation == _generation ? _cache : null;
  }

  void _saveCatalog(WorkspaceCatalog catalog, Json data, _NodeHistory history) {
    final previous = history.projects;
    final projects = _catalogProjects(data);
    final changed =
        previous != null &&
        previous.entries.any(
          (e) => !projects.containsKey(e.key) || projects[e.key] != e.value,
        );
    if (changed) history.generation = Object();
    history.projects = projects;
    final generation = history.generation!;
    _catalogGenerations[catalog] = generation;
    final store = _recent!;
    history.catalogWrite = store._save(() async {
      final cache = generation == _generation ? _cache : null;
      if (cache == null) return;
      if (changed) {
        // Don't expose the broader catalog if the replacement cannot commit.
        final old = File(
          '${(await cache.folder).path}/${_HistoryCache.catalog}',
        );
        if (await old.exists()) await old.delete();
        final keep = <String>{};
        for (final entry in projects.entries) {
          final name = _snapshotName(entry.key, entry.value);
          keep.addAll([name, '$name.reading']);
        }
        await store._trimSnapshots(await cache.folder, keep: keep);
      }
      await cache.write(
        _HistoryCache.catalog,
        history.filtered(data),
        history,
        generation,
      );
    });
  }

  Future<ReadingPosition?> _cachedReadingPosition(String id) async {
    final store = _recent;
    final generation = _generation;
    if (store == null || generation == null) return null;
    // Only wait for this session's last write on a rapid close and reopen.
    await _history!.readingWrites[id];
    final cache = await _readyCache(generation);
    final record = await cache?.read('${_history!.snapshot(id)}.reading');
    if (_closed ||
        generation != _generation ||
        _history!.deleted.contains(id)) {
      return null;
    }
    if (record case {
      'role': String role,
      'entryId': String entry,
      'top': num top,
      'limit': int limit,
    }) {
      if ((role == 'user' || role == 'assistant') &&
          _validHistoryId(entry) &&
          top.isFinite &&
          limit > 0) {
        return (role: role, id: entry, top: top.toDouble(), limit: limit);
      }
    }
    return null;
  }

  Future<void> _saveReadingPosition(
    String id,
    ReadingPosition? position,
  ) async {
    final store = _recent;
    final generation = _generation;
    if (store == null || generation == null || _closed) return;
    final ready = _readyCache(generation);
    final writes = _history!.readingWrites;
    final pending = store._save(() async {
      if (generation != _generation || _history!.deleted.contains(id)) return;
      final cache = await ready;
      if (cache == null || generation != _generation) return;
      final path = '${_history!.snapshot(id)}.reading';
      if (position == null) {
        try {
          await File('${(await cache.folder).path}/$path').delete();
        } on FileSystemException {
          // Like snapshots, reading positions are optional local state.
        }
      } else {
        await cache.write(
          path,
          {
            'role': position.role,
            'entryId': position.id,
            'top': position.top,
            'limit': position.limit,
          },
          _history!,
          generation,
        );
      }
    });
    writes[id] = pending;
    try {
      await pending;
    } finally {
      if (identical(writes[id], pending)) writes.remove(id);
    }
  }

  Future<void> _removeCachedSession(String id) async {
    final store = _recent;
    final generation = _generation;
    if (store == null || generation == null) return;
    final history = _history!..deleted.add(id);
    await store._save(() async {
      final cache = await _readyCache(generation);
      if (cache == null) return;
      final path = '${(await cache.folder).path}/${history.snapshot(id)}';
      for (final file in [File(path), File('$path.reading')]) {
        if (await file.exists()) await file.delete();
      }
      final data = await cache.read(_HistoryCache.catalog, strict: true);
      if (data != null && data['sessions'] is List) {
        await cache.write(
          _HistoryCache.catalog,
          history.filtered(data),
          history,
          generation,
          strict: true,
        );
      }
    });
  }

  Future<WorkspaceCatalog?> cachedCatalog() async {
    final generation = _generation;
    if (generation == null || _closed) return null;
    try {
      await _history?.catalogWrite;
    } on FileSystemException {
      return null;
    }
    final cache = await _readyCache(generation);
    final data = await cache?.read(_HistoryCache.catalog);
    if (data == null || _closed || generation != _generation) {
      return null;
    }
    final catalog = _decode(
      () => WorkspaceCatalog(
        syncedAt: _cachedSyncTime(data),
        projects: _array(
          data['projects'],
          (item) => WorkProject._fromJson(_object(item)),
        ),
        sessions: _array(
          _history!.filtered(data)['sessions'],
          (item) => SessionSummary._fromJson(_object(item)),
        ),
      ),
    );
    if (catalog != null) _catalogGenerations[catalog] = generation;
    return catalog;
  }

  Future<SessionSnapshot?> _cachedSnapshot(String id) async {
    final generation = _generation;
    final cache = await _readyCache(generation);
    final data = await cache?.read(_history!.snapshot(id));
    if (_closed ||
        generation == null ||
        generation != _generation ||
        _history!.deleted.contains(id)) {
      return null;
    }
    return _decodeCachedSnapshot(id, data);
  }

  SessionSnapshot? _decodeCachedSnapshot(String id, Json? data) {
    if (data == null) return null;
    final snapshot = _decode(
      () => SessionSnapshot._fromJson({
        ...data,
        'pendingDialogs': const [],
        'pendingDialog': null,
      }, syncedAt: _cachedSyncTime(data)),
    );
    return snapshot?.sessionId == id ? snapshot : null;
  }

  Future<void> cacheRecentSessions(WorkspaceCatalog catalog) async {
    if (_generation == null ||
        _closed ||
        (_catalogGenerations[catalog] ?? _generation) != _generation) {
      return;
    }
    // A slow snapshot can overlap several catalog refreshes. Keep the latest.
    _pendingPrefetch = (catalog, _generation!);
    if (_prefetching) return;
    _prefetching = true;
    try {
      while (!_closed) {
        final latest = _pendingPrefetch;
        if (latest == null) {
          await _recent?._cacheWrites;
          if (_pendingPrefetch == null) return;
          continue;
        }
        _pendingPrefetch = null;
        await _cacheRecentSessions(latest.$1, latest.$2);
      }
    } finally {
      _prefetching = false;
      _pendingPrefetch = null;
    }
  }

  Future<void> _cacheRecentSessions(
    WorkspaceCatalog catalog,
    Object generation,
  ) async {
    final sessions =
        catalog.sessions.where((session) => !session.archived).toList()
          ..sort((a, b) => b.updatedAt.compareTo(a.updatedAt));
    final revision = recovery.revision;
    // Limit background traffic on metered links. The active conversation saves its own snapshot.
    final count = recovery._path?.startsWith('mobile:') == true ? 2 : 12;
    for (final session in sessions.take(count)) {
      if (session.id == recovery._liveSession) continue;
      if (_closed ||
          !recovery.available ||
          recovery.revision != revision ||
          _pendingPrefetch != null ||
          generation != _generation) {
        return;
      }
      if (_history!.deleted.contains(session.id)) continue;
      if (session.status == 'offline' && session.lastSeq == 0) continue;
      final cache = await _readyCache(generation);
      if (cache == null) return;
      final record = await cache.read(_history!.snapshot(session.id));
      if (_closed ||
          !recovery.available ||
          recovery.revision != revision ||
          _pendingPrefetch != null ||
          generation != _generation) {
        return;
      }
      if (_history!.deleted.contains(session.id)) continue;
      final cached = _decodeCachedSnapshot(session.id, record);
      // Native event cursors restart with the host. Check the catalog time too.
      if (cached?.lastSeq == session.lastSeq &&
          record?['catalogUpdatedAt'] == session.updatedAt) {
        continue;
      }
      try {
        await _snapshot(
          session.id,
          limit: max(80, cached?.messages.length ?? 0).clamp(80, 2000),
          catalogUpdatedAt: session.updatedAt,
        );
      } on NodeException catch (error) {
        if (error.status != 404 && error.status != 501) return;
      }
    }
  }

  void _saveSnapshot(
    SessionSnapshot snapshot,
    Json data,
    int? catalogUpdatedAt,
  ) {
    final store = _recent;
    final generation = _generation;
    if (store == null || generation == null) return;
    final history = _history!;
    store._save(() async {
      final cache = generation == _generation ? _cache : null;
      if (cache == null || history.deleted.contains(snapshot.sessionId)) return;
      final path = history.snapshot(snapshot.sessionId);
      final previous = await cache.read(path);
      final oldMessages = previous?['messages'];
      final count = snapshot.messages.length;
      final sameTail =
          oldMessages is List &&
          count > 0 &&
          oldMessages.length >= count &&
          jsonEncode(oldMessages.sublist(oldMessages.length - count)) ==
              jsonEncode(snapshot.messages);
      final record = {
        ...data,
        'syncedAt': snapshot.syncedAt?.millisecondsSinceEpoch,
      };
      if (sameTail && oldMessages.length > count) {
        record['messages'] = oldMessages;
        record['hasMore'] =
            previous?['hasMore'] ?? previous?['has_more'] ?? false;
      }
      final previousUpdate =
          (sameTail && previous?['lastSeq'] == snapshot.lastSeq)
          ? (previous?['catalogUpdatedAt'])
          : null;
      if (catalogUpdatedAt != null || previousUpdate is int) {
        record['catalogUpdatedAt'] = catalogUpdatedAt ?? previousUpdate;
      }
      if (previous != null && jsonEncode(previous) == jsonEncode(record)) {
        return;
      }
      await cache.write(path, record, history, generation);
      await store._trimSnapshots(await cache.folder);
    });
  }
}
