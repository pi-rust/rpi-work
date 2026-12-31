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
  Completer<void>? holdWrite;
  final writing = Completer<void>();
  final reading = Completer<void>();
  final deleted = Completer<void>();

  @override
  dynamic noSuchMethod(Invocation call) {
    final key = call.namedArguments[#key] as String;
    if (call.memberName == #read) return _read(records[key]);
    if (locked) return Future<void>.error(Exception('locked'));
    if (call.memberName == #write) {
      final value = call.namedArguments[#value] as String;
      if (holdWrite case final gate?) {
        holdWrite = null;
        writing.complete();
        return gate.future.then<void>((_) {
          records[key] = value;
        });
      }
      records[key] = value;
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
  bool validLogin = true;
  late int authStatus;
  late int snapshotStatus;
  late Completer<void>? delaySnapshot;
  late Completer<void> snapshotStarted;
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
    validLogin = true;
    authStatus = snapshotStatus = HttpStatus.ok;
    delaySnapshot = null;
    snapshotStarted = Completer<void>();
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
      if (path == 'auth') response.statusCode = authStatus;
      if (path == 'snapshot') {
        response.statusCode = snapshotStatus;
        final gate = delaySnapshot;
        if (gate != null) {
          delaySnapshot = null;
          snapshotStarted.complete();
          await gate.future;
        }
      }
      if ((path == 'auth' && request.method == 'POST') ||
          path == 'redeem' ||
          path == 'renew') {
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
          'authenticated': validLogin,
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

  Future<WorkNode> login() async {
    final signedIn = await WorkNode.login(
      tls.address.toString(),
      'work',
      'fixture',
      certificatePin: tls.certSha256,
    );
    addTearDown(signedIn.close);
    return signedIn;
  }

  test('normal login after explicit server denial', () async {
    node = await login();
    expect(node.usesPairing, isFalse);
    await populate();
    expect(await node.cachedSnapshot('one'), isNotNull);
    final events = <LinkEvent>[];
    node.recovery.listen(events.add);
    validLogin = false;
    await expectLater(
      node.checkConnection(),
      throwsA(isA<NodeException>().having((e) => e.status, 'status', 401)),
    );
    expect(events, contains(LinkEvent.revoked));
    expect(node.needsAuthorization, isTrue);
    expect(await node.cachedReadingPosition('one'), isNull);
    expect(storage.records, isEmpty);
    node.markAuthorizationLost();
    final after = reopen();
    final results = [
      (await node.cachedCatalog()) != null,
      (await node.cachedSnapshot('one')) != null,
      (await after.cachedCatalog()) != null,
      (await after.cachedSnapshot('one')) != null,
    ];
    expect(
      results,
      [false, false, false, false],
      reason: 'current catalog, current snapshot, restarted catalog, restarted snapshot',
    );
  });
  test('legacy record upgrade after successful automatic reconnect', () async {
    await populate();
    final key = storage.records.keys.single;
    final record = jsonDecode(storage.records[key]!) as Json;
    record.remove('cacheKey');
    storage.records[key] = jsonEncode(record);
    await restart().load();
    node = reopen();
    await node.checkConnection();
    await node.cacheRecentSessions(await node.catalog());
    final first = reopen();
    final stale = [
      (jsonDecode(storage.records[key]!) as Json).containsKey('cacheKey'),
      await first.cachedCatalog() != null,
      await first.cachedSnapshot('one') != null,
    ];
    final recent = restart();
    final selected = recent.open(node.recentNode);
    addTearDown(selected.close);
    await selected.checkConnection();
    await recent.remember(selected);
    await selected.cacheRecentSessions(await selected.catalog());
    final latest = reopen();
    expect(await latest.cachedCatalog(), isNotNull);
    expect(await latest.cachedSnapshot('one'), isNotNull);
    expect(
      stale,
      [true, true, true],
      reason: 'automatic reopen should match manually opening Recent connections: key, catalog, snapshot',
    );
  });
  test(
    'local expiry, a pause and a temporary outage keep password history',
    () async {
      node = await login();
      await populate();
      node.markAuthorizationLost();
      expect(await node.cachedSnapshot('one'), isNotNull);
      for (authStatus in [
        HttpStatus.serviceUnavailable,
        HttpStatus.forbidden,
      ]) {
        await expectLater(
          node.checkConnection(),
          throwsA(isA<NodeException>()),
        );
        expect(await node.cachedCatalog(), isNotNull);
        expect(await reopen().cachedSnapshot('one'), isNotNull);
      }
      authStatus = HttpStatus.ok;
      final key = storage.records.keys.single;
      final record = jsonDecode(storage.records[key]!) as Json;
      storage.records[key] = jsonEncode({...record, 'expiresAt': 0});
      final expired = reopen();
      await expectLater(
        expired.checkConnection(),
        throwsA(isA<NodeException>()),
      );
      expect(expired.needsAuthorization, isTrue);
      expect(await expired.cachedReadingPosition('one'), position);
      expect(await reopen().cachedCatalog(), isNotNull);
    },
  );

  test('HTTP denial with a locked keychain stops a sibling request and preserves drafts', () async {
    node = await login();
    await populate();
    final drafts = await store.draftDirectory(node.recentNode);
    await drafts.create(recursive: true);
    final draft = await File('${drafts.path}/draft').writeAsString('pending');
    final sibling = store.open(node.recentNode);
    addTearDown(sibling.close);
    await sibling.checkConnection();
    final gate = delaySnapshot = Completer<void>();
    final late = expectLater(
      sibling.snapshot('one'),
      throwsA(isA<NodeException>()),
    );
    try {
      await snapshotStarted.future;
      storage.locked = true;
      snapshotStatus = HttpStatus.unauthorized;
      await expectLater(
        node.snapshot('two'),
        throwsA(isA<NodeException>().having((e) => e.status, 'status', 401)),
      );
      expect(node.needsAuthorization, isTrue);
    } finally {
      storage.locked = false;
      gate.complete();
    }
    await late;
    expect(await sibling.cachedCatalog(), isNull);
    expect(await reopen().cachedSnapshot('one'), isNull);
    expect((await store.inspectOfflineStorage(node.recentNode)).bytes, 0);
    expect(await draft.readAsString(), 'pending');
  });

  test(
    'a stale denial cannot remove a replacement login with the same cookie',
    () async {
      node = await login();
      await populate();
      final old = reopen();
      await old.checkConnection();
      final gate = delaySnapshot = Completer<void>();
      snapshotStatus = HttpStatus.unauthorized;
      final denied = expectLater(
        old.snapshot('one'),
        throwsA(isA<NodeException>()),
      );
      try {
        await snapshotStarted.future;
        snapshotStatus = HttpStatus.ok;
        node = await login();
        await populate();
      } finally {
        gate.complete();
      }
      await denied;
      expect(await reopen().cachedSnapshot('one'), isNotNull);
    },
  );

  test(
    'a legacy password record upgrades only after an online check',
    () async {
      node = await login();
      await populate();
      final key = storage.records.keys.single;
      final record = jsonDecode(storage.records[key]!) as Json;
      final oldKey = record.remove('cacheKey');
      storage.records[key] = jsonEncode(record);
      node = reopen();
      expect(await node.cachedCatalog(), isNull);
      authStatus = HttpStatus.serviceUnavailable;
      await expectLater(node.checkConnection(), throwsA(isA<NodeException>()));
      expect(jsonDecode(storage.records[key]!), record);
      authStatus = HttpStatus.ok;
      await node.cacheRecentSessions(await node.catalog());
      final upgraded = jsonDecode(storage.records[key]!) as Json;
      expect(upgraded.remove('cacheKey'), isNot(equals(oldKey)));
      expect(upgraded, record);
      expect(await reopen().cachedSnapshot('one'), isNotNull);
    },
  );

  for (final paired in [false, true]) {
    test(
      'revocation from a sibling legacy handle clears upgraded history (paired: $paired)',
      () async {
        if (!paired) node = await login();
        await populate();
        final key = storage.records.keys.single;
        final legacy = jsonDecode(storage.records[key]!) as Json;
        legacy.remove('cacheKey');
        storage.records[key] = jsonEncode(legacy);
        final reopened = restart();
        final first = reopened.open(node.recentNode);
        final second = reopened.open(node.recentNode);
        addTearDown(first.close);
        addTearDown(second.close);
        expect(await first.cachedCatalog(), isNull);
        expect(await second.cachedCatalog(), isNull);
        await first.cacheRecentSessions(await first.catalog());
        expect(await reopen().cachedSnapshot('one'), isNotNull);
        expect(await second.cachedSnapshot('one'), isNotNull);
        final events = <LinkEvent>[];
        first.recovery.listen(events.add);
        validLogin = false;
        challengeStatus = HttpStatus.unauthorized;
        await expectLater(
          second.checkConnection(),
          throwsA(isA<NodeException>().having((e) => e.status, 'status', 401)),
        );
        expect(events, contains(LinkEvent.revoked));
        expect(first.needsAuthorization, isTrue);
        expect(await first.cachedSnapshot('one'), isNull);
        expect(await reopen().cachedSnapshot('one'), isNull);
        expect(storage.records, isEmpty);
      },
    );
  }

  test(
    'denial during legacy key publication cannot restore access on restart',
    () async {
      node = await login();
      await populate();
      final key = storage.records.keys.single;
      final legacy = jsonDecode(storage.records[key]!) as Json;
      legacy.remove('cacheKey');
      storage.records[key] = jsonEncode(legacy);
      final recent = restart();
      final first = recent.open(node.recentNode);
      final second = recent.open(node.recentNode);
      addTearDown(first.close);
      addTearDown(second.close);
      expect(await first.cachedCatalog(), isNull);
      expect(await second.cachedCatalog(), isNull);
      final gate = storage.holdWrite = Completer<void>();
      final check = expectLater(
        first.checkConnection(),
        throwsA(isA<NodeException>()),
      );
      await storage.writing.future.timeout(const Duration(seconds: 5));
      final revoked = Completer<void>();
      first.recovery.listen((event) {
        if (event == LinkEvent.revoked) revoked.complete();
      });
      validLogin = false;
      final denied = expectLater(
        second.checkConnection(),
        throwsA(isA<NodeException>().having((e) => e.status, 'status', 401)),
      );
      try {
        await revoked.future.timeout(const Duration(seconds: 5));
      } finally {
        gate.complete();
      }
      await Future.wait([check, denied]);
      expect(storage.records, isEmpty);
      expect(await reopen().cachedCatalog(), isNull);
    },
  );

  test('a queued legacy upgrade cannot overwrite a newer login', () async {
    node = await login();
    await populate();
    final key = storage.records.keys.single;
    final record = jsonDecode(storage.records[key]!) as Json;
    record.remove('cacheKey');
    storage.records[key] = jsonEncode(record);
    final old = store.open(node.recentNode);
    addTearDown(old.close);
    expect(await old.cachedCatalog(), isNull);
    final gate = storage.delay = Completer<void>();
    final check = expectLater(
      old.checkConnection(),
      throwsA(isA<NodeException>()),
    );
    await storage.reading.future;
    node = await login();
    final saving = store.remember(node);
    gate.complete();
    await check;
    await saving;
    await node.cacheRecentSessions(await node.catalog());
    expect(await old.cachedSnapshot('one'), isNull);
    expect(await reopen().cachedSnapshot('one'), isNotNull);
  });

  test(
    'forget can finish while a new handle queues a reading position',
    () async {
      await populate();
      final entry = node.recentNode;
      final forgetting = store.forget(entry);
      final opened = store.open(entry);
      addTearDown(opened.close);
      await Future.wait([
        forgetting,
        opened.saveReadingPosition('one', position),
      ]).timeout(const Duration(seconds: 5));
      expect(storage.records, isEmpty);
      expect(await opened.cachedReadingPosition('one'), isNull);
    },
  );

  test('narrow scope with locked store', () async {
    await populate();
    expect(await node.cachedSnapshot('two'), isNotNull);
    narrow = true;
    storage.locked = true;
    expect((await node.catalog()).sessions, hasLength(1));
    await store.inspectOfflineStorage(node.recentNode);
    storage.locked = false;
    expect(await reopen().cachedSnapshot('two'), isNull);
  });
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
