# 插件私有记录与分域配置

[English](plugin-data.md) · [SDK 类型](../../crates/foundation/work-plugin-api/sdk/scoped-data.d.mts)

这些面板动作只适合保存在本机的少量**非敏感**数据。每个动作都需要针对当前归档单独授权，并在组件动作中声明 `localOnly: true`。宿主根据当前本机绑定选择项目，或选择项目与会话的组合。面板不能指定目标、执行 SQL 或传入文件路径。绑定过期或连接远程节点时，宿主应拒绝调用。旧宿主无法加载要求这些新动作的组件。原有 `desktop.storage.*` 数据独立保留。

每个插件使用一个私有 SQLite 文件。数据按归档摘要、本机配置目录、项目、可选会话和数据类别隔离。不同归档从空数据开始。卸载后数据保留在磁盘上，重新安装相同归档并重新授权后可再次访问，旧面板实例不能使用新授权。会话不继承项目值。SQLite 以明文保存 JSON。宿主会拦截常见凭据字段和格式，但无法识别所有机密，请用专用凭据服务保存凭据。

## 清理本机的一个分区

连接本机节点，选中项目或会话。在「设置 → 集成 → 插件管理」中找到已启用的插件，在「清理本机数据」下选择一个范围和一种数据。核对插件 ID、归档 SHA-256、项目 ID、会话 ID（如有）、条目数和分区版本。点击「永久清理」会删除该分区的全部已存条目。点击「取消」会保留数据。空分区不弹出确认框，也不修改版本。

| 类别 | 所需已有授权 | 清理结果 |
| --- | --- | --- |
| 普通记录 | `desktop.data.commit` | 删除所选范围的普通记录。 |
| 配置覆盖项 | `desktop.scopedConfig.commit` | 删除已保存的覆盖项，恢复清单默认值。 |
| 加密文档 | `desktop.vault.clear` | 仅删除 SQLite 密文，不解密，不访问系统凭据库。 |

入口要求面板范围和已有授权匹配，开发插件和安全模式下不可用。此桌面操作不新增面板权限，不影响其他分区、其他归档版本、插件、任务、设备、`desktop.storage.*`、备份或凭据。清理不会卸载插件或撤销授权。插件读取新版本后仍可写入新数据。

宿主会重新核验登记、授权、面板摘要、数据库身份和预览，在同一事务内删除所选条目、保留并递增版本，再回读核验。旧版本写入会被拒绝。若选择已变更或核验失败，请重新查看当前数据后再决定是否重试。

## 读取和提交

例如，在组件的 `actions` 中声明两个动作。

```json
{
  "readMode": {"capability":"desktop.scopedConfig.get","localOnly":true},
  "setMode": {"capability":"desktop.scopedConfig.commit","localOnly":true}
}
```

在插件清单第 2 版的 `configuration` 中声明对应字段。

```json
{"mode":{"type":"choice","label":"视图","options":["full","compact"],"default":"full"}}
```

这里仅支持 `toggle` 和 `choice`。同一作用域内，记录和配置各有一个初始值为 `0` 的版本号，同类所有键共享版本。每批成功提交只递增一次，删除不存在的键也会递增。提交前先读取当前版本。

```js
const current = await panel.call('readMode', {key: 'mode'});
await panel.call('setMode', {
  expectedVersion: current.version,
  changes: [{key: 'mode', value: 'compact'}]
});
```

| 能力 | 请求 | 返回结果 |
| --- | --- | --- |
| `desktop.data.get` | `{key}` | `{version,found,value}`。缺失时返回 `false` 和 `null`，已保存 JSON `null` 时返回 `true`。 |
| `desktop.data.list` | `{after?,limit?}` | `{version,keys,next}`。按键的二进制顺序排列。用 `next` 作为下一页的 `after`，不含该键，直到 `null`。默认 32，范围 1–64。版本变化时重新分页。 |
| `desktop.data.commit` | `{expectedVersion,changes}` | 全部写入和删除成功后返回 `{version}`。 |
| `desktop.scopedConfig.get` | `{key}` | `{version,found,value}`。未设置时返回 `false` 和清单默认值。 |
| `desktop.scopedConfig.commit` | `{expectedVersion,changes}` | 返回 `{version}`，删除后恢复默认值。 |
| `desktop.scopedConfig.export` | `{keys}` | `{version,backup}`，只包含选中配置的生效值。 |
| `desktop.scopedConfig.import` | `{expectedVersion,keys,backup}` | 只恢复选中的备份项，成功后返回 `{version}`。 |

每批变更或选择包含 1–32 个互不重复的键。变更项格式为 `{key,value}` 或 `{key,delete:true}`。键不能全为空白、包含控制字符或超过 128 个 UTF-8 字节。请求按紧凑 JSON 计算，最多 15 KiB，含外层对象最多 16 层，单个编码值最多 8 KiB。同一插件的所有作用域和归档合计最多 2,048 条记录，编码后的键和值共 4 MiB，数据库文件上限 16 MiB。未知字段或类型错误会导致整次请求失败。

## 备份与恢复所选配置

导出和导入均须由用户明确确认。宿主应展示准确的选择范围和要恢复的值，确认后复核原面板、本机绑定、注册版本和当前能力，面板已替换时丢弃迟到回包。导出时可能初始化本机数据库。备份对象格式为 `{format:1,binding,values:[{key,value}]}`。请原样保留 `binding`。恢复时传入目标当前版本，只能恢复到同一本机数据库、归档和作用域。所有备份项都必须重新通过清单校验。备份不包含数据记录、机密或授权，也不能转移权限。导入时按不可信输入处理。

遇到 `plugin_data_conflict` 请重新读取并决定是否提交。`plugin_data_invalid` 表示请求格式错误、字段不受支持或备份不匹配。`plugin_data_limit` 表示大小或配额超限。`plugin_data_unavailable` 可能表示数据库忙、路径不安全或文件损坏。回包丢失时先回读状态，再决定是否需要写入。

## 用户确认的本机加密文档

本机项目或会话面板可单独申请 `desktop.vault.get`、`desktop.vault.set`、`desktop.vault.clear`。每项操作都要声明 `localOnly: true`，并由用户在宿主对话框中确认。读取会把解密后的文档交给当前插件，请先确认插件可信。保存替换整个文档。删除只清除当前分区，保留版本号和系统密钥。操作不会改变旧的普通记录或配置。旧宿主会拒绝未知能力。

| 能力 | 请求 | 返回 |
|---|---|---|
| `desktop.vault.get` | `{}` | `{version,found,value}`。初始版本为 0。文档不存在时值为 `null`。 |
| `desktop.vault.set` | `{expectedVersion,value}` | `{version}`。`value` 是 JSON 对象。 |
| `desktop.vault.clear` | `{expectedVersion}` | `{version}`。版本不匹配或文档不存在时拒绝。 |

每个插件在每个本机项目或会话中保存一份文档，归档摘要变化会隔离旧数据。沿用 15 KiB 请求、16 层深度和插件总配额。密钥保存在系统凭据库，SQLite 仅保存加密文档、版本和分区元数据。AES-256-GCM 校验数据库标识、作用域与版本。整个数据库被恢复到旧快照时仍应由用户核对内容。密钥缺失、认证失败或凭据库拒绝访问时，不会回退到普通记录。请勿用它存储访问令牌、登录凭据或私钥。失去响应时请先回读，不要自动重发写入。

[加密笔记示例](../../examples/work-plugin-vault-notes/plugin.json)使用项目面板。用 SDK 将 `examples/work-plugin-vault-notes` 打包后，导入支持上述能力的本机桌面构建。打开检查器中的「加密笔记」，选择「读取」并确认，输入虚构笔记并保存。点「清空视图」后重新读取可核对持久化结果。选择「删除已存笔记」并确认后，重新读取应显示「尚无笔记」。失败或超时会清空视图，包括未保存的编辑。示例不自动重试。

## 授权时限与本机调用记录

- **限时授权**。在「已安装」里点「查看插件权限」。仅使用本机记录、配置或加密文档的纯面板插件可点「仅保留 15 分钟」。这会立即移除持久授权，只让当前桌面进程短暂保留原有权限。退出、进入安全模式或任何插件登记变更都会提前结束授权。每次加密文档操作仍需确认。到期后请重新审核归档，不会自动续期。
- **权限时间线**。连接本机节点，在插件管理中打开「插件调试」，点「记录本机面板权限调用」。在同一窗口、项目和会话中使用插件，再回到调试器查看。记录持续 5 分钟，仅保留最近 32 次已声明的桌面面板调用的能力名、相对时间、耗时和结果状态。耗时包含用户确认，达到 500 毫秒时标记为「耗时较长」。不记录参数或结果正文。点击「停止并清空调用记录」或收起调试器可清除记录。
