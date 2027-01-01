# 本机节点工作流检查点

[English](README.md) · [类型化请求](../../crates/components/work-component-api/src/workflow.rs) · [面板 SDK](../../crates/foundation/work-plugin-api/sdk/work.d.mts)

使用兼容的安装器与桌面端（`>=0.1.94, <0.2.0`），在进程内本机节点打开项目。远程和本机 HTTP 连接不支持此操作，也不会切换节点。流程只处理公开整数，不提供脚本、命令、文件操作、工具、模型、自动触发或支付。节点在私有数据目录以明文保存记录。请使用合成数值，切勿将敏感内容编码进计划或标识中。

```sh
out=$(mktemp -d "${TMPDIR%/}/checkpoints.XXXXXX")
python3 examples/work-plugin-checkpoints/pack.py > "$out/checkpoints.tar"
node tests/e2e/checkpoints.cjs
```

通过插件管理导入 TAR，核对六项本机项目授权。在检查器打开 **检查点**。挂载时不发请求。

1. 点击 **读取或刷新**，再点 **填入示例**。检查各步后点 **保存新计划**，在原生对话框中确认。节点创建暂停的记录。
2. 点击 **单步** 记录 12。点 **继续** 计算 5 和 60，在复核前暂停。关闭重开面板或重启节点后，重新读取当前项目，选择原运行记录。
3. 只确认显示的 60，记录该值后暂停。再次继续得到 65。取消未结束的流程会保留中间结果，删除终态记录不可恢复。每次变更都需要宿主重新确认。回执不明、冲突或拒绝后请刷新核实，不自动重发写入。

## 调用契约

`desktop.workflow` 的各操作分别授权，须声明 `localOnly`。节点绑定项目、插件 ID 和归档摘要。更新到其他归档将隔离旧记录，移除插件后数据仍保留。请先核对并清理不再需要的终态记录。

| 操作 | 输入与结果 |
| --- | --- |
| `list` | `{}` 返回当前绑定的 `{runs}`。 |
| `create` | `{run,version,steps}` 返回回执。使用新的随机 32 位小写十六进制标识，计划版本为 1–65535。已有同一标识及内容时返回当前回执，同名异内容拒绝。 |
| `advance` | `{run,instance,revision,single}` 单步执行或继续至复核或完成。每步先保存检查点再推进。 |
| `confirm` | `{expected:{run,instance,revision},value}` 仅确认一个匹配的复核值，不授予任何外部执行权。 |
| `cancel` / `remove` | `{run,instance,revision}` 取消待处理流程或永久删除终态记录。删除返回 `{removed:true}`。 |

回执含 `plan`、节点签发的 `instance`、`revision`、`status` 和已提交的 `results`。操作复核实例和版本，同名重建会产生新实例。计划包含 1–16 步。`value` 提供 32 位有符号整数。`add`、`multiply` 和 `greater` 的 `left` 和 `right` 引用从 0 开始的前序结果。`choose` 在 `condition` 非零时选 `yes`，否则选 `no`。`review` 只在确认后复制 `source`。两个分支都需校验。前向引用、未知操作和溢出均会拒绝。

每个绑定最多 12 条记录，全节点文件最多 256 条、1 MiB，先达到哪项限制就停止写入。只读查询不创建文件。仅在获准的请求内推进，不改变已有面板工作流、定时器和作业授权。断网浏览器测试使用模拟宿主，Rust 测试验证本机节点、权限、重开、过期决定和异常数据。
