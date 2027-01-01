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
import 'package:mobile_scanner/mobile_scanner.dart';
import 'package:qr_flutter/qr_flutter.dart';
import 'package:work_mobile/main.dart';
import 'package:work_mobile/src/mobile_components.dart';
import 'package:work_mobile/src/node/work_node.dart';
import 'package:work_mobile/src/work_controls.dart';
import 'package:work_mobile/src/workspace.dart';

import 'support/mobile_components.dart';
import 'support/node_tls.dart';

const _links = '插件链接与离线目录';
const _scan = '打开相机扫描插件码';
const _show = '显示插件二维码';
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
      recovery.available ? (login, recovery.revision) : null;
  Object login = Object();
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

// Mock the existing plugin boundary so the real route, controller and
// detection callback run without camera access or a platform permission UI.
class _Camera {
  _Camera(WidgetTester t, {bool denied = false}) {
    t.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
    final messenger = t.binding.defaultBinaryMessenger;
    for (final name in ['method', 'event', 'deviceOrientation']) {
      final channel = MethodChannel(
        'dev.steenbakker.mobile_scanner/scanner/$name',
      );
      messenger.setMockMethodCallHandler(channel, (call) async {
        calls.add(call.method);
        if (call.method == 'start') {
          expect(call.arguments['formats'], [BarcodeFormat.qrCode.rawValue]);
        }
        return switch (call.method) {
          'state' => denied ? 2 : 1,
          'start' => {
            'textureId': 1,
            'cameraDirection': 1,
            'size': {'width': 1280.0, 'height': 720.0},
            'handlesCropAndRotation': true,
            'naturalDeviceOrientation': 'PORTRAIT_UP',
            'sensorOrientation': 90,
          },
          _ => null,
        };
      });
      addTearDown(() => messenger.setMockMethodCallHandler(channel, null));
    }
  }

  final calls = <String>[];

  Future<ValueChanged<BarcodeCapture>> open(WidgetTester t) async {
    await _tap(t, find.text(_scan));
    return t.widget<MobileScanner>(find.byType(MobileScanner)).onDetect!;
  }
}

Barcode _code(String raw) =>
    Barcode(format: BarcodeFormat.qrCode, rawValue: raw);
BarcodeCapture _capture(String raw) => BarcodeCapture(barcodes: [_code(raw)]);

// qr_flutter keeps its payload private. Compare the actual drawn modules.
List<Rect> _modules(QrPainter painter) {
  final canvas = TestRecordingCanvas();
  painter.paint(canvas, const Size.square(320));
  return [
    for (final call in canvas.invocations)
      if (call.invocation.memberName == #drawRect)
        call.invocation.positionalArguments.first as Rect,
  ];
}

void main() {
  testWidgets(
    'plugin QR requires separate display, camera, confirmation and invocation',
    (t) async {
      final camera = _Camera(t);
      final clipboard = _Clipboard()..install(t);
      final node = _Node();
      await _open(t, node);
      expect(find.byType(QrImageView), findsNothing);
      await _tap(t, find.byTooltip('复制插件链接'));
      final link = clipboard.value!;
      clipboard.value = null;
      await _tap(t, find.byTooltip(_show));
      expect(camera.calls, isEmpty);
      expect(clipboard.value, isNull);
      expect(find.byType(QrImageView), findsOneWidget);
      final paint = t.widget<CustomPaint>(
        find.byWidgetPredicate(
          (widget) => widget is CustomPaint && widget.painter is QrPainter,
        ),
      );
      final modules = _modules(paint.painter! as QrPainter);
      expect(modules, isNotEmpty);
      expect(
        modules,
        _modules(
          QrPainter(data: link, version: QrVersions.auto, gapless: true),
        ),
      );
      await _tap(t, find.byType(BackButton));
      final detect = await camera.open(t);
      expect(camera.calls.where((c) => c == 'start'), hasLength(1));
      detect(_capture(link));
      detect(_capture('invalid'));
      await t.pumpAndSettle();
      expect(find.byType(MobileScanner), findsNothing);
      expect(
        camera.calls.lastIndexOf('stop'),
        greaterThan(camera.calls.indexOf('start')),
      );
      expect(find.text(_title), findsNothing);
      expect(find.text('a' * 64), findsOneWidget);
      final oldConfirm = t
          .widget<FilledButton>(find.widgetWithText(FilledButton, _confirm))
          .onPressed!;
      await _tap(t, find.text('取消'));
      final again = await camera.open(t);
      again(_capture(link));
      await t.pumpAndSettle();
      oldConfirm();
      await t.pumpAndSettle();
      expect(find.text(_title), findsNothing);
      await _tap(t, find.text(_confirm));
      expect(find.text(_title), findsOneWidget);
      expect(node.calls, 0);
      expect(clipboard.reads, 0);
      await _tap(t, find.text(_title));
      expect(node.calls, 1);
      expect(find.text('fixture reply'), findsOneWidget);
    },
  );

  testWidgets(
    'plugin QR rejects foreign, ambiguous and altered input without echoing it',
    (t) async {
      final camera = _Camera(t);
      final clipboard = _Clipboard()..install(t);
      final node = _Node();
      await _open(t, node);
      await _tap(t, find.byTooltip('复制插件链接'));
      final link = clipboard.value!;
      for (final bad in [
        _capture('https://example.invalid/'),
        _capture('{"type":"rpi-work-node-auth","ticket":"synthetic"}'),
        _capture('$link?run=1'),
        _capture('$link#go'),
        _capture(' $link'),
        _capture(link.replaceFirst('demo', '%64emo')),
        _capture(link.replaceFirst('settings', 'other')),
        _capture(link.replaceFirst('a' * 64, 'b' * 64)),
        _capture('x' * 100000),
        BarcodeCapture(barcodes: [_code(link), _code(link)]),
        BarcodeCapture(barcodes: [Barcode(rawValue: link)]),
        BarcodeCapture(
          barcodes: [Barcode(format: BarcodeFormat.qrCode, displayValue: link)],
        ),
      ]) {
        final detect = await camera.open(t);
        detect(bad);
        await t.pumpAndSettle();
        expect(find.text('链接无效或已失效。'), findsOneWidget);
        expect(find.textContaining('synthetic'), findsNothing);
        expect(find.text(_confirm), findsNothing);
      }
      expect(node.calls, 0);
      expect(clipboard.reads, 0);
    },
  );

  testWidgets(
    'plugin QR denies camera access without falling back to clipboard',
    (t) async {
      final camera = _Camera(t, denied: true);
      final clipboard = _Clipboard()..install(t);
      final node = _Node();
      await _open(t, node);
      await _tap(t, find.byTooltip('复制插件链接'));
      final detect = await camera.open(t);
      expect(find.text('无法使用相机。请检查系统权限。'), findsOneWidget);
      detect(_capture(clipboard.value!));
      await t.pumpAndSettle();
      expect(camera.calls, isNot(contains('start')));
      await _tap(t, find.byType(BackButton));
      expect(find.text(_confirm), findsNothing);
      expect(clipboard.reads, 0);
      expect(node.calls, 0);
    },
  );

  testWidgets('plugin QR hides the displayed code on catalog replacement', (
    t,
  ) async {
    final camera = _Camera(t);
    final node = _Node();
    await _open(t, node);
    await _tap(t, find.byTooltip(_show));
    expect(find.byType(QrImageView), findsOneWidget);
    node.generation = '2' * 64;
    node.update.complete(node.listing());
    await t.pumpAndSettle();
    expect(find.byType(QrImageView), findsNothing);
    expect(find.text(_row), findsNothing);
    expect(camera.calls, isEmpty);
    expect(node.calls, 0);
  });

  testWidgets('plugin QR rejects a pending confirmation after revocation', (
    t,
  ) async {
    final camera = _Camera(t);
    final clipboard = _Clipboard()..install(t);
    final node = _Node();
    await _open(t, node);
    await _tap(t, find.byTooltip('复制插件链接'));
    final detect = await camera.open(t);
    detect(_capture(clipboard.value!));
    await t.pumpAndSettle();
    final confirm = t.widget<FilledButton>(
      find.widgetWithText(FilledButton, _confirm),
    );
    node.recovery.revokeAuthorization();
    confirm.onPressed!();
    await t.pumpAndSettle();
    expect(find.text(_confirm), findsNothing);
    expect(find.text(_title), findsNothing);
    expect(node.calls, 0);
  });

  testWidgets(
    'plugin QR selection cannot invoke a stale panel after a session switch',
    (t) async {
      final camera = _Camera(t);
      final clipboard = _Clipboard()..install(t);
      final node = _Node();
      await _open(t, node);
      final catalog = t
          .widget<MobileScope>(
            find.byType(MobileScope, skipOffstage: false).first,
          )
          .notifier!;
      await _tap(t, find.byTooltip('复制插件链接'));
      final detect = await camera.open(t);
      detect(_capture(clipboard.value!));
      await t.pumpAndSettle();
      await _tap(t, find.text(_confirm));
      final selected = t.widget<WorkPanelAction>(
        find.widgetWithText(WorkPanelAction, _title),
      );
      expect(node.calls, 0);
      catalog.sessionChanged();
      selected.onPressed!();
      await t.pumpAndSettle();
      expect(find.text(_title), findsNothing);
      expect(node.calls, 0);
    },
  );

  for (final end in [
    'close',
    'login',
    'session',
    'project',
    'revoked',
    'reinstall',
    'background',
  ]) {
    testWidgets('plugin QR ignores late detection after $end', (t) async {
      final camera = _Camera(t);
      final clipboard = _Clipboard()..install(t);
      final node = _Node();
      await _open(t, node);
      final catalog = t
          .widget<MobileScope>(
            find.byType(MobileScope, skipOffstage: false).first,
          )
          .notifier!;
      await _tap(t, find.byTooltip('复制插件链接'));
      final link = clipboard.value!;
      final detect = await camera.open(t);
      switch (end) {
        case 'close':
          await _tap(t, find.byType(BackButton));
        case 'login':
          node.login = Object();
          await catalog.load(node);
        case 'session':
          catalog.sessionChanged();
        case 'project':
          catalog.updateLinkProject(() => ('other', null));
        case 'revoked':
          node.recovery.revokeAuthorization();
        case 'reinstall':
          node.generation = '2' * 64;
          node.update.complete(node.listing());
        case 'background':
          t.binding.handleAppLifecycleStateChanged(AppLifecycleState.inactive);
          addTearDown(
            () => t.binding.handleAppLifecycleStateChanged(
              AppLifecycleState.resumed,
            ),
          );
      }
      await t.pumpAndSettle();
      detect(_capture(link));
      await t.pumpAndSettle();
      expect(find.byType(MobileScanner), findsNothing);
      expect(find.text(_confirm, skipOffstage: false), findsNothing);
      expect(find.text(_title), findsNothing);
      if (end == 'login' || end == 'reinstall' || end == 'session') {
        await _tap(t, find.byType(BackButton));
        await _tap(t, find.byType(BackButton));
        await _sheet(t);
        await _tap(t, find.text(_links));
        final fresh = await camera.open(t);
        fresh(_capture(link));
        await t.pumpAndSettle();
        expect(find.text('链接无效或已失效。'), findsOneWidget);
      }
      expect(node.calls, 0);
    });
  }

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
      expect(find.byTooltip(_show), findsNothing);
      expect(find.text(_scan), findsNothing);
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
      expect(find.text('Open camera to scan plugin QR'), findsOneWidget);
      await _tap(t, find.byTooltip('Show plugin QR code'));
      expect(find.text('Plugin QR code'), findsOneWidget);
      expect(find.byType(QrImageView), findsOneWidget);
      await _tap(t, find.byType(BackButton));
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
