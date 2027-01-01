# 离线插件公告和发布者主页

[English](plugin-bulletins.md)

在安装插件的设备上使用 `rpi-work`。订阅默认关闭。以下命令不会定时运行、连接远程节点、联网下载、执行插件或自动更新。成功时输出一个 JSON 对象，失败时向标准错误写入错误信息并返回非零退出码。

## 查看发布者

使用 `rpi-work list` 列出的完整注册 ID。示例假设已从 `/opt/team-market` 的[本机市场](plugin-market.zh-CN.md)安装稳定版，请按实际情况替换 ID 和目录。

```sh
rpi-work plugin-publisher example.plugin
rpi-work plugin-publisher example.plugin /opt/team-market
```

第一条命令显示注册 ID、版本和 SHA-256。通过[设备策略 v2](plugin-policy.zh-CN.md) 审批时，`policyV2` 还会显示固定的 Ed25519 根公钥 `rootKey`、授权发布公钥 `publicKey` 以及以 Unix 秒表示的到期时间 `expiresAt`。请通过独立渠道核对公钥。没有策略或 v1 策略允许时，`policyV2` 为 `null`。策略拒绝、无效或过期时查询失败。命令只检查注册信息，不重新计算已安装文件的摘要。

提供原目录的绝对路径后，命令从匹配的本地索引条目读取 `author`。未提供目录或条目没有作者时，该字段为 `null`。**`identity` 始终为 `unverified`，表示身份未验证。** 归档签名覆盖 ID、版本和归档摘要，无法证明真实身份、作者归属或目录文案的准确性。查看主页不会订阅或输出公告正文。

## 订阅和手动刷新

请先由管理员通过设备策略 v2 审批已安装的版本及其准确的 `local:` 来源。选择受保护的本机目录，限制插件及其他不受信任的主体写入配置目录和父目录。独立核实根公钥并审核原来源。这些命令不会修改信任、策略、权限或注册记录。

```sh
rpi-work plugin-bulletins subscribe example.plugin
rpi-work plugin-bulletins status example.plugin
rpi-work plugin-bulletins refresh example.plugin /opt/team-market
rpi-work plugin-bulletins unsubscribe example.plugin
```

- `subscribe` 在设备配置目录新建 `gpui-plugin-bulletins-v1-<ID>.json`，仅保存注册信息及密钥的组合摘要和订阅代次。目录路径、作者和公告均不保存。重复订阅不会覆盖原记录。
- `status` 返回是否存在订阅记录 `subscribed`，以及当前注册信息和策略是否仍符合订阅条件 `active`。查询状态不会读取市场。
- 每次 `refresh` 都从原本机目录的绝对路径读取 `plugin-index.json`，要求稳定版的 ID、版本和 SHA-256 与注册记录完全一致。输出前会复核注册记录、策略和订阅，失败时没有缓存回退。`advisory` 是纯文本或 `null`，`withdrawn` 表示目录是否声明撤回。**`verification: "unverified"` 表示这两项声明均未验证。** 请勿执行公告中的命令或打开其中的链接。没有公告不能保证安全。撤回声明不会停用已安装的插件。
- 即使已卸载插件或策略拒绝访问，仍可使用 `unsubscribe` 撤订。密钥变更、重装或注册表版本变化（包括其他插件引起的变化）后，请重新核对发布者，撤订后再明确订阅。策略过期或拒绝时请联系管理员，请勿删除策略来绕过拒绝。

准备好已编译的 CLI、Python 3 和 Node.js 后，运行 `python3 tests/e2e/plugin-bulletins.py /path/to/rpi-work`。离线回归使用隔离的临时配置、静态 TAR 和临时签名密钥。
