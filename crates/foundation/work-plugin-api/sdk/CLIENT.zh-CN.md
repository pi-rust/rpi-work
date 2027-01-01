# 面板与设备脚本 SDK

[English](CLIENT.md) · [类型声明](work.d.mts) · [面板协议](README.md) · [后台授权](background.md) · [多页面工作空间与集合](../../../../examples/work-plugin-board/README.zh-CN.md)

将 [work.mjs](work.mjs) 与面板入口打包成一个 ES 模块。下文 `panel` 来自 `work-ready` 事件的 `event.detail`。旧版协议 1 面板可继续使用原来的 `call`、`onEvent` 和作用域。设备脚本单独打包至 `background/main.js`。这些接口不增加权限。

## 语言与主题

```js
const labels = panel.i18n({
  en: {saved:'Saved {count}'}, 'zh-CN': {saved:'已保存 {count} 项'}
})
const stop = panel.theme.subscribe(({mode, values}) => {
  const root = document.documentElement
  root.lang = labels.locale
  root.style.colorScheme = mode ?? 'normal'
  root.style.setProperty('--accent', values['--accent'] ?? '')
  document.querySelector('output').textContent = labels.tr('saved', {count:3})
})
// 卸载时调用 stop()，也可交由 scope.effect(() => stop) 清理。
```

`subscribe` 立即返回一次 `getSnapshot()` 的内容，随后跟随当前端口的 `theme` 消息更新。缺失的 `id`、`mode`、`locale` 为 `null`。只读色板只接收 `--bg`、`--card`、`--fg`、`--muted`、`--line`、`--accent`、`--red`、`--green`、`--gold` 的六位或八位十六进制颜色值。每条消息替换整个色板。面板关闭时清除订阅。

翻译先查宿主语言，再查 `panel.i18n` 第二个参数指定的回退语言（默认 `en`），最后返回键名。旧宿主可省略 `locale`。未提供的 `{name}` 原样保留。用纯文本显示结果。SDK 不读取浏览器设置，不请求远程翻译，也不查询其他插件。

## 性能统计与诊断导出

`panel.metrics()` 返回打开面板或调用 `panel.clearDiagnostics()` 后已结算的调用次数、错误次数、总耗时和峰值耗时，单位为毫秒，包含作用域调用。结果分为 `success`、`rejected`、`timeout`、`busy`、`transport`。SDK 不解析宿主错误文案。超时后操作结果仍未知。

用户主动导出时，可用 `panel.exportDiagnostics()` 在本机展示并核对报告。返回的 schema 1 JSON 只含汇总值和最近最多 64 条调用的本地序号、结果类别、取整耗时。报告不含动作名、宿主标识、参数、结果正文、异常内容、事件、网址或后台日志。SDK 不调用文件、剪贴板或网络接口。关闭面板后报告清空。分享前需另行征得用户同意。读取宿主耗时仍需独立授权 `desktop.runtime.metrics`。

## 升级项目数据

升级归档时，先核对来源并在桌面执行「导入旧版项目数据」。宿主要求用户确认且目标版本尚无数据。SDK 无法打开另一摘要的数据、回退安装包、转移授权或恢复密钥。示例需要本机项目面板独立授权 `read`（`desktop.state.get`）和 `commit`（`desktop.state.transaction`）。

```js
import {migrateState} from './work.mjs'
const receipt = await migrateState(panel, {get:'read', transaction:'commit'}, {
  keys:['entry','entries'], versionKey:'schema',
  steps:[draft => {
    if (typeof draft.entry !== 'string' || Object.hasOwn(draft,'entries')) throw Error('invalidEntry')
    draft.entries = [draft.entry]
    delete draft.entry
  }],
  verify: saved => Array.isArray(saved.entries) && saved.entries.length === 1
})
```

使用独立版本键，缺失时按版本零处理。每个步骤只修改草稿，不返回值，推进一个版本。升级时保留历史步骤并追加新步骤。迁移前后都须至少有一个数据键。SDK 按同一修订号读取指定键，跳过已完成步骤，拒绝降级，写入前检查正向和回滚事务大小。最多 31 个数据键加一个版本键，每键最多 96 个 UTF-8 字节，每个事务最多 16 KiB。使用普通 JSON，整数须在安全范围内，容器嵌套最多 64 层。转换和校验函数应无外部副作用。

转换失败不会写入。提交时一次事务原子写入版本和数据，再按回执的修订号回读。若 `verify` 抛错或返回值不为 `true`，第二次事务只在**提交后的修订号仍匹配**时恢复原值并删除新增键。`rolledBack` 表示已回读确认恢复。`missingState`、`invalidState`、`readFailed`、`invalidPlan`、`stepFailed`、`transactionLimit`、`downgrade` 和 `conflict` 均在提交前停止。遇到 `commitUnconfirmed` 或 `rollbackUnconfirmed`，先核对当前值和授权。SDK 不自动重试或强制覆盖，两个事务之间发生进程崩溃也无法自动恢复。

## 跨插件服务发现与故障反馈

```js
// 仅打包到设备脚本。
import {createServiceClient} from './work.mjs'
const peer = createServiceClient(work)
const catalog = peer.discover('example.provider')
if (catalog.ok && catalog.services.count === '1.0.0') {
  const result = peer.call('example.provider','count','1.0.0',[1,2])
  if (result.ok) consumeValidated(result.value)
  else showLocalFailure(result.code)
}
```

双方设备脚本均需 `background.run` 和互相授权 `background.connect.<对方插件ID>`，调用方还需 `background.services.call`，提供方还需 `background.services.provide`。发现操作可能启动指定提供方。调用前每次重新发现，精确匹配包含构建元数据的 SemVer 字符串，最多发送一次调用。使用结果前按业务契约校验 JSON。

分别处理 `unsupported`、`invalidRequest`、`invalidCatalog`、`discoveryFailed`、`missingService`、`versionMismatch`（含 `available`）和 `callFailed`。现有桥接协议没有稳定错误码来区分撤权、提供方异常和超时。SDK 不解析或记录原始报错。写操作失败后禁止自动重发。面板和项目脚本不能直接访问设备服务。

## 按版本和类型绑定设备服务

`work.services.resolve` 仅供 `background/main.js` 使用。两个插件都要声明 `background.run` 并逐项授权。下例的 `dashboard` 还需要 `background.connect.reports`、`background.services.call` 和 `background.services.resolve`。`reports` 需要 `background.connect.dashboard`、`background.services.provide` 和 `background.services.bind`。旧授权不会自动扩大。旧宿主拒绝未知权限，原 `discover` 和精确版本 `call` 接口保持原行为。

下例在收到消息时绑定两个服务，计算两件商品的总价。提供方只注册 `total`，因此调用方使用本地数字格式返回字符串 `6`。

```js
// reports / background/main.js
work.on('activate', () => {
  work.services.register('total', '1.4.2', ({count, price}) => count * price,
    {input: 'object', fields: {count: 'number', price: 'number'}, output: 'number'})
})
```

```js
// dashboard / background/main.js
work.on('message', () => {
  const [total, label] = work.services.resolve([
    {provider: 'reports', name: 'total', versions: '>=1.2, <2',
     signature: {input: 'object', fields: {count: 'number', price: 'number'}, output: 'number'}},
    {provider: 'reports', name: 'label', versions: '^1', optional: true,
     signature: {input: 'number', output: 'string'}}
  ])
  const value = total.call({count: 2, price: 3})
  return label === null ? String(value) : label.call(value)
})
```

每批按数组顺序解析 1 至 16 个不同的提供方和名称组合。调用会唤醒指定的已授权提供方，不会下载或安装依赖。`versions` 使用 Rust `semver::VersionReq` 语法，最长 128 字节。每个名称对应一个当前注册版本。`signature` 必须指定 `input`、`output`，可为对象入参指定最多 32 个 `fields`。字段集合和类型须与服务注册完全相符。类型见[后台声明](background.d.ts)。

必选项不匹配时整批不返回句柄，已经唤醒的进程沿用原休眠策略。只有已授权提供方缺少指定服务或其版本、类型不符时，`optional: true` 才返回 `null`。越权、停用、递归、超出四层和执行失败都会报错。每个依赖占用一次后台操作预算。每个调用进程最多保留 64 个有效绑定，重复解析同一注册会复用绑定。

调用时只传业务参数。服务注销、同名重新注册、进程回收或撤权使旧句柄失效。服务执行期间被替换时宿主拒绝迟到结果。写操作结果不明时先由用户核对，禁止自动重发。
