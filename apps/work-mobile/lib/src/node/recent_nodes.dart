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

// Handles that restored the same legacy login before its first online check
// share the new key, including the interval while secure storage is writing it.
class _LegacyUpgrade {
  _HistoryCache? pending;
  _HistoryCache? published;
}

class _NodeHistory {
  Object? generation = Object();
  // A local forget also clears generation, but only a replaced or rejected
  // login invalidates responses already in flight.
  bool revoked = false;
  final handles = <WorkNode>{};
  final upgrades = <String, _LegacyUpgrade>{};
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

  void invalidate({WorkNode? renewing, _DevicePairing? device}) {
    revoked = true;
    generation = null;
    for (final handle in handles.toList()) {
      if (handle._closed ||
          handle._history != this ||
          identical(handle, renewing)) {
        continue;
      }
      handle.markAuthorizationLost();
      handle._restoredCache = null;
      handle._legacy = null;
      handle._cookie = null;
      handle._cookieExpiresAt = null;
      if (renewing != null ||
          device != null && handle._device?.id == device.id) {
        handle._device = null;
        handle._bridge = null;
        handle._relay?.close();
        handle._relay = null;
        handle._bindingSaved = false;
      }
      handle.recovery.revokeAuthorization();
    }
    handles.clear();
    upgrades.clear();
  }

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
  const OfflineStorageInfo(
    this.node,
    this.catalogBytes,
    this.snapshots, {
    this.favoriteBytes = 0,
  });
  final int favoriteBytes;
  final RecentNode node;
  final int? catalogBytes;
  final List<({String? title, int bytes})> snapshots;
  int get bytes => snapshots.fold(
    (catalogBytes ?? 0) + favoriteBytes,
    (sum, item) => sum + item.bytes,
  );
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
    node._history?.handles.remove(node);
    node._recent = this;
    node._history = _histories.putIfAbsent(
      node.recentNode.key,
      _NodeHistory.new,
    );
    node._history!.handles.add(node);
    _favoriteHistory[node] = node._history;
  }

  void _replaceGrant(WorkNode node) {
    final entry = node.recentNode;
    _histories.remove(entry.key)?.invalidate(renewing: node);
    node._restoredCache = null;
    node._legacy = null;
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
        var favoriteBytes = 0;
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
            } else if (name.endsWith(_favoriteSuffix)) {
              favoriteBytes += await file.length();
            } else if (name.endsWith('.snapshot.json')) {
              snapshots.add((title: titles[name], bytes: await file.length()));
            }
          }
          snapshots.sort((a, b) => b.bytes.compareTo(a.bytes));
        }
        if (!await cache.current()) {
          return OfflineStorageInfo(entry, null, const []);
        }
        return OfflineStorageInfo(
          entry,
          catalogBytes,
          snapshots,
          favoriteBytes: favoriteBytes,
        );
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

  // A relay binding can outlive a login. If secure storage was locked at
  // rejection, the missing grant directory still rules out its cookie/key.
  Future<Json?> _readGrant(RecentNode entry) async {
    final value = await _credentials.read(key: 'work-node-${entry.key}');
    if (value == null) return null;
    final data = _object(jsonDecode(value));
    if (data['pin'] != null && data['pin'] != entry._pin) return null;
    if (data.containsKey('token')) {
      if (!_secretPattern.hasMatch(_string(data['token']))) return null;
      if (!data.containsKey('cacheKey')) return data;
      final cache = _HistoryCache.fromRecord(this, entry, data);
      if (cache == null) return null;
      if (await (await cache.folder).exists()) return data;
    }
    if (!entry._usesPairing ||
        data['pin'] != entry._pin ||
        data['device'] != null ||
        data['easyTier'] == null) {
      return null;
    }
    return {'pin': data['pin'], 'easyTier': data['easyTier']};
  }

  Future<(_DevicePairing?, EasyTierProfile?)> _savedPairing(
    RecentNode entry,
  ) async {
    try {
      final data = await _readGrant(entry);
      return data == null ? (null, null) : _pairing(data, entry);
    } on FormatException {
      return (null, null);
    }
  }

  // Invalidate all handles synchronously. Removing just this grant's directory
  // also blocks restoration when the keychain is locked during revocation.
  Future<void> _revokeGrant(WorkNode node, {_DevicePairing? device}) {
    final history = node._history!;
    final entry = node.recentNode;
    if (history.generation == null || _histories[entry.key] != history) {
      return Future.value();
    }
    final key = 'work-node-${entry.key}';
    final cache = node._cache;
    final upgrading = node._legacy?.pending;
    final token = node._cookie?.value;
    _histories.remove(entry.key);
    history.invalidate(device: device);
    final cleanup = _save(() async {
      final grant = cache ?? upgrading;
      if (grant != null) {
        final folder = await grant.folder;
        if (await folder.exists()) await folder.delete(recursive: true);
      }
      await _HistoryCache.purge(this, entry, legacyOnly: true);
    });
    final pending = _updates.then((_) async {
      final value = await _credentials.read(key: key);
      if (value == null) return;
      final data = _object(jsonDecode(value));
      final savedId = _HistoryCache.fromRecord(this, entry, data)?.id;
      if (data['pin'] != entry._pin ||
          (savedId != cache?.id &&
              (upgrading == null || savedId != upgrading.id))) {
        return;
      }
      if (device != null) {
        if (_object(data['device'])['deviceId'] != device.id) return;
      } else {
        if (data['device'] != null || data['token'] != token) return;
        // A login-only QR may have an independent relay binding.
        if (data['easyTier'] != null) {
          await _credentials.write(
            key: key,
            value: jsonEncode({
              'pin': data['pin'],
              'easyTier': data['easyTier'],
            }),
          );
          return;
        }
      }
      await _credentials.delete(key: key);
    });
    _updates = pending.catchError((Object _) {});
    return Future.wait<void>([_updates, cleanup.catchError((Object _) {})])
        .then((_) {});
  }

  Future<void> _updateDevice(WorkNode node, _DevicePairing device) {
    final history = node._history!;
    final entry = node.recentNode;
    final key = 'work-node-${entry.key}';
    final cache = node._cache;
    final pending = _updates.then((_) async {
      final value = await _credentials.read(key: key);
      if (value == null) return;
      final data = _object(jsonDecode(value));
      if (data['pin'] != entry._pin ||
          _object(data['device'])['deviceId'] != device.id ||
          _HistoryCache.fromRecord(this, entry, data)?.id != cache?.id) {
        return;
      }
      if (history.generation != null &&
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
    return _updates;
  }

  // Only upgrade a restored credential after online verification. This runs
  // on the credential queue, never inside a cache write awaiting restoration.
  Future<void> _upgradeHistory(WorkNode node, int transport) {
    final history = node._history!;
    final generation = history.generation;
    final entry = node.recentNode;
    final token = node._cookie?.value;
    final upgrade = node._legacy;
    if (generation == null ||
        token == null ||
        upgrade == null ||
        history.preparing != null) {
      return Future.value();
    }
    bool current() =>
        node._transport == transport &&
        node._confirmed &&
        node._cookie?.value == token &&
        history.generation == generation &&
        node._cache == null;
    final key = 'work-node-${entry.key}';
    final pending = _updates.then((_) async {
      if (!current()) return;
      final value = await _credentials.read(key: key);
      if (value == null || !current()) return;
      final data = _object(jsonDecode(value));
      if (data.containsKey('cacheKey') ||
          data['pin'] != entry._pin ||
          data['token'] != token ||
          _pairing(data, entry).$1?.id != node._device?.id) {
        return;
      }
      data['cacheKey'] = await _HistoryCache.newKey();
      final cache = _HistoryCache.fromRecord(this, entry, data)!;
      final folder = await cache.folder;
      if (!current()) return;
      await folder.create(recursive: true);
      final latest = await _credentials.read(key: key);
      if (latest != value || !current()) return;
      upgrade.pending = cache;
      try {
        await _credentials.write(key: key, value: jsonEncode(data));
        if (history.generation != null &&
            await cache.current() &&
            !history.revoked) {
          upgrade.published = cache;
        }
      } finally {
        upgrade.pending = null;
      }
    });
    _updates = pending.catchError((Object _) {});
    return _updates;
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
        node._restoredCache = saved;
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
      final data = await _readGrant(node.recentNode);
      if (data == null ||
          generation == null ||
          generation != history.generation ||
          node._closed ||
          node._cookie != null) {
        return;
      }
      final token = data['token'] as String?;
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
      node._restoredCache = cache;
      if (device != null || profile != null) {
        node._device = device;
        node._bridge = device?.bridge;
        node._setRelay(profile);
        node._bindingSaved = true;
      }
      if (token == null) return;
      if (cache == null) {
        // Renewal rotates cookies on paired devices. Unpaired logins are
        // distinguished by their cookie, even at the same pinned origin.
        final identity = sha256
            .convert(
              utf8.encode(
                jsonEncode([
                  node._certificatePin,
                  node.usesPairing,
                  device?.id,
                  if (device == null) token,
                ]),
              ),
            )
            .toString();
        node._legacy = history.upgrades.putIfAbsent(
          identity,
          _LegacyUpgrade.new,
        );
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
                file.path.endsWith('.snapshot.json.reading') ||
                file.path.endsWith(_favoriteSuffix)) &&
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
          keep.addAll([name, '$name.reading', '$name$_favoriteSuffix']);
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
    // Credential restoration can wait for forget(), which itself queues a
    // cache purge. Resolve it before taking a slot on the cache write queue.
    final pending = ready.then(
      (cache) => store._save(() async {
        if (cache == null ||
            generation != _generation ||
            _history!.deleted.contains(id)) {
          return;
        }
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
      }),
    );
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
    final cache = await _readyCache(generation);
    if (cache == null) return;
    await store._save(() async {
      if (generation != _generation) return;
      final path = '${(await cache.folder).path}/${history.snapshot(id)}';
      for (final file in [
        File(path),
        File('$path.reading'),
        File('$path$_favoriteSuffix'),
      ]) {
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

// One authenticated sidecar per session. Its name binds the project and
// session through the same hash and authenticated directory as the snapshot.
const _favoriteSuffix = '.favorites';
// Only a node attached by RecentNodes can offer encrypted favorites.
final _favoriteHistory = Expando<_NodeHistory>();
const _maxFavoritesPerSession = 256;
const _previewRunes = 320;

/// A short public excerpt and an opaque timeline anchor. Never a wire message.
typedef MessageFavorite = ({
  String sessionId,
  String role,
  String entryId,
  String preview,
  int savedAt,
});

extension WorkNodeFavorites on WorkNode {
  /// Bind a library to the saved grant and current catalog. A cleared cache,
  /// changed project or replaced login requires a fresh handle.
  MessageFavorites? messageFavorites(String sessionId, String? projectId) {
    final history = _favoriteHistory[this];
    final generation = history?.generation;
    if (history == null || generation == null || _cache == null) return null;
    final handle = MessageFavorites._(
      this,
      sessionId,
      projectId,
      generation,
      history.deleted.length,
      _grant,
    );
    return handle.current ? handle : null;
  }
}

/// Serialized access to encrypted favorites belonging to one project.
class MessageFavorites {
  MessageFavorites._(
    this._node,
    this.sessionId,
    this._project,
    this._generation,
    this._deletions,
    this._grant,
  );
  final WorkNode _node;
  final String sessionId;
  final String? _project;
  final Object _generation;
  final int _deletions;
  final Object _grant;

  bool _listed(String id) {
    final history = _node._history!;
    return !history.deleted.contains(id) &&
        history.projects?.containsKey(id) == true &&
        history.projects![id] == _project;
  }

  /// False once this scope can no longer read or mutate saved messages.
  bool get current =>
      !_node._closed &&
      !_node.needsAuthorization &&
      _node._grant == _grant &&
      _node._generation == _generation &&
      _node._history!.deleted.length == _deletions &&
      _listed(sessionId);

  Future<T> _access<T>(
    Future<T> Function(_HistoryCache, _NodeHistory) run,
  ) async {
    if (!current) throw const FormatException();
    final cache = _node._cache!;
    return cache.store._save(() async {
      if (!await cache.current() || !current) throw const FormatException();
      final result = await run(cache, _node._history!);
      if (!await cache.current() || !current) throw const FormatException();
      return result;
    });
  }

  bool _valid(String role, String entry) =>
      (role == 'user' || role == 'assistant') && _validHistoryId(entry);

  Future<List<MessageFavorite>> _read(
    _HistoryCache cache,
    String name,
    String id,
  ) async {
    final record = await cache.read(name, strict: true);
    if (record == null) return [];
    final items = record['items'];
    if (items is! List || items.length > _maxFavoritesPerSession) {
      throw const FormatException();
    }
    return items.map((item) {
      if (item
          case {
            'role': String role,
            'entry': String entry,
            'preview': String preview,
            'time': int time,
          }
          when _valid(role, entry) &&
              preview.isNotEmpty &&
              preview.runes.length <= _previewRunes) {
        return (
          sessionId: id,
          role: role,
          entryId: entry,
          preview: preview,
          savedAt: time,
        );
      }
      throw const FormatException();
    }).toList();
  }

  /// Newest first. Only explicitly listed sessions in this project qualify.
  Future<List<MessageFavorite>> load() => _access((cache, history) async {
    final names = <String, String>{
      for (final id in history.projects!.keys)
        if (_listed(id)) '${history.snapshot(id)}$_favoriteSuffix': id,
    };
    final result = <MessageFavorite>[];
    await for (final file in (await cache.folder).list(followLinks: false)) {
      if (!current) throw const FormatException();
      final name = file.uri.pathSegments.last;
      if (file is! File) continue;
      if (names[name] case final id?) {
        result.addAll(await _read(cache, name, id));
      }
    }
    result.removeWhere((item) => !_listed(item.sessionId));
    return result..sort((a, b) => b.savedAt.compareTo(a.savedAt));
  });

  /// Add or refresh one excerpt without silently evicting older favorites.
  Future<void> save(String role, String entryId, String text) => _update(
    sessionId,
    role,
    entryId,
    String.fromCharCodes(text.trim().runes.take(_previewRunes)),
  );

  /// Remove only the exact saved version selected in the panel.
  Future<void> remove(MessageFavorite item) =>
      _update(item.sessionId, item.role, item.entryId, null, previous: item);

  Future<void> _update(
    String id,
    String role,
    String entry,
    String? preview, {
    MessageFavorite? previous,
  }) => _access((cache, history) async {
    if (!_listed(id) || !_valid(role, entry) || preview == '') {
      throw const FormatException();
    }
    final name = '${history.snapshot(id)}$_favoriteSuffix';
    final items = await _read(cache, name, id);
    if (!current ||
        !_listed(id) ||
        (previous != null && !items.contains(previous))) {
      throw const FormatException();
    }
    items.removeWhere((item) => item.role == role && item.entryId == entry);
    if (preview != null) {
      if (items.length >= _maxFavoritesPerSession) {
        throw const FormatException();
      }
      items.add((
        sessionId: id,
        role: role,
        entryId: entry,
        preview: preview,
        savedAt: DateTime.now().microsecondsSinceEpoch,
      ));
    }
    await cache.write(
      name,
      {
        'items': [
          for (final item in items)
            {
              'role': item.role,
              'entry': item.entryId,
              'preview': item.preview,
              'time': item.savedAt,
            },
        ],
      },
      history,
      _generation,
      strict: true,
    );
    if (!_listed(id) || !listEquals(await _read(cache, name, id), items)) {
      throw const FormatException();
    }
  });
}
