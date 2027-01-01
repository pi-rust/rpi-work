# 偏好实验室

[English](preferences-lab.md) · [插件源码](../../examples/work-plugin-preferences-lab/) · [存储协议](work-plugin-spec.zh-CN.md#插件本地存储)

此独立示例只改变两个面板自身的外观。在本机打开项目后，从插件设置菜单或工作区底部进入「面板偏好」和「恢复偏好」。两个面板起初均不读写。点击「读取当前偏好或刷新」才载入本机快照，另一面板须手动刷新。主题默认跟随宿主，间距和边角默认使用插件样式。选择「继承」会移除相应覆盖项。

## 打包与安装

在仓库根目录用 Python 3 生成两个同 ID 的独立 USTAR 归档。日常使用只需第二条命令。

```sh
python3 examples/work-plugin-preferences-lab/pack.py --legacy > preferences-1.tar
python3 examples/work-plugin-preferences-lab/pack.py > preferences-2.tar
```

选用支持交互面板的本机 WorkrPi 桌面端（`>=0.1.94, <0.2.0`）。核对来源，在插件设置导入 TAR 并启用。安装或更新时逐项核对三项本机授权，缺项时 CLI 拒绝安装。每次调用仍以当前归档授权为准。

| 独立能力 | 用户触发的操作 |
| --- | --- |
| `desktop.storage.get` | 读取当前值或副本，审核复制目标，确认时复核来源、目标及最终结果 |
| `desktop.storage.set` | 确认后替换单个键，保存、迁移、备份、交接或恢复 |
| `desktop.storage.delete` | 审核并确认删除当前偏好或所选副本，其他键保持不变 |

## 复现更新与恢复

1. 安装 `1.0.0`，打开「面板偏好」并读取。选「深色」和「紧凑」，点「审核保存或迁移」。核对变更前后 JSON，再点「确认、复核并回读」。当前 JSON 可手动选中复制，建议升级前在设备存储之外另存一份。
2. 分别点「读取并审核备份目标」和「读取并审核交接目标」，每次确认后等待回读成功。各目标只保留最近一次明确保存的副本。先保存想保留的编辑，复制只取已保存值。
3. 更新为 `2.0.0`，重新核对授权并读取。旧格式只在内存中映射。可以直接审核保存，或改成「浅色」「宽松」「直角」后审核保存，以便比较。取消审核不会改写旧记录。
4. 打开「恢复偏好」，读取当前值，点「读取交接」。勾选主题，检查结果，再确认。仅主题恢复为深色。读取备份并只恢复间距，直角仍保留。回到「面板偏好」手动刷新即可看到结果。交接副本保留到用户另行审核删除或覆盖。
5. 也可在「恢复偏好」粘贴导出的 JSON，点「校验并比较 JSON」。逐项勾选差异，核对后确认。无差异时不写入。若只需升级当前格式，请在「面板偏好」审核保存。清空视图不删除设备上的值。

## 格式和边界

```json
{"schema":1,"values":{"mode":"night","spacing":"tight"}}
```

```json
{"schema":2,"values":{"theme":"dark","density":"compact","corners":"square"}}
```

`mode` 的 `day/night` 对应 `theme` 的 `light/dark`。`spacing` 的 `tight/wide` 对应 `density` 的 `compact/spacious`。格式 2 新增 `corners` 的 `square/round`。`values` 必填，允许空对象。来源版本支持但省略的字段表示继承，勾选相应差异可清除覆盖。格式 1 不含边角，恢复时保留目标边角。未选项保持原值。格式 1 拒绝读取格式 2。粘贴内容最多 1024 个 UTF-8 字节，拒绝重复或未知键、未知版本、非法类型和值。不要粘贴秘密。

`appearance.current`、`appearance.backup`、`appearance.handoff` 分别保存当前偏好、备份和更新交接。根据 [宿主授权](../../crates/host/work-host/src/plugins/store.rs) 和 [设备存储实现](../../crates/host/work-host/src/plugins/storage.rs)，同一设置目录内按插件 ID 和键定位数据。归档摘要参与授权校验。设备值可跨面板、项目、节点和版本共享，切换版本不会自动迁移或转授权限。仅在信任同 ID 新归档时授权。更换设备、目录、ID 或丢失本地数据时，可显式导入已导出的 JSON。

仅允许非敏感外观枚举。无项目或会话内容、凭据、权限、进程状态或未决任务交接。无后台进程、网络、文件或剪贴板调用。每次确认先重读相关设备键，变化则停止。宿主只保证单键原子写入，复核与写入之间仍可能发生并发覆盖。请串行操作。撤权、超时、关闭视图或回读失败时，已提交的写入可能生效。重开并读取核对后再决定是否重试。没有自动重试或回滚。

## 离线验证

在仓库根目录使用 Python 3、tar、Node.js 及 `tools` 已安装的 Playwright 和 Chromium。

```sh
node tests/e2e/preferences-lab.cjs
node tests/e2e/preferences-lab.cjs target/debug/rpi-work
```

第二条可选，需与目标宿主版本兼容的现有 CLI。它额外使用临时注册表验证缺权拒绝、安装、更新、移除和重装。浏览器测试加载两版实际归档并复用桌面沙箱桥，模拟原生授权和设备存储。未覆盖原生 WebView、系统输入法或真实设备存储的跨版本读写。
