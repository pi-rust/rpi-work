part of 'mobile_components.dart';

// The node fingerprint is private to one live catalog, project and session.
// A new binding also invalidates links to a reinstall with identical bytes.
class _LinkScope {
  _LinkScope(String nodeId, this.project) : key = _fingerprint(nodeId);
  final (String?, String?) project;
  final String key;
  bool pinned = false;
  bool offline = false;

  static String _fingerprint(String nodeId) {
    final random = Random.secure();
    // A fresh 256-bit nonce prevents correlating node IDs across grants.
    return sha256.convert([
      ...List.generate(32, (_) => random.nextInt(256)),
      ...utf8.encode(nodeId),
    ]).toString();
  }

  // Use only fields already validated by MobileComponent.decodeList. Compare
  // the original input exactly, without URI parsing or decoding.
  String link(MobileComponent item) =>
      'workrpi://mobile/v1/$key/${item.plugin}/${item.id}/${item.sha256}';

  bool active(MobileCatalog catalog) =>
      this == catalog._links && !offline && catalog._live;

  _LinkCheck match(MobileCatalog catalog, String? raw) => _LinkCheck(
    catalog._items
        .where((item) => catalog._visible(item) && link(item) == raw)
        .firstOrNull,
  );
}

String _linkTitle(BuildContext context) =>
    context.tr('插件链接与离线目录', 'Plugin links and offline directory');

/// In-app navigation only. No OS link handler or external URL dispatch.
extension MobileLinks on MobileCatalog {
  /// Capture the live settings entry before the node details sheet closes.
  Widget? linkButton(
    BuildContext sheet,
    BuildContext workspace,
    (String?, String?) Function() project,
  ) {
    // One-shot legacy lists cannot retire a stale authorization.
    if (!_tracked || !_live || !_items.any(_visible)) return null;
    final request = _request;
    final session = _session;
    final scope = project();
    return WorkPanelAction(
      icon: Icons.link,
      label: _linkTitle(sheet),
      onPressed: () {
        if (!sheet.mounted ||
            !workspace.mounted ||
            project() != scope ||
            !_live ||
            request != _request ||
            session != _session) {
          return;
        }
        final links = _links ??= _LinkScope(_node!.nodeId, scope);
        Navigator.pop(sheet);
        Navigator.of(workspace).push<void>(
          MaterialPageRoute(
            builder: (context) => Scaffold(
              appBar: AppBar(title: Text(_linkTitle(context))),
              body: SafeArea(
                child: ListenableBuilder(
                  listenable: this,
                  builder: (context, _) {
                    if (links != _links || (!links.offline && !_live)) {
                      return Center(child: Text(_unavailable(context)));
                    }
                    return _DirectoryPage(catalog: this, links: links);
                  },
                ),
              ),
            ),
          ),
        );
      },
    );
  }
}

typedef _DirectoryEntry = ({String plugin, String id, MobileSlot slot});

class _DirectoryPage extends StatefulWidget {
  const _DirectoryPage({required this.catalog, required this.links});
  final MobileCatalog catalog;
  final _LinkScope links;

  @override
  State<_DirectoryPage> createState() => _DirectoryPageState();
}

class _DirectoryPageState extends State<_DirectoryPage> {
  // Limit exposure while disconnected, when remote revocations cannot arrive.
  static const _lifetime = Duration(minutes: 5);
  SealedDirectory? _snapshot;
  Object? _writing;
  bool _failed = false;
  Future<List<_DirectoryEntry>?>? _display;
  Timer? _expiry;

  void _forget() {
    _expiry?.cancel();
    _writing = null;
    _display = null;
    _snapshot?.dispose();
    _snapshot = null;
    widget.links.pinned = false;
  }

  @override
  void dispose() {
    _forget();
    super.dispose();
  }

  Future<void> _pin(bool value) async {
    final catalog = widget.catalog;
    if (!widget.links.active(catalog)) return;
    setState(() {
      _forget();
      _failed = false;
    });
    if (!value) return;
    final token = _writing = Object();
    final links = widget.links;
    final sealed = await SealedDirectory.seal(
      links.key,
      jsonEncode([
        for (final item in catalog._items.where(catalog._visible))
          [item.plugin, item.id, item.slot.wire],
      ]),
    );
    if (!mounted || _writing != token || !links.active(catalog)) {
      sealed?.dispose();
      return;
    }
    setState(() {
      _writing = null;
      _snapshot = sealed;
      if (sealed == null) {
        _failed = true;
        return;
      }
      links.pinned = true;
      _expiry = Timer(_lifetime, () => setState(_forget));
    });
  }

  Future<List<_DirectoryEntry>?> _open(SealedDirectory snapshot) async {
    final links = widget.links;
    final text = await snapshot.read(links.key);
    if (text == null ||
        !mounted ||
        widget.catalog._links != links ||
        !links.offline ||
        _snapshot != snapshot) {
      return null;
    }
    // Only internally encoded, authenticated triples may reach this decoder.
    try {
      return [
        for (final raw in jsonDecode(text) as List)
          (
            plugin: raw[0] as String,
            id: raw[1] as String,
            slot: MobileSlot.values.singleWhere((s) => s.wire == raw[2]),
          ),
      ];
    } catch (_) {
      return null;
    }
  }

  @override
  Widget build(BuildContext context) {
    final minutes = _lifetime.inMinutes;
    if (widget.links.offline) {
      final snapshot = _snapshot;
      if (snapshot == null) return Center(child: Text(_unavailable(context)));
      return FutureBuilder<List<_DirectoryEntry>?>(
        future: _display ??= _open(snapshot),
        builder: (context, result) {
          if (result.connectionState != ConnectionState.done) {
            return const Center(child: CircularProgressIndicator());
          }
          final data = result.data;
          if (data == null ||
              widget.catalog._links != widget.links ||
              snapshot != _snapshot) {
            return Center(child: Text(_unavailable(context)));
          }
          return ListView(
            padding: const EdgeInsets.all(16),
            children: [
              Text(
                context.tr(
                  '离线只读 · 目录可能已过期，关闭页面即清除。',
                  'Offline and read-only. This directory may be outdated. Closing the page clears it.',
                ),
              ),
              for (final entry in data)
                ListTile(
                  title: Text('${entry.plugin} / ${entry.id}'),
                  subtitle: Text(_label(context, entry.slot)),
                ),
            ],
          );
        },
      );
    }
    return ListView(
      padding: const EdgeInsets.all(16),
      children: [
        SwitchListTile(
          title: Text(
            context.tr('断网时保留只读目录', 'Keep a read-only directory if offline'),
          ),
          subtitle: Text(
            context.tr(
              '仅在本页内存中加密保留 ID 和位置，最多 $minutes 分钟。',
              'Keep only encrypted IDs and locations in memory on this page for up to $minutes minutes.',
            ),
          ),
          value: _snapshot != null,
          onChanged: _writing == null ? _pin : null,
        ),
        if (_failed)
          Text(
            context.tr(
              '无法加密目录，未保留副本。',
              'Could not encrypt the directory. Nothing was retained.',
            ),
          ),
        const Divider(),
        _OnlineLinks(catalog: widget.catalog, links: widget.links),
      ],
    );
  }
}

class _OnlineLinks extends StatefulWidget {
  const _OnlineLinks({required this.catalog, required this.links});
  final MobileCatalog catalog;
  final _LinkScope links;

  @override
  State<_OnlineLinks> createState() => _OnlineLinksState();
}

enum _LinkFeedback { copied, invalid, failed }

// Each check owns its confirmation, even if two scans match the same entry.
class _LinkCheck {
  const _LinkCheck(this.item);
  final MobileComponent? item;
}

class _OnlineLinksState extends State<_OnlineLinks> {
  bool _busy = false;
  _LinkFeedback? _feedback;
  _LinkCheck? _check;

  bool get _current =>
      mounted &&
      ModalRoute.of(context)?.isCurrent == true &&
      widget.links.active(widget.catalog);

  Iterable<MobileComponent> get _entries =>
      widget.catalog._items.where(widget.catalog._visible);

  void _begin() => setState(() {
    _busy = true;
    _feedback = null;
    _check = null;
  });

  void _accept(_LinkCheck check) {
    _check = check;
    if (check.item == null) _feedback = _LinkFeedback.invalid;
  }

  Future<void> _qr({MobileComponent? show}) async {
    if (_busy || !_current || (show != null && !_entries.contains(show))) {
      return;
    }
    _begin();
    try {
      final page = _PluginQrPage(
        catalog: widget.catalog,
        links: widget.links,
        show: show,
      );
      final result = await Navigator.of(context)
          .push<_LinkCheck>(MaterialPageRoute(builder: (_) => page));
      if (!_current || result == null) return;
      _accept(result);
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  Future<void> _clipboard({MobileComponent? copy}) async {
    if (_busy || !_current || (copy != null && !_entries.contains(copy))) {
      return;
    }
    _begin();
    try {
      if (copy != null) {
        await Clipboard.setData(ClipboardData(text: widget.links.link(copy)));
        if (_current) _feedback = _LinkFeedback.copied;
      } else {
        final raw = (await Clipboard.getData(Clipboard.kTextPlain))?.text;
        if (!_current) return;
        _accept(widget.links.match(widget.catalog, raw));
      }
    } on PlatformException {
      if (_current) _feedback = _LinkFeedback.failed;
    } on MissingPluginException {
      if (_current) _feedback = _LinkFeedback.failed;
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final check = _check;
    final target = check?.item;
    final feedback = switch (_feedback) {
      null => null,
      _LinkFeedback.copied => context.tr('链接已复制', 'Link copied'),
      _LinkFeedback.invalid => context.tr(
        '链接无效或已失效。',
        'Invalid or expired link.',
      ),
      _LinkFeedback.failed => context.tr('无法访问剪贴板。', 'Clipboard unavailable.'),
    };
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Text(
          context.tr(
            '链接含插件和条目 ID，仅当前连接和会话可用。',
            'Links contain plugin and entry IDs and work only in this connection and conversation.',
          ),
        ),
        OutlinedButton(
          onPressed: _busy ? null : _clipboard,
          child: Text(context.tr('从剪贴板检查链接', 'Check link from clipboard')),
        ),
        OutlinedButton.icon(
          icon: const Icon(Icons.qr_code_scanner),
          onPressed: _busy ? null : _qr,
          label: Text(context.tr('打开相机扫描插件码', 'Open camera to scan plugin QR')),
        ),
        if (feedback != null)
          Semantics(liveRegion: true, child: Text(feedback)),
        if (target != null) ...[
          Text('${target.plugin} / ${target.id}'),
          Text(_label(context, target.slot)),
          Text(target.sha256),
          FilledButton(
            onPressed: () {
              if (!_current || check != _check || !_entries.contains(target)) {
                return;
              }
              setState(() => _check = null);
              final links = widget.links;
              final catalog = widget.catalog;
              final open = catalog.action(context, [
                target,
              ], current: () => catalog._links == links);
              unawaited(open());
            },
            child: Text(context.tr('确认定位条目', 'Go to this entry')),
          ),
          TextButton(
            onPressed: () => setState(() => _check = null),
            child: Text(context.tr('取消', 'Cancel')),
          ),
        ] else
          for (final entry in _entries)
            ListTile(
              title: Text('${entry.plugin} / ${entry.id}'),
              subtitle: Text(_label(context, entry.slot)),
              trailing: Row(
                mainAxisSize: MainAxisSize.min,
                children: [
                  IconButton(
                    icon: const Icon(Icons.qr_code),
                    tooltip: context.tr('显示插件二维码', 'Show plugin QR code'),
                    onPressed: _busy ? null : () => _qr(show: entry),
                  ),
                  IconButton(
                    icon: const Icon(Icons.copy),
                    tooltip: context.tr('复制插件链接', 'Copy plugin link'),
                    onPressed: _busy ? null : () => _clipboard(copy: entry),
                  ),
                ],
              ),
            ),
      ],
    );
  }
}
