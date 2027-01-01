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

## 轮换发布密钥并拦截漏洞版本

启用这些控制时使用 `schemaVersion` 2。只支持 v1 策略的客户端会拒绝整份 v2 策略。v1 保留原契约，出现任一新增字段都会拒绝。保留上例的四个字段，将 `schemaVersion` 改为 `2`，再把下列两个数组加入顶层。示例拦截从 1.0.1 开始、低于 1.0.4 的版本。

```json
{
  "publishers": [{
    "id": "example.plugin",
    "rootKey": "<管理员独立确认的根公钥>",
    "publicKey": "<当前发布公钥>",
    "signature": "<根密钥对绑定信息的签名>"
  }],
  "denyVersions": [{"id": "example.plugin", "from": "1.0.1", "until": "1.0.4"}]
}
```

1. 管理员先通过独立渠道核实并固定该 ID 的离线根公钥。根密钥和发布密钥须为不同的 Ed25519 密钥。授权前向发布者核实新的发布公钥。公钥使用 32 字节原始值的标准 Base64 编码，保留填充符。不得从归档、目录或签名工具输出中自动获取可信根。
2. 根密钥保管人指定已固定的根公钥、审核后的新公钥和准确的策略到期时间。只在离线签名机上通过标准输入提供受保护的根私钥。

   ```sh
   node scripts/ci/plugin-sign.mjs --delegate example.plugin 1893456000 "$PINNED_ROOT_PUBLIC_KEY" "$NEW_PUBLIC_KEY" < "$PROTECTED_ROOT_KEY_FILE"
   ```

3. 工具核实根密钥对是否匹配，输出 `id`、`publicKey` 和 `signature`。管理员手动填入独立确认的 `rootKey`。签名的 ASCII 内容为 `workrpi-plugin-publisher-v2\n<ID>\n<publicKey>\n<expiresAt>\n`，时间使用十进制秒数。修改到期时间时须重新签署所有绑定。更换根密钥需管理员另行核实并确认信任。
4. 替换旧绑定，用新发布密钥按原归档签名命令重签所有保留的 `allow` 条目。重新审核准确的 ID、完整版本、摘要和来源，再原子替换整个文件。每个规范 ID 只允许一个当前绑定。审批使用旧密钥、缺少绑定、ID 不完全相符或签名伪造都会使整份策略失效。只有绑定无法放行任何版本。既有登记与权限保持原状，只有再次明确审批且完全匹配的归档才能在新绑定下运行。

两个数组均为必填，可为空，每个最多 128 项。`denyVersions` 优先于命中的审批，覆盖已安装版本和回滚候选，历史别名共用拒绝规则。每个区间按 SemVer 优先级采用左闭右开 `[from, until)`。端点须为不带构建元数据的完整版本，各限 64 字节。预发布版按顺序比较，同一版本的所有构建均受影响。空区间、反向区间或重复区间都会使策略失效。命中区间返回 `plugin_policy_version`。漏洞规则由设备管理员维护，无需在线查询公告。

## 执行规则与限制

- 拒绝列表覆盖已发布的历史 ID 别名，优先级最高。未列入允许列表的插件和开发热重载均被拒绝。获批版本须符合 Rust `semver` 版本要求，并与签名中的身份和版本完全一致，包括构建元数据。升级或回滚的每个版本都需独立签名和条目。规范 ID 与版本组合重复、未知字段或任何无效签名都会使整份策略失效。文件上限为 256 KiB，最多允许 128 个版本，版本号和版本要求各限 64 字节。
- `source` 必须与注册来源完全一致。官方或私有目录使用规范的 HTTPS 索引 URL，本地目录使用 `local:` 加所选目录的小写 SHA-256 标识，未登记来源的归档使用 `direct`。URL 不能包含凭据、查询串、片段、百分号转义、越界路径或路径参数。请勿在路径中放置秘密信息。来源检查只比较注册元数据，不发起网络请求。
- 签名的 ASCII 内容为 `workrpi-plugin-v1\n<ID>\n<version>\n<sha256>\n`，每个 `\n` 代表一个 LF。来源、到期时间、密钥绑定和版本限制由本地管理员控制。策略不会授予插件权限，宿主仍须校验归档。可删除文件的主体也可关闭策略，请通过设备管理防止旧策略回滚。
- 撤销密钥或版本时原子替换文件。每次检查重新读取策略、判断有效期并核对当前注册信息。已受理的任务不会因检查而自动取消。需要立即终止时，请停用正在运行的插件。

备好本地依赖后，运行 `node --test scripts/ci/plugin-sign.test.mjs` 和 `cargo test --locked --offline -p work-host --features background --lib plugins::policy` 做离线验证。准备兼容的本地测试归档，运行 `node tests/e2e/plugin-policy.cjs <rpi-work> <model-lab.tar>`。只在验证旧 v1 CLI 拒绝新策略时追加 `--v1-client`。
