# 试用桌面离线插件

[English](plugin-apps.md) · [桌面指南](desktop-user-guide.zh-CN.md) · [SDK 开发](../../crates/foundation/work-plugin-api/sdk/DEVELOPMENT.zh-CN.md)

下表中的示例相互独立。使用版本兼容的本机安装器和桌面端，检查 `engines.work`，安装前核对最终归档和权限。表中示例要求 `>=0.1.94, <0.2.0`。`0.1.93` 安装器会拒绝这些包。版本范围不表示已经发布。请使用临时项目和虚构数据，分别检查入口登记、面板加载及操作授权。

| 示例 | 从哪里开始 | 范围与限制 |
| --- | --- | --- |
| [项目看板](../../examples/work-plugin-board/README.zh-CN.md) | 中央页签 → 读取或刷新 → 任务 | 读取和提交本机记录，每次保存先核对。其他窗口需刷新。 |
| [工作流](../../examples/work-plugin-automation/README.zh-CN.md) | 检查器 → 手动 → 启动 | 仅限 docs 内文件变更元数据、退订和通知。每次通知单独审核。 |
| [项目事件](../../examples/work-plugin-signals/README.zh-CN.md) | 检查器 → 填入示例 | 仅本机生命周期监听调用宿主。构建与运维状态需手动提供。 |
| [消息卡片](plugin-message-cards.zh-CN.md) | 已保存的消息 → 分组 | 仅本地查看，无需动作权限。符合条件的消息显示相同清单数据。 |
| [角色队列](../../examples/work-plugin-agent-queue/README.zh-CN.md) | 检查器 → 角色队列 | 按角色在内存调度，可人工接管，不发起付费推理。 |
| [离线评审组](../../examples/work-plugin-review-team/README.zh-CN.md) | 项目菜单 → 离线评审组 | 十项本地规则，不执行 SQL 或代码。 |
| [任务日程](../../examples/work-plugin-schedule/README.zh-CN.md) | 编辑器页签 → 任务日程 | 内存排期、依赖检查和甘特图，不连接真实日历。 |
| [协作交接草稿](../../examples/work-plugin-brief/README.zh-CN.md) | 编辑器页签 → 协作交接草稿 | 选择字段、预览并确认，手动复制，不发送。 |
| [图片标注](../../examples/work-plugin-image-notes/README.zh-CN.md) | 图片查看器 → 标注 | 单独核对查看器点击与像素读取。只用合成素材试用，临时标注不保存。 |
| [向量检索](../../examples/work-plugin-vector-lab/README.zh-CN.md) | 编辑器页签 → 向量检索 | 手动提供向量和引用预算，不连接向量生成服务。 |
| [会话复盘](../../examples/work-plugin-retrospective/README.zh-CN.md) | 编辑器页签 → 会话复盘 | 仅处理内存中的虚构会话和用量，不读取真实历史。 |

在仓库根目录按需准备归档。表中的 board、automation、signals、agent-queue、image-notes 和 review-team 用各自的 `pack.py` 嵌入 SDK 模块。schedule、brief、vector-lab 和 retrospective 打包 `plugin.json` 和 `panels`。消息卡片只打包 `plugin.json`。

```sh
out=$(mktemp -d "${TMPDIR%/}/plugin-examples.XXXXXX")
python3 examples/work-plugin-board/pack.py > "$out/board.tar"
COPYFILE_DISABLE=1 tar --format=ustar -cf "$out/schedule.tar" -C examples/work-plugin-schedule plugin.json panels
COPYFILE_DISABLE=1 tar --format=ustar -cf "$out/message-cards.tar" -C examples/work-plugin-message-cards plugin.json
```

免安装核验可使用[离线工作室](../../crates/foundation/work-plugin-api/sdk/STUDIO.zh-CN.md)。试用界面时，在桌面插件管理中先预览导入。试用后可停用或移除插件。卸载后本机记录可能保留，请先阅读[分区清理指南](plugin-data.zh-CN.md)再决定是否删除。文本和文件预览示例另见[文档实验室](document-lab.zh-CN.md)与[离线评审](plugin-review-lab.zh-CN.md)。
