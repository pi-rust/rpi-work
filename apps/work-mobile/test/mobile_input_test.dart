import 'dart:async';
import 'dart:convert';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:work_mobile/src/conversation/draft_attachment.dart';
import 'package:work_mobile/src/mobile_input.dart';

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  const channel = MethodChannel('rpi_work/mobile_input');
  final messenger =
      TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
  Matcher code(String value) =>
      throwsA(isA<PlatformException>().having((e) => e.code, 'code', value));
  Map<String, Object> batch(List<Object> files, [String text = '']) => {
    'text': text,
    'files': files,
  };
  Map<String, Object> log(String text) => {
    'name': '../example.log',
    'bytes': utf8.encode(text),
  };
  tearDown(() => messenger.setMockMethodCallHandler(channel, null));

  test(
    'subscribes before polling and consumes cold and warm shares once',
    () async {
      Object? pending = batch([], 'https://example.org');
      messenger.setMockMethodCallHandler(channel, (call) async {
        expect(call.method, 'takeShare');
        final item = pending;
        pending = null;
        return item;
      });
      final hint = MobileInput.incoming.first;
      expect((await MobileInput.takeShare())?.text, 'https://example.org');
      expect(await MobileInput.takeShare(), isNull);
      pending = batch([log('示例\n')], 'debug');
      await messenger.handlePlatformMessage(
        channel.name,
        channel.codec.encodeMethodCall(const MethodCall('incoming')),
        (_) {},
      );
      await hint;
      final item = await MobileInput.takeShare();
      expect(item?.text, 'debug');
      expect(item?.files.single.name, 'example.log');
      expect(item?.files.single.text, '示例\n');
      expect(await MobileInput.takeShare(), isNull);
    },
  );

  test(
    'rejects malformed, oversized and mixed unsafe shares atomically',
    () async {
      Object? value;
      messenger.setMockMethodCallHandler(channel, (_) async => value);
      for (final bad in [
        false,
        batch([]),
        batch(['file:///private']),
        batch(List.filled(9, log('x'))),
        batch([
          {'name': 'a', 'bytes': Uint8List(16 * 1024 * 1024 + 1)},
        ]),
      ]) {
        value = bad;
        await expectLater(MobileInput.takeShare(), code('invalid_share'));
      }
      for (final bad in [
        batch([log('ok'), log('x\u0000')]),
        batch([log('x' * 32768)], 'x'),
        batch([], '中' * 12000),
      ]) {
        value = bad;
        await expectLater(
          MobileInput.takeShare(),
          throwsA(isA<DraftAttachmentException>()),
        );
      }
    },
  );

  test('images use the existing draft decoder and four image limit', () async {
    final file = {
      'name': 'img.png',
      'bytes': base64Decode(
        'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=',
      ),
    };
    var count = 4;
    messenger.setMockMethodCallHandler(
      channel,
      (_) async => batch(List.filled(count, file)),
    );
    expect((await MobileInput.takeShare())?.files.last.mime, 'image/png');
    count++;
    await expectLater(
      MobileInput.takeShare(),
      throwsA(isA<DraftAttachmentException>()),
    );
  });

  test('exports plain text only after validation', () async {
    final calls = <MethodCall>[];
    messenger.setMockMethodCallHandler(channel, (call) async {
      calls.add(call);
      return null;
    });
    await expectLater(MobileInput.shareText('  '), code('invalid_text'));
    await expectLater(MobileInput.shareText('中' * 45000), code('invalid_text'));
    await MobileInput.shareText('a\nb');
    expect(calls.single.method, 'shareText');
    expect(calls.single.arguments, 'a\nb');
  });

  test('stop returns editable speech, cancel discards late results', () async {
    final calls = <String>[];
    var result = Completer<String>();
    messenger.setMockMethodCallHandler(channel, (call) async {
      calls.add(call.method);
      if (call.method == 'dictate') return result.future;
      return null;
    });
    final first = MobileInput.dictate();
    await expectLater(MobileInput.dictate(), code('busy'));
    await MobileInput.stopDictation();
    result.complete(' hello ');
    expect(await first, 'hello');
    result = Completer<String>();
    final second = MobileInput.dictate();
    await MobileInput.cancelDictation();
    result.complete('discard');
    expect(await second, isNull);
    await MobileInput.stopDictation();
    expect(calls, ['dictate', 'stopDictation', 'dictate', 'cancelDictation']);
  });

  test(
    'unsupported inbox is empty, voice failure releases the next attempt',
    () async {
      expect(await MobileInput.takeShare(), isNull);
      await expectLater(MobileInput.dictate(), code('unavailable'));
      await expectLater(MobileInput.shareText('test'), code('unavailable'));
      for (final error in ['denied', 'unavailable']) {
        messenger.setMockMethodCallHandler(
          channel,
          (_) async => throw PlatformException(code: error),
        );
        await expectLater(MobileInput.dictate(), code(error));
      }
      messenger.setMockMethodCallHandler(channel, (_) async => null);
      expect(await MobileInput.dictate(), isNull);
    },
  );
}
