<p align="center">
  <img src="clients/apple/Resources/HarnessGroup.png" alt="HarnessGroup" width="128">
</p>

<h1 align="center">HarnessGroup</h1>

控制面与工作面分离的三层无状态智能体集群系统（演进自单机版 HarnessStudio）。所有 UI 客户端操作均统一经过控制层下发与持久化。

## 三层架构概览

1. **协议契约层（`proto/` -> `gen/`）**：基于 Protobuf v3 与 ConnectRPC 统一定义接口契约，通过 `make proto`（`buf generate`）一键生成 **Go、Rust、TypeScript（Web 与鸿蒙共用）、Swift、Kotlin、C#** 六套强类型客户端/服务端代码。
2. **控制层（`control-plane/` — Go `harness-control`）**：进程完全无状态，单端口（HTTP/2 `h2c`）同时兼容 gRPC、ConnectRPC（Proto/JSON）、大产物 HTTP 流传输与静态 Web 服务；默认极简部署内嵌纯 Go SQLite（WAL），生产集群可无状态水平扩展；统一管理加密密钥库、Project/Memory/Skill/MCP 装配、Worker 反向隧道调度、SSH 远程部署与 K8s 环境模板。**控制层不做 LLM 代理网关**，仅在任务下发包内存态下发密钥由工作层直连模型厂商。
3. **工作层（`worker/` — Rust `harnessd`）**：完全无状态智能体执行核心，主动反向连接控制层建立双向 gRPC 流隧道（内置 64MB 未确认事件环形重连缓冲），支持 OpenAI Chat Completions、OpenAI Responses、Anthropic Messages 三种流式协议，内置 macOS Seatbelt（`sandbox-exec`）终端沙箱与进程组无残留回收（`ProcessGroupGuard`）。
4. **操作层（`clients/`）**：
   - `clients/apple/`：macOS 原生 SwiftUI 客户端（`HarnessGroup.app`），统一通过 `harness-control` 控制层管理多集群节点与任务流，并内置菜单 **「检查版本更新…」**（对接 GitHub Actions CI/CD 自动发布的 GitHub Releases 一键下载、SHA-256 校验、原子替换并重启更新）。

## 目录结构

```text
HarnessGroup/
├── .github/workflows/        # macOS 客户端自动构建与 GitHub Release 发布流水线
├── buf.yaml / buf.gen.yaml   # Buf 协议检查与 6 语言代码生成配置
├── proto/harness/v1/         # 唯一协议源 (types / execution / catalog_cluster / tunnel)
├── gen/                      # 自动生成的协议 SDK (go / rust / ts / swift / kotlin / csharp)
├── control-plane/            # Go 无状态控制层服务 (harness-control)
├── worker/                   # Rust 无状态工作层 Cargo Workspace (harnessd)
└── clients/
    └── apple/                # macOS 原生客户端 (HarnessGroup.app)
```

## 快速构建与运行（macOS）

```bash
# 1. 生成全语言协议代码
make proto

# 2. 编译 Go 控制层 + Rust 工作层 + macOS 客户端应用包
make all

# 3. 运行全栈测试与端到端验证
make test
make e2e
```

### 启动方式

```bash
# 终端 1：启动无状态控制层（默认监听 :8080，SQLite 自动创建于 ./data/control.db）
./bin/harness-control --listen :8080 --data-dir ./data

# 终端 2：启动 macOS Rust 工作层反向连入控制层
./bin/harnessd worker --control-url http://127.0.0.1:8080 --labels os=macos,arch=arm64

# 终端 3：打开 macOS 客户端（默认连接 http://127.0.0.1:8080，也可添加多个远程控制层端点）
open ./dist/HarnessGroup.app
```

### 项目策略与 MCP（控制端 API v1.3）

升级时请同时更新控制端、Worker 和 macOS 客户端。旧版 Worker 没有新的权限检查。旧版控制端不支持按字段合并策略或在项目里明确关闭全部 MCP。

- 在「设置 → MCP」维护服务库。**升级后，旧服务不会自动成为默认服务**。要让继承默认设置的工作区使用某项服务，请编辑服务并勾选默认启用。
- 在「编辑工作区 → MCP 服务」选择继承默认、指定服务或全部关闭。原有非空列表继续生效。变更在下一次装配任务时生效。右栏「工作区 → MCP 服务」显示当前会话最近一次发现的工具及连接失败信息。
- Ask 模式下，主智能体与子智能体访问工作区及额外授权目录以外的文件、首次调用 MCP 工具时会请求批准。「允许一次」只适用本次调用，「本轮允许此工具」只在当前 Run 内对同名工具有效。内置强制拒绝和项目禁止前缀优先。只读和计划模式仅允许一组前台检查命令，禁止写文件、脱离沙箱、后台命令和启动 MCP。命令检查不能替代操作系统级隔离。

普通 `SubmitTurn` 会在派发时读取会话所属项目，按字段合并 `policyOverride`。未发送的字段继承项目配置，列表按整列替换。对无 presence 的 proto3 字段，显式零值、空字符串、空列表和关闭开关需同时列入 `policyOverrideFields`，使用 proto 字段名。以下请求片段只更改权限模式、关闭沙箱联网并清空目标，保留命令规则、路径和其他设置。

```json
{
  "policyOverride": {
    "permissionMode": "PERMISSION_MODE_ASK",
    "sandbox": { "allowNetwork": false },
    "goalCondition": ""
  },
  "policyOverrideFields": ["sandbox.allow_network", "goal_condition"]
}
```

`UpsertProject.updateFields` 可限定编辑范围。例如重命名只传 `["name"]`。修改 MCP 范围时同时更新 `["use_default_mcp_ids", "default_mcp_ids"]`。开关为 false 且列表为空表示继承服务的 `enabledByDefault`，开关为 true 且列表为空表示全部关闭。请求指定 `useMcpIdsOverride=true` 时，空列表禁用全部，非空列表在继承模式下指定本轮服务，在明确选择的工作区只能缩小范围。完整内联请求为独立执行包，在已登记的项目中仅使用获准的服务 ID 和控制端保存的连接配置。

### 任务恢复与产物留存

**升级顺序**　先升级控制端，再升级 Worker 和 macOS 客户端。新版 Worker 在握手时检查 `supports_run_ack`，遇到不支持逐 Run 确认的旧控制端会记录错误并退出。升级期间旧 Worker 仍使用旧确认机制。

- 发送新消息启动任务时清空 Todo。排队消息在实际接手会话时清空。「继续」、手动压缩和未回答输入的失败重试沿用原清单。模型调用 `todo_write` 传空数组可主动清空。子智能体有独立的清单和文件读取记录。其他智能体改动了已读文件后，写入前需要重新读取。
- 开启自动唤醒后，运行中的后台命令结束时会把结果送回模型。结束任务时已入队的结果也会写入会话。取消不会触发新一轮模型调用。
- 控制端按 Run 确认持久化的事件，并在终态和会话数据一起提交后确认提交版本。普通事件的未确认窗口达到 64 MiB 后，Worker 会放慢生产速度，保留未确认数据。重发依赖同一 Worker 进程仍在运行，控制端默认断线宽限期为 10 秒。超期后原运行可能已被判定为节点失联，迟到的提交会被拒绝。
- 首个审批决定保存后可重复提交相同决定。工作端重连时控制端自动补发，收到处理结果或运行结束后移除审批卡片。
- 单次运行最多交付 512 个文件。单文件上限取本次策略的 `maxArtifactBytes`，未设或非正值使用 512 MiB，最高 2 GiB。上传中断或服务端临时出错时，Worker 用同一 ID 重试一次。只有经最终提交确认的文件才列入会话产物。
- 产物默认保留 7 天。在 macOS 检查器的「产物」页点击「延长 7 天」可从原到期时间顺延。重复提交同一到期时间只生效一次。已过期文件无法续期或下载，清理器每 10 分钟检查一次。

运行 `make e2e` 可在本机用模拟模型验证后台唤醒、Todo、读写冲突、提交回滚、断线重发、审批和产物留存。故障注入仅操作测试进程和临时数据库。

### macOS 客户端自动发布与在线更新

- 当 `clients/apple/**` 或 `proto/**` 更新并推送到 `main` 分支时，GitHub Actions（`.github/workflows/macos-ui-release.yml`）自动构建 Universal（`arm64` + `x86_64`）版本的 `HarnessGroup.app`，生成 `HarnessGroup-macos.zip` 及 SHA-256 清单发布至 GitHub Releases。
- 在 macOS 客户端顶部菜单栏点击 **`HarnessGroup` -> `检查版本更新…`**（或快捷键 `⇧⌘U` / 侧边栏底部版本号按钮），即可检测最新 Release 并一键下载更新重启。
