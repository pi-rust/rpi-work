# 项目面板单次文本推理

[English](INFERENCE.md) · [可运行示例](../../../../examples/work-plugin-inference/README.zh-CN.md) · [类型定义](inference.d.mts)

`inference.mjs` 复用 `work.mjs` 和协议 1。示例面向临时 WorkrPi 0.1.94 引擎。在**本机项目面板**声明四个不同的动作别名，每项均设 `localOnly: true`。

| SDK 参数 | 示例别名 | 所需能力 |
| --- | --- | --- |
| `catalog` | `catalog` | `desktop.models.capabilities` |
| `stream` | `start` | `desktop.models.stream` |
| `read` | `read` | `desktop.models.read` |
| `cancel` | `cancel` | `desktop.models.cancel` |

保留已有 `limits.models` 限制。缺少能力目录的旧宿主可能拒绝安装，权限不足时应禁用生成。SDK 不回退到旧列表，不在后台运行，不自动路由、重试或直连网络。宿主负责核验授权、挂载隔离、单次确认及供应商凭据。SDK 无法替插件鉴别真实点击。

## 调用顺序

每次挂载创建一个实例。读取目录、核对和确认分别由用户操作触发。下方片段分属各自的事件处理函数。`selected` 是用户从展示列表选中的原始对象，`draft` 只包含手填的非敏感正文与数字预算。

```js
import {createInference, eligibleModels, estimateMicros} from './inference.mjs'
const api = createInference(panel, {catalog:'catalog', stream:'start', read:'read', cancel:'cancel'})

// 读取按钮
const catalog = await api.load()
const limits = {maxTotalTokens:1024, maxOutputTokens:64}
const choices = eligibleModels(catalog, limits, requireReasoning)
// 不预选。catalog.truncated 为真时提示目录已截断。

// 用户选定后，点击核对
const estimate = estimateMicros(limits, rates)
const ticket = api.prepare({...limits, model:selected, prompt:draft.prompt,
  maxCostMicros:draft.maxCostMicros, reasoning:requireReasoning, rates})
// 展示 ticket.request 全文、ticket.estimate、ticket.expiresAt，锁定编辑。

// 仅在用户点击确认时执行
const receipt = await api.confirm(ticket)
if (receipt.status === 'completed') output.textContent = receipt.text
```

* `load()` 读取当前授权目录。目录不可用或回包异常时抛出 `catalogUnavailable`。忙碌或销毁后禁止加载。重新加载使旧选择失效。`eligibleModels` 要求明确支持文本输入，上下文与输出上限已知并足够。要求推理能力仅用于筛选。
* `prepare()` 核对选择是否来自当前快照，预算、正文或费率无效时在本地抛错。重新核对使旧票据失效。展示冻结的完整请求，编辑或导航时取消。`confirm` 只接受原票据对象，单次消费票据和目录。核对有效期 30 秒。宿主在适用的钩子执行后另行确认最终正文，节点校验目录版本。
* `cancel()` 清除目录和待确认票据，并中止当前流的本地观察。`dispose()` 永久结束实例，卸载时调用。端口关闭也会中止所属作用域。单次请求本地时限 150 秒，包含宿主确认等待时间。流迟到时 `streamText` 会尽可能请求取消。请手动拒绝尚未处理的原生确认框，面板无法代为关闭或保证上游已停止。
* `completed` 仅返回最终纯文本和 `usage`，用量及 `usage.costMicros` 都可能为 `null`，请明确标为未知。`stale` 表示票据无效，`expired` 表示本地超时，`cancelled` 表示本地观察停止。`failed` 涵盖拒绝、配置变更、异常帧、撤权或传输失败。失败不返回原始错误和部分输出。再次请求前请先核对用量。回执仅保留在内存，不保证最终账单。

## 预算与单价

必填整数 `maxOutputTokens` 在 1 到 8192 之间，`maxTotalTokens` 至多 128000，`maxCostMicros` 在 0 到 1000000000 之间。零上限需明确填写。总预算须覆盖输出上限、正文 UTF-8 字节数和 256 余量。正文最多 8192 字节，控制字符只允许制表与换行，序列化参数最多 16 KiB。SDK 同时拒绝双向控制符与不成对的代理码元。钩子变换输出时仍按节点原始字节游标读取。节点原文与累计展示文本各限 64 KiB。

可为各候选模型提供一对十进制字符串 `rates = {input, output}`，表示每百万 token 的美元单价，范围 0 到 1000000，最多六位小数。设总预算为 `T`、输出上限为 `O`，`estimateMicros` 将 `max(T × input, (T − O) × input + O × output)` 向上取整至微美元。`T=1024`、`O=64`、单价 `1` 和 `2` 时为 1088 微美元。试算超出上限时禁止核对。省略费率表示本地估算未知。手填单价留在面板内，节点只接收显式费用上限并要求自身已配置价格。供应商计量、舍入和附加费用可能不同，预算检查无法撤销已产生的费用。
