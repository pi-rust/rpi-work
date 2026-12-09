# 「设置 → 模型」操作流转图

四张图对应 [模型设置原型](index.html)。默认从空列表开始。打开 [示例预览](index.html?demo=1) 可直接体验已有供应商的操作。保存、回读和授权在浏览器中均为模拟。

## 1. 为已有服务商添加模型

```mermaid
flowchart TD
  A([设置 → 模型]) --> B[点击已添加服务商的「管理」]
  B --> C{需要更改地址或协议？}
  C -- 是 --> D[编辑连接并应用更改<br/>重新打开「管理」]
  C -- 否 --> E[点击「获取模型列表」]
  D --> E
  E --> P[按已保存的地址和协议获取<br/>如已保存 Key，则直接复用]
  P --> F{有可用模型？}
  F -- 是 --> G[搜索并勾选待添加模型<br/>已添加的模型只读]
  F -- 否 --> H[查看错误或空列表<br/>重试或手动添加，见图 3]
  H -- 继续 --> G
  G --> I[核对已选，点击「应用更改」]
  G -- 取消 --> J([返回模型页<br/>放弃未应用的选择])
  I --> K{回读确认？}
  K -- 已确认 --> L([回到供应商列表<br/>模型数量已更新])
  K -- 待核对 --> M[刷新目录，核对新增模型]
  M -- 已看到目标配置 --> L
  M -- 原定义未变 --> N[恢复上次编辑<br/>检查后重新应用]
  M -- 定义已变 --> O([从节点当前配置重新开始])
  N --> I
  classDef start fill:#eaeaea,stroke:#c3c3c3,color:#202020;
  classDef done fill:#eef6f0,stroke:#aac8b6,color:#244e3b;
  classDef check fill:#f7f7f7,stroke:#aaa,color:#202020;
  class A,J,O start;
  class L done;
  class C,F,K check;
```

修改已有服务商的地址或协议后，先应用更改，再使用节点已保存的凭据向新连接获取模型列表。若节点提示配置需要重载，在会话模型选项中重载空闲宿主。当前会话继续使用原模型。

## 2. 添加自定义供应商

```mermaid
flowchart TD
  A([设置 → 模型 → 添加供应商]) --> B[在选择器里点击「自定义地址」]
  B --> C[填写名称、ID、API 协议和服务地址<br/>按需填写 API Key]
  C --> D{模型来源}
  D -- 获取列表 --> E[点击「获取模型列表」]
  D -- 手动添加 --> F[输入模型 ID 并添加]
  E -- 失败或为空 --> G[检查连接或手动添加，见图 3]
  G -- 重试 --> E
  G -- 手动添加 --> F
  E -- 勾选所需模型 --> H[核对待添加模型<br/>点击「应用更改」]
  F --> H
  H --> I{表单有效？}
  I -- 修正字段 --> C
  I -- 有效 --> J{回读确认？}
  J -- 已确认 --> K([返回模型页<br/>显示新供应商及模型数量])
  J -- 待核对 --> L([刷新目录并核对<br/>恢复编辑条件见图 1])
  C -- 返回 --> M([回到供应商选择器<br/>保留搜索，丢弃未应用草稿])
  classDef start fill:#eaeaea,stroke:#c3c3c3,color:#202020;
  classDef done fill:#eef6f0,stroke:#aac8b6,color:#244e3b;
  classDef check fill:#f7f7f7,stroke:#aaa,color:#202020;
  class A,L,M start;
  class K done;
  class D,I,J check;
```

新建表单中填写的 API Key 随自定义供应商配置保存到节点。公开接口可留空。

## 3. 获取失败或列表为空

```mermaid
flowchart TD
  A([点击「获取模型列表」]) --> B{请求结果}
  B -- 有可用模型 --> C([显示列表并继续选择])
  B -- 鉴权失败 --> D[核对 API 协议与供应商凭据<br/>已有服务商使用节点已保存的凭据]
  B -- 地址错误或返回网页 --> E[核对 API 地址和协议<br/>已有服务商先编辑连接并应用更改]
  B -- 超时或断网 --> F[显示失败原因<br/>保留已填表单]
  B -- 返回空列表 --> G[提示没有可用模型]
  D --> H{后续操作}
  E --> H
  F --> H
  G --> H
  H -- 重新获取 --> A
  H -- 已知模型 ID --> I[点击「手动添加模型」<br/>输入并确认模型 ID]
  I --> J([回到待添加列表<br/>确认后应用更改])
  H -- 取消 --> K([关闭弹窗并返回模型页])
  classDef start fill:#eaeaea,stroke:#c3c3c3,color:#202020;
  classDef done fill:#eef6f0,stroke:#aac8b6,color:#244e3b;
  classDef check fill:#f7f7f7,stroke:#aaa,color:#202020;
  class A,K start;
  class C,J done;
  class B,H check;
```

同一连接重新获取时保留已选模型。更改服务地址或协议后，手动录入的模型 ID 保留在当前草稿中，查询结果需重新选取。新建供应商可直接用表单中的连接信息重试。已有服务商先应用连接更改，再从「管理」重试。

## 4. 为内置供应商授权

```mermaid
flowchart TD
  A([设置 → 模型 → 添加供应商]) --> B[在独立选择器里搜索或选择分类中的供应商]
  B --> C{供应商类型}
  C -- 订阅 --> D[点击「打开授权页面」<br/>在浏览器完成登录]
  D --> E[回到 WorkrPi<br/>粘贴回调地址或授权码]
  E --> F[点击「完成登录」]
  C -- API Key --> G[输入供应商的授权 API Key]
  G --> H[点击「保存 Key」]
  H -- 格式有误 --> G
  F --> I{授权已确认？}
  H -- 提交 --> I
  I -- 已确认 --> J([返回模型页<br/>显示已配置的授权状态])
  I -- 未确认 --> K[返回模型页并刷新配置<br/>核对凭据后重新授权]
  K -- 再次授权 --> B
  G -- 返回 --> L([回到供应商选择器])
  E -- 取消 --> L
  classDef start fill:#eaeaea,stroke:#c3c3c3,color:#202020;
  classDef done fill:#eef6f0,stroke:#aac8b6,color:#244e3b;
  classDef check fill:#f7f7f7,stroke:#aaa,color:#202020;
  class A,L start;
  class J done;
  class C,I check;
```

授权成功后，首页的服务商行提供「管理」，可更换 API Key 或重新授权。订阅入口依赖节点支持。页面提示缺少 `rpi-provider` 时，可先按当前节点的安装提示操作。
