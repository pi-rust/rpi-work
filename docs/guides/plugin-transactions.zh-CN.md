# 插件安装和更新中断后的恢复

[English](plugin-transactions.md)

本机节点在生命周期写锁内重新预检资源，逐项调用原生安装并回读全局目录。已匹配的资源只复用。新安装排在同版本重装和升级之前。客户端断开后，已受理的工作仍持有写锁直至回读和补偿结束。全部资源和外部依赖通过回读后，调用方才能继续注册插件。

## 自动补偿的范围

多资源批次失败时，节点逆序检查原生已确认的写入。节点仅对安装前不存在、本次随包新增、回执与当前目录的名称、类型、范围、来源、版本、路径、所有权及摘要一致的资源尝试原生移除。每次操作都重新检查原生管理能力及已保存的项目和会话引用。明确批准的独占扩展同版本重装，只有在旧快照路径、文件内容及原授权身份均可核验时才尝试用原生重装恢复。移除和恢复都须原生确认并再次回读。

已有资源、共享扩展、外部依赖、旧接口缺少完整回执的写入和结果未知的写入不会被自动移除。升级后禁止降级。原生命令按名称逐项提交，独占锁只覆盖本节点，其他进程直接修改原生目录与进程崩溃均可能留下部分安装。该机制不回滚宿主随后发生的注册失败，不重放操作，也不清理原生回执可能引用的暂存源。

## 发现和检查未完成事务

先关闭本机桌面端或无界面节点。以下命令独占同一台设备的节点数据目录，不接受远程地址、认证、市场来源或授权参数。启动时不会自动恢复。命令输出 JSON。

```sh
rpi-work plugin-transactions list
rpi-work plugin-transactions inspect ID
rpi-work plugin-transactions inspect ID FILE.tar
```

将 `ID` 换成 `receipts` 或错误 `plugin_install_receipt` 给出的完整 `install-*` 文件名。`list` 只读取本机日志。`rejected` 统计无效或不可读的条目，损坏文件应留给管理员核查。`inspect` 回读全局目录，复核原生管理能力、资源身份及已保存的项目和会话引用。提供可信的原始 TAR 后还会校验归档 SHA-256，并可只读核对不可变快照、全部资源及依赖。检查不会重新创建缺失的快照。`items[].archiveState` 显示精确匹配、缺失或不一致、快照无法核实、外部依赖或未知目标。即使显示 `exact`，结果未知的写入仍须核实。

| `review.next` | 建议操作 |
| --- | --- |
| `resolve_unknown_write` | 保留资源，请本机管理员核实原生操作及实际结果。名称或摘要相同也不足以确认丢失的回包。 |
| `review_global_resources` | 查看 `items[].current`，核对变更、共享、缺失、摘要不明或被引用的条目。操作前检查其他插件、当前权限和原始来源。禁止降级扩展。 |
| `inspect_original_tar` | 带上可信的原始 TAR 再次执行 `inspect`，核对能否补办注册。 |
| `review_registration` | 核实插件 ID、版本、归档 SHA-256 和 `registry`。仅当输出顶层包含 `registerConfirmation` 时才能尝试下方的注册操作。 |
| `review_new_install` | 所有结果均已查明且仍需安装时，通过常规安装或更新命令重新审核。 |

## 确认单项操作

```sh
rpi-work plugin-transactions register ID FILE.tar REGISTER_CONFIRMATION
rpi-work plugin-transactions archive ID ARCHIVE_CONFIRMATION
```

- `register` 使用检查原始 TAR 时得到的 `registerConfirmation`，只补办本机注册。常规安装流程在注册锁内检查策略、版本、固定版本限制和授权。命令重新检查原始 TAR、回执、管理能力、保存的引用及原生状态。注册版本或核验依据变化后确认失效。命令不会下载或执行原生写入，完成后保留回执。回包丢失时先用 `rpi-work list` 核实注册结果。
- 注册要求自行确认本机 TAR 可信，所有计划写入均已应答或复用，且身份均可核验。目标共享、归属不明、缺少证据、已有市场或开发注册、插件已停用、涉及后台工作进程或面板权限时需要另行审核。待结果明确后走原安装流程。本命令不授予权限，也不能用不同摘要替换同版本构建。
- `archive` 使用 `review.archiveConfirmation`。复核通过后仅把这份回执移到 `artifacts/plugin-transactions/reviewed/` 下的新目录。未知结果的证据会保留，资源、暂存源和注册均不变。归档不代表操作成功。目录不可用或确认失效时保留回执并重新检查。

## 回执格式和限制

包括单资源更新在内，节点在发生原生插件写入前会创建本机 `artifacts/plugin-transactions/install-*` 日志。原生回读成功后通常在宿主注册前清理日志。清理后崩溃或注册失败可能没有回执，此时先分别核实全局目录与注册状态，再重新审核。单资源失败不会触发自动补偿。

逐行 JSON 的首行包含归档 SHA-256 和写入计划。`target` 是 UTF-8 文本的 SHA-256，文本由 `Package`、`Skill` 或 `Extension`、一个空格和资源名组成。第 2 版新增管理能力和可获得的回包身份摘要。第 1 版只支持检查和归档回执。回执不含明文资源名、路径、配置或原生命令输出，不授予操作权限。

事件以从零开始的 `index` 对应计划。`pending` 和 `compensating` 记录操作意图，`acknowledged` 表示原生应答，`unchanged` 表示复用，`removed` 和 `restored` 表示已回读确认的补偿，`retained` 表示跳过补偿，`review` 表示结果需要核查。末行 `verified` 仅代表原生核验。事件缺失、尾行破损、`plugin_install_journal_incomplete` 或断线均须人工核实。读取器拒绝非法状态转换、重复字段、链接和超限回执（32 KiB、32 项操作）。目录超过 1,024 项时停止扫描。核查期间应避免其他进程修改目录。恢复命令不会重放或撤销原生写入。
