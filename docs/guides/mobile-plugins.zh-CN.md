# 移动端组件操作

[English](mobile-plugins.md)

节点所有者在本机安装组件时逐项审核授权。所有者在移动端点选已授权的条目后，客户端展示纯文本或受限的原生视图。邀请用户、受限共享用户以及授权已过期或已撤销的用户均不可使用。不支持移动接口的节点或客户端不会显示这些条目。能力缺失时隐藏入口，禁止回退到通用组件调用或其他节点。

## 本机安装

将下文 JSON 另存为 `mobile.json`，关闭持有该数据目录的本机节点，再用本机 CLI 逐项授权。该命令生成仅含声明的组件。文件上限 256 KiB，不接受脚本或额外字段。

```sh
rpi-work mobile-install demo 1.0.0 mobile.json --allow hello --allow info
rpi-work mobile-list
```

完成后重新启动节点并连接移动端。只显示明确允许的条目。要撤销，关闭本机节点，使用 `rpi-work mobile-remove demo SHA256`，将 `SHA256` 替换为安装或列举命令显示的当前归档摘要。更改授权须先移除再安装，拒绝远端目标和不匹配的摘要。

[十个入口的完整声明](../../examples/mobile-actions/mobile.json)可直接用于 `mobile-install`。例如 `--allow workspace.cards --allow composer.context.items` 只开放工作区卡片和输入框上下文。运行 `tests/e2e/mobile-components.py` 时传入 `rpi-work` 和 `rpi` 可执行文件路径，可在临时目录验证安装、撤销、重装和错误摘要。按[移动端测试说明](../../apps/work-mobile/README.zh-CN.md)构建真实节点夹具后，Flutter 集成测试会通过配对桥接和 TLS 直连逐一调用十个入口。

通用远程组件接口同样不能移除含移动声明的包，即使所有条目都未获授权。只有持有本机数据目录的所有者可以移除这类包。普通组件的现有管理权限保持不变。

## 打包与逐项授权

保留版本 1 的 `settings` 面板和 HTML 入口，例如 `index.html`。在 `Bundle.files` 中新增 `mobile.json`，值为**字符串**。以下是组件 `demo` 的清单解码示例。

```json
{
  "schemaVersion": 1,
  "items": [
    {"id":"hello","slot":"mobile.composer.actions","title":"Hello","operation":"show","text":"Welcome"},
    {"id":"note","slot":"mobile.composer.context.items","title":"Note","operation":"context","text":"Check the tests."},
    {"id":"info","slot":"mobile.settings.sections","title":"Info","operation":"health"}
  ]
}
```

在 `manifest.actions` 中声明对应操作。每个键须与一个条目 ID 一一对应。`localOnly` 省略或设为 `false`，移动端专用路由负责验证节点所有者身份。

```json
{
  "hello": {"capability":"node.mobile.hello"},
  "note": {"capability":"node.mobile.note"},
  "info": {"capability":"node.mobile.info"}
}
```

使用 `Bundle::new` 构建组件，使摘要覆盖清单和全部文件。摘要仅校验完整性，需另行核实发布者身份。面板禁止引用 `mobile.json`，桌面检查器包也不能包含该文件。

例如将 `InstallRequest.grants` 设为 `["node.mobile.hello","node.mobile.info"]`，仅允许使用 Hello 和 Info。Note 不会出现在目录中，也无法调用。旧权限不会自动授予新条目。移除组件即可撤权，变更授权时请重新审核清单并重装。宿主保留 `node.mobile.` 前缀，拒绝为这些能力注册外部处理器、自动授予内置组件权限或通过通用接口调用。

## 操作与限制

- `show` 默认以纯文本预览条目声明的 `text`。下文的版本标记可启用原生视图。
- `context` 仅可用于 `mobile.composer.context.items`。先预览静态 `text`，用户再次确认且会话和草稿均未变化时才可追加，禁止自动发送。
- `health` 省略 `text`，由节点返回组件当前版本和该组件已获授权的移动条目数。
- `board` 仅允许 `mobile.workspace.cards` 的 `tasks.board`，省略 `text`。需另行授权 `node.mobile.tasks.board`。见[任务看板](mobile-tasks.zh-CN.md)。

可用槽位为 `mobile.composer.actions`、`mobile.composer.context.items`、`mobile.message.actions`、`mobile.message.footer`、`mobile.session.actions`、`mobile.session.decorations`、`mobile.workspace.cards`、`mobile.notification.items`、`mobile.settings.sections` 和 `mobile.bottom.sheet`。

组件和条目 ID 由 1 至 96 个 ASCII 字母、数字、点、下划线或连字符组成，排除 `.` 和 `..`。标题和正文须包含非空白内容，按 UTF-8 分别限 120 和 4096 字节。两者均禁止双向控制字符和其他控制字符，正文允许换行符 LF 和制表符。拒绝未知字段。单个组件仍限 32 个操作，序列化后总大小不超过 2 MiB。安装后若全节点已授权移动条目将超过 64 个，宿主会拒绝此次安装。

## 原生视图与本机确认

按上面的本机安装流程使用[原生示例](../../examples/mobile-actions/native.json)。在仓库根目录执行以下命令，可按需删去任一 `--allow` 及其条目名。

```sh
rpi-work mobile-install demo.views 1.0.0 examples/mobile-actions/native.json --allow overview --allow preferences --allow notice
```

重新连接后，在手机会话列表或平板常驻侧栏打开「工作区插件」「插件设置」或「插件通知中心」，再点选条目。未授权的入口隐藏。只在点选时读取所选内容，通知中心会标记已查看的条目。统计数据和通知均来自静态声明，不代表实时任务或系统推送。

仅 `show` 可以在 `text` 开头写入 `workrpi-view/1`、一个 LF 换行和一个 JSON 数组。包含标记在内的整个 `text` 仍限 4096 个 UTF-8 字节。支持 v1 的旧客户端按纯文本显示，已有 v1 节点直接传递字符串。普通文本、其他版本、`context` 和 `health` 不会触发原生解析。标记匹配但内容无效时，客户端拒绝整张视图。

数组含 1 至 16 个区块，每个区块按下表使用固定长度数组。字符串经过解码后再次按标题规则验证，详情正文使用正文规则。禁止未知区块、附加参数、脚本回调和嵌套控件。所有文本均按字面显示。

| 区块示例 | 约束与行为 |
| --- | --- |
| `["stat","已审核","3 / 4",75]` | 可省略最后一项。提供 0 至 100 的整数时显示条形图 |
| `["list","待办",["检查文档"]]` | 1 至 16 行 |
| `["table","检查",["名称","状态"],[["界面","通过"]]]` | 1 至 6 列，1 至 16 行，每行与表头等宽 |
| `["details","说明","静态数据"]` | 点按展开或收起正文 |
| `["input","名称"]` | 单行必填，本机输入最多 120 个 Unicode 标量值 |
| `["toggle","含备注",false]` | 布尔默认值 |
| `["choice","布局",["紧凑","完整"]]` | 1 至 8 个不同选项，默认首项 |
| `["confirm","已阅读"]` | 通过宿主确认对话框在本机确认 |

同一张视图的表单和确认字段名称须唯一。点「核对内容」查看本机值。取消不会发起调用。点「仅本机确认」只会重新提交原目录条目，核对授权和完整回包。表单值不会传给节点、其他插件或草稿，也不会授予权限。请勿填写敏感信息。

确认后，只有设置页条目的值会在关闭后暂存于当前会话内存中，按插件、条目和原文隔离。其他视图的输入随视图关闭而释放。会话切换、退到后台、连接或授权变化、目录替换都会清空临时设置和通知已读标记，并使旧确认失效。无跨设备同步或离线副本。

## 所有者接口

`GET /api/v1/components/mobile` 返回 `Catalog { schemaVersion, items }`，版本号为 1。每对 `(plugin, id)` 仅出现一次。将选中条目的 `plugin`、`id`、`slot`、`title`、`sha256`、`generation`、`operation` 原样作为对象提交到 `POST /api/v1/components/mobile/invoke`。返回值包含相同的 `item` 和纯文本 `text`。请求不得携带项目、会话、消息、草稿或其他客户端内容。此路径不会执行插件脚本。

传输层每次调用 `Host::mobile_catalog` 或 `Host::mobile_invoke` 前均须核验当前节点所有者身份。`sha256` 和 `generation` 均为 64 位小写十六进制字符串。代次仅用于识别过期请求，在安装、移除、重装或重启时更新。请求过期后刷新目录，请用户重新点选。授权、连接或会话发生变化时丢弃迟到的回包。

## 目录变化通知

目录的 v1 JSON 保持兼容。支持通知的节点在读取目录时返回 `x-work-mobile-revision`，空目录也有版本。在线前台工作区一次只发送一个带 `?after=<revision>` 的目录请求。节点在安装、移除、重装或授权变化后返回新快照，等待 12 秒仍没有变化则返回 `{"unchanged":true}`。通知只传版本和已授权的条目，不含项目或会话内容。

旧节点没有该响应头，客户端仍支持手动刷新。授权过期、退到后台和断开连接会中止等待。新快照使旧菜单和确认失效。遇到错误不会重发写操作。

## 管理与协作

- [管理和发起请求](mobile-management.zh-CN.md) · [节点所有者审核](mobile-owner.zh-CN.md)
- [安装健康审计、状态订阅和取消](mobile-tasks.zh-CN.md)
- [主动同步显示偏好](mobile-sync.zh-CN.md) · [受限链接与离线目录](mobile-links.zh-CN.md)
