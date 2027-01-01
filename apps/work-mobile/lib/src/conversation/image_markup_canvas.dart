part of 'image_markup.dart';

// Match chat preview input limits. Editing also needs a full-size output surface.
const _maxBytes = 20 * 1024 * 1024;
const _maxSide = 8192;
const _maxPixels = 16 * 1024 * 1024;
const _maxMarks = 200;
const _maxTextLength = 120;
const _strokeFraction = 0.009;
const _textFraction = 0.055;

class _TooLarge implements Exception {}

Future<ui.Image> _decode(Uint8List bytes) async {
  if (bytes.length > _maxBytes) throw _TooLarge();
  if (RasterImageFormat.detect(bytes) == null) throw const FormatException();
  final buffer = await ui.ImmutableBuffer.fromUint8List(bytes);
  try {
    final descriptor = await ui.ImageDescriptor.encoded(buffer);
    try {
      final w = descriptor.width, h = descriptor.height;
      if (w < 1 ||
          h < 1 ||
          w > _maxSide ||
          h > _maxSide ||
          w * h > _maxPixels) {
        throw _TooLarge();
      }
      final codec = await descriptor.instantiateCodec();
      try {
        return (await codec.getNextFrame()).image;
      } finally {
        codec.dispose();
      }
    } finally {
      descriptor.dispose();
    }
  } finally {
    buffer.dispose();
  }
}

enum _Tool {
  pen(LucideIcons300.pencil, '画笔', 'Pen'),
  arrow(LucideIcons300.arrowUpRight, '箭头', 'Arrow'),
  box(LucideIcons300.square, '方框', 'Rectangle'),
  text(LucideIcons300.type, '文字', 'Text'),
  cover(LucideIcons300.eyeOff, '实色遮盖', 'Redact'),
  crop(LucideIcons300.crop, '裁剪', 'Crop');

  const _Tool(this.icon, this.zh, this.en);
  final IconData icon;
  final String zh, en;
}

// Keep every coordinate in original image pixels, including after a crop.
class _Mark {
  _Mark(this.tool, this.color, this.start, this.shortSide, {this.text = ''})
    : end = start,
      path = Path()..moveTo(start.dx, start.dy);

  final _Tool tool;
  final Color color;
  final Offset start;
  final double shortSide;
  final String text;
  final Path path;
  Offset end;

  void move(Offset point) {
    end = point;
    if (tool == _Tool.pen) path.lineTo(point.dx, point.dy);
  }

  Rect get bounds => Rect.fromPoints(start, end);
  Rect get pixels => Rect.fromLTRB(
    bounds.left.floorToDouble(),
    bounds.top.floorToDouble(),
    bounds.right.ceilToDouble(),
    bounds.bottom.ceilToDouble(),
  );

  void paint(Canvas canvas, Rect clip) {
    final width = math.max(1.0, shortSide * _strokeFraction);
    final paint = Paint()
      ..color = color
      ..style = PaintingStyle.stroke
      ..strokeWidth = width
      ..strokeCap = StrokeCap.round
      ..strokeJoin = StrokeJoin.round;
    switch (tool) {
      case _Tool.pen:
        canvas.drawPath(path, paint);
        canvas.drawCircle(start, width / 2, paint..style = PaintingStyle.fill);
      case _Tool.arrow:
        final delta = end - start;
        final length = math.min(width * 5, delta.distance / 2);
        final head = Offset.fromDirection(delta.direction, length);
        final wing = Offset(-head.dy, head.dx) / 2;
        canvas.drawLine(start, end, paint);
        canvas.drawLine(end, end - head + wing, paint);
        canvas.drawLine(end, end - head - wing, paint);
      case _Tool.box:
        canvas.drawRect(bounds, paint);
      case _Tool.cover:
        // Overwrite whole pixels, even along the selection boundary.
        canvas.drawRect(
          pixels,
          Paint()
            ..color = color
            ..isAntiAlias = false,
        );
      case _Tool.text:
        final label = TextPainter(
          text: TextSpan(
            text: text,
            style: TextStyle(
              color: color,
              fontSize: shortSide * _textFraction,
              fontWeight: FontWeight.bold,
            ),
          ),
          textDirection: TextDirection.ltr,
        )..layout(maxWidth: clip.width);
        label.paint(
          canvas,
          Offset(
            math.min(start.dx, clip.right - label.width),
            math.max(clip.top, math.min(start.dy, clip.bottom - label.height)),
          ),
        );
        label.dispose();
      case _Tool.crop:
        // Only the in-progress selection is painted. Committed crops change the viewport.
        canvas.drawPath(
          Path.combine(
            PathOperation.difference,
            Path()..addRect(clip),
            Path()..addRect(pixels),
          ),
          Paint()..color = Colors.black54,
        );
        canvas.drawRect(pixels, paint..color = Colors.white);
    }
  }
}

class _MarkupPainter extends CustomPainter {
  _MarkupPainter(this.image, this.marks, this.pending);
  final ui.Image image;
  final List<_Mark> marks;
  final _Mark? pending;
  late final original = Rect.fromLTWH(
    0,
    0,
    image.width.toDouble(),
    image.height.toDouble(),
  );
  late final crop =
      marks.reversed.where((m) => m.tool == _Tool.crop).firstOrNull?.pixels ??
      original;

  @override
  void paint(Canvas canvas, Size size) {
    canvas.save();
    canvas.clipRect(Offset.zero & size);
    canvas.translate(-crop.left, -crop.top);
    canvas.drawImage(image, Offset.zero, Paint());
    var clip = original;
    for (final mark in marks) {
      if (mark.tool == _Tool.crop) {
        clip = mark.pixels;
      } else {
        mark.paint(canvas, clip);
      }
    }
    pending?.paint(canvas, crop);
    canvas.restore();
  }

  @override
  bool shouldRepaint(_MarkupPainter oldDelegate) => true;

  Future<Uint8List> encode() async {
    final recorder = ui.PictureRecorder();
    paint(Canvas(recorder), crop.size);
    final picture = recorder.endRecording();
    try {
      final copy = await picture.toImage(
        crop.width.toInt(),
        crop.height.toInt(),
      );
      try {
        final data = await copy.toByteData(format: ui.ImageByteFormat.png);
        if (data == null) throw const FormatException();
        if (data.lengthInBytes > _maxBytes) throw _TooLarge();
        return Uint8List.sublistView(data);
      } finally {
        copy.dispose();
      }
    } finally {
      picture.dispose();
    }
  }
}
