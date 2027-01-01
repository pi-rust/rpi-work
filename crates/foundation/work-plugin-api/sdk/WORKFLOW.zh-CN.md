# WorkrPi 面板离线工作流

[本机节点检查点与六项独立授权](../../../../examples/work-plugin-checkpoints/README.zh-CN.md)

[English](WORKFLOW.md) · [类型定义](workflow.d.mts) · [工作流示例](../../../../examples/work-plugin-automation/README.zh-CN.md) · [Agent Graph](../../../../examples/work-plugin-agent-graph/README.zh-CN.md)

`workflow.mjs` 是供可信插件代码使用的独立 ES 模块。可像示例一样在打包时嵌入。无新增宿主命令、存储、第三方依赖或授权。现有 `work.mjs` 客户端和 Agent Graph 保持兼容。给 Agent Graph 的**计划**加上 `trigger:'manual'` 即可复用离线任务、角色与执行器。本模块的交接消息为空，检查点、交接和历史回放仍由 Agent Graph 管理。

```js
import {createWorkflow} from './workflow.mjs'
const lifetime = new AbortController()
const runner = createWorkflow({
  trigger:'manual', parallel:2, vars:{}, executors:{clean:['trim','unique','sort']},
  roles:{editor:{executor:'clean',template:'{{input}}'}},
  tasks:[{id:'list',role:'editor',needs:[],input:'{{event.text}}'}]
}, {signal:lifetime.signal, isCurrent:()=>!lifetime.signal.aborted})
const activation = runner.start() // 由用户明确点击启动
const result = await activation.emit(1,{kind:'manual',text:'Zinc\nCopper\nZinc'})
console.log(result.nodes[0].output) // 分两行输出 Copper 和 Zinc
activation.stop()
lifetime.abort()
```

## 编辑和执行

`inspectWorkflow(jsonOrPlan)` 返回冻结的 `{plan,layers}`。按层绘图，用 `needs` 连边。通过 `onChange(state)` 或 `getSnapshot()` 展示各节点状态和输出。编辑器另存草稿。启动前会检查全部连通分量，拒绝环、缺失依赖、重复节点或边、非法引用、未知字段、危险键和访问器。视图只按纯文本展示标签和结果。非可信来源只接受 JSON 数据，禁止直接传入可执行对象或 JS 代理。

- 计划指定一个 `trigger`，`parallel` 取 1–4，`vars` 最多 16 个字符串，`executors` 和 `roles` 各最多 10 项，`tasks` 最多 20 项。每项任务必须有 `id`、`role`、`needs` 和 `input`，最多 6 个依赖。标识符以 ASCII 字母开头，后接不超过 31 个字母、数字或下划线。保留对象原型名称。计划最多 32768 个 UTF-16 代码单元，JSON 深度最多 12，每棵树最多 512 个值。变量、模板上限 2048，单步文本上限 4096。
- 输入单次展开 `{{event.kind}}`、当前事件字段如 `{{event.text}}`、`{{var.x}}`、`{{out.直接依赖名}}` 和 `{{message}}`。非字符串字段转为 JSON。角色模板支持 `{{task}}`、`{{input}}`、`{{upstream}}`（按换行合并依赖结果）和 `{{message}}`。`when:{from:'directDependency',equals:'text'}` 严格比较，跳过会传播到后继。可组合多个直接依赖的输出进行汇总。
- 流水线为 1–8 步。`trim`、`upper`、`lower`、`json`、`unique`、`sort`、`count` 处理文本，后三项先移除空行和行首尾空白。`{op:'pick',key:'x'}` 读取自有 JSON 字段，`{op:'wrap',key:'x'}` 构造对象，`{op:'replace',find:'x',with:'y'}` 做字面替换，`{op:'add',by:1}` 做安全整数加法。`repeat` 最多循环 8 轮，以上轮输出作为输入，设置 `until` 后未命中即失败。非空输出可用 `contains` 和最多 12 个字段的精确 `schema` 校验。
- 按拓扑层和声明顺序选择就绪任务。异步等待可并发，共用面板事件循环，整批一起提交。`delayMs` 和 `timeoutMs` 取 1–60000 毫秒，默认超时 60 秒，包含延迟、审批和交付。`breakpoint:true` 在派发前暂停，暂停期间尚未开始计时。把当前 `state.pause` 原始引用传给 `activation.resume(ticket,'step')` 单步运行一个节点，或传 `'continue'` 继续。旧票据不能放行新断点。
- `emit(seq,event)` 的 `seq` 必须由可信生产方生成，取严格递增的正安全整数。无效或过期事件会拒绝。单个引擎同时只运行一轮。忙时消耗序号并拒绝为 `busy`，不排队或自动重试。受理后返回终态 `completed`、`failed` 或 `cancelled`。批次失败停止本轮。`rollback:true` 在失败或取消时按提交逆序撤回内存结果。`cancel()` 仅取消本轮，触发器仍监听。`stop()` 清空结果、计时器和待审批项，旧实例失效。`dispose()` 或中止挂载信号将永久关闭引擎。

## 触发来源

| 触发类型 | 来源与字段 |
| --- | --- |
| `manual`、`timer` | 手动传入 `{kind:'manual',text}`。定时器按 `intervalMs` 自动生成 `tick`，间隔 1000–86400000 毫秒。 |
| `files`、`git` | `watchProject` 读取协议 1 当前订阅的 `projectEvent`。文件变更含 `change` 和最多 8 条相对 `paths`。Git 快照含 `head`、`branch`、`dirty`、`revision`。首次快照作为基线，HEAD 改变不能证明产生新提交。 |
| `agent.settled`、`tool.completed` | `await watchSession(activation,scope,handle)` 创建子 `PanelScope`。声明本机 `runs` → `desktop.events.subscribe` 或 `tools` → `desktop.events.tools`，以及 `release` → `desktop.events.unsubscribe`。传入当前宿主句柄。`failed` 反映宿主错误标记，工具事件还含 `name`，未知错误状态保留 `null`。 |
| `session.opened`、`session.closed`、`workspace.idle`、`network.restored` | 由可信适配器提供仅含 `kind` 的事件。 |
| `pr.status`、`test.finished`、`build.finished`、`budget.exceeded`、`data.changed`、`service.failed` | 应用侧按[类型定义](workflow.d.mts)提供 `status`、`spent` 与 `budget`、`key` 与 `value` 或 `name`。 |

```js
import {watchProject} from './workflow.mjs'
// 可信代码绑定目录，清单 limits.readRoots 仅允许 docs。
const feed = watchProject(activationForFiles, {
  directory:'docs', onEvent:fn=>panel.onEvent(fn),
  files:directory=>panel.call('docs',{directory}),
  unsubscribe:subscription=>panel.call('release',{subscription})
})
if (!await feed.ready) throw Error('subscription')
// 用户明确停止
activationForFiles.stop()
if (!await feed.closed) throw Error('release')
```

为 `desktop.events.files` 和 `desktop.events.unsubscribe` 声明本机别名。Git 单独授权 `desktop.events.git` 并绑定 `git:()=>panel.call('git',{})`，需要完整仓库可见性。仅在用户启动后订阅，保留原客户端直到迟到订阅回执得到释放。重置、溢出或当前订阅数据非法会停止触发器。会话事件核对句柄、订阅及游标。项目事件没有宿主游标，适配器在每份订阅内分配本地序号，无法识别重复投递的相同内容。重连后重新启动。不提供 Webhook 监听、互联网访问、手机审批或后台调度。

## 权限与审批

每个引擎绑定一个插件实例、节点、项目、会话、授权版本和连接代次。变化或撤权时立即中止 `signal`。`isCurrent()` 从可信挂载状态核验归属，返回假或抛错时关闭引擎。禁止向事件数据暴露启动实例。宿主仍需核验每次真实调用的能力、绑定、版本和授权，权限缺失时拒绝。

`review:true` 或**每一次**外部作用都需要可信 `approve(request,signal)` 展示确切任务、轮次、目标和正文，等待用户本次明确操作。仅布尔值 `true` 放行。仅支持 `notify`、`saveReport`、`checkTool`、`reviewAgent`、`publishRecord`，分别以 `{target,invoke(text,signal)}` 绑定一个固定的本机操作，缺少绑定时拒绝计划。示例仅绑定 `notify`，沿用桌面单行 256 字节限制。其余为接入回调。禁止把文本解释为路径、动作、脚本、端点或凭据。保留宿主独立确认，核验确实完成后再返回 `true`。

外部作用和审批逐个执行，任务结算时回调信号失效。超时、取消或撤权后不发布迟到的成功结果。已经提交的操作仍可能完成，重试前先查原回执。补偿仅撤回本地结果，无法回滚宿主动作，关闭面板后不恢复进度。

## 本机生命周期事件

[项目事件](../../../../examples/work-plugin-signals/README.zh-CN.md)演示如何用 `watchLifecycle(activation, adapter)` 接收 `session.opened`、`session.closed` 和 `workspace.idle`。每次为该订阅单独使用新面板和适配器，仅在用户点击启动后调用。`onEvent(listener)` 须同步返回清理函数。将 `observe(subscribe)` 仅绑定到本机 `desktop.observeLifecycle` 对应的动作，传入 `{subscribe}`。请求须设超时，交付不明时停用挂载。协议 1 的此类帧没有订阅 ID，请勿与关联订阅混用或替换事件流。

`ready` 在确认订阅后返回真。包括其他种类在内的序号须从 1 连续递增。匹配项按序处理，最多等待 64 条。格式错误、序号断开、丢失事件或溢出时停止。`activation.stop()` 解除监听，即使订阅成功回执迟到也会退订。连续性丢失或退订未确认时 `closed` 返回假。再次订阅请重开面板。适配器只向工作流传入 `{kind}`，不授予执行权限。
