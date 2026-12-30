import 'dart:async';
import 'dart:convert';

// ignore: deprecated_member_use
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:work_mobile/src/conversation/attachment_tile.dart';
import 'package:work_mobile/src/conversation/draft_attachment.dart';
import 'package:work_mobile/src/conversation/message_images.dart';
import 'package:work_mobile/src/conversation/transcript.dart';
import 'package:work_mobile/src/image_download.dart';
import 'package:work_mobile/src/node/work_node.dart';
import 'package:work_mobile/src/raster_image.dart';

import 'content_actions_test.dart' show captureCopies, message, showContent;

const _channel = MethodChannel('rpi_work/image_download');
const _png =
    'iVBORw0KGgoAAAANSUhEUgAAAAQAAAACCAIAAADwyuo0AAAAEElEQVR4nGMwXvUOjhiQOQC0ug5ZNh9CuQAAAABJRU5ErkJggg==';
final _bytes = base64Decode(_png);

List<MethodCall> _capture(WidgetTester t, Future<String> Function() save) {
  final calls = <MethodCall>[];
  final messenger = t.binding.defaultBinaryMessenger;
  messenger.setMockMethodCallHandler(_channel, (call) async {
    calls.add(call);
    return save();
  });
  addTearDown(() => messenger.setMockMethodCallHandler(_channel, null));
  return calls;
}

final _digest = 'c' * 64;
String _reference(String name) =>
    '项目附件 · $name\n路径：/Users/demo/Library/Application Support/rpi-work/attachments/${'a' * 64}/${'b' * 64}/$_digest/$name';

void main() {
  testWidgets(
    'desktop screenshot replaces the path in a user bubble with a scoped preview',
    (t) async {
      final copies = captureCopies(t);
      final file = _reference('截图.png');
      final row = message({
        'role': 'user',
        'entryId': 'u',
        'content': [
          {'type': 'text', 'text': '检查截图'},
          {'type': 'text', 'text': '\n\n$file'},
        ],
      });
      final loads = <(String, String)>[];
      await showContent(
        t,
        ChatMessageTile(
          message: row,
          onRestoreInComposer: (_) =>
              fail('cannot restore a reference as a draft'),
          loadDesktopImage: (digest, name) async {
            loads.add((digest, name));
            return _bytes;
          },
        ),
      );
      expect(loads, [(_digest, '截图.png')]);
      expect(row.text, '检查截图\n[截图.png]');
      expect(row.matchesUserPrompt(ChatMessage.pendingPrompt('检查截图')), isFalse);
      expect(
        find.textContaining('Application Support', findRichText: true),
        findsNothing,
      );
      expect(find.byType(MessageImage), findsOneWidget);
      await t.tap(find.byTooltip('Copy message'));
      await t.pumpAndSettle();
      expect(copies, ['检查截图']);
      await t.tap(find.byType(MessageImage));
      await t.pumpAndSettle();
      expect(find.byTooltip('Download image'), findsOneWidget);
      expect(loads, hasLength(1));
      await expectLater(row.restoreDraft(), throwsFormatException);
    },
  );

  testWidgets(
    'desktop image without caption and mixed files stay compact on older nodes',
    (t) async {
      t.view.devicePixelRatio = 1;
      t.view.physicalSize = const Size(360, 780);
      addTearDown(t.view.resetDevicePixelRatio);
      addTearDown(t.view.resetPhysicalSize);
      final row = message({
        'role': 'user',
        'content': '${_reference('截图.png')}\n\n${_reference('说明.pdf')}',
      });
      await showContent(
        t,
        ChatMessageTile(
          message: row,
          loadDesktopImage: (_, _) async =>
              throw const NodeException('missing', status: 404),
        ),
      );
      expect(find.text('截图.png'), findsOneWidget);
      expect(find.text('说明.pdf'), findsOneWidget);
      expect(find.byType(SelectableText), findsNothing);
      expect(find.byTooltip('Reload image'), findsOneWidget);
      expect(t.takeException(), isNull);
    },
  );

  testWidgets(
    'late screenshot responses cannot replace another session or a redacted attachment',
    (t) async {
      final row = message({
        'role': 'user',
        'entryId': 'old',
        'content': _reference('截图.png'),
      });
      final late = Completer<Uint8List>();
      await t.pumpWidget(
        MaterialApp(
          home: Scaffold(
            body: ChatMessageTile(
              message: row,
              attachmentScope: 'old',
              loadDesktopImage: (_, _) => late.future,
            ),
          ),
        ),
      );
      expect(find.byType(CircularProgressIndicator), findsOneWidget);
      final redacted = message({
        'role': 'user',
        'entryId': 'new',
        'redacted': true,
        'content': _reference('截图.png'),
      });
      await t.pumpWidget(
        MaterialApp(
          home: Scaffold(
            body: ChatMessageTile(
              message: redacted,
              attachmentScope: 'new',
              loadDesktopImage: (_, _) async =>
                  fail('redacted content must not load'),
            ),
          ),
        ),
      );
      late.complete(_bytes);
      await t.pumpAndSettle();
      expect(find.byType(MessageImage), findsNothing);
      expect(
        find.textContaining('Application Support', findRichText: true),
        findsNothing,
      );
      expect(t.takeException(), isNull);
    },
  );

  test('desktop envelope detection preserves prose, malformed and non-user messages', () {
    final file = _reference('截图.png');
    for (final body in [
      'example: $file',
      '```\n\n$file\n```',
      '$file\ncontinuation',
      file.replaceFirst(_digest, 'invalid'),
      file.replaceFirst('截图.png', 'other.jpg'),
      file.replaceFirst('/attachments/', '/../attachments/'),
    ]) {
      expect(message({'role': 'user', 'content': body}).text, body);
    }
    expect(message({'role': 'assistant', 'content': file}).text, file);
    for (final path in [
      'rpi-attachments/$_digest/截图.png',
      'C:\\WorkrPi\\tmp\\attachments\\${'a' * 64}\\${'b' * 64}\\$_digest\\截图.png',
    ]) {
      expect(
        message({'role': 'user', 'content': '项目附件 · 截图.png\n路径：$path'}).text,
        '[截图.png]',
      );
    }
    final mixed = message({
      'role': 'user',
      'content': '查看\n\n$file\n\n附件 · note.txt\n一段说明',
    });
    expect(mixed.text, '查看\n\n附件 · note.txt\n一段说明\n[截图.png]');
    expect(desktopAttachmentPreview(file.substring(0, 100)), '项目附件 · 截图.png');
  });

  test(
    'only an exact public read in the same turn supplies the screenshot',
    () {
      final file = _reference('截图.png');
      final user = message({'role': 'user', 'content': file});
      final path = file.split('路径：').last;
      ChatMessage tool(
        String target, {
        bool failed = false,
        bool hidden = false,
      }) => message({
        'role': 'toolResult',
        'toolName': 'read',
        'toolCallId': 'read',
        'arguments': {'path': target},
        'isError': failed,
        'content': [
          {
            'type': 'image',
            'mimeType': 'image/png',
            'data': _png,
            if (hidden) 'redacted': true,
          },
        ],
      });
      expect(desktopAttachmentImages([user, tool(path)])[user]![path], _bytes);
      for (final denied in [
        tool(path, failed: true),
        tool(path, hidden: true),
        tool('/another/截图.png'),
      ]) {
        expect(desktopAttachmentImages([user, denied]), isEmpty);
      }
      expect(
        desktopAttachmentImages([
          user,
          message({'role': 'user', 'content': 'next'}),
          tool(path),
        ]),
        isEmpty,
      );
    },
  );

  test(
    'download format follows the bytes without widening attachment support',
    () {
      expect(RasterImageFormat.detect(_bytes), RasterImageFormat.png);
      final jpeg = Uint8List.fromList([0xff, 0xd8, 0xff]);
      expect(RasterImageFormat.detect(jpeg)?.extension, 'jpg');
      expect(DraftAttachment.imageMime(jpeg), 'image/jpeg');
      for (final entry in {
        'GIF87a': 'gif',
        'GIF89a': 'gif',
        'RIFF0000WEBP': 'webp',
        'BM': 'bmp',
      }.entries) {
        final data = ascii.encode(entry.key);
        expect(RasterImageFormat.detect(data)?.extension, entry.value);
        expect(DraftAttachment.imageMime(data), isNull);
      }
      expect(RasterImageFormat.detect(ascii.encode('RIFF0000WAVE')), isNull);
      expect(RasterImageFormat.detect(Uint8List(0)), isNull);
    },
  );

  testWidgets(
    'long press on an attachment saves only that image, not the message',
    (t) async {
      final calls = _capture(t, () async => 'downloads');
      await showContent(
        t,
        ChatMessageTile(
          collapseActivity: true,
          message: message({
            'role': 'user',
            'content': [
              {'type': 'text', 'text': 'caption'},
              {'type': 'image', 'mimeType': 'image/png', 'data': _png},
            ],
          }),
        ),
      );
      await t.longPress(find.byType(MessageImage));
      await t.pumpAndSettle();
      expect(find.text('Image actions'), findsOneWidget);
      expect(find.text('Copy message text'), findsNothing);
      expect(find.byType(InteractiveViewer), findsNothing);
      expect(calls, isEmpty);
      await t.tap(find.text('Download image'));
      await t.pumpAndSettle();
      expect(calls.single.method, 'save');
      expect(calls.single.arguments, {
        'bytes': _bytes,
        'mime': 'image/png',
        'extension': 'png',
      });
      expect(find.text('Image saved to Downloads/WorkrPi.'), findsOneWidget);
    },
  );

  testWidgets(
    'preview saves original bytes once while zoomed, cancellation keeps it open',
    (t) async {
      final pending = Completer<String>();
      final calls = _capture(t, () => pending.future);
      await showContent(
        t,
        MessageImage(bytes: _bytes, index: 0, multiple: false),
      );
      await t.tap(find.byType(MessageImage));
      await t.pumpAndSettle();
      await t.tap(find.byTooltip('Zoom in'));
      await t.pumpAndSettle();
      final button = find.byTooltip('Download image');
      await t.tap(button);
      await t.pump();
      await t.tap(button);
      await t.pump();
      expect(calls.single.arguments['bytes'], _bytes);
      pending.complete('cancelled');
      await t.pumpAndSettle();
      expect(find.text('Image saved.'), findsNothing);
      expect(find.textContaining('Could not save'), findsNothing);
      expect(find.byTooltip('Fit image'), findsOneWidget);
      await t.longPress(find.byType(InteractiveViewer));
      await t.pumpAndSettle();
      expect(find.text('Download image'), findsOneWidget);
      await t.tap(find.text('Download image'));
      await t.pumpAndSettle();
      expect(calls, hasLength(2));
      await t.tap(find.byTooltip('Close image'));
      await t.pumpAndSettle();
      expect(find.byType(InteractiveViewer), findsNothing);
    },
  );

  testWidgets('draft image keeps its original data, failure allows retry', (
    t,
  ) async {
    final file = await t.runAsync(
      () => DraftAttachment.fromBytes('test.jpg', _bytes),
    );
    var failed = false;
    final calls = _capture(t, () async {
      if (failed) return 'saved';
      failed = true;
      throw PlatformException(code: 'image_save_failed');
    });
    await t.pumpWidget(
      MaterialApp(
        home: Scaffold(body: AttachmentTile(file: file!, onRemove: null)),
      ),
    );
    await t.longPress(find.byType(Image));
    await t.pumpAndSettle();
    await t.tap(find.text('下载图片'));
    await t.pumpAndSettle();
    expect(find.text('图片下载失败，请重试。'), findsOneWidget);
    expect(calls.single.arguments['extension'], 'png');
    await t.pump(const Duration(seconds: 5));
    await t.tap(find.byType(Image));
    await t.pumpAndSettle();
    await t.tap(find.byTooltip('下载图片'));
    await t.pumpAndSettle();
    expect(find.text('图片已保存。'), findsOneWidget);
    expect(calls.last.arguments['bytes'], _bytes);
  });

  testWidgets('unsupported image bytes never reach the file provider', (
    t,
  ) async {
    final calls = _capture(t, () async => 'saved');
    await showContent(t, ImageDownloadButton(bytes: ascii.encode('<svg/>')));
    await t.tap(find.byTooltip('Download image'));
    await t.pumpAndSettle();
    expect(find.text('Unsupported image format.'), findsOneWidget);
    expect(calls, isEmpty);
  });
}
