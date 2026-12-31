part of 'work_node.dart';

// Each interactive sign-in gets a fresh key. Device cookie refreshes keep the
// same grant. Neither the key nor the account identifiers go into file names.
class _HistoryCache {
  _HistoryCache(this.store, this.entry, this.id, this._key);

  static final _cipher = AesGcm.with256bits();
  static const _prefix = 'cache-v2-';
  static const catalog = 'catalog.json';
  static final _legacy = RegExp(
    r'^(catalog\.json|[a-f0-9]{64}\.snapshot\.json(\.reading)?)(\.tmp)?$',
  );
  static final _directoryName = RegExp('^$_prefix[a-f0-9]{64}\$');
  final RecentNodes store;
  final RecentNode entry;
  final String id;
  final SecretKey _key;
  String get path => '${entry.key}/$_prefix$id';
  Future<Directory> get folder async =>
      Directory('${(await store._folder()).path}/$path');

  static Future<String> newKey() async =>
      base64Encode(await (await _cipher.newSecretKey()).extractBytes());

  static _HistoryCache? fromRecord(
    RecentNodes store,
    RecentNode entry,
    Json record,
  ) {
    if (record['cacheKey'] is! String || record['pin'] != entry._pin) {
      return null;
    }
    final bytes = base64Decode(_string(record['cacheKey']));
    if (bytes.length != _cipher.secretKeyLength) return null;
    final device = record['device'];
    final token = _string(record['token']);
    if (!_secretPattern.hasMatch(token)) return null;
    final identity = [
      entry.key,
      entry._pin,
      entry._usesPairing,
      if (device != null) _object(device)['deviceId'] else token,
      record['cacheKey'],
    ];
    final id = sha256.convert(utf8.encode(jsonEncode(identity))).toString();
    return _HistoryCache(store, entry, id, SecretKey(bytes));
  }

  static Future<_HistoryCache?> saved(
    RecentNodes store,
    RecentNode entry,
  ) async {
    try {
      final value = await store._credentials.read(
        key: 'work-node-${entry.key}',
      );
      if (value != null) {
        return fromRecord(store, entry, _object(jsonDecode(value)));
      }
    } on Exception {
      // A locked keychain or invalid record never enables a plaintext fallback.
    }
    return null;
  }

  Future<bool> current() async =>
      (await saved(store, entry))?.id == id && await (await folder).exists();
  List<int> _aad(String name) => utf8.encode('$path/$name');

  Future<Json?> read(String name, {bool strict = false}) async {
    try {
      final file = File('${(await folder).path}/$name');
      final length = await file.length();
      final overhead = _cipher.nonceLength + _cipher.macAlgorithm.macLength;
      if (length <= overhead ||
          length > RecentNodes._maxRecordBytes + overhead) {
        throw const FormatException();
      }
      final box = SecretBox.fromConcatenation(
        await file.readAsBytes(),
        nonceLength: _cipher.nonceLength,
        macLength: _cipher.macAlgorithm.macLength,
      );
      final plain = await _cipher.decrypt(
        box,
        secretKey: _key,
        aad: _aad(name),
      );
      if (!await current()) return null;
      return _object(jsonDecode(utf8.decode(plain)));
    } on PathNotFoundException {
      return null;
    } on Exception {
      if (strict) rethrow;
      return null;
    }
  }

  Future<void> write(
    String name,
    Json data,
    _NodeHistory history,
    Object generation, {
    bool strict = false,
  }) async {
    File? staging;
    try {
      final plain = utf8.encode(jsonEncode(data));
      if (plain.length > RecentNodes._maxRecordBytes) {
        throw const FormatException();
      }
      final box = await _cipher.encrypt(
        plain,
        secretKey: _key,
        aad: _aad(name),
      );
      final output = File('${(await folder).path}/$name');
      // Only remember() can create a grant directory. Late writes cannot
      // recreate it after revocation, even from another store instance.
      if (generation != history.generation) return;
      staging = File('${output.path}.tmp');
      await staging.writeAsBytes(box.concatenation(), flush: true);
      if (!await current() || generation != history.generation) return;
      await staging.rename(output.path);
      staging = null;
    } on Exception {
      if (strict) rethrow;
    } finally {
      if (staging != null) {
        try {
          await staging.delete();
        } on FileSystemException {
          // Cleanup can race a purge. Staging files contain ciphertext only.
        }
      }
    }
  }

  static Future<void> purge(
    RecentNodes store,
    RecentNode entry, {
    bool legacyOnly = false,
    bool keepGrants = false,
  }) async {
    final parent = Directory('${(await store._folder()).path}/${entry.key}');
    if (!await parent.exists()) return;
    await for (final item in parent.list(followLinks: false)) {
      final name = item.path.split(Platform.pathSeparator).last;
      if (item is File && _legacy.hasMatch(name)) {
        await item.delete();
      } else if (!legacyOnly &&
          item is Directory &&
          _directoryName.hasMatch(name)) {
        if (keepGrants) {
          // Clearing offline files must not require keychain access or remove
          // the directory that distinguishes a live grant from a revoked one.
          await for (final file in item.list(followLinks: false)) {
            if (file is File) await file.delete();
          }
        } else {
          await item.delete(recursive: true);
        }
      }
    }
  }
}
