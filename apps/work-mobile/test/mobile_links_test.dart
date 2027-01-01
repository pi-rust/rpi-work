import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:crypto/crypto.dart';

// Test the Material controls used by the workspace.
// ignore: deprecated_member_use
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:work_mobile/main.dart';
import 'package:work_mobile/src/mobile_components.dart';
import 'package:work_mobile/src/node/work_node.dart';
import 'package:work_mobile/src/workspace.dart';

import 'support/mobile_components.dart';
import 'support/node_tls.dart';

const _links = '插件链接与离线目录';
const _check = '从剪贴板检查链接';
const _confirm = '确认定位条目';
const _pin = '断网时保留只读目录';
const _row = 'demo / settings';
const _title = 'Test settings';

class _Node extends Fake implements WorkNode {
  @override
  final nodeId = 'fixture-node';
  @override
  final origin = Uri.parse('https://node.invalid');
  @override
  bool get keepsHistory => false;
  @override
  bool needsAuthorization = false;
  @override
  Future<WorkspaceCatalog> catalog({void Function()? onProjectsLoaded}) async =>
      const WorkspaceCatalog(projects: [], sessions: []);
  @override
  Object? get mobileComponentGeneration =>
      recovery.available ? recovery.revision : null;
  bool legacy = false;
  bool empty = false;
  int calls = 0;
  final update = Completer<MobileSnapshot>();
  String generation = '1' * 64;
  MobileSnapshot listing() => (
    revision: legacy ? null : generation,
    items: MobileComponent.decodeList({
      'schemaVersion': 1,
      'items': [
        if (!empty)
          {...componentItem(MobileSlot.settings), 'generation': generation},
      ],
    }),
  );
  @override
  Future<MobileSnapshot> readMobileCatalog(
    Object generation,
    MobileCatalogRead read,
  ) async {
    if (read.after == null) return listing();
    final result = await update.future;
    return result.revision == read.after
        ? (revision: read.after, items: null)
        : result;
  }

  @override
  Future<String> invokeMobileComponent(
    Object generation,
    MobileComponent item, {
    bool Function()? isCurrent,
  }) async {
    calls++;
    return 'fixture reply';
  }
}

class _Clipboard {
  String? value;
  int reads = 0;
  Completer<void>? pending;
  void install(WidgetTester t) {
    final messenger = t.binding.defaultBinaryMessenger;
    messenger.setMockMethodCallHandler(SystemChannels.platform, (call) async {
      if (call.method == 'Clipboard.setData') value = call.arguments['text'];
      if (call.method == 'Clipboard.getData') {
        reads++;
        await pending?.future;
        return {'text': value};
      }
      return null;
    });
    addTearDown(
      () => messenger.setMockMethodCallHandler(SystemChannels.platform, null),
    );
  }
}

Future<void> _tap(WidgetTester t, Finder finder) async {
  await t.ensureVisible(finder.first);
  await t.tap(finder.first);
  await t.pumpAndSettle();
}

Future<void> _open(
  WidgetTester t,
  _Node node, {
  bool unavailable = false,
  String label = _links,
}) async {
  FlutterSecureStorage.setMockInitialValues({});
  await t.pumpWidget(
    WorkMobileApp(
      home: WorkspaceScreen(
        node: node,
        disconnect: (_) => fail('unexpected disconnect'),
        authorizationLost: () {},
      ),
    ),
  );
  await t.pumpAndSettle();
  await _sheet(t);

  if (unavailable) {
    expect(find.text(_links), findsNothing);
    return;
  }
  await _tap(t, find.text(label));
  expect(find.text(_row), findsOneWidget);
}

// Keep the real workspace recovery listener. Fake nodes cannot exercise the
// private device binding used by the unrelated invitation controls.
Future<void> _sheet(WidgetTester t) async {
  final scope = find.byType(MobileScope).first;
  final context = t.element(scope);
  final catalog = t.widget<MobileScope>(scope).notifier!;
  unawaited(
    showDialog<void>(
      context: context,
      builder: (sheet) => Dialog(
        child:
            catalog.linkButton(sheet, context, () => (null, null)) ??
            const SizedBox.shrink(),
      ),
    ),
  );
  await t.pumpAndSettle();
}

void main() {
  testWidgets('mobile links open through real node settings over local TLS', (
    t,
  ) async {
    FlutterSecureStorage.setMockInitialValues({});
    await t.runAsync(() async {
      const id = 'links-fixture';
      final tls = await NodeTls.start();
      addTearDown(() => tls.server.close(force: true));
      final hash = sha256
          .convert(utf8.encode('mobile-tls:$id'))
          .toString()
          .substring(0, 16);
      final cookie = 'rpi_work_desktop_$hash=${'ab' * 32}';
      final unexpected = <String>[];
      tls.server.listen((request) async {
        final response = request.response;
        response.headers.contentType = ContentType.json;
        await request.drain<void>();
        switch (request.uri.path) {
          case '/api/v1/health':
            response.write(jsonEncode({'nodeId': id, 'sharingEnabled': true}));
          case '/api/v1/auth/qr/redeem':
            response.headers.add(
              HttpHeaders.setCookieHeader,
              '$cookie; Path=/; Secure; HttpOnly',
            );
            response.write(jsonEncode({'authenticated': true}));
          case '/api/v1/auth':
            response.write(jsonEncode({'authenticated': true}));
          case '/api/v1/projects':
            response.write(jsonEncode({'projects': []}));
          case '/api/v1/sessions':
            response.write(jsonEncode({'sessions': []}));
          case '/api/v1/components/mobile':
            if (request.method != 'GET') unexpected.add(request.method);
            response.headers.set('x-work-mobile-revision', '1' * 64);
            response.write(
              jsonEncode(
                request.uri.hasQuery
                    ? {'unchanged': true}
                    : {
                        'schemaVersion': 1,
                        'items': [componentItem(MobileSlot.settings)],
                      },
              ),
            );
          default:
            unexpected.add(request.uri.path);
            response.statusCode = 404;
        }
        await response.close();
      });
      final node = await tls.connect(id);
      addTearDown(node.close);
      await t.pumpWidget(
        WorkMobileApp(
          home: WorkspaceScreen(
            node: node,
            disconnect: (_) => fail('disconnect'),
            authorizationLost: () => fail('revoked'),
          ),
        ),
      );
      for (var i = 0; i < 150 && find.text('插件设置').evaluate().isEmpty; i++) {
        await Future<void>.delayed(const Duration(milliseconds: 10));
        await t.pump(const Duration(milliseconds: 50));
      }
      await t.pumpAndSettle();
      for (final label in ['设置', '节点连接', _links, _pin]) {
        await _tap(t, find.text(label).hitTestable());
      }
      node.recovery.networkChanged('offline');
      await t.pumpAndSettle();
      expect(find.text(_row), findsOneWidget);
      expect(find.textContaining('离线只读'), findsOneWidget);
      expect(unexpected, isEmpty);
      await t.pumpWidget(const SizedBox.shrink());
    });
  });

  testWidgets(
    'mobile links navigate via settings only after explicit confirmation',
    (t) async {
      final clipboard = _Clipboard()..install(t);
      final node = _Node();
      await _open(t, node);
      await _tap(t, find.byTooltip('复制插件链接'));
      expect(clipboard.reads, 0);
      final link = clipboard.value!;
      expect(
        link,
        matches(
          RegExp(r'^workrpi://mobile/v1/[a-f0-9]{64}/demo/settings/a{64}$'),
        ),
      );
      for (final bad in [
        'https://example.invalid',
        'workrpi://mobile',
        'file:///x',
        '$link?message=hello',
        '$link#run',
        ' $link',
        '$link\n',
        link.replaceFirst('demo', '%64emo'),
        link.replaceFirst('demo', '..'),
        link.replaceFirst('settings', 'other'),
        link.replaceFirst('a' * 64, 'b' * 64),
        link.replaceFirst(RegExp('[a-f0-9]{64}'), '0' * 64),
        'x' * 100000,
      ]) {
        clipboard.value = bad;
        await _tap(t, find.text(_check));
        expect(find.text('链接无效或已失效。'), findsOneWidget);
        expect(find.text(_confirm), findsNothing);
      }
      clipboard.value = link;
      await _tap(t, find.text(_check));
      await _tap(t, find.text('取消'));
      expect(find.text(_title), findsNothing);
      await _tap(t, find.text(_check));
      await _tap(t, find.text(_confirm));
      expect(find.text(_title), findsOneWidget);
      expect(node.calls, 0);
      await _tap(t, find.text(_title));
      expect(find.text('fixture reply'), findsOneWidget);
      expect(node.calls, 1);
    },
  );

  for (final end in [
    'revoked',
    'retry',
    'session',
    'project',
    'expiry',
    'background',
  ]) {
    testWidgets('mobile offline directory has no actions and ends on $end', (
      t,
    ) async {
      final node = _Node();
      await _open(t, node);
      final catalog = t
          .widget<MobileScope>(
            find.byType(MobileScope, skipOffstage: false).first,
          )
          .notifier!;
      await _tap(t, find.text(_pin));
      node.recovery.networkChanged('offline');
      await t.pumpAndSettle();
      expect(find.textContaining('离线只读'), findsOneWidget);
      expect(find.text(_row), findsOneWidget);
      expect(find.text(_title), findsNothing);
      expect(find.byTooltip('复制插件链接'), findsNothing);
      expect(find.text(_check), findsNothing);
      expect(find.byType(SwitchListTile), findsNothing);
      expect(catalog.items(MobileSlot.settings), isEmpty);
      switch (end) {
        case 'revoked':
          node.recovery.revokeAuthorization();
        case 'retry':
          node.recovery.networkChanged('wifi:test');
        case 'session':
          catalog.sessionChanged();
        case 'project':
          catalog.updateLinkProject(() => ('other', null));
        case 'expiry':
          await t.pump(const Duration(minutes: 5));
        case 'background':
          t.binding.handleAppLifecycleStateChanged(AppLifecycleState.inactive);
          addTearDown(
            () => t.binding.handleAppLifecycleStateChanged(
              AppLifecycleState.resumed,
            ),
          );
      }
      await t.pumpAndSettle();
      expect(find.text(_row), findsNothing);
      expect(node.calls, 0);
    });
  }

  testWidgets(
    'mobile links on a narrow English screen require a current grant',
    (t) async {
      t.view.devicePixelRatio = 1;
      t.view.physicalSize = const Size(320, 680);
      addTearDown(t.view.resetDevicePixelRatio);
      addTearDown(t.view.resetPhysicalSize);
      const channel = MethodChannel('rpi_work/language');
      final messenger = t.binding.defaultBinaryMessenger;
      messenger.setMockMethodCallHandler(channel, (call) async => 'en');
      addTearDown(() => messenger.setMockMethodCallHandler(channel, null));
      _Clipboard().install(t);
      final node = _Node();
      await _open(t, node, label: 'Plugin links and offline directory');
      await _tap(t, find.text('Keep a read-only directory if offline'));
      await _tap(t, find.byTooltip('Copy plugin link'));
      await _tap(t, find.text('Check link from clipboard'));
      final confirm = t.widget<FilledButton>(
        find.widgetWithText(FilledButton, 'Go to this entry'),
      );
      node.update.completeError(const NodeException('Denied', status: 403));
      await t.pumpAndSettle();
      confirm.onPressed!();
      await t.pumpAndSettle();
      expect(find.text('Go to this entry'), findsNothing);
      expect(find.text(_title), findsNothing);
      node.recovery.networkChanged('offline');
      await t.pumpAndSettle();
      expect(find.text(_row), findsNothing);
      expect(node.calls, 0);
    },
  );

  for (final mode in ['default', 'disabled', 'closed']) {
    testWidgets('mobile offline directory retains nothing when $mode', (
      t,
    ) async {
      final node = _Node();
      await _open(t, node);
      if (mode != 'default') await _tap(t, find.text(_pin));
      if (mode == 'disabled') await _tap(t, find.text(_pin));
      if (mode == 'closed') await _tap(t, find.byType(BackButton));
      node.recovery.networkChanged('offline');
      await t.pumpAndSettle();
      expect(find.text(_row), findsNothing);
      expect(find.textContaining('离线只读'), findsNothing);
    });
  }

  testWidgets(
    'mobile links retire pending clipboard and snapshot on reinstall',
    (t) async {
      final clipboard = _Clipboard()..install(t);
      final node = _Node();
      await _open(t, node);
      await _tap(t, find.text(_pin));
      await _tap(t, find.byTooltip('复制插件链接'));
      clipboard.pending = Completer();
      await _tap(t, find.text(_check));
      expect(clipboard.reads, 1);
      node.generation = '2' * 64;
      node.update.complete(node.listing());
      await t.pumpAndSettle();
      clipboard.pending!.complete();
      await t.pumpAndSettle();
      expect(find.text(_confirm), findsNothing);
      expect(find.text(_row), findsNothing);
      await _tap(t, find.byType(BackButton));
      await _sheet(t);
      await _tap(t, find.text(_links));
      await _tap(t, find.text(_check));
      expect(find.text('链接无效或已失效。'), findsOneWidget);
      expect(node.calls, 0);
    },
  );

  for (final legacy in [false, true]) {
    testWidgets(
      'mobile links absent on empty or one-shot catalog, legacy=$legacy',
      (t) async {
        await _open(
          t,
          _Node()
            ..legacy = legacy
            ..empty = !legacy,
          unavailable: true,
        );
      },
    );
  }
}
