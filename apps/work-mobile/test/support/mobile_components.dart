import 'package:work_mobile/src/node/work_node.dart';

Json componentItem(MobileSlot slot) => {
  'plugin': 'demo',
  'id': slot.name,
  'slot': slot.wire,
  'title': 'Test ${slot.name}',
  'sha256': 'a' * 64,
  'generation': '1' * 64,
  'operation': switch (slot) {
    MobileSlot.composerContext => 'context',
    MobileSlot.settings => 'health',
    _ => 'show',
  },
};

Json componentList() => {
  'schemaVersion': 1,
  'items': MobileSlot.values.map(componentItem).toList(),
};
