# 桌面后台插件

桌面端为每个运行中的插件启动独立的 QuickJS 子进程。它只接收本归档的 `background/main.js` 和宿主转发的 JSON，不提供 Node.js、DOM、网络、文件系统、动态模块加载器、原生工具或会话句柄。它没有默认项目。面板关闭时，已授权的设备级脚本可以继续运行。退出桌面会结束这些进程。

## 声明与授权

在 `plugin.json` 的 schema 2 清单中加入以下字段。纯后台插件可以省略 `contributions`。脚本必须是 不超过 256 KiB的非空 UTF-8 单文件，外部模块需提前打包。

```json
{
  "background": {
    "activation": "onDemand",
    "permissions": ["background.run", "background.services.provide", "background.connect.example.monitor"]
  }
}
```

`background.run` 必填。安装和更新都要核对完整清单，CLI 每项使用一个 `--grant-background`，面板能力仍用 `--grant-panel`。旧授权不会授予脚本权限。开发目录的无授权自动重载不接受后台脚本。启用前重新读取 TAR，验证摘要、清单及当前授权。停用、撤权、卸载或注册表变化会使之前的调用与事件失效。撤权时直接终止，不再执行插件清理回调。

`startup` 随桌面启动，在异常退出后以 2 到 64 秒退避重试。`onDemand` 由面板请求、服务发现或调用激活，没有定时器且空闲 60 秒后回收。显式停止会保持到重新启动脚本或退出桌面。注册表代次变化会重建后台环境，不应依赖内存跨代保存。

## 脚本接口

查看 [后台类型声明](background.d.ts) 和 [两个可构建的示例](../../../../examples/work-plugin-workers/README.md)。回调必须同步返回可序列化的 JSON。服务提供者应验证业务输入。未处理的异常会结束当前进程。

| API | 行为 |
|---|---|
| `work.on('activate', fn)` | 脚本加载后调用一次 |
| `work.on('deactivate', fn)`、`work.on('dispose', fn)` | 有序停止、重载或空闲回收时依次调用。可注销、取消订阅和写日志 |
| `work.on('message', fn)` | 处理本插件面板传入的 JSON，返回 JSON |
| `work.log(text)` | 单条最多 1024 字节，保留最近 64 条。避免写入敏感数据 |
| `work.after(ms, fn)`、`work.cancel(id)` | 一次性计时器，100 毫秒至 24 小时，最多 64 个，不跨重启 |
| `work.services.register(name, version, fn)` | 使用 `background.services.provide`，返回注销函数。回调收到输入和真实调用者 ID |
| `work.services.discover(provider)` | 使用 `background.services.call`，返回服务名到版本的映射 |
| `work.services.call(provider, name, version, input)` | 使用 `background.services.call`，精确匹配 SemVer 字符串。拒绝循环和超过四层的调用 |
| `work.events.subscribe(provider, name, fn)` | 使用 `background.events.subscribe`，返回退订函数。回调收到事件和发布者 ID |
| `work.events.publish(name, input)` | 使用 `background.events.publish`，返回排入队列的数量。仅向活动订阅者投递，不保证持久交付 |

注册服务时可传第四个参数，例如 `{input:'object',fields:{a:'number',b:'number'},output:'number'}`。宿主在分发前验证参数、交付前验证结果。类型可用 `json`、`null`、`number`、`boolean`、`string`、`array`、`object`，默认 `json`。`fields` 只适用于对象，要求字段集合完全一致，最多 32 项。

跨插件通信要求双方分别声明并获准 `background.connect.<对方插件ID>`，还要分别获准对应操作。服务和事件名按插件 ID 格式验证，每个后台最多 32 个服务和 32 个订阅。宿主限制每个调用链为 3 秒、64 次后台操作或事件投递，单个 QuickJS 堆为 16 MiB，脚本向宿主发出的请求最多 32 KiB。超时后不要自动重试有副作用的请求。

## 面板调用

含后台脚本的插件可在 `panels/component.json` 声明以下 `localOnly:true` 能力。宿主从当前面板绑定目标，拒绝额外的目标参数。操作只有在本机节点连接中可用，返回时再次核验归档授权和导航。

| 能力 | 参数 | 结果 |
|---|---|---|
| `desktop.runtime.start`、`desktop.runtime.stop`、`desktop.runtime.reload` | `{}` | `null` |
| `desktop.runtime.status` | `{}` | `{running,stopped,failures,services}` |
| `desktop.runtime.logs` | `{}` | 当前后台实例的日志字符串数组 |
| `desktop.runtime.message` | `{input}` | `input` 最多 16 KiB，返回脚本处理结果 |

## 操作系统隔离

进程在读取首个脚本字节前设置以下约束，设置失败时拒绝执行。每个进程只继承 JSON 管道和空环境，QuickJS 不提供任何系统调用绑定。

| 平台 | 额外的内核约束 |
|---|---|
| macOS | 使用系统沙箱默认拒绝，允许系统信息读取和随机设备，禁止普通文件、联网和启动子进程。使用的 `sandbox_init` 已被 Apple 标记弃用，宿主会在不可用时拒绝启动脚本 |
| Linux x86-64 和 arm64 | 启用 `no_new_privs` 和 seccomp 系统调用白名单，禁止创建进程、打开文件和网络套接字 |
| Windows | Job Object 限一个进程、256 MiB 进程内存，并限制桌面、剪贴板和窗口访问。该机制本身不隔离文件系统和网络 |

这些约束适用于独立后台脚本进程。原生动态库仍具有所在进程的系统权限，运行项目测试命令也需要单独核对。

## 持久任务

面板申请 `desktop.jobs.create` 后，可请求执行固定的项目测试套件或后台脚本。运行前宿主逐次展示输入和执行范围。`worker` 任务另需该归档的 `background.run`。脚本每步返回 `{checkpoint}` 或 `{result}` 之一。宿主将检查点写入磁盘，再开始下一步。每次恢复的 `step` 从 0 开始，`attempt` 递增，`id` 保持不变。

```js
work.on('job', ({input, checkpoint}) => {
  const index = checkpoint?.index ?? 0
  const sum = checkpoint?.sum ?? 0
  if (index >= input.length) return {result: sum}
  return {checkpoint: {index: index + 1, sum: sum + input[index]}}
})
```

每个任务一次最多执行 256 步或约 180 秒。输入最多 8192 字节，单步结果和检查点最多 12 KiB。取消会在步骤间生效。固定测试套件接受 `git`、`cargo`、`npm`、`python`，恢复时会从头执行命令。程序退出后没有执行锁的运行中任务会被识别为中断，用户需确认才能继续。已有副作用与检查点写入之间可能发生中断，请为外部操作实现幂等处理。

| 独立面板授权 | 参数 | 返回值 |
|---|---|---|
| `desktop.jobs.create` | `{requestId,task}`，`requestId` 使用 `newRequestId()`，`task` 为 `{kind:'worker',input}` 或 `{kind:'suite',suite}` | `{id,requestId,status,attempt}`。同键同参数返回原回执，同键不同参数拒绝 |
| `desktop.jobs.list` | `{}` | `{jobs}`，每项为任务回执 |
| `desktop.jobs.get` | `{id}` | 回执以及 `task`、`checkpoint`、`result` |
| `desktop.jobs.cancel` | `{id}` | `{requested}`，用 `get` 核对最终状态 |
| `desktop.jobs.resume` | `{id,attempt,task}` | 仅接受最后一次尝试和原始任务定义，允许继续 `interrupted`、`failed`、`cancelled`、`timeout` 任务 |

任务与下列状态能力均需 `localOnly:true` 和本机项目面板。按项目、项目根路径、归档摘要隔离。每个范围最多保存 128 条任务记录，同时运行一个任务。达到上限时拒绝新任务，避免遗忘请求标识后重复执行。任务输入、结果和状态以 JSON 保存，不能用于保存密钥。撤权阻止后续调度与结果交付。仅有 `desktop.tasks.run` 的旧插件不会获得这些权限。

## 状态和显式检查点

`desktop.state.get` 和 `desktop.checkpoints.restore` 均接收 `{key}`，返回 `{revision,found,value}`。两个键空间独立，共享一个从 0 开始的版本号。`desktop.state.set` 和 `desktop.checkpoints.save` 均接收 `{revision,key,value}`。`desktop.state.transaction` 接收 `{revision,values,remove?}`，原子写入或删除最多 32 项。写入成功后返回新的 `{revision}`。发生并发冲突时，先读取最新值再决定如何合并。每个键空间最多 256 项，单次请求最多 16 KiB，含任务在内的状态文件最多 4 MiB。

在仓库根目录使用 `python3 tests/e2e/plugin-jobs.py <CLI路径> <桌面可执行文件> <桌面测试可执行文件>` 可在隔离配置中验证三个进程生命周期中的中断识别、检查点恢复、取消和请求去重。

## 向智能体动态提供工具

申请 `background.tools.provide` 和 `background.run` 后，脚本可在运行时注册或注销工具。使用 WorkrPi 的内置 `desktop-tools` 扩展时，智能体可调用 `plugins.tools` 获取提供者 ID，传入 `{plugin}` 查看当前工具列表。每条包含 `name`、`description`、`version`、`registration` 和 `signature`。工具说明和返回内容由插件编写，应视为不可信数据。

```js
const withdraw = work.tools.register({
  name: 'double', description: 'Double a numeric input', version: '1.0.0',
  signature: {input:'object', fields:{x:'number'}, output:'number'}
}, ({x}) => x * 2)
work.on('deactivate', withdraw)
```

`plugins.call_tool` 接受 `{plugin,name,registration,input}`。宿主核对当前可见的本机会话、动作权限、归档摘要、注册标识和参数类型，用户逐次核对完整输入，确认后才交给后台脚本。插件面板不能通过浏览器动作调用这些工具。每个插件最多注册 16 项，输入限制 8 KiB，结果限制 16 KiB。注销、重载、退出或撤权后旧注册标识失效，即使名称相同也需要重新查询。该路径只传入已核准的输入，不交付会话历史或凭据。原生扩展可继续使用其运行时提供的动态注册 ABI。

## 执行钩子

`background.hooks.observe` 允许本插件的后台脚本接收本插件面板的执行事件。另行声明 `background.hooks.intercept` 可以拒绝请求，`background.hooks.transform` 可以更改限定的输入或返回文本。用户安装时核对这三项权限。脚本不能通过钩子指定其他插件、会话、模型、命令或工具。需要参与原生智能体每轮执行的可信插件可使用[原生扩展接口](../../../../examples/work-plugin-native-hooks/README.md)。

```js
const off = work.hooks.on('agent.beforeStart', text => `${text}\n请列出验证结果。`,
  {mode:'transform', priority:10})
work.hooks.on('tool.beforeExecute', args => !args.path?.startsWith('.env'),
  {mode:'intercept', priority:20})
work.on('dispose', () => { off() })
```

注册返回注销函数。每个后台实例最多 64 个处理器，优先级从 −10000 到 10000，较小的值先执行，相同值按注册顺序执行。`observe` 只接收副本，`transform` 返回下一个处理器的输入，`intercept` 返回 `false` 时停止。处理器共享同一次后台调用的超时与资源限制。脚本失败时本次写请求会被拒绝。对于变换后的消息和工具参数，宿主重新校验，再向用户展示最终内容并执行原生审批。工具请求的幂等键按原请求计算，查回执不会再运行执行前钩子。

| 事件 | 时机与输入 |
|---|---|
| `session.created`、`session.changed` | 创建、分支、关联和恢复的动作标识，已订阅的运行状态投影 |
| `agent.beforeStart` | `desktop.sessions.send` 的文本，可变换或拒绝 |
| `model.beforeRequest`、`model.afterResponse` | `desktop.models.stream` 的提示词和 `read` 返回的非空文本片段。可以变换文本，只有执行前可拒绝。字节游标按原始流推进 |
| `tool.beforeExecute` | 面板直接工具请求的参数对象，可变换或拒绝。上下文包含动作名与面板句柄 |
| `tool.afterExecute`、`tool.result` | 先观察调用标识及错误和截断标志，再处理结果文本。仅可更改文本，最多 8192 字节 |
| `turn.beforeFinish` | `desktop.events.turns` 的回合结束事件交给面板之前，仅可观察 |
| `context.beforeCompact`、`context.afterCompact` | `desktop.events.compaction` 的主会话压缩开始和结束通知，仅包含元数据 |
| `agent.error` | 已订阅的失败运行或面板请求失败，过滤原始异常和工具参数 |

事件订阅仍需各自的 `desktop.events.*` 权限。面板挂载结束或切换会话后原订阅失效。后台钩子不接收其他会话的运行时事件，不改变原生持久会话内容。直接调用的工具结果变换只影响返回面板的投影。

## 开发和诊断

在组件清单中单独声明 `desktop.runtime.metrics`，输入为 `{}`。返回 `{calls,errors,totalUs,peakUs,recent}`。`recent` 保留最近 64 个后台回调的序号、类别、耗时和成功标志。统计按当前安装记录隔离，包含回调等待其他服务的时间。`desktop.runtime.logs` 单独授权，返回最近的 `work.log` 日志。耗时记录不采集参数、响应或异常正文。

开发时可用 [devtools.mjs](devtools.mjs) 包装面板请求。它只依赖本地 SDK，导入面板时请先把依赖打包进同一个入口。`breakpoint` 在提交之前暂停，`resume(id,false)` 取消。`history()` 提供最近 128 条动作和事件的元数据，`profile()` 汇总各动作耗时和失败次数。`detach()` 取消尚未提交的断点并移除观察者，不关掉原始面板。

```js
import {debugPanel, mockHost} from './devtools.mjs'
const host = mockHost({read:{capability:'desktop.state.get',localOnly:true}}, {
  'desktop.state.get': async ({key}) => ({found:true, revision:1, value:key})
}, {grants:['desktop.state.get']})
const debug = debugPanel(host.panel)
debug.breakpoint('read')
const pending = debug.call('read', {key:'notes'})
debug.resume(debug.paused()[0].id)
await pending
console.table(debug.profile())
debug.detach()
host.close()
```

模拟宿主使用正式版 `createClient` 和 `scope()` 处理消息。未列出的授权默认拒绝。`local:false` 可验证远程拒绝，`revoke(capability)` 和 `navigate()` 可中断未完成的模拟请求，`emit(event)` 注入主题及状态事件。模拟路由只在本地运行，不连接桌面服务。实际原生权限、系统沙箱和导航失效需另行运行集成测试。
