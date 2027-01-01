import 'dart:typed_data';
import 'dart:ui' as ui;

// ignore: deprecated_member_use
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:work_mobile/src/conversation/attachment_tile.dart';
import 'package:work_mobile/src/conversation/draft_attachment.dart';
import 'package:work_mobile/src/conversation/image_markup.dart';
import 'package:work_mobile/src/conversation/message_images.dart';
import 'package:work_mobile/src/work_language.dart';

final _canvas = find.byKey(const ValueKey('image-markup-canvas'));

Future<Uint8List> _png({int width = 100, int height = 100}) async {
  final recorder = ui.PictureRecorder();
  Canvas(recorder).drawColor(Colors.white, BlendMode.src);
  final picture = recorder.endRecording();
  final image = await picture.toImage(width, height);
  final data = await image.toByteData(format: ui.ImageByteFormat.png);
  image.dispose();
  picture.dispose();
  return Uint8List.sublistView(data!);
}

Future<ByteData> _pixels(Uint8List bytes, int side) async {
  expect(DraftAttachment.imageMime(bytes), 'image/png');
  final codec = await ui.instantiateImageCodec(bytes);
  final image = (await codec.getNextFrame()).image;
  expect([image.width, image.height], [side, side]);
  final data = await image.toByteData();
  image.dispose();
  codec.dispose();
  return data!;
}

// Engine image codecs complete asynchronously outside the fake test clock.
Future<void> _waitFor(WidgetTester t, Finder target) async {
  for (var i = 0; i < 100 && target.evaluate().isEmpty; i++) {
    await t.runAsync(
      () => Future<void>.delayed(const Duration(milliseconds: 5)),
    );
    await t.pump(const Duration(milliseconds: 20));
  }
  expect(target, findsOneWidget);
  await t.pumpAndSettle();
}

Future<void> _show(
  WidgetTester t,
  Widget child, {
  Future<void> Function(Uint8List)? add,
  WorkLanguage language = WorkLanguage.english,
}) async {
  t.view.devicePixelRatio = 1;
  t.view.physicalSize = const Size(360, 720);
  addTearDown(t.view.resetDevicePixelRatio);
  addTearDown(t.view.resetPhysicalSize);
  await t.pumpWidget(
    WorkLanguageScope(
      language: language,
      select: (_) async => false,
      child: MaterialApp(
        home: Scaffold(
          body: Center(
            child: add == null
                ? child
                : ImageMarkupScope(onAdd: add, child: child),
          ),
        ),
      ),
    ),
  );
}

Future<void> _tap(WidgetTester t, String label) async {
  await t.tap(find.byTooltip(label));
  await t.pumpAndSettle();
}

Future<void> _draw(WidgetTester t, Offset from, Offset to) async {
  final box = t.renderObject<RenderBox>(_canvas);
  final gesture = await t.startGesture(box.localToGlobal(from));
  await gesture.moveTo(box.localToGlobal(to));
  await gesture.up();
  await t.pumpAndSettle();
}

void main() {
  testWidgets('draft preview redacts, crops, undoes and adds a separate PNG', (
    t,
  ) async {
    final bytes = (await t.runAsync(_png))!;
    final original = Uint8List.fromList(bytes);
    final file = (await t.runAsync(
      () => DraftAttachment.fromBytes('draft.png', bytes),
    ))!;
    final copies = <Uint8List>[];
    await _show(
      t,
      AttachmentTile(file: file, onRemove: () {}),
      add: (data) async => copies.add(data),
    );
    await t.tap(find.text('draft.png'));
    await t.pumpAndSettle();
    await _tap(t, 'Zoom in');
    expect(find.byTooltip('Download image'), findsOneWidget);
    await t.tap(find.byTooltip('Edit image'));
    await _waitFor(t, _canvas);
    await _tap(t, 'Black');
    await _tap(t, 'Redact');
    await _draw(t, const Offset(40.2, 40.2), const Offset(60.8, 60.8));
    await _tap(t, 'Crop');
    await _draw(t, const Offset(80.5, 80.5), const Offset(20.5, 20.5));
    expect(t.getSize(_canvas), const Size.square(61));
    await _tap(t, 'Undo');
    expect(t.getSize(_canvas), const Size.square(100));
    await _tap(t, 'Redo');
    await t.tap(find.text('Add copy'));
    await _waitFor(t, find.text('draft.png').hitTestable());
    expect(file.bytes, orderedEquals(original));
    final data = (await t.runAsync(() => _pixels(copies.single, 61)))!;
    int pixel(int x, int y) => data.getUint32((y * 61 + x) * 4);
    expect(pixel(19, 19), 0xffffffff);
    expect(pixel(20, 20), 0x000000ff);
    expect(pixel(40, 40), 0x000000ff);
    expect(pixel(41, 41), 0xffffffff);
    expect(find.byType(InteractiveViewer), findsNothing);
  });

  testWidgets(
    'message preview paints pen, arrow, box and text and retries a rejected add',
    (t) async {
      final bytes = (await t.runAsync(_png))!;
      var calls = 0;
      Uint8List? result;
      await _show(
        t,
        MessageImage(bytes: bytes, index: 0, multiple: false),
        language: WorkLanguage.chinese,
        add: (data) async {
          if (++calls == 1) {
            throw const DraftAttachmentException('图片过多', 'Too many images');
          }
          result = data;
        },
      );
      await t.tap(find.byType(MessageImage));
      await t.pumpAndSettle();
      await t.tap(find.byTooltip('编辑图片'));
      await _waitFor(t, _canvas);
      await _tap(t, '蓝色');
      await _draw(t, const Offset(5, 10.5), const Offset(80, 10.5));
      await _tap(t, '箭头');
      await _draw(t, const Offset(5, 20.5), const Offset(80, 20.5));
      await _tap(t, '方框');
      await _draw(t, const Offset(5, 30.5), const Offset(80, 40));
      await _tap(t, '文字');
      await t.tap(_canvas);
      await t.pumpAndSettle();
      await t.enterText(find.byType(TextField), 'Note');
      await t.tap(find.text('确定'));
      await t.pumpAndSettle();
      await t.tap(find.text('添加副本'));
      await _waitFor(t, find.text('图片过多'));
      expect(result, isNull);
      await t.pump(const Duration(seconds: 5));
      await t.tap(find.text('添加副本'));
      await _waitFor(t, find.byType(MessageImage).hitTestable());
      final data = (await t.runAsync(() => _pixels(result!, 100)))!;
      for (final row in [10, 20, 30]) {
        expect(data.getUint32((row * 100 + 25) * 4), 0x1976d2ff);
      }
      expect(
        data.buffer.asUint8List(50 * 100 * 4).any((byte) => byte < 255),
        isTrue,
      );
      expect(calls, 2);
    },
  );

  testWidgets('a missing or revoked draft cannot add a copy', (t) async {
    final bytes = (await t.runAsync(_png))!;
    final image = MessageImage(bytes: bytes, index: 0, multiple: false);
    await _show(t, image);
    await t.tap(find.byType(MessageImage));
    await t.pumpAndSettle();
    expect(find.byTooltip('Edit image'), findsNothing);
    await _tap(t, 'Close image');
    await _show(t, image, add: (_) async => fail('revoked callback'));
    await t.tap(find.byType(MessageImage));
    await t.pumpAndSettle();
    await t.tap(find.byTooltip('Edit image'));
    await _waitFor(t, _canvas);
    await t.tap(_canvas);
    await t.pumpAndSettle();
    await _show(t, image, add: (_) async => fail('wrong draft'));
    await t.tap(find.text('Add copy'));
    await _waitFor(t, find.text('Draft changed. Reopen the image.'));
    await t.pump(const Duration(seconds: 5));
    await _tap(t, 'Cancel editing');
    expect(_canvas, findsNothing);
    expect(find.byTooltip('Download image'), findsOneWidget);
  });

  testWidgets(
    'attachment sheet retains scope and cancelled edits add nothing',
    (t) async {
      final bytes = (await t.runAsync(_png))!;
      final file = (await t.runAsync(
        () => DraftAttachment.fromBytes('sheet.png', bytes),
      ))!;
      final copies = <Uint8List>[];
      await _show(
        t,
        Builder(
          builder: (context) => TextButton(
            onPressed: () => showModalBottomSheet<void>(
              context: context,
              builder: (_) => AttachmentTile(file: file, onRemove: () {}),
            ),
            child: const Text('Sheet'),
          ),
        ),
        add: (data) async => copies.add(data),
      );
      await t.tap(find.text('Sheet'));
      await t.pumpAndSettle();
      await t.tap(find.text('sheet.png'));
      await t.pumpAndSettle();
      await t.tap(find.byTooltip('Edit image'));
      await _waitFor(t, _canvas);
      await t.tap(_canvas);
      await t.pumpAndSettle();
      await _tap(t, 'Cancel editing');
      expect(copies, isEmpty);
      await t.tap(find.byTooltip('Edit image'));
      await _waitFor(t, _canvas);
      await t.tap(_canvas);
      await t.pumpAndSettle();
      await t.tap(find.text('Add copy'));
      await _waitFor(t, find.text('sheet.png').hitTestable());
      expect(copies, hasLength(1));
      await _show(t, const SizedBox(), add: (_) async => fail('new draft'));
      await t.tap(find.text('sheet.png'));
      await t.pumpAndSettle();
      expect(find.byTooltip('Edit image'), findsNothing);
      expect(find.byTooltip('Download image'), findsOneWidget);
    },
  );

  testWidgets('an oversized source is rejected before editing', (t) async {
    final bytes = (await t.runAsync(() => _png(width: 8193, height: 1)))!;
    await _show(
      t,
      MessageImage(bytes: bytes, index: 0, multiple: false),
      add: (_) async => fail('oversized'),
    );
    await t.tap(find.byType(MessageImage));
    await t.pumpAndSettle();
    await t.tap(find.byTooltip('Edit image'));
    await _waitFor(t, find.textContaining('Image too large'));
    expect(_canvas, findsNothing);
    expect(find.byTooltip('Download image'), findsOneWidget);
  });
}
