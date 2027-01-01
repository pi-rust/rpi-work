import 'package:flutter_test/flutter_test.dart';
import 'package:work_mobile/src/mobile_directory.dart';

void main() {
  test(
    'directory is bound to one page and never survives key destruction',
    () async {
      const data = '[["demo","item","mobile.settings.sections"]]';
      final first = (await SealedDirectory.seal('first', data))!;
      final second = (await SealedDirectory.seal('second', data))!;
      expect(await first.read('first'), data);
      expect(await first.read('second'), isNull);
      expect(await second.read('first'), isNull);
      final late = first.read('first');
      first.dispose();
      expect(await late, isNull);
      expect(await first.read('first'), isNull);
      first.dispose();
      expect(await second.read('second'), data);
      second.dispose();
    },
  );
}
