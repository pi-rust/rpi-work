part of 'transcript.dart';

// Desktop steer messages are text-only. Accept the complete trailing envelope
// only, including an exact filename and the desktop's fixed SHA-256 components.
typedef _DesktopFile = ({String name, String path, String digest, bool scoped});
typedef _DesktopFiles = ({String caption, List<_DesktopFile> files});
// These bounds match rpi-extcore's text-only prompt limits and the desktop
// picker filename policy. The first content block is reserved for the body.
const _maxEnvelopeLength = 32 * 1024;
const _maxDesktopFiles = 63;
const _maxDesktopNameBytes = 240;
final _desktopHeader = RegExp(r'(?:^|\n\n)项目附件 · ([^\r\n]+)\n路径：([^\r\n]+)$');
final _desktopDigest = RegExp(r'^[0-9a-f]{64}$');
final _desktopImage = RegExp(r'\.(png|jpe?g)$', caseSensitive: false);
final _desktopAbsolute = RegExp(r'^(?:/|[A-Za-z]:/)');
final _desktopInvalidName = RegExp(r'[\\/:<>"|?*\x00-\x1f\x7f]');

_DesktopFiles? _desktopFilesFromBody(String body) {
  if (body.length > _maxEnvelopeLength || !body.contains('项目附件 · ')) {
    return null;
  }
  // Inline notes can follow a staged file in a text-only queued prompt.
  // Preserve their contents verbatim outside the internal path envelope.
  var caption = body;
  final notes = <String>[];
  final files = <_DesktopFile>[];
  while (files.length + notes.length < _maxDesktopFiles) {
    final match = _desktopHeader.firstMatch(caption);
    if (match == null) {
      final note = caption.lastIndexOf('\n\n附件 · ');
      if (note < 0 || !caption.substring(0, note).contains('项目附件 · ')) break;
      notes.add(caption.substring(note));
      caption = caption.substring(0, note);
      continue;
    }
    final name = match[1]!;
    final path = match[2]!.replaceAll(r'\', '/');
    if (name.trim() != name ||
        name.startsWith('.') ||
        name.endsWith('.') ||
        utf8.encode(name).length > _maxDesktopNameBytes ||
        _desktopInvalidName.hasMatch(name)) {
      break;
    }
    final parts = path.split('/');
    if (parts.last != name ||
        parts.any((part) => part == '..' || part == '.')) {
      break;
    }
    final absolute = _desktopAbsolute.hasMatch(path);
    final scoped =
        absolute &&
        parts.length >= 6 &&
        parts[parts.length - 5] == 'attachments' &&
        parts
            .getRange(parts.length - 4, parts.length - 1)
            .every(_desktopDigest.hasMatch);
    final legacy =
        (parts.length == 3 || absolute && parts.length > 3) &&
        parts[parts.length - 3] == 'rpi-attachments' &&
        _desktopDigest.hasMatch(parts[parts.length - 2]);
    if (!scoped && !legacy) break;
    files.add((
      name: name,
      path: path,
      digest: parts[parts.length - 2],
      scoped: scoped,
    ));
    caption = caption.substring(0, match.start);
  }
  return files.isEmpty
      ? null
      : (
          caption: (caption + notes.reversed.join()).trimRight(),
          files: files.reversed.toList(),
        );
}

/// Native history previews may be truncated in the middle of a desktop path.
String desktopAttachmentPreview(String preview) {
  final marker = RegExp(
    r'项目附件 · [^\r\n]+?\s+路径：(?=/|[A-Za-z]:[\\/]|rpi-attachments/)',
  ).firstMatch(preview);
  return marker == null
      ? preview
      : preview.substring(0, marker.end - '路径：'.length).trimRight();
}

/// A read result may be reused only in its own turn and for the exact source.
Map<ChatMessage, Map<String, Uint8List>> desktopAttachmentImages(
  Iterable<ChatMessage> messages,
) {
  final matches = <ChatMessage, Map<String, Uint8List>>{};
  ChatMessage? prompt;
  for (final message in messages) {
    if (message.startsTurn || message.role == 'compaction') {
      prompt = message._incompleteDraft || message._desktopFiles == null
          ? null
          : message;
    } else if (prompt != null &&
        message.isTool &&
        message.toolStatus == 'Completed' &&
        message._images.length == 1 &&
        toolKind(message.toolName) == ToolKind.read) {
      final path = _singleFileTarget(message)?.replaceAll(r'\', '/');
      if (path == null ||
          !prompt._desktopFiles!.files.any((file) => file.path == path)) {
        continue;
      }
      final bytes = message._images.single.bytes;
      if (bytes != null) (matches[prompt] ??= {})[path] = bytes;
    }
  }
  return matches;
}

class _DesktopAttachment extends StatefulWidget {
  const _DesktopAttachment({
    super.key,
    required this.file,
    required this.load,
    required this.bytes,
    required this.multiple,
  });
  final _DesktopFile file;
  final Future<Uint8List> Function(String digest, String name)? load;
  final Uint8List? bytes;
  final bool multiple;

  @override
  State<_DesktopAttachment> createState() => _DesktopAttachmentState();
}

class _DesktopAttachmentState extends State<_DesktopAttachment> {
  Future<Uint8List>? _request;

  @override
  Widget build(BuildContext context) {
    final file = widget.file;
    final load = widget.load;
    final image = _desktopImage.hasMatch(file.name);
    Widget preview(Uint8List bytes) => MessageImage(
      bytes: bytes,
      index: 0,
      multiple: widget.multiple,
      label: file.name,
    );
    if (widget.bytes case final bytes? when image) return preview(bytes);
    Widget card({VoidCallback? retry, bool loading = false}) => Material(
      color: Theme.of(context).colorScheme.surfaceContainerHighest,
      borderRadius: workControlRadius,
      child: ListTile(
        dense: true,
        leading: Icon(
          image ? LucideIcons300.image : LucideIcons300.file,
          size: 18,
        ),
        title: Text(file.name, maxLines: 2, overflow: TextOverflow.ellipsis),
        trailing: loading
            ? const SizedBox.square(
                dimension: 16,
                child: CircularProgressIndicator(strokeWidth: 2),
              )
            : retry == null
            ? null
            : IconButton(
                tooltip: context.tr('重新加载图片', 'Reload image'),
                onPressed: retry,
                icon: const Icon(LucideIcons300.refreshCw, size: 16),
              ),
      ),
    );
    if (!image || !file.scoped || load == null) return card();
    return FutureBuilder<Uint8List>(
      future: _request ??= load(file.digest, file.name),
      builder: (context, snapshot) {
        if (snapshot.data case final bytes?) return preview(bytes);
        if (snapshot.hasError) {
          return card(retry: () => setState(() => _request = null));
        }
        return card(loading: true);
      },
    );
  }
}
