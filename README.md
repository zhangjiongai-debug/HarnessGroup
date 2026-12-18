# HarnessGroup

控制面与工作面分离的三层无状态智能体集群系统（演进自单机版 HarnessStudio）。

## 三层架构概览

1. **协议契约层（`proto/` -> `gen/`）**：基于 Protobuf v3 与 ConnectRPC 统一定义接口契约，通过 `make proto`（`buf generate`）一键生成 **Go、Rust、TypeScript（Web 与鸿蒙共用）、Swift、Kotlin、C#** 六套强类型客户端/服务端代码。
2. **控制层（`control-plane/` — Go `harness-control`）**：进程完全无状态，单端口（HTTP/2 `h2c`）同时兼容 gRPC、ConnectRPC（Proto/JSON）、大产物 HTTP 流传输与静态 Web 服务；默认极简部署内嵌纯 Go SQLite（WAL），生产集群可无状态水平扩展；管理加密密钥库、Project/Memory/Skill/MCP 装配、Worker 反向隧道调度、SSH 远程部署与 K8s 环境模板。**控制层不做 LLM 代理网关**，仅在任务下发包内存态下发密钥由工作层直连模型厂商。
3. **工作层（`worker/` — Rust `harnessd`）**：完全无状态智能体执行核心，支持 OpenAI Chat Completions、OpenAI Responses、Anthropic Messages 三种流式协议，内置 macOS Seatbelt（`sandbox-exec`）终端沙箱与进程组无残留回收（`ProcessGroupGuard`），同时提供：
   - `harnessd worker`：主动反向连接控制层建立双向 gRPC 流隧道（内置 64MB 未确认事件环形重连缓冲）；
   - `harnessd local`：桌面端本机直连守护进程（通过 `0600` Unix Domain Socket / 本机令牌保护端点暴露与控制层完全同构的 `CatalogService` + `ExecutionService`，不绕道控制层原地操作本地目录）。
4. **操作层（`clients/` & `web-ui/`）**：
   - `clients/apple/`：macOS 原生 SwiftUI 双模式客户端（`HarnessGroup.app`），内置本机 `harnessd` 直连工作层，同时可挂载管理多个远程 `harness-control` 控制层节点。

## 目录结构

```text
HarnessGroup/
├── buf.yaml / buf.gen.yaml   # Buf 协议检查与 6 语言代码生成配置
├── proto/harness/v1/         # 唯一协议源 (types / execution / catalog_cluster / tunnel)
├── gen/                      # 自动生成的协议 SDK (go / rust / ts / swift / kotlin / csharp)
├── control-plane/            # Go 无状态控制层服务 (harness-control)
├── worker/                   # Rust 无状态工作层 Cargo Workspace (harnessd)
└── clients/
    └── apple/                # macOS 原生双模式客户端 (HarnessGroup.app)
```

## 快速构建与运行（macOS）

```bash
# 1. 生成全语言协议代码
make proto

# 2. 编译 Go 控制层 + Rust 工作层 + macOS 客户端应用包
make all

# 3. 运行全栈测试
make test
```

### 启动方式

- **方式 A：直接打开 macOS 客户端（单机本机直连 + 远程控制层双模式）**
  打开 `clients/apple/dist/HarnessGroup.app`，默认自动拉起本机 `harnessd local` 守护进程，也可在侧边栏「端点」中添加任意远程 `harness-control` 地址。
- **方式 B：本地启动控制层集群 + 远程模式 Worker**
  ```bash
  # 终端 1：启动无状态控制层（默认监听 :8080，SQLite 自动创建于 ./data/control.db）
  ./bin/harness-control --listen :8080 --data-dir ./data

  # 终端 2：启动 macOS Rust 工作层反向连入控制层
  ./bin/harnessd worker --control-url http://127.0.0.1:8080 --labels os=macos,arch=arm64
  ```
