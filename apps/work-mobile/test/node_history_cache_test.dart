import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:crypto/crypto.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:work_mobile/src/node/work_node.dart';

import 'support/node_network.dart';
import 'support/node_tls.dart';

class _Storage extends Fake implements FlutterSecureStorage {
  final records = <String, String>{};
  bool locked = false;
  Completer<void>? delay;
  final reading = Completer<void>();
  final deleted = Completer<void>();

  @override
  dynamic noSuchMethod(Invocation call) {
    final key = call.namedArguments[#key] as String;
    if (call.memberName == #read) return _read(records[key]);
    if (locked) return Future<void>.error(Exception('locked'));
    if (call.memberName == #write) {
      records[key] = call.namedArguments[#value] as String;
    } else if (call.memberName == #delete) {
      records.remove(key);
      deleted.complete();
    } else {
      return super.noSuchMethod(call);
    }
    return Future<void>.value();
  }

  Future<String?> _read(String? value) async {
    if (locked) throw Exception('locked');
    final pending = delay;
    if (pending != null) {
      delay = null;
      reading.complete();
      await pending.future;
    }
    return value;
  }
}

void main() {
  setUpAll(loadNodeNetwork);
  late Directory root;
  late _Storage storage;
  late RecentNodes store;
  late NodeTls tls;
  late WorkNode node;
  const id = 'test-node';
  const position = (role: 'user', id: 'secret-anchor', top: 1.0, limit: 80);
  late String project;
  late bool narrow;
  late int challengeStatus;
  late Completer<void>? hold;
  late Completer<void> started;
  RecentNodes restart() =>
      RecentNodes(directory: () async => root, credentials: storage);
  WorkNode reopen() {
    final restored = restart().open(node.recentNode);
    addTearDown(restored.close);
    return restored;
  }

  Future<WorkNode> pair() async {
    final paired = await WorkNode.connect(
      PairingCode.parse(
        jsonEncode({
          'type': 'rpi-work-node-auth',
          'v': 5,
          'address': '${tls.address}',
          'nodeId': id,
          'allowRelay': true,
          'ticket': 'ab' * 32,
          'certSha256': tls.certSha256,
          'expiresAt': DateTime.now().millisecondsSinceEpoch ~/ 1000 + 120,
          'bridge': {'url': 'wss://example.invalid/', 'channel': 'bc' * 32},
        }),
      ),
    );
    addTearDown(paired.close);
    return paired;
  }

  setUp(() async {
    root = await Directory.systemTemp.createTemp('cache-test.');
    addTearDown(() => root.delete(recursive: true));
    storage = _Storage();
    hold = null;
    started = Completer<void>();
    store = RecentNodes(
      credentials: storage,
      directory: () async {
        final gate = hold;
        if (gate != null) {
          hold = null;
          started.complete();
          await gate.future;
        }
        return root;
      },
    );
    tls = await NodeTls.start();
    addTearDown(() => tls.server.close(force: true));
    project = 'secret-project';
    narrow = false;
    challengeStatus = 200;
    final hash = sha256
        .convert(utf8.encode('mobile-tls:$id'))
        .toString()
        .substring(0, 16);
    tls.server.listen((request) async {
      final response = request.response;
      final body = await utf8.decoder.bind(request).join();
      final path = request.uri.pathSegments.last;
      if (path == 'challenge') response.statusCode = challengeStatus;
      if (path == 'redeem' || path == 'renew') {
        response.headers.add(
          'Set-Cookie',
          'rpi_work_desktop_$hash=${'cd' * 32}; Secure; HttpOnly; Path=/; Max-Age=600',
        );
      }
      final key = body.isEmpty
          ? null
          : (jsonDecode(body) as Json)['deviceKey'] as String?;
      final data = switch (path) {
        'health' => {'nodeId': id, 'sharingEnabled': true},
        'challenge' => {'challenge': 'ef' * 32},
        'projects' => {'projects': []},
        'sessions' => {
          'sessions': [
            for (final session in ['one', if (!narrow) 'two'])
              {
                'sessionId': session,
                'projectId': project,
                'title': 'secret-title',
                'status': 'idle',
                'updatedAt': 1,
                'lastSeq': 1,
              },
          ],
        },
        'snapshot' => {
          'sessionId': request.uri.pathSegments.reversed.elementAt(1),
          'lastSeq': 1,
          'messages': [
            {'role': 'user', 'content': 'secret-message'},
          ],
        },
        _ => {
          'authenticated': true,
          if (key != null)
            'deviceId': sha256.convert([
              for (var i = 0; i < key.length; i += 2)
                int.parse(key.substring(i, i + 2), radix: 16),
            ]).toString(),
          if (path == 'renew')
            'deviceId': (jsonDecode(body) as Json)['deviceId'],
        },
      };
      response.write(jsonEncode(data));
      await response.close();
    });
    node = await pair();
  });
  Future<void> populate() async {
    await store.remember(node);
    await node.cacheRecentSessions(await node.catalog());
    await node.saveReadingPosition('one', position);
  }

  test('authenticated offline files survive restart and reject damage and wrong keys', () async {
    await populate();
    final restored = reopen();
    expect((await restored.cachedCatalog())!.sessions, hasLength(2));
    expect(await restored.cachedSnapshot('one'), isNotNull);
    expect(await restored.cachedReadingPosition('one'), position);
    final files = root.listSync(recursive: true).whereType<File>();
    for (final file in files) {
      expect(latin1.decode(file.readAsBytesSync()), isNot(contains('secret-')));
    }
    final snapshots = files
        .where((file) => file.path.endsWith('.snapshot.json'))
        .toList();
    expect(snapshots, hasLength(2));
    snapshots.first.copySync(snapshots.last.path);
    final remaining = [
      await restored.cachedSnapshot('one'),
      await restored.cachedSnapshot('two'),
    ];
    expect(remaining.whereType<SessionSnapshot>(), hasLength(1));
    final key = storage.records.keys.single;
    final saved = storage.records[key]!;
    storage.records[key] = jsonEncode({
      ...jsonDecode(saved) as Json,
      'cacheKey': base64Encode(List.filled(32, 0)),
    });
    expect(await reopen().cachedCatalog(), isNull);
    expect(await restored.cachedCatalog(), isNull);
    storage.records[key] = saved;
    final catalog = files.singleWhere(
      (file) => file.path.endsWith('/catalog.json'),
    );
    final bytes = catalog.readAsBytesSync();
    bytes.last ^= 1;
    catalog.writeAsBytesSync(bytes);
    expect(await reopen().cachedCatalog(), isNull);
  });
  test('locked credentials never write or read unprotected history', () async {
    storage.locked = true;
    await populate();
    expect(await node.cachedSnapshot('one'), isNull);
    expect(root.listSync(recursive: true).whereType<File>(), isEmpty);
  });
  test(
    'same origin rebind blocks a delayed restoration and narrows session scope',
    () async {
      await populate();
      final pending = storage.delay = Completer<void>();
      final old = store.open(node.recentNode);
      addTearDown(old.close);
      final read = old.cachedCatalog();
      await storage.reading.future;
      narrow = true;
      node.renewFrom(await pair());
      expect(await node.cachedSnapshot('one'), isNull);
      await store.remember(node);
      pending.complete();
      expect(await read, isNull);
      expect(old.hasRemoteCredential, isFalse);
      await node.cacheRecentSessions(await node.catalog());
      expect(await reopen().cachedSnapshot('two'), isNull);
      expect(await reopen().cachedSnapshot('one'), isNotNull);
    },
  );
  test(
    'catalog removal and project changes invalidate old snapshots',
    () async {
      await populate();
      narrow = true;
      project = 'another-project';
      await node.catalog();
      await store.inspectOfflineStorage(node.recentNode);
      expect(await reopen().cachedSnapshot('two'), isNull);
      expect(await reopen().cachedSnapshot('one'), isNull);
      expect(await node.cachedReadingPosition('one'), isNull);
    },
  );
  test(
    'legacy plaintext is never restored and cleanup preserves drafts',
    () async {
      await populate();
      final entry = node.recentNode;
      final drafts = await store.draftDirectory(entry);
      await drafts.create(recursive: true);
      final draft = await File('${drafts.path}/catalog.json')
          .writeAsString('draft');
      final stale = [
        'catalog.json',
        '${'a' * 64}.snapshot.json',
        '${'a' * 64}.snapshot.json.reading.tmp',
      ];
      for (final name in stale) {
        await File('${drafts.parent.path}/$name').writeAsString('legacy');
      }
      await restart().load();
      for (final name in stale) {
        expect(await File('${drafts.parent.path}/$name').exists(), isFalse);
      }
      storage.locked = true;
      expect(await node.cachedCatalog(), isNull);
      await store.clearOfflineStorage(entry);
      storage.locked = false;
      expect(await draft.readAsString(), 'draft');
      final active = reopen();
      expect(await active.cachedCatalog(), isNull);
      await active.checkConnection();
      await active.cacheRecentSessions(await active.catalog());
      expect(await active.cachedSnapshot('one'), isNotNull);
    },
  );
  test('revocation while keychain is locked cannot restore the binding after restart', () async {
    await populate();
    final restored = store.open(node.recentNode);
    addTearDown(restored.close);
    expect(await restored.cachedSnapshot('one'), isNotNull);
    storage.locked = true;
    challengeStatus = 401;
    await expectLater(
      restored.checkConnection(),
      throwsA(isA<NodeException>()),
    );
    storage.locked = false;
    expect(storage.records, isNotEmpty);
    final after = reopen();
    expect(await after.cachedCatalog(), isNull);
    expect(after.hasRemoteCredential, isFalse);
    expect((await restart().load()).single.hasSavedBinding, isFalse);
    await expectLater(node.checkConnection(), throwsA(isA<NodeException>()));
  });
  test(
    'a delayed snapshot read is rejected after a new grant on the same node',
    () async {
      await populate();
      final pending = storage.delay = Completer<void>();
      final reading = node.cachedSnapshot('one');
      await storage.reading.future;
      final replacement = await pair();
      await store.remember(replacement);
      pending.complete();
      expect(await reading, isNull);
      expect(await replacement.cachedSnapshot('one'), isNull);
      expect(await node.cachedCatalog(), isNull);
    },
  );
  test('pause keeps history, confirmed revocation wins over pending writes and preserves drafts', () async {
    await populate();
    final entry = node.recentNode;
    final drafts = await store.draftDirectory(entry);
    await drafts.create(recursive: true);
    final file = await File('${drafts.path}/attachment').writeAsString('draft');
    final restored = store.open(entry);
    addTearDown(restored.close);
    challengeStatus = 403;
    await expectLater(
      restored.checkConnection(),
      throwsA(isA<NodeException>()),
    );
    expect(restored.needsAuthorization, isFalse);
    expect(await restored.cachedSnapshot('one'), isNotNull);
    final gate = hold = Completer<void>();
    await node.snapshot('one');
    await started.future.timeout(const Duration(seconds: 5));
    challengeStatus = 401;
    final denied = expectLater(
      restored.checkConnection(),
      throwsA(isA<NodeException>()),
    );
    try {
      await storage.deleted.future.timeout(const Duration(seconds: 5));
      expect(restored.needsAuthorization, isTrue);
      expect(await node.cachedSnapshot('one'), isNull);
    } finally {
      gate.complete();
    }
    await denied;
    expect(await node.cachedSnapshot('one'), isNull);
    expect(await reopen().cachedCatalog(), isNull);
    expect((await store.inspectOfflineStorage(entry)).bytes, 0);
    expect(await file.readAsString(), 'draft');
  });
}
