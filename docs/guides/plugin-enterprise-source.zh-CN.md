# 从企业内部源准备单个插件供离线导入

[English](plugin-enterprise-source.md)

在可信的 POSIX 设备上，使用 Python 3.9 以上版本和私密交互终端，手动运行 [prepare.py](../../examples/work-plugin-enterprise-source/prepare.py)。工具只使用 Python 标准库。登录和下载需要连接企业服务，审核和导入可在另一台离线设备上完成。WorkrPi 不会启动工具，插件、工作进程、会话和 WorkrPi CLI 均不会获得令牌或任何新增权限。

## 登录前准备

1. 向管理员核实**唯一的 HTTPS 源**和 OAuth 公开客户端 ID。填写包含域名后缀的 DNS 名或规范 IPv4 地址，可指定端口。省略尾部斜杠、路径、凭据、查询串和片段。使用可信环境和 CA 信任库。若设置 `SSL_CERT_FILE`，工具只加载该 PEM 信任包。仅使用通过独立渠道向管理员核实过的 CA 包。要求 TLS 1.2 以上并校验证书和主机名，不支持代理或重定向。
2. 通过独立可信的发布渠道取得准确的插件 ID、完整 SemVer 和**整个未压缩 TAR** 的小写 SHA-256。仅凭下载服务给出的摘要无法核实发布者身份。先确认设备策略允许从 `direct` 导入此版本。
3. 在支持硬链接的可信私有目录中选择全新文件名。目录须归当前用户所有，组和其他用户均不可写。避免共享终端、录屏和 Shell 跟踪。请勿通过命令行传递客户端密钥、设备码或令牌。将示例中的占位值换成已经核实的值，示例域名为保留域名。

```sh
python3 -I -B examples/work-plugin-enterprise-source/prepare.py \
  --origin https://plugins.example.invalid --client-id workrpi-public \
  --id enterprise.guide --version 1.2.3 --sha256 "$TRUSTED_SHA256" \
  --output ./guide.tar
```

自行在可信浏览器中打开终端显示的校验地址，确认来源、客户端、账号和读取权限后，才在该站输入短用户码。遇到异常跳转或额外请求请停止。授权后回到同一终端输入 `DOWNLOAD`，确认开始轮询并下载一次。其他输入或 Ctrl+C 会取消操作。取消不会撤销已经授予的服务端权限，必要时请在签发方撤权。

校验通过后才会以新文件名发布原始字节，权限最多为 `0600`。工具不会解包、安装或执行归档内容。网络故障、拒绝、过期、身份或摘要不符、响应无效、目标已存在都会停止操作。重试前先核对目标文件，再重新登录。Python 无法保证彻底擦除内存，请在无进程跟踪和内存采集的可信设备上运行。

## 单独审核和导入

在目标设备重新计算 SHA-256，与独立渠道的值核对，跨设备传输后尤其需要复核。按[插件规范](work-plugin-spec.zh-CN.md)审查清单、资源和所需权限，确认兼容性及发布者审批。准备工具仅检查归档结构与身份。

对于符合[离线套装](plugin-kit.zh-CN.md)要求的静态参考卡片，在 `guide.tar` 旁创建 `kit.json`，用独立核实的摘要替换占位符。运行 `rpi-work plugin-kit inspect ./kit.json` 审核，不会提交注册。套装限制单个 TAR 最多 1 MiB，仅允许特定静态贡献。其他类型的包请使用桌面 TAR 预览，并另行审核代码和依赖。

```json
{"schemaVersion":1,"packages":[{"archive":"guide.tar","id":"enterprise.guide","version":"1.2.3","sha256":"<已核实的小写 SHA-256>","stage":1}]}
```

只有审核通过后才手动执行以下命令。`install` 会实际安装，同时表示信任随包的原生代码。

```sh
rpi-work install ./guide.tar
rpi-work list
```

新导入的本地 TAR 没有目录来源，[设备策略](plugin-policy.zh-CN.md)按 `direct` 匹配。仅批准特定 HTTPS 私有索引或 `local:` 本地目录的策略不会放行。请保留原策略，按要求走获批的目录流程。不能给本地 TAR 追加 `--source`。`update --all` 会跳过仅通过直接导入安装的插件，后续版本须逐包重新审核。

## 企业服务约定

本工具支持 RFC 8628 的受限用法。三个端点须严格同源，每个响应须带唯一的正十进制 `Content-Length`，不接受内容编码或传输编码。OAuth 响应须为 UTF-8 `application/json`，最多 16 KiB，不能有重复键。不使用端点发现、Cookie、客户端密钥、令牌刷新或持久化。服务端须在下载时核验账号、目标服务、对应包的访问权限和撤权状态。

| 请求 | 预期响应 |
| --- | --- |
| 表单 POST `/oauth/device_authorization`，传 `client_id` 和 `scope=plugins.read` | HTTP 200，包含 `device_code`、`user_code`（4–32 个 ASCII 字母、数字或连字符）、同源 `verification_uri`（路径段仅允许字母、数字、`_` 和 `-`）、正整数 `expires_in` 和可选的正整数 `interval`，时间单位为秒。 |
| 表单 POST `/oauth/token`，传 `client_id`、`device_code` 和 `grant_type=urn:ietf:params:oauth:grant-type:device_code` | HTTP 400 的 `authorization_pending` 继续等待，`slow_down` 将后续每次等待增加 5 秒，其他错误立即停止。HTTP 200 必须包含 `token_type=Bearer`、`access_token`、精确的 `scope=plugins.read` 和 1–300 秒的 `expires_in`，不得下发 `refresh_token`。 |
| GET `/plugins/{id}/{version}.tar` | HTTP 200 返回指定归档。仅此请求携带 Bearer 令牌。下载路径不接受 OAuth 响应指定。 |

授权和下载总时限为 5 分钟，包含等待用户输入的时间。设备码有效期约束轮询，令牌有效期约束下载。默认轮询间隔 5 秒，首次轮询前也会等待。套接字超时最多 15 秒。凭据仅短期保存在进程内存中，错误信息省略服务端详情。

使用含填充最多 32 MiB、至多 512 项的 POSIX USTAR。仅接受普通文件与非空目录。根目录唯一的 UTF-8 `plugin.json` 最多 64 KiB，`id` 和 `version` 须完全匹配。使用可移植的 ASCII 路径（最多 160 字节、12 段，每段最多 96 字节）。拒绝链接、PAX/GNU 头、重复路径、大小写冲突、文件与目录冲突、路径穿越、缺失结束块和尾随载荷。

## 离线验证

使用支持 `plugin-kit` 的可信预编译 CLI，运行 `python3 -I -B tests/e2e/enterprise-source.py /path/to/rpi-work`。仅生成临时测试证书需要本机 `openssl` 命令。测试使用回环 TLS、伪终端、随机测试凭据和临时注册表，覆盖确认、拒绝、过期、重定向、大小限制、异常归档、摘要、CLI 审核、策略拒绝和直接导入。测试不接触真实身份服务，不覆盖浏览器登录、原生包及生产策略签名。
