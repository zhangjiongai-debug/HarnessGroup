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

### macOS 客户端自动发布与在线更新

- 当 `clients/apple/**` 或 `proto/**` 更新并推送到 `main` 分支时，GitHub Actions（`.github/workflows/macos-ui-release.yml`）自动构建 Universal（`arm64` + `x86_64`）版本的 `HarnessGroup.app`，生成 `HarnessGroup-macos.zip` 及 SHA-256 清单发布至 GitHub Releases。
- 在 macOS 客户端顶部菜单栏点击 **`HarnessGroup` -> `检查版本更新…`**（或快捷键 `⇧⌘U` / 侧边栏底部版本号按钮），即可检测最新 Release 并一键下载更新重启。
