# 本地 Agent 注册与调度

[English](AGENTS-SDK.md) · [类型声明](agents.d.mts) · [独立示例](../../../../examples/work-plugin-agent-queue/README.zh-CN.md)

直接导入 `agents.mjs`。协议 1 允许同一可信插件实例内的多个组件共享带版本的类型化注册项。宿主 API、插件清单和权限保持原样。打包时可以将模块嵌入面板。注册中心仅在内存中生效，无法跨框架、插件、节点或设备发现能力。

## 注册和组合

```js
import {createAgentQueue} from './agents.mjs'

// 所有者提供绑定、同步权限判断和界面更新回调。
function createPipeline(binding, isCurrent, allow, changed) {
  const queue = createAgentQueue({binding, isCurrent, allow, changed,
    parallel:2, budget:30, roles:{team:2, writer:{parent:'team',limit:1}, reviewer:{parent:'team',limit:1}}})
  const text = {text:'string'}
  const base = {protocol:1, version:'1.0.0', units:1, input:text}
  const trim = queue.register({...base, id:'trim', role:'writer', description:'修剪文本',
    approval:false, output:text}, x => ({text:x.text.trim()}))
  queue.register({...base, id:'count', role:'reviewer', description:'统计编码单元',
    approval:true, output:{length:'integer'}}, x => ({length:x.text.length}))
  const count = queue.lookup('count','1.0.0',text,{length:'integer'})
  const job = queue.plan(trim).pipe(count).enqueue({text:'  sample  '},{priority:5,budget:2})
  return {queue, job}
}
```

收到 `changed` 通知后读取 `job.read()`。在 `approval` 状态展示待核对的 `input`。用户明确批准后，以当前显示的从零开始的步骤号调用 `job.approve(snapshot.step)`，驳回则调用 `job.cancel()`。示例最终的 `result` 为 `{length:6}`。TypeScript 5 及以上版本将结构存入变量时请使用 `as const` 保留字面量类型。`pipe` 校验相邻步骤的结构，`supply` 按步骤号匹配输出类型。运行时再次校验所有边界。

## 归属与授权

- 所有者提供非空字符串 `node`、`project`、`session`、`plugin`、`instance`、`connection` 和 `grant`。重新挂载、重连或授权变更时使用新实例或代次。`isCurrent(binding)` 必须与权威状态核对**全部字段**。`allow(binding, agent, action)` 分别决定 `discover`、`execute`、`approve`、`takeOver` 和 `rate`。两个判断函数须同步且无副作用，只有返回布尔值 `true` 时才允许，异常时拒绝。
- 绑定和注册来自可信代码。由所有者保管队列和任务句柄，按需交给其他可信组件。`discover()` 返回冻结的描述，不包含执行函数。`lookup` 必须匹配精确版本和输入输出结构。组合只接受当前队列的有效注册项，复制描述或重用过期项会被拒绝。`unregister(handle)` 使所有关联任务失效，包括已完成任务。重新注册同名同版本会产生新身份。
- 卸载或绑定变化时立即 `close()`。队列在访问、调度和结算时也会复核权限。旧绑定会永久关闭队列，步骤失权会使关联任务失效。迟到的成功和失败都无法恢复已撤销、取消或被接管的执行。接收者已经复制的快照无法追回，卸载时还须清空界面及引用。
- 执行器获得冻结的输入、注册描述、`AbortSignal` 和 `memory.read()/write(string)`。只有成功步骤才能提交暂存文本，按任务与角色隔离，任务结束时清除。跨角色只传递显式输出。可信函数共享 JavaScript 运行环境，请勿捕获特权对象、重入队列或产生外部副作用。SDK 不提供脚本语言、通用 JSON 分发、模型选择、工具适配、持久化、系统级沙箱或跨设备续跑。

## 调度与限制

`agentLimits` 导出数值上限。每个队列支持 1–10 个角色、1–4 个并发调用，各角色并发额度为 1 到 `parallel`。子角色占用每层上级的额度，循环继承和未知上级会被拒绝。权限和记忆各自独立。`plan(first).pipe(next)` 创建不可变的有序组合，最多八个不同的 Agent ID，同一 ID 换版本也不能重复。执行器不能向本队列同步递归提交，异步闭包仍须由可信代码控制。队列可同时保留十个注册项、二十个任务。调用终态任务的 `release()` 清除输出并释放位置。

ID 和字段名以英文字母开头，后续最多 31 个英文字母、数字、下划线或连字符，禁用对象原型键。版本为精确的 `主.次.补丁`，各段 1–6 位数字且无多余前导零。描述与绑定字段各限 320 个 UTF-16 编码单元。结构为普通对象的 1–12 个必填字段，类型支持 `string`（最多 4096 个编码单元，暂存文本同限）、`integer`（安全整数）和 `boolean`。拒绝多余字段、访问器、嵌套值、不支持的控制字符和双向格式控制符。

新队列默认调度。`pause()` 暂停派发，已运行的步骤可继续结算。`resume()` 恢复当前队列。就绪步骤按整数优先级（0–100）从高到低执行，同优先级按提交顺序，跳过并发已满的组。`status()` 提供运行数、保留数、暂停和关闭状态、已用及预留额度。优先级调度不抢占，持续有高优先级任务时低优先级任务可能一直等待。取消会发出中止信号，忽略信号的执行器在实际返回前仍占用名额。

步骤成本为正整数。任务和队列预算均为 0 到 1,000,000,000 个单位。入队时按两级预算一次性预留整条链，超额抛出 `budget`，不会开始执行。派发或人工替代时只扣一次，取消和失败退还未使用的预留额度。移除任务不退还已消耗的额度。单位仅用于本地记账。

`takeOver(step)` 需要单独授权，限排队中或执行中的步骤，无法跳过审批。`supply(step, output)` 校验人工结果后继续。成功任务接受一次 `rate(0…100)`。`read().events` 提供步骤号、Agent ID、版本、角色、状态变化、当次及累计消耗，回看时不会重新执行。同步调用错误返回稳定错误码，如 `denied`、`recursive`、`expired`、`input` 和 `schema`。执行器失败会进入 `failed`，记录 `executor` 或 `output`，不传递异常正文。

## 既有契约与验证

[Agent Graph](../../../../examples/work-plugin-agent-graph/README.zh-CN.md) 自行管理工作流语言、审核和保险库检查点。[Agent Team](../../../../examples/work-plugin-agent-team/panels/component.json) 使用独立授权的模型能力。[Tool Lab](../../../../examples/work-plugin-tool-lab/panels/component.json) 遵循[会话工具契约](work.d.mts)，需要句柄、代次、结构 ID、原生审批和调用回执。本地审批不能授予这些权限。旧宿主无需新增 Agent 命令，面板挂载沿用示例清单的宿主版本范围。

在仓库根目录运行 `node --test crates/foundation/work-plugin-api/sdk/agents.test.mjs` 和 `node tests/e2e/agent-queue.cjs`。后者在离线 Chromium 中通过桌面桥接加载归档 HTML，核对本地实际输出、零网络请求和零宿主业务调用。未涉及原生安装和真实宿主授权。
