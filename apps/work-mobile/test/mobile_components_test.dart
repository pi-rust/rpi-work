import 'dart:convert';

import 'package:flutter_test/flutter_test.dart';
import 'package:work_mobile/src/node/work_node.dart';

import 'support/mobile_components.dart';

void main() {
  final items = MobileComponent.decodeList(componentList());
  final show = items.first;
  const prefix = 'workrpi-view/1\n';
  MobileView decode(List<Object?> blocks) =>
      MobileView.decode(show, '$prefix${jsonEncode(blocks)}')!;

  test('mobile components only interpret explicitly marked show replies', () {
    for (final item in items.where(
      (i) => i.operation != MobileOperation.show,
    )) {
      expect(MobileView.decode(item, '$prefix[]'), isNull);
    }
    for (final text in ['hello', '[["input","Name"]]', 'workrpi-view/2\n[]']) {
      expect(MobileView.decode(show, text), isNull);
    }
    final view = decode([
      ['stat', 'Count', '0', 0],
      ['stat', 'Count', '100', 100],
      ['stat', 'Count', '4'],
      ['list', 'List', List.filled(16, 'Text')],
      [
        'table',
        'Table',
        List.filled(6, 'A'),
        List.filled(16, List.filled(6, 'Cell')),
      ],
      ['details', 'Info', 'a\nb'],
      ['input', '😀' * 30],
      ['choice', 'Choose', List.generate(8, (i) => '$i')],
      ['toggle', 'Enable', true],
      ['confirm', 'Acknowledge'],
    ]);
    expect(view.blocks, hasLength(10));
    expect((view.blocks.first as MobileStat).percent, 0);
    expect((view.blocks[4] as MobileTable).rows, hasLength(16));
    expect(
      decode(List.filled(16, ['details', 'a', 'b'])).blocks,
      hasLength(16),
    );
    expect(MobileInput.valid('行' * 120), isTrue);
    for (final text in [
      '',
      ' ',
      'x' * 121,
      'a\nb',
      'a\tb',
      '\u202e',
      '\ud800',
    ]) {
      expect(MobileInput.valid(text), isFalse);
    }
  });

  test('mobile components reject entire unsafe or oversized native views', () {
    for (final body in [
      '',
      '{',
      '{}',
      'null',
      '[]',
      '[' * 1500 + ']' * 1500,
      jsonEncode(List.filled(17, ['details', 'a', 'b'])),
      jsonEncode([
        ['details', 'a', 'b' * 4096],
      ]),
    ]) {
      expect(
        () => MobileView.decode(show, '$prefix$body'),
        throwsFormatException,
      );
    }
    for (final block in [
      null,
      false,
      {},
      ['input'],
      ['input', 'A', 'default'],
      ['input', 'A'],
      ['toggle', 'A', true],
      ['script', 'Open', 'doSomething()'],
      [
        'confirm',
        'Title',
        {'action': 'delete'},
      ],
      ['choice', 'Pick', []],
      [
        'choice',
        'Pick',
        ['a', 'a'],
      ],
      ['choice', 'Pick', List.generate(9, (i) => '$i')],
      ['toggle', 'Flag', 1],
      ['list', 'L', []],
      ['list', 'L', List.filled(17, '1')],
      [
        'table',
        'T',
        ['a'],
        [
          ['1', '2'],
        ],
      ],
      [
        'table',
        'T',
        ['a', 'b'],
        [
          ['1'],
        ],
      ],
      ['table', 'T', List.filled(7, 'c'), []],
      [
        'table',
        'T',
        ['a'],
        List.filled(17, ['1']),
      ],
      [
        'table',
        'T',
        ['a'],
        [
          [1],
        ],
      ],
      for (final value in [101, -1, 1.0, '1', null])
        ['stat', 'Metric', 'v', value],
      for (final value in ['\u202e', 'a\u0000', '\ud800', '   ', 1, null])
        ['details', 'Details', value],
      for (final value in ['界' * 41, 'a\tb', 'a\nb']) ['confirm', value],
    ]) {
      expect(
        () => decode([
          ['input', 'A'],
          block,
        ]),
        throwsFormatException,
        reason: '$block',
      );
    }
  });

  test('mobile components require a bounded, unambiguous v1 schema', () {
    final item = componentItem(MobileSlot.composerActions);
    Json list(List<Object?> items) => {'schemaVersion': 1, 'items': items};
    expect(MobileComponent.decodeList(componentList()), hasLength(10));
    expect(MobileComponent.decodeList(list([])), isEmpty);
    expect(
      MobileComponent.decodeList(
        list(
          List.generate(64, (i) => {...item, 'id': '$i', 'title': '😀' * 30}),
        ),
      ),
      hasLength(64),
    );
    for (final invalid in [
      null,
      {},
      {...componentList(), 'schemaVersion': 1.0},
      {...componentList(), 'schemaVersion': 2},
      {...componentList(), 'extra': true},
      list([item, item]),
      list([item, null]),
      list(List.generate(65, (i) => {...item, 'id': '$i'})),
      for (final field in item.keys) list([Map.of(item)..remove(field)]),
      for (final change in [
        {'id': '.'},
        {'plugin': '..'},
        {'plugin': 'a/b'},
        {'id': 'a' * 97},
        {'id': 'é'},
        {'operation': 'context'},
        {'operation': 'send'},
        {'slot': 'desktop.foo'},
        {'generation': 'A' * 64},
        {'sha256': '0' * 63},
        {'extra': null},
        for (final title in [
          ' ',
          '\n',
          'a\tb',
          'a\u0000b',
          'a\u0080',
          'a\u202e',
          'a\u2068',
          'a\ud800',
          '界' * 41,
        ])
          {'title': title},
      ])
        list([
          {...item, ...change},
        ]),
    ]) {
      expect(() => MobileComponent.decodeList(invalid), throwsFormatException);
    }
  });
}
