# 设备端 Agent 服务

[English](AGENT-SERVICES.md) · [类型](agent-services.d.mts) · [三个独立插件](../../../../examples/work-plugin-agent-services/README.zh-CN.md) · [宿主契约](CLIENT.zh-CN.md)

`agent-services.mjs` 在 `background/main.js` 中复用 `work.services.register` 和 `resolve`。按示例在构建时将模块打包进单个 QuickJS 脚本。面板只能请求本插件已授权的设备后台，拿不到服务句柄。现有插件、[进程内 Agent SDK](AGENTS-SDK.zh-CN.md)、权限和服务签名保持兼容。旧宿主缺少类型化绑定时操作失败，不回退到旧接口。

## 发布与发现

提供方在激活时注册，服务名标识能力。宿主提供真实调用者 ID 并校验版本与签名。注册函数返回注销函数，可在进程存活时撤下服务。

```js
work.on('activate', () => {
  registerAgent(work, {name:'text.words', version:'1.0.0', input:'string', output:'number'},
    text => (text.match(/\S+/gu) ?? []).length)
})
```

消费方维护事先核准的候选清单，用户点击后才解析。双方都需要 `background.run` 和 `background.connect.<对方 ID>`。提供方还需 `background.services.provide`、`background.services.bind`，消费方还需 `background.services.call`、`background.services.resolve`。发现时宿主可以唤醒获准的对端，执行 `step()` 才传入业务数据。

```js
const directory = resolveAgents(work, [
  {provider:'example.agent-clean', name:'text.clean', versions:'^1.1', input:'string', output:'string'},
  {provider:'example.agent-count', name:'text.words', versions:'^1', input:'string', output:'number'}
])
const visible = directory.search('text')
const counter = directory.lookup('example.agent-count', 'text.words')
const run = directory.plan([
  {id:'clean', name:'text.clean'},
  {id:'words', name:'text.words', from:'clean'}
], '  two   words  ', 2)
// 仅在相应的用户确认消息中调用，结束时关闭目录。
function confirmStep() { return run.step() }
function dispose() { directory.close() }
```

- 每批 1–16 个不同的提供方与服务名组合。采用宿主标识符格式，注册精确 SemVer，协商时使用不超过 128 个 ASCII 字符的 Rust SemVer 范围。`optional:true` 仅忽略已授权对端上缺失或不兼容的服务。授权失败、对端缺失或必选项不匹配时整批失败。没有全局扫描、远程目录、订阅或自动刷新。
- `search` 筛选提供方和服务名，`lookup` 精确查找，未命中返回 `null`。描述不含句柄。关闭前保留发现时的元数据快照。每次调用及交付前，宿主重新核验双方授权和注册实例。服务被替换、进程退出或撤权后，先前可见的服务可能已失效。
- 输入和输出支持同步布尔值、有限数值及最多 4096 个 UTF-16 单元的有效 Unicode 字符串。模板含 1–16 个唯一任务 ID。每步使用根输入或 `from` 指定的前序输出。多提供方需约定相同能力语义。可固定 `provider`，否则选择已分配任务最少的兼容提供方，同负载按清单顺序决定。调用预算为 1–16 的整数，执行前按每步一次检查，不涉及费用。
- 调用串行执行。`step()` 返回 `receipt`，成功才附带值。`run.receipts` 不包含输入、输出或宿主报错。结果未知或调用失败会停止并标为 `failed`。核对实际结果后再决定是否新建计划，不自动重试或重新绑定。`cancel()` 清除待执行任务并忽略迟到结果，`close()` 取消目录下所有未完成计划。已经发出的同步调用无法中断或撤回。
- `directory.review(provider,name)` 将一个字符串输入、布尔输出的绑定适配到[工作流](WORKFLOW.zh-CN.md)的 `reviewAgent` 效果。集成环境需能同时运行两个 SDK。工作流所有者负责确认当前上下文，并让用户审批具体文本和带版本的目标。只有信号仍有效且结果严格等于 `true` 才成功。Node 测试覆盖该组合，示例桌面面板不运行工作流引擎，也不接收后台句柄。

## 验证与限制

示例说明列出打包、授权与验证命令。OCP-01、SEC-01 至 SEC-04 复用宿主现有绑定和授权。DAT-01、DAT-02 将输入和回执限制在当前交互。QA-01 至 QA-04 分开验证 SDK、浏览器及 `plugin_workers` 真实进程。GOV-01、GOV-02 对应双语指南与验收命令。不涉及模型、共享记忆、持久化恢复、远程执行或后台投递。
