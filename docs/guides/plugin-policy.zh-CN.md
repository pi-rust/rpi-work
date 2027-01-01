# 插件归档的设备策略

[English](plugin-policy.md)

设备管理员在宿主设置目录中、与 `gpui-plugin-archives*.json` 同级放置 `gpui-plugin-policy.json` 即可启用策略。文件须为 UTF-8 JSON 普通文件。请限制设置目录和父目录的写权限，避免插件或其他非可信主体修改，并以原子替换方式更新。删除文件会恢复原有的未管理行为。需要暂停所有归档准入时，请保留策略并将 `allow` 设为空数组。只有文件不存在时才关闭检查。文件格式错误、使用符号链接、不可读或过期都会阻止准入。

## 审批一个版本

1. 审核最终的未压缩 USTAR 归档和根目录 `plugin.json`。发布者使用准确的 ID、完整版本和归档路径运行离线工具。通过标准输入从项目外受保护的位置提供 Ed25519 PKCS#8 PEM 私钥。请勿把私钥写入命令参数、插件、仓库或日志。

   ```sh
   node scripts/ci/plugin-sign.mjs example.plugin 1.0.0 ./example.plugin-1.0.0.tar < "$PROTECTED_KEY_FILE"
   ```

2. 工具输出五个公开字段。它按输入的身份信息签署归档摘要，不解析清单。请通过独立渠道核实发布者原始公钥，并对照审核过的归档检查 SHA-256、ID 和版本。只使用管理员确认的公钥，禁止直接信任归档或目录提供的密钥。
3. 替换下例中的全部占位值。`expiresAt` 是 UTC Unix 时间戳，单位为秒，请根据管理期限设置并确保设备时钟可靠。每个获批版本还须配置 `versions` 版本要求。示例过期时间仅作演示。

```json
{
  "schemaVersion": 1,
  "expiresAt": 1893456000,
  "deny": ["blocked.plugin"],
  "allow": [{
    "id": "example.plugin",
    "versions": ">=1.0.0, <2.0.0",
    "version": "1.0.0",
    "source": "https://catalog.example.invalid/private/plugin-index.json",
    "sha256": "<整个 tar 文件的小写 SHA-256>",
    "publicKey": "<可信 Ed25519 原始公钥的标准 Base64>",
    "signature": "<Ed25519 分离签名的标准 Base64>"
  }]
}
```

## 执行规则与限制

- 拒绝列表覆盖已发布的历史 ID 别名，优先级最高。未列入允许列表的插件和开发热重载均被拒绝。获批版本须符合 Rust `semver` 版本要求，并与签名中的身份和版本完全一致，包括构建元数据。升级或回滚的每个版本都需独立签名和条目。规范 ID 与版本组合重复、未知字段或任何无效签名都会使整份策略失效。文件上限为 256 KiB，最多允许 128 个版本，版本号和版本要求各限 64 字节。
- `source` 必须与注册来源完全一致。官方或私有目录使用规范的 HTTPS 索引 URL，本地目录使用 `local:` 加所选目录的小写 SHA-256 标识，未登记来源的归档使用 `direct`。URL 不能包含凭据、查询串、片段、百分号转义、越界路径或路径参数。请勿在路径中放置秘密信息。来源检查只比较注册元数据，不发起网络请求。
- 签名的 ASCII 内容为 `workrpi-plugin-v1\n<ID>\n<version>\n<sha256>\n`，每个 `\n` 代表一个 LF。来源、到期时间、密钥绑定和版本限制由本地管理员控制。策略不会授予插件权限，宿主仍须校验归档。可删除文件的主体也可关闭策略，请通过设备管理防止旧策略回滚。
- 撤销密钥或版本时原子替换文件。每次检查重新读取策略、判断有效期并核对当前注册信息。已受理的任务不会因检查而自动取消。需要立即终止时，请停用正在运行的插件。

备好本地依赖后，运行 `node --test scripts/ci/plugin-sign.test.mjs` 和 `cargo test --locked -p work-host --lib plugins::policy::` 做离线验证。
