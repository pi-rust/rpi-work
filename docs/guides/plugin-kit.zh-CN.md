# 离线工作区插件套装

[English](plugin-kit.md)

使用 `rpi-work plugin-kit` 可以在多台设备间复用静态参考卡片和设置说明页。用户手动指定本机 JSON 文件，打开工作区不会触发读取或安装。宿主将确认的 TAR 登记为**本设备全局启用**的插件。套装不会改变项目信任、会话访问范围、面板授权或后台权限，也不会连接节点、调用模型、下载资源、查询市场或启动插件进程。

## 准备套装

将 `kit.json` 和所有未压缩的 POSIX ustar 归档放在同一个本机目录。先独立核实来源。按照[插件规范](work-plugin-spec.zh-CN.md)在每个归档根目录放置 `plugin.json`。下面的最小样例提供一张静态首页卡片。

```json
{
  "schemaVersion": 2, "id": "team.guide", "version": "1.0.0", "name": "团队指南",
  "engines": {"work": "*"},
  "contributions": [{"type":"ui", "id":"guide", "slot":"home.cards", "title":"团队指南", "text":"请核对发布检查项。"}]
}
```

套装 v1 只支持设备级静态 `home.cards` 卡片和展示说明字段的 `settingsPanel`。请勿包含动作、交互控件、条件、配置、嵌套插槽、提示模板、HTML、脚本、后台进程、原生资源或资源依赖。宿主会校验兼容性和归档内容。交互式插件需要单独审查。

在 `kit.json` 填写精确的 ID、SemVer 版本和完整 TAR 文件的小写 SHA-256。下面两个摘要仅用于示意，请替换为已核实的值。可运行 `shasum -a 256 guide.tar help.tar` 计算本机摘要。摘要本身无法证明发布者身份。

```json
{
  "schemaVersion": 1,
  "packages": [
    {"archive":"guide.tar", "id":"team.guide", "version":"1.0.0", "sha256":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa", "stage":1},
    {"archive":"help.tar", "id":"team.help", "version":"1.1.0", "sha256":"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb", "stage":2, "requires":["team.guide"]}
  ]
}
```

- 每套包含 1 至 24 个包。阶段从 1 开始连续编号。可选的 `requires` 只能引用本套装更早阶段已锁定的精确 ID。重复依赖、冲突的迁移别名、重复摘要、不区分大小写的同名归档和未知字段都会被拒绝。清单无法授权。
- `.json` 输入和规范化锁定清单各限 64 KiB。单个 `.tar` 含填充最多 1 MiB。归档名最多 128 个 ASCII 字节，以字母或数字开头，只能包含字母、数字、点、下划线和连字符。请避开连续的点和系统保留设备名。拒绝 URL、父目录穿越、符号链接和非常规文件。请使用各级目录均无符号链接的实际路径。Linux 还需要 `/proc/self/fd`。
- 预检覆盖所有阶段，核对当前登记、旧版插件清单、设备策略及容量。已有记录须启用、非开发模式、清单和摘要完全相同且无授权，才可直接沿用。其他同 ID 冲突会阻止整套安装。可保留原插件并选择兼容套装或其他 ID 的插件。套装不会覆盖、重新启用或删除已有插件。

## 审查和安装

请为输出选择新文件名，Shell 重定向会截断已有文件。将锁定清单与 TAR 保存在一起，迁移时一并复制。

```sh
rpi-work plugin-kit lock kit.json > kit.lock.json
rpi-work plugin-kit inspect kit.lock.json
```

`lock` 仅在成功时输出规范化 JSON。`inspect` 返回这份规范化输出的 SHA-256（含末尾换行 LF），并列出各包的锁定信息和状态。两条命令可能创建宿主登记锁文件，均不会提交插件登记。预检失败时，对原始清单执行 `inspect`，根据 `issue` 和 `suggestion` 检查路径及锁定值、选择纯展示替代包或核实设备策略。结构错误写入标准错误。失败时退出码非零。

核对所有行和 `nextStage`。每次决定安装一个阶段时，将对应命令的 `CONFIRMATION` 替换为刚刚对同一文件执行 `inspect` 得到的 64 个字符的 `confirmation`。

```sh
rpi-work plugin-kit install kit.lock.json 1 CONFIRMATION
rpi-work plugin-kit inspect kit.lock.json
rpi-work plugin-kit install kit.lock.json 2 CONFIRMATION
rpi-work plugin-kit inspect kit.lock.json
rpi-work list
```

确认值绑定文件路径、各包锁定信息和审查状态、本机配置目录、宿主版本、登记修订号和阶段。`install` 重新执行预检，仅按清单顺序提交下一个待安装阶段中本次校验过的归档字节。宿主在登记锁内核对目标仍为空，CLI 逐项回读。全部满足后 `nextStage` 和 `confirmation` 都为 `null`。回执只确认安装登记，界面是否显示取决于桌面端及其显示偏好。

## 核对回执

**阶段和整套安装都不保证原子性。** 即使失败也请保留标准输出。`installed` 表示已确认新增登记，`unchanged` 表示沿用完全匹配的记录，`deferred` 表示留待后续阶段。首次失败即停止。`failed` 表示已确认失败，`unknown` 表示无法确认写入结果，`notAttempted` 表示本阶段尚未尝试。命令不会自动重发或回滚。发生中断、丢失回执或出现 `unknown` 时，请先用 `list` 和 `inspect` 核对同一设备的登记，查明差异后再决定是否确认剩余项目。

离线验证依次运行 `cargo test --offline --locked -p work-cli --bin rpi-work`、`cargo build --offline --locked -p work-cli --bin rpi-work` 和 `python3 tests/e2e/plugin-kit.py target/debug/rpi-work`。请根据实际构建位置调整二进制路径。测试会创建并清理专用临时登记目录。
