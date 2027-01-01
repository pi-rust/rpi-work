import 'dart:async';

// ignore: deprecated_member_use
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import 'node/work_node.dart';
import 'work_language.dart';

const _pushChannel = MethodChannel('rpi_work/remote_push');

/// The native inbox retains only the latest notification tap until consumed.
abstract final class RemotePushTaps {
  static final _events = StreamController<void>.broadcast();

  /// Subscribe before the initial [take]. A hint carries no routing data.
  static final Stream<void> incoming = _listen();

  static Stream<void> _listen() {
    _pushChannel.setMethodCallHandler((call) async {
      if (call.method != 'incoming') throw MissingPluginException();
      _events.add(null);
    });
    return _events.stream;
  }

  /// Resolve a single tap on the current login. Empty, unsupported, stale and
  /// unauthorized notifications have no target. Call again after resume.
  static Future<({String projectId, String sessionId})?> take(
    WorkNode node,
  ) async {
    final connection = node.remotePush;
    if (connection == null) return null;
    try {
      final id = await _pushChannel.invokeMethod<Object>('takeTap');
      if (id is! String) return null;
      return await connection.resolveTap(id);
    } on MissingPluginException {
      return null;
    } on PlatformException {
      return null;
    } on NodeException {
      return null;
    }
  }
}

/// Node panel entry. Opening the dialog only probes build support. The OS
/// permission prompt and device token request require an explicit button tap.
class RemotePushAction extends StatelessWidget {
  const RemotePushAction({
    super.key,
    required this.node,
    required this.projects,
    required this.authorizationLost,
  });

  final WorkNode node;
  final List<WorkProject> projects;
  final VoidCallback authorizationLost;

  @override
  Widget build(BuildContext context) {
    final connection = node.remotePush;
    return ListTile(
      leading: const Icon(Icons.notifications_outlined),
      title: Text(context.tr('后台任务推送', 'Background task notifications')),
      subtitle: connection == null
          ? Text(
              context.tr(
                '需要已授权的 App 安全连接',
                'Requires an authorized App TLS connection',
              ),
            )
          : null,
      enabled: connection != null,
      onTap: connection == null
          ? null
          : () => showDialog<void>(
              context: context,
              builder: (_) => _PushDialog(
                connection: connection,
                projects: projects,
                active: () =>
                    context.mounted &&
                    (context.widget as RemotePushAction).node == node,
                authorizationLost: authorizationLost,
              ),
            ),
    );
  }
}

class _PushDialog extends StatefulWidget {
  const _PushDialog({
    required this.connection,
    required this.projects,
    required this.active,
    required this.authorizationLost,
  });
  final RemotePushConnection connection;
  final List<WorkProject> projects;
  final bool Function() active;
  final VoidCallback authorizationLost;

  @override
  State<_PushDialog> createState() => _PushDialogState();
}

enum _Result {
  registered,
  revoked,
  denied,
  unsupported,
  forbidden,
  conflict,
  invalid,
  stale,
  unavailable,
  unconfirmed,
}

class _PushDialogState extends State<_PushDialog> {
  late final _muted = {...?widget.connection.previous?.mutedProjectIds};
  late bool _sound = widget.connection.previous?.sound ?? false;
  bool _busy = false;
  String? _provider;
  _Result? _result;

  @override
  void initState() {
    super.initState();
    _probe();
  }

  Future<void> _probe() async {
    String? provider;
    try {
      provider = await _pushChannel.invokeMethod<String>('provider');
    } on MissingPluginException {
      // An unconfigured build still supports explicit node revocation.
    } on PlatformException {
      provider = null;
    }
    if (!mounted) return;
    setState(() {
      if (provider == 'apns' || provider == 'fcm') {
        _provider = provider;
      } else {
        _result ??= _Result.unavailable;
      }
    });
  }

  bool get _active =>
      mounted && widget.active() && ModalRoute.of(context)?.isCurrent == true;

  Future<void> _apply({required bool revoke}) async {
    if (_busy || !_active) return;
    final connection = widget.connection;
    if (!connection.current) {
      setState(() => _result = _Result.stale);
      return;
    }
    final language = context.tr('zh-CN', 'en');
    setState(() {
      _busy = true;
      _result = null;
    });
    var result = _Result.unconfirmed;
    try {
      if (revoke) {
        await connection.revoke(isCurrent: () => _active);
        result = _Result.revoked;
      } else {
        final token = await _pushChannel.invokeMethod<String>('token');
        if (!_active) return;
        if (token == null) {
          result = _Result.denied;
        } else {
          await connection.register(
            provider: _provider!,
            token: token,
            preferences: RemotePushPreferences(
              language: language,
              mutedProjectIds: _muted,
              sound: _sound,
            ),
            isCurrent: () => _active,
          );
          result = _Result.registered;
        }
      }
    } on NodeException catch (error) {
      if (error.status == 401 &&
          mounted &&
          _active &&
          connection.authorizationLost) {
        Navigator.of(context).pop();
        widget.authorizationLost();
        return;
      }
      result = switch (error.status) {
        403 => _Result.forbidden,
        404 || 501 => _Result.unsupported,
        409 => _Result.conflict,
        400 || 413 => _Result.invalid,
        _ => _Result.unconfirmed,
      };
    } on FormatException {
      result = _Result.invalid;
    } on PlatformException {
      result = _Result.unavailable;
    } on MissingPluginException {
      result = _Result.unavailable;
    } finally {
      if (mounted) {
        setState(() {
          _busy = false;
          _result = connection.current && widget.active()
              ? result
              : _Result.stale;
        });
      }
    }
  }

  String _message(BuildContext context, _Result result) => switch (result) {
    _Result.registered => context.tr(
      '节点已接受注册。实际送达取决于系统和推送服务。',
      'Registered with the node. Delivery depends on the OS and push service.',
    ),
    _Result.revoked => context.tr(
      '已撤销本次登录的推送。',
      'Notifications revoked for this login.',
    ),
    _Result.denied => context.tr(
      '请在系统设置中允许通知后重试。',
      'Allow notifications in system settings and try again.',
    ),
    _Result.unsupported => context.tr(
      '节点未启用推送或版本不支持。',
      'Push is disabled or unsupported on this node.',
    ),
    _Result.forbidden => context.tr(
      '仅未受共享范围限制的所有者可以管理推送。',
      'Only unrestricted owners can manage push.',
    ),
    _Result.conflict => context.tr(
      '请先撤销其他登录的推送或退出旧登录。',
      'Revoke push or sign out of the previous login first.',
    ),
    _Result.invalid => context.tr(
      '令牌或项目列表无效，请检查免打扰范围。',
      'Invalid token or project list. Check muted projects.',
    ),
    _Result.stale => context.tr(
      '连接已变更。请重新打开设置确认操作。',
      'Connection changed. Reopen settings before making changes.',
    ),
    _Result.unavailable => context.tr(
      '此版本未配置推送或无法获取令牌。',
      'Push is not configured or the token is unavailable.',
    ),
    _Result.unconfirmed => context.tr(
      '节点未确认操作。推送可能仍然有效。',
      'No confirmation from the node. Notifications may still be active.',
    ),
  };

  @override
  Widget build(BuildContext context) {
    final previous = widget.connection.previous != null;
    final stale = !widget.connection.current || !widget.active();
    final disabled = _busy || stale || _result == _Result.stale;
    return PopScope(
      canPop: !_busy,
      child: AlertDialog(
        title: Text(context.tr('后台任务推送', 'Background task notifications')),
        scrollable: true,
        content: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Text(
              context.tr(
                '同意后将请求通知权限，向当前节点及其推送中继提供设备令牌。Apple 或 Google 会收到任务完成、失败、审批或提问的通用提示，不含对话内容。',
                'With your consent, the app requests notification access and shares a device token with this node and its relay. Apple or Google receives generic completion, failure, approval or question alerts without conversation content.',
              ),
            ),
            Text(
              context.tr(
                '每次注册替换本次登录的全部设置。换令牌或节点重启后请重新注册。',
                'Each registration replaces all settings for this login. Register again after token changes or node restarts.',
              ),
            ),
            if (_provider == 'apns')
              SwitchListTile(
                contentPadding: EdgeInsets.zero,
                title: Text(context.tr('声音', 'Sound')),
                value: _sound,
                onChanged: disabled
                    ? null
                    : (v) => setState(() {
                        _sound = v;
                        _result = null;
                      }),
              ),
            if (!stale && _provider != null && widget.projects.isNotEmpty) ...[
              Text(
                context.tr('项目免打扰', 'Mute projects'),
                style: Theme.of(context).textTheme.titleSmall,
              ),
              for (final project in widget.projects)
                CheckboxListTile(
                  contentPadding: EdgeInsets.zero,
                  title: Text(project.name),
                  value: _muted.contains(project.id),
                  onChanged: disabled
                      ? null
                      : (v) => setState(() {
                          if (v == true) {
                            _muted.add(project.id);
                          } else {
                            _muted.remove(project.id);
                          }
                          _result = null;
                        }),
                ),
            ],
          ],
        ),
        actions: [
          if (_busy) const LinearProgressIndicator(),
          if ((stale ? _Result.stale : _result) case final result?)
            Semantics(liveRegion: true, child: Text(_message(context, result))),
          TextButton(
            onPressed: _busy ? null : () => Navigator.of(context).pop(),
            child: Text(context.tr('关闭', 'Close')),
          ),
          TextButton(
            onPressed: disabled ? null : () => _apply(revoke: true),
            child: Text(context.tr('撤销推送', 'Revoke push')),
          ),
          if (_provider != null)
            FilledButton(
              onPressed: disabled ? null : () => _apply(revoke: false),
              child: Text(
                previous
                    ? context.tr('同意并重新注册', 'Agree and register again')
                    : context.tr('同意并注册', 'Agree and register'),
              ),
            ),
        ],
      ),
    );
  }
}
