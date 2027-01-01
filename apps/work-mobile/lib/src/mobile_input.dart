import 'dart:async';
import 'dart:convert';

import 'package:flutter/services.dart';

import 'conversation/draft_attachment.dart';

/// Native input stays separate from the selected session. Review and merge the
/// result into the still-current draft before sending anything to a node.
abstract final class MobileInput {
  static const _channel = MethodChannel('rpi_work/mobile_input');
  // Keep these transport ceilings in sync with both native inboxes. Draft
  // validation below applies the stricter contentBlocks limits after decoding.
  static const _maxFiles = 8;
  static const _maxBytes = 16 * 1024 * 1024;
  static const _maxText = 32 * 1024;
  static const _maxName = 1024;
  static const _maxExport = 128 * 1024;
  static final _events = StreamController<void>.broadcast();
  static final _incoming = _register();
  static bool _pending = false;
  static bool _cancelled = false;

  static Stream<void> _register() {
    _channel.setMethodCallHandler((call) async {
      if (call.method != 'incoming') throw MissingPluginException();
      _events.add(null);
    });
    return _events.stream;
  }

  /// Subscribe before the initial [takeShare]. Notifications are hints and may
  /// arrive after another listener has already consumed the share.
  static Stream<void> get incoming => _incoming;

  /// Consumes one system share, or returns null when the inbox is empty.
  /// Malformed batches are rejected as a unit, including oversized log files.
  static Future<({String text, List<DraftAttachment> files})?>
  takeShare() async {
    final Object? value;
    try {
      value = await _channel.invokeMethod<Object>('takeShare');
    } on MissingPluginException {
      return null;
    }
    if (value == null) return null;
    if (value is! Map) throw PlatformException(code: 'invalid_share');
    final text = value['text'];
    final items = value['files'];
    if (text is! String ||
        text.length > _maxText ||
        text.contains('\u0000') ||
        items is! List ||
        items.length > _maxFiles ||
        (text.trim().isEmpty && items.isEmpty)) {
      throw PlatformException(code: 'invalid_share');
    }
    final files = <DraftAttachment>[];
    var remaining = _maxBytes;
    for (final item in items) {
      if (item is! Map) throw PlatformException(code: 'invalid_share');
      final name = item['name'];
      final bytes = item['bytes'];
      if (name is! String ||
          name.length > _maxName ||
          bytes is! Uint8List ||
          bytes.isEmpty ||
          bytes.length > remaining) {
        throw PlatformException(code: 'invalid_share');
      }
      remaining -= bytes.length;
      files.add(await DraftAttachment.fromBytes(name, bytes));
      DraftAttachment.validateCount(files);
    }
    DraftAttachment.promptText(text, files);
    return (text: text, files: files);
  }

  /// Presents the system share sheet. Completion only indicates presentation.
  static Future<void> shareText(String text) async {
    if (text.length > _maxExport ||
        text.trim().isEmpty ||
        utf8.encode(text).length > _maxExport ||
        text.contains('\u0000')) {
      throw PlatformException(code: 'invalid_text');
    }
    try {
      await _channel.invokeMethod<void>('shareText', text);
    } on MissingPluginException {
      throw PlatformException(code: 'unavailable');
    }
  }

  /// Starts system speech recognition on an explicit tap or long press.
  /// Returns editable text, or null on cancellation. Permission denial and
  /// service failure surface as PlatformException (denied or unavailable).
  static Future<String?> dictate() async {
    if (_pending) throw PlatformException(code: 'busy');
    _pending = true;
    _cancelled = false;
    try {
      final value = await _channel.invokeMethod<Object>('dictate');
      if (_cancelled || value == null) return null;
      if (value is! String ||
          value.length > _maxText ||
          utf8.encode(value).length > _maxText ||
          value.contains('\u0000')) {
        throw PlatformException(code: 'invalid_text');
      }
      final result = value.trim();
      return result.isEmpty ? null : result;
    } on MissingPluginException {
      throw PlatformException(code: 'unavailable');
    } on PlatformException {
      if (_cancelled) return null;
      rethrow;
    } finally {
      _pending = false;
    }
  }

  /// Ends recording on release or a second tap. Await [dictate] for the text.
  static Future<void> stopDictation() async {
    if (_pending && !_cancelled) {
      await _channel.invokeMethod<void>('stopDictation');
    }
  }

  /// Discards the pending recording, including results already in transit.
  static Future<void> cancelDictation() async {
    if (!_pending || _cancelled) return;
    _cancelled = true;
    await _channel.invokeMethod<void>('cancelDictation');
  }
}
