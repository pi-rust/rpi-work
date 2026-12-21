part of 'transcript.dart';

/// A view over the existing timeline, including turn boundaries that have no tile.
class MinimalTurn {
  MinimalTurn._(this.rows, this.live) {
    for (final row in rows) {
      final message = row.message;
      if (message.isTool) {
        calls += 1 + row.previousTodoUpdates.length;
        if (message.toolStatus == 'Failed') failed = true;
        if (message.toolStatus == 'Running' ||
            message.toolStatus == 'Pending') {
          activeTool = message;
        }
        if (message.toolStatus == 'Completed' &&
            (toolKind(message.toolName) == ToolKind.edit ||
                toolKind(message.toolName) == ToolKind.write)) {
          final path = _toolField(_structuredArgs(message), const [
            'path',
            'filePath',
            'file_path',
            'file',
          ]);
          final diff = message._completeToolPatch == null
              ? null
              : message._diff?.code;
          final paths = diff?.changedFiles ?? const <String>{};
          if (paths.isEmpty && path != null) {
            files.add(path);
          } else {
            files.addAll(paths);
          }
          if (diff?.completePatch != null) {
            added += diff!.added;
            removed += diff.removed;
          } else {
            completeCounts = false;
          }
        }
        answer = null;
      } else if (!live &&
          message.role == 'assistant' &&
          message.text.trim().isNotEmpty) {
        answer = message;
      }
    }
  }

  static Iterable<MinimalTurn> split(
    List<TranscriptRow> rows, {
    required bool running,
  }) sync* {
    var first = 0;
    for (var i = 1; i < rows.length; i++) {
      if (!rows[i].message.startsTurn) continue;
      yield MinimalTurn._(rows.sublist(first, i), false);
      first = i;
    }
    if (rows.isNotEmpty) yield MinimalTurn._(rows.sublist(first), running);
  }

  final List<TranscriptRow> rows;
  final bool live;
  final files = <String>{};
  int calls = 0;
  int added = 0;
  int removed = 0;
  bool completeCounts = true;
  bool failed = false;
  ChatMessage? answer;
  ChatMessage? activeTool;

  Object get key => rows.first.message._displayIdentity;
  bool get thinking =>
      rows.last.message._hasThinking && rows.last.message.text.isEmpty;
  bool get hasProcess =>
      rows.any((row) => row.message._hasThinking || hides(row.message));
  bool hides(ChatMessage message) =>
      (message.isTool &&
          !(toolKind(message.toolName) == ToolKind.question &&
              !message.groupWithTools)) ||
      (message.role == 'assistant' &&
          !identical(message, answer) &&
          message._failure == null);

  Duration? get duration {
    final first = rows.first.message;
    if (!first.startsTurn) return null;
    final start = first._timestamp;
    final end = answer?._timestamp;
    if (start is! int || end is! int || end <= start) return null;
    return Duration(milliseconds: end - start);
  }
}
