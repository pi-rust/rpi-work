import 'package:flutter_test/flutter_test.dart';
import 'package:work_mobile/src/node/work_node.dart';

import 'support/mobile_components.dart';

void main() {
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
