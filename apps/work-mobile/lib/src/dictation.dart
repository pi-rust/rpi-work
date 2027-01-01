import 'dart:async';

// ignore: deprecated_member_use
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import 'mobile_input.dart';
import 'work_language.dart';

/// Only the editor that started recognition can accept its result.
class DictationAction extends StatefulWidget {
  const DictationAction({
    super.key,
    required this.onText,
    required this.current,
  });
  final ValueChanged<String> onText;
  final bool Function() current;
  @override
  State<DictationAction> createState() => _DictationActionState();
}

class _DictationActionState extends State<DictationAction> {
  bool _recording = false;
  bool _finishing = false;
  bool _held = false;
  String? _error;
  Future<void> _start() async {
    if (_recording || !widget.current()) return;
    setState(() {
      _recording = true;
      _error = null;
    });
    try {
      final result = await MobileInput.dictate();
      if (!mounted ||
          !widget.current() ||
          ModalRoute.isCurrentOf(context) != true) {
        return;
      }
      if (result != null) widget.onText(result);
    } on PlatformException catch (e) {
      if (mounted) _error = e.code;
    } finally {
      if (mounted) {
        setState(() {
          _recording = false;
          _finishing = false;
          _held = false;
        });
      }
    }
  }

  Future<void> _stop({bool cancel = false}) async {
    if (!_recording || (_finishing && !cancel)) return;
    if (mounted) setState(() => _finishing = true);
    try {
      if (cancel) {
        await MobileInput.cancelDictation();
      } else {
        await MobileInput.stopDictation();
      }
    } on PlatformException catch (e) {
      if (mounted) setState(() => _error = e.code);
    }
  }

  @override
  void dispose() {
    if (_recording) {
      unawaited(MobileInput.cancelDictation().catchError((Object _) {}));
    }
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => GestureDetector(
    onLongPressStart: (_) {
      if (!_recording) {
        _held = true;
        _start();
      }
    },
    onLongPressEnd: (_) {
      if (_held) _stop();
    },
    onLongPressCancel: () {
      if (_held) _stop(cancel: true);
    },
    child: ListTile(
      leading: Icon(_recording ? Icons.stop_circle_outlined : Icons.mic_none),
      title: Text(
        _finishing
            ? context.tr('正在识别…', 'Transcribing…')
            : _recording
            ? context.tr('结束录音', 'Finish recording')
            : context.tr('语音输入', 'Dictate'),
      ),
      subtitle: Text(switch (_error) {
        'denied' => context.tr(
          '请允许麦克风和语音识别权限。',
          'Allow microphone and speech access.',
        ),
        null => context.tr(
          '点按或长按使用系统听写，结果仅填入草稿。',
          'Tap or hold for system dictation. Text goes to your draft.',
        ),
        _ => context.tr(
          '系统听写不可用，请重试。',
          'System dictation unavailable. Try again.',
        ),
      }),
      trailing: _recording
          ? IconButton(
              tooltip: context.tr('取消听写', 'Cancel dictation'),
              onPressed: () => _stop(cancel: true),
              icon: const Icon(Icons.close),
            )
          : null,
      onTap: _finishing
          ? null
          : _recording
          ? _stop
          : _start,
    ),
  );
}
