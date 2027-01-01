# 离线连接器契约 v1

[English](CONNECTORS.md) · [类型](connectors.d.mts) · [实现](connectors.mjs) · [连接器实验室](../../../../examples/work-plugin-connector-lab/README.zh-CN.md)

这个可选 ES 模块用合成计数演示访问控制。没有代理服务、外部账户、供应商 SDK、传输、脚本执行、回调或持久化。只接受目录中的服务 ID、样本账户、预设范围和时长，以及本实例签发的回执对象。不接收正文、网址、凭据、查询语句、提示词、文档、文件或传入事件。所有处理均同步完成，样本授权不授予宿主权限。

## 每个面板实例创建一个独立目录

```js
import {createOfflineConnectors} from './connectors.mjs'
const registry = createOfflineConnectors(1)
const pair = registry.bind('github', 'A')
// 点击本地授权按钮时
const lease = pair.grant('breakdown', 30000)
// 另行点击准备按钮时
const ticket = lease.prepare('summary')
lease.receipt(ticket) // {status:'awaitingReview', synthetic:true}
// 用户明确确认预览时
lease.confirm(ticket) // {status:'previewOnly', synthetic:true, total:12}
lease.receipt(ticket) // 返回同一冻结对象，不再执行操作
pair.revoke()
registry.close() // 面板卸载、端口失效或实例替换时
```

- `connectorCatalog` 是封闭的指标目录。两个样本账户均使用固定汇总数，B 的两项计数各比 A 多一。`summary` 只允许查看 `total`，`breakdown` 允许查看 `subset`，也可单独请求总数。不会提取任何真实内容、外部标识或时间戳。
- `bind` 按实例、服务和样本账户隔离。重复绑定同一组合沿用状态和额度。每次授权有效期为 30 或 300 秒，重新授权会清空待确认和已预览回执。每次访问都检查过期时间，包括确认和查询。时钟回退或失效时关闭整个实例。`disconnect()` 立即撤销访问，`reconnect()` 只恢复到 `ungranted`，不自动续期或重放。
- `prepare` 在滚动 60 秒内最多受理 3 次，每次授权最多保留 8 张回执，满额后须明确重新授权。`confirm` 可幂等确认，`receipt` 只读查询，两者均不额外计费或占用额度。必须保留原始回执对象，序号、副本和序列化结果都无效。同一实例内重新授权、撤权和重连不会重置限流，重新打开后从空状态开始。此限制仅用于本地演示。
- `state()` 给出状态、范围、到期时间、剩余额度、下次回补时间和当前组合最近 8 条本地事件码。时间为 Unix 毫秒或 `null`。审计不保存原始参数和宿主错误。撤权会清空回执，保留事件码和速率历史。调用方已经复制的计数无法收回，过期、切换范围或卸载时应清理显示内容。
- 异常通过 `Error.message` 返回 [ConnectorError](connectors.d.mts) 中的稳定错误码。未知版本和绑定均被拒绝。遇到 `staleGrant`、`invalidTicket` 或 `closed` 时丢弃失效引用。`rateLimited` 和 `historyFull` 不启动任何操作。任何回执都不表示发送、外部受理或完成。本地确认仅对模拟流程有效。

## 候选服务适配表

每行定义一个离线指标和同一总体的子集，只需两项固定计数。服务名用于标明适配对象，所有真实集成均未启用。

| 类别 | 候选服务 | ID | 总数 | 子集 |
| --- | --- | --- | --- | --- |
| 开发 | GitHub | `github` | 拉取请求 | 待评审 |
| 开发 | GitLab | `gitlab` | 合并请求 | 有冲突 |
| 开发 | Gitea | `gitea` | 工单 | 未指派 |
| 开发 | Jenkins | `jenkins` | 构建 | 不稳定 |
| 开发 | GitHub Actions | `github-actions` | 工作流运行 | 排队中 |
| 开发 | Docker | `docker` | 镜像 | 无标签 |
| 开发 | Kubernetes | `kubernetes` | Pod | 等待中 |
| 开发 | 数据库 | `database` | 表 | 缺少说明 |
| 开发 | API 调试 | `api-debug` | 测试用例 | 结构不匹配 |
| 开发 | 日志分析 | `logs` | 事件 | 警告 |
| 开发 | 远程开发环境 | `remote-dev` | 工作区 | 空闲 |
| 办公 | 飞书 | `feishu` | 审批单 | 待审批 |
| 办公 | 企业微信 | `wecom` | 通知 | 未读 |
| 办公 | 钉钉 | `dingtalk` | 任务 | 逾期 |
| 办公 | Slack | `slack` | 讨论串 | 未回复 |
| 办公 | Notion | `notion` | 页面 | 草稿 |
| 办公 | Jira | `jira` | 工单 | 受阻 |
| 办公 | Linear | `linear` | 事项 | 进行中 |
| 办公 | Trello | `trello` | 卡片 | 即将到期 |
| 办公 | 邮件 | `email` | 邮件 | 未读 |
| 办公 | 日历 | `calendar` | 会议 | 时间冲突 |
| 办公 | 企业知识库 | `knowledge` | 文章 | 待复核 |
| AI | 本地模型 | `local-model` | 模型配置 | 已禁用 |
| AI | 模型网关 | `model-gateway` | 请求 | 受限流 |
| AI | Langfuse | `langfuse` | 追踪记录 | 未评分 |
| AI | 向量数据库 | `vector-db` | 集合 | 未建索引 |
| AI | RAG | `rag` | 回答 | 缺少引用 |
| AI | OCR | `ocr` | 页面 | 置信度低 |
| AI | 语音识别 | `speech` | 片段 | 未对齐 |
| AI | 图片生成 | `image` | 任务 | 待审核 |
| AI | 多模态分析 | `multimodal` | 样本 | 缺少标注 |

## 宿主边界与兼容性

示例沿用设备级检查器标签、协议 1 和编译后 HTML 64 KiB 上限。归档没有动作授权和后台入口。沙箱端口只接收主题和语言，握手不兼容时禁用操作。可选 SDK 不修改既有宿主接口、授权、客户端或节点协议。增加样本须同步目录、类型、测试和双语适配表。未知契约版本返回 `unsupportedVersion`。

[宿主 API](README.md) 单独定义了 `desktop.network.get`，每次经原生确认后才可读取规范的公网 HTTPS 地址。网址最多 1024 字节，禁止自定义请求头、Cookie 和跳转，UTF-8 响应最多 32 KiB。仅本机项目可用的 `desktop.secrets.*` 需要声明域名、使用系统凭据库并经原生确认，`use` 绑定完整端点且只返回 HTTP 状态。实验室未申请上述权限，也没有域名或路径配置。此处不支持 OAuth2、设备登录、令牌更新、带鉴权的正文、Webhook 投递与验签、外部确认和权威回执查询。不会调用服务商、模型、数据库、远程环境或对外发送操作。
