import 'dart:async';
import 'dart:convert';

import 'package:crypto/crypto.dart';
// Match the Material controls in the actual management route.
// ignore: deprecated_member_use
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:work_mobile/src/mobile_components.dart';
import 'package:work_mobile/src/node/work_node.dart';
import 'package:work_mobile/src/work_language.dart';

import 'support/mobile_components.dart';

const _open = 'Plugin display preferences';
const _compare = 'View plugins side by side';
const _confirm = 'Confirm read-only view';
const _export = 'Export to clipboard';
const _import = 'Import from clipboard';
const _apply = 'Apply selected';
const _copy = 'Copy selected';
const _columns = 'Use two columns when space allows';
const _slot = MobileSlot.settings;

class _Node extends Fake implements WorkNode {
  @override
  Object? mobileComponentGeneration = Object();
  bool legacy = false;
  bool empty = false;
  String generation = '1' * 64;
  final update = Completer<MobileSnapshot>();
  final calls = <String>[];
  final replies = <String, FutureOr<String>>{};
  bool Function()? active;
  bool denied = false;

  MobileSnapshot listing() => (
    revision: legacy ? null : generation,
    items: MobileComponent.decodeList({
      'schemaVersion': 1,
      'items': [
        if (!empty) ...[
          for (final plugin in ['alpha', 'beta', 'gamma'])
            {
              ...componentItem(_slot),
              'plugin': plugin,
              'title': 'Title $plugin',
              'operation': 'show',
              'generation': generation,
            },
          for (final slot in [MobileSlot.composerContext, MobileSlot.settings])
            {...componentItem(slot), 'generation': generation},
          {
            ...componentItem(MobileSlot.workspaceCards),
            'generation': generation,
            'id': 'tasks.board',
          },
        ],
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
    return read.after == result.revision
        ? (revision: result.revision, items: null)
        : result;
  }

  @override
  Future<String> invokeMobileComponent(
    Object generation,
    MobileComponent item, {
    bool Function()? isCurrent,
  }) async {
    expect(generation, mobileComponentGeneration);
    expect(item.operation, MobileOperation.show);
    expect(isCurrent!(), isTrue);
    active = isCurrent;
    calls.add(item.plugin);
    if (denied) throw const NodeException('denied', status: 403);
    return replies[item.plugin] ?? 'Content ${item.plugin}';
  }
}

class _Clipboard {
  String? text;
  int reads = 0;
  int writes = 0;
  Completer<void>? pending;
  void install(WidgetTester t) {
    final messenger = t.binding.defaultBinaryMessenger;
    messenger.setMockMethodCallHandler(SystemChannels.platform, (call) async {
      if (call.method == 'Clipboard.setData') {
        writes++;
        text = call.arguments['text'];
      }
      if (call.method == 'Clipboard.getData') {
        reads++;
        await pending?.future;
        return {'text': text};
      }
      return null;
    });
    addTearDown(
      () => messenger.setMockMethodCallHandler(SystemChannels.platform, null),
    );
  }
}

Future<void> _tap(WidgetTester t, Finder target) async {
  await t.ensureVisible(target);
  await t.pumpAndSettle();
  await t.tap(target);
  await t.pumpAndSettle();
}

Future<void> _press(WidgetTester t, String label) => _tap(t, find.text(label));

Future<MobileCatalog> _manage(
  WidgetTester t,
  _Node node, {
  bool narrow = false,
  bool english = true,
}) async {
  t.view.devicePixelRatio = 1;
  t.view.physicalSize = Size(narrow ? 320 : 1100, 850);
  addTearDown(t.view.resetPhysicalSize);
  addTearDown(t.view.resetDevicePixelRatio);
  final catalog = MobileCatalog(() => true);
  addTearDown(catalog.dispose);
  await catalog.load(node);
  await t.pumpWidget(
    WorkLanguageScope(
      language: english ? WorkLanguage.english : WorkLanguage.chinese,
      select: (_) async => true,
      child: MaterialApp(
        home: Builder(
          builder: (context) => Scaffold(
            body: Column(
              children: [
                TextButton(
                  onPressed: () => catalog.manage(context),
                  child: const Text('Manage'),
                ),
                TextButton(
                  onPressed: () => catalog.action(
                    context,
                    catalog.items(_slot),
                    page: _slot,
                  )(),
                  child: const Text('Settings'),
                ),
              ],
            ),
          ),
        ),
      ),
    ),
  );
  await _press(t, 'Manage');
  return catalog;
}

String _pack(Json data) {
  final payload = jsonEncode(data);
  return 'workrpi-display/1\n${sha256.convert(utf8.encode(payload))}\n$payload';
}

Json _row(String plugin, {bool visible = false}) => {
  'plugin': plugin,
  'id': 'settings',
  'sha256': 'a' * 64,
  'visible': visible,
};
Json _data(List<Json> rows) => {
  'generation': '1' * 64,
  'twoColumns': true,
  'items': rows,
};

void main() {
  testWidgets(
    'P11 order and actual settings menu geometry follow local choices and width',
    (t) async {
      final node = _Node();
      final catalog = await _manage(t, node);
      await _press(t, _open);
      Offset position(String label) => t.getTopLeft(find.text(label));
      expect(
        position('1. Title alpha').dy,
        lessThan(position('2. Title beta').dy),
      );
      await _press(t, _columns);
      expect(position('1. Title alpha').dy, position('2. Title beta').dy);
      await _tap(t, find.byTooltip('Move later').first);
      expect(catalog.items(_slot).first.plugin, 'beta');
      for (var i = 0; i < 2; i++) {
        await _tap(t, find.byType(BackButton));
      }
      await _press(t, 'Settings');
      expect(position('Title beta').dx, lessThan(position('Title alpha').dx));
      expect(position('Title beta').dy, position('Title alpha').dy);
      t.view.physicalSize = const Size(320, 650);
      await t.pumpAndSettle();
      expect(position('Title beta').dy, lessThan(position('Title alpha').dy));
      expect(node.calls, isEmpty);
      await _press(t, 'Title beta');
      expect(find.text('Content beta'), findsOneWidget);
      await t.pumpWidget(const SizedBox());
    },
  );

  testWidgets(
    'P12 both panes require their own confirmation and stay read-only',
    (t) async {
      final node = _Node();
      node.replies['beta'] = 'workrpi-view/1\n[["stat","Count","42"]]';
      node.replies['gamma'] =
          'workrpi-view/1\n[["input","Never show"],["stat","Partial","1"]]';
      node.replies['demo'] =
          'workrpi-view/1\n[["details","tasks.board","${node.generation}"]]';
      final catalog = await _manage(t, node);
      await _press(t, _open);
      await _press(t, _compare);
      expect(find.text('Test settings'), findsNothing);
      expect(find.text('Test composerContext'), findsNothing);
      await _tap(t, find.text('Title alpha').first);
      expect(find.text('Title alpha'), findsOneWidget);
      expect(node.calls, isEmpty);
      await _press(t, _confirm);
      await _press(t, 'Title beta');
      expect(node.calls, ['alpha']);
      await _press(t, _confirm);
      expect(node.calls, ['alpha', 'beta']);
      expect(
        t.getTopLeft(find.text('Content alpha')).dx,
        lessThan(t.getTopLeft(find.text('42')).dx),
      );
      for (final entry in ['Title gamma', 'Test workspaceCards']) {
        await _tap(t, find.text('Choose another').last);
        await _press(t, entry);
        await _press(t, _confirm);
        expect(find.textContaining('Only read-only'), findsOneWidget);
        expect(find.byType(TextFormField), findsNothing);
        expect(find.text('Partial'), findsNothing);
        expect(find.text('Content alpha'), findsOneWidget);
      }
      catalog.sessionChanged();
      await t.pumpAndSettle();
      expect(find.text('Content alpha'), findsNothing);
      expect(find.text('Choose another'), findsNothing);
      await t.pumpWidget(const SizedBox());
    },
  );

  for (final mode in [
    'reinstall',
    'revoke',
    'session',
    'reconnect',
    'denied',
  ]) {
    testWidgets('P12 clears both panes including late reply on $mode', (
      t,
    ) async {
      final node = _Node();
      final catalog = await _manage(t, node);
      await _press(t, _open);
      await _press(t, _compare);
      await _tap(t, find.text('Title alpha').first);
      await _press(t, _confirm);
      await _press(t, 'Title beta');
      final pending = Completer<String>();
      node.replies['beta'] = pending.future;
      node.denied = mode == 'denied';
      await t.tap(find.text(_confirm));
      await t.pump();
      expect(node.calls, ['alpha', 'beta']);
      if (mode == 'session') {
        catalog.sessionChanged();
      } else if (mode == 'reconnect') {
        node.mobileComponentGeneration = Object();
        await catalog.load(node);
      } else if (mode != 'denied') {
        node.generation = '2' * 64;
        node.empty = mode == 'revoke';
        node.update.complete(node.listing());
        await t.pump(const Duration(milliseconds: 510));
      }
      await t.pumpAndSettle();
      expect(node.active!(), isFalse);
      expect(find.text('Content alpha'), findsNothing);
      pending.complete('late');
      await t.pumpAndSettle();
      expect(find.text('late'), findsNothing);
      expect(find.textContaining('Plugin unavailable'), findsOneWidget);
      await t.pumpWidget(const SizedBox());
    });
  }

  testWidgets(
    'P12 a replaced pane cannot overwrite its successor or clear its neighbor',
    (t) async {
      final node = _Node();
      final pending = Completer<String>();
      node.replies['alpha'] = pending.future;
      await _manage(t, node);
      await _press(t, _open);
      await _press(t, _compare);
      await _tap(t, find.text('Title alpha').first);
      await t.tap(find.text(_confirm));
      await t.pump();
      final original = node.active!;
      await t.tap(find.text('Choose another'));
      await t.pumpAndSettle();
      expect(original(), isFalse);
      await _tap(t, find.text('Title gamma').first);
      await _press(t, _confirm);
      await _press(t, 'Title beta');
      await _press(t, _confirm);
      pending.completeError(const NodeException('expired', status: 403));
      await t.pumpAndSettle();
      expect(find.text('Content gamma'), findsOneWidget);
      expect(find.text('Content beta'), findsOneWidget);
      t.view.physicalSize = const Size(320, 650);
      await t.pumpAndSettle();
      t.view.physicalSize = const Size(1100, 850);
      await t.pumpAndSettle();
      expect(find.text('Content gamma'), findsNothing);
      expect(find.text('Content beta'), findsNothing);
      expect(node.calls, ['alpha', 'gamma', 'beta']);
      await t.pumpWidget(const SizedBox());
    },
  );

  testWidgets(
    'P15 confirmed local form values and unselected layout never enter export',
    (t) async {
      final clip = _Clipboard()..install(t);
      final node = _Node();
      node.replies['alpha'] = 'workrpi-view/1\n[["input","Local field"]]';
      await _manage(t, node);
      await _tap(t, find.byType(BackButton));
      await _press(t, 'Settings');
      await _press(t, 'Title alpha');
      await t.enterText(find.byType(TextFormField), 'test-only value');
      await _press(t, 'Review values');
      await _press(t, 'Confirm locally');
      expect(find.text('Confirmed locally'), findsOneWidget);
      await _tap(t, find.byType(BackButton));
      await _press(t, 'Manage');
      await _press(t, _open);
      await _press(t, _export);
      await _press(t, '1. alpha / settings');
      await _press(t, _copy);
      expect(
        clip.text,
        _pack({
          'generation': node.generation,
          'items': [_row('alpha', visible: true)],
        }),
      );
      expect(node.calls, ['alpha', 'alpha']);
      await t.pumpWidget(const SizedBox());
    },
  );

  testWidgets(
    'P13/P15 export is explicit and contains only chosen display fields',
    (t) async {
      final clip = _Clipboard()..install(t);
      final node = _Node();
      await _manage(t, node);
      await _tap(t, find.text('Hide locally').first);
      await _press(t, _open);
      await _press(t, _columns);
      await _tap(t, find.byTooltip('Move later').first);
      expect(clip.reads, 0);
      expect(clip.writes, 0);
      await _press(t, _export);
      expect(
        t
            .widget<FilledButton>(find.widgetWithText(FilledButton, _copy))
            .onPressed,
        isNull,
      );
      await _press(t, '1. beta / settings');
      await _press(t, 'Cancel');
      expect(clip.writes, 0);
      await _press(t, _export);
      await _press(t, 'Include layout · Two columns');
      await _press(t, '2. alpha / settings');
      await _press(t, '1. beta / settings');
      expect(clip.writes, 0);
      await _press(t, _copy);
      expect(clip.writes, 1);
      expect(clip.reads, 0);
      expect(
        clip.text,
        _pack(_data([_row('beta', visible: true), _row('alpha')])),
      );
      expect(node.calls, isEmpty);
      await t.pumpWidget(const SizedBox());
    },
  );

  testWidgets(
    'P15 import requires preview and preserves unchecked positions, visibility and layout',
    (t) async {
      final clip = _Clipboard()
        ..install(t)
        ..text = _pack(
          _data([_row('gamma', visible: true), _row('beta'), _row('alpha')]),
        );
      final node = _Node();
      final catalog = await _manage(t, node);
      await _press(t, _open);
      expect(clip.reads, 0);
      await _press(t, _import);
      expect(
        t
            .widget<FilledButton>(find.widgetWithText(FilledButton, _apply))
            .onPressed,
        isNull,
      );
      await _press(t, '2. beta / settings');
      await _press(t, 'Cancel');
      expect(catalog.items(_slot), hasLength(4));
      await _press(t, _import);
      await _press(t, '1. gamma / settings');
      await _press(t, '3. alpha / settings');
      expect(catalog.items(_slot).first.plugin, 'alpha');
      await _press(t, _apply);
      expect(clip.reads, 2);
      expect(clip.writes, 0);
      expect(catalog.items(_slot).map((i) => i.plugin), [
        'gamma',
        'beta',
        'demo',
      ]);
      expect(find.text('2. Title beta'), findsOneWidget);
      expect(
        t.widget<SwitchListTile>(find.byType(SwitchListTile)).value,
        isFalse,
      );
      await _press(t, _import);
      await _press(t, 'Include layout · Two columns');
      await _press(t, '1. gamma / settings');
      await _press(t, _apply);
      expect(
        t.widget<SwitchListTile>(find.byType(SwitchListTile)).value,
        isTrue,
      );
      expect(node.calls, isEmpty);
      await t.pumpWidget(const SizedBox());
    },
  );

  testWidgets(
    'P15 reject corruption, extra fields, duplicates, old grants and missing identities atomically',
    (t) async {
      final clip = _Clipboard()..install(t);
      final node = _Node();
      final catalog = await _manage(t, node);
      await _press(t, _open);
      final valid = _data([_row('alpha')]);
      for (final raw in [
        '',
        'x' * 24577,
        _pack(valid).replaceFirst('false', 'true'),
        _pack({...valid, 'generation': '2' * 64}),
        _pack({...valid, 'twoColumns': 1}),
        _pack({...valid, 'permissions': true}),
        _pack(_data([])),
        _pack(_data([_row('alpha'), _row('alpha')])),
        for (final change in [
          {'plugin': 'gone'},
          {'id': 'old'},
          {'sha256': 'b' * 64},
          {'visible': 1},
          {'form': 'value'},
          {'grant': true},
        ])
          _pack(
            _data([
              _row('alpha'),
              {..._row('beta'), ...change},
            ]),
          ),
      ]) {
        clip.text = raw;
        final before = clip.reads;
        await _press(t, _import);
        expect(clip.reads, before + 1);
        expect(find.textContaining('Invalid preferences'), findsOneWidget);
        expect(find.text(_apply), findsNothing);
        expect(catalog.items(_slot), hasLength(4));
      }
      expect(clip.writes, 0);
      expect(node.calls, isEmpty);
      await t.pumpWidget(const SizedBox());
    },
  );

  for (final where in ['clipboard', 'import', 'export']) {
    testWidgets('P15 retire $where on identical package reinstall', (t) async {
      final clip = _Clipboard()
        ..install(t)
        ..text = _pack(_data([_row('alpha')]));
      final node = _Node();
      final catalog = await _manage(t, node);
      await _press(t, _open);
      if (where == 'clipboard') clip.pending = Completer();
      await _press(t, where == 'export' ? _export : _import);
      if (where != 'clipboard') await _press(t, '1. alpha / settings');
      node.generation = '2' * 64;
      node.update.complete(node.listing());
      await t.pump(const Duration(milliseconds: 510));
      clip.pending?.complete();
      await t.pumpAndSettle();
      expect(find.text(_apply), findsNothing);
      expect(find.text(_copy), findsNothing);
      expect(clip.writes, 0);
      expect(catalog.items(_slot).first.generation, node.generation);
      await t.pumpWidget(const SizedBox());
    });
  }

  for (final mode in ['legacy', 'empty', 'no grant', 'narrow']) {
    testWidgets('P11/P12 Chinese entry and safe fallback for $mode', (t) async {
      final node = _Node()
        ..legacy = mode == 'legacy'
        ..empty = mode == 'empty';
      if (mode == 'no grant') node.mobileComponentGeneration = null;
      await _manage(t, node, narrow: true, english: false);
      if (mode == 'narrow') {
        await _press(t, '插件显示偏好');
        await _press(t, '宽度足够时使用双列');
        expect(find.text('并排查看插件'), findsNothing);
        expect(find.text('导出到剪贴板'), findsOneWidget);
      } else {
        expect(find.text('插件显示偏好'), findsNothing);
      }
      expect(node.calls, isEmpty);
      await t.pumpWidget(const SizedBox());
    });
  }
}
