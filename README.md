<p align="center">
  <img src="clients/apple/Resources/HarnessGroup.png" alt="HarnessGroup" width="128">
</p>

<h1 align="center">HarnessGroup</h1>

控制面与工作面分离的智能体集群系统（演进自单机版 HarnessStudio）。客户端通过独立目录发现控制端，集群操作仍由控制端下发与持久化。

## 架构概览

**配置与服务发现（`server/` — Go `harness-server`）**：提供共享的控制端地址簿与全局统一的模型配置中心（含 AES-256-GCM 加密的 API 密钥、余额凭据与 ChatGPT OAuth 凭证），使用独立的 SQLite 数据库（`server.db`）。只负责配置与目录发现，不代理任务推理流量。

1. **协议契约层（`proto/` -> `gen/`）**：基于 Protobuf v3 与 ConnectRPC 统一定义接口契约，通过 `make proto`（`buf generate`）一键生成 **Go、Rust、TypeScript（Web 与鸿蒙共用）、Swift、Kotlin、C#** 六套强类型客户端/服务端代码。
2. **控制层（`control-plane/` — Go `harness-control`）**：进程完全无状态，单端口（HTTP/2 `h2c`）同时兼容 gRPC、ConnectRPC（Proto/JSON）、大产物 HTTP 流传输与静态 Web 服务；每次启动时从 `harness-server` 拉取模型配置数据保存在内存中，**不再将模型配置持久化到控制端 SQLite（`control.db`）**；统一管理 Project/Memory/Skill/MCP 装配、Worker 反向隧道调度、SSH 远程部署与 K8s 环境模板。**控制层不做 LLM 代理网关**，仅在任务下发包内存态下发密钥由工作层直连模型厂商。
3. **工作层（`worker/` — Rust `harnessd`）**：完全无状态智能体执行核心，主动反向连接控制层建立双向 gRPC 流隧道（内置 64MB 未确认事件环形重连缓冲），支持 OpenAI Chat Completions、OpenAI Responses、Anthropic Messages 三种流式协议，内置 macOS Seatbelt（`sandbox-exec`）终端沙箱与进程组无残留回收（`ProcessGroupGuard`）。
4. **操作层（`clients/`）**：
   - `clients/apple/`：macOS 原生 SwiftUI 客户端（`HarnessGroup.app`），统一通过 `harness-control` 控制层管理多集群节点与任务流，并内置菜单 **「检查版本更新…」**（对接 GitHub Actions CI/CD 自动发布的 GitHub Releases 一键下载、SHA-256 校验、原子替换并重启更新）。

## 目录结构

```text
HarnessGroup/
├── .github/workflows/        # 各组件自动构建与 GitHub Release 发布流水线
├── buf.yaml / buf.gen.yaml   # Buf 协议检查与 6 语言代码生成配置
├── proto/harness/v1/         # 唯一协议源 (types / execution / catalog_cluster / tunnel)
├── gen/                      # 自动生成的协议 SDK (go / rust / ts / swift / kotlin / csharp)
├── server/                   # Go 控制端目录 (harness-server)
├── control-plane/            # Go 无状态控制层服务 (harness-control)
├── worker/                   # Rust 无状态工作层 Cargo Workspace (harnessd)
└── clients/
    └── apple/                # macOS 原生客户端 (HarnessGroup.app)
```

## 快速构建与运行（macOS）

```bash
# 1. 生成全语言协议代码
make proto

# 2. 编译 Go 目录服务、控制层 + Rust 工作层 + macOS 客户端应用包
make all

# 3. 运行全栈测试与端到端验证
make test
make e2e
```

### 启动方式

```bash
# 终端 1：启动目录与模型配置服务（单独编译：make server，SQLite 自动创建于 ./data/server.db）
./bin/harness-server --listen 127.0.0.1:8090 --data-dir ./data

# 终端 2：启动无状态控制层（启动时从 harness-server 拉取模型配置至内存）
./bin/harness-control --listen :8080 --data-dir ./data --server-url http://127.0.0.1:8090

# 终端 3：启动 macOS Rust 工作层反向连入控制层
./bin/harnessd worker --control-url http://127.0.0.1:8080 --labels os=macos,arch=arm64

# 终端 4：打开 macOS 客户端，输入用户 ID 后在「集群管理」添加控制层
open ./dist/HarnessGroup.app
```

### 配置 harness-server 与控制端

- 应用启动时从本机 `~/Library/Application Support/HarnessGroup/server.json` 读取目录地址和可选令牌（文件权限 `0600`，首次默认 `http://127.0.0.1:8090`）。在 **设置 → 集群管理** 修改并点「保存并连接」。目录不可达时可以从工作台直接进入这里，不会回退到旧本机控制端。
- 新目录为空。在「添加控制层 → 填入地址」选择本机 `http://127.0.0.1:8080`、旧版 `endpoints.json` 中的某一项，或手动输入名称和地址后保存。旧文件不会自动上传或删除。**地址由客户端直连**，远程集群请填写从各客户端可达的地址，而不是目录服务器的 `localhost`。
- 控制端名称、地址和稳定 ID 保存在目录服务器 `--data-dir` 下的 `server.db`。编辑、移除对共享目录生效，其他客户端点「刷新目录」或重启可见。删除最后一项后目录仍为空，删除不会清除控制端上的项目和会话。迁移服务器时请保留该数据库。
- 默认仅监听本机。远程部署时可通过 `--listen` 指定监听地址（例如 `:8080`），建议通过受信任的 HTTPS 反向代理暴露并限制访问范围。
- 本地验证：`(cd server && go test -race ./...)` 检查目录接口与持久化。macOS 上 `make test-directory` 使用临时目录和两个回环控制端，验证真实 Swift 客户端的发现、重连、增删改和鉴权失败。
- HTTP API：`GET /api/v1/controls` 查询，`POST /api/v1/controls` 新增，`PUT /api/v1/controls/{id}` 修改，`DELETE /api/v1/controls/{id}` 删除。写入内容为 `application/json`，例如 `{"name":"本机","baseURL":"http://127.0.0.1:8080"}`。成功返回完整列表，重复地址返回 409。启用令牌时需要 `Authorization: Bearer <token>`。

### 按用户 ID 恢复会话（macOS）

每次启动输入用户 ID。下次打开或升级客户端后，输入相同的 ID 即可恢复上次使用的控制端、项目和会话。ID 区分大小写，忽略首尾空白；它仅用于区分使用位置，不提供登录或访问隔离。请勿输入密码。

- 客户端先从 harness-server 获取列表，输入用户 ID 后并行查询目录中的控制端。每个控制端在自己的 SQLite 数据库中按 ID 摘要保存会话引用和打开时间，客户端选择最近的一条并加载会话当前所属的项目。换设备时配置同一个 harness-server 即可。
- 请同时更新客户端与控制端。首次使用或原会话已删除时沿用默认选择逻辑。部分端点不可达时，自动回退不会覆盖记录；主动切换会话或发送消息时再保存。点击通知时优先打开通知指定的会话。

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
- 待办按步骤记录执行结果。最后一批前台验证工具可同轮调用 `todo_write` 并设置 `complete_on_success=true`。已有进行中步骤时可省略 `todos`。运行结束后，缺少完成凭据的步骤显示“未确认”，未开始的步骤仍为待办。失败、受阻、待确认、暂停及中止会分别显示，悬停可查看说明。总结正文不参与待办判定。
- 核验 GitHub 发布时，在等待构建的前台 `bash` 调用中传入 `verify_release`，格式为 `owner/repo workflow.yml tag asset1,asset2 [完整提交 SHA 或 @仓库目录]`，默认取工作区 HEAD。命令成功后 Worker 在相同沙箱和授权范围内通过 `gh api` 核对工作流、标签、正式发布及所有指定附件。需要可用的 GitHub CLI 和联网权限。检查不调用模型，不能读取结果时保留“未确认”。
- 开启自动唤醒后，运行中的后台命令结束时会把结果送回模型。结束任务时已入队的结果也会写入会话。取消不会触发新一轮模型调用。
- 控制端按 Run 确认持久化的事件，并在终态和会话数据一起提交后确认提交版本。普通事件的未确认窗口达到 64 MiB 后，Worker 会放慢生产速度，保留未确认数据。重发依赖同一 Worker 进程仍在运行，控制端默认断线宽限期为 10 秒。超期后原运行可能已被判定为节点失联，迟到的提交会被拒绝。
- 首个审批决定保存后可重复提交相同决定。工作端重连时控制端自动补发，收到处理结果或运行结束后移除审批卡片。
- 单次运行最多交付 512 个文件。单文件上限取本次策略的 `maxArtifactBytes`，未设或非正值使用 512 MiB，最高 2 GiB。上传中断或服务端临时出错时，Worker 用同一 ID 重试一次。只有经最终提交确认的文件才列入会话产物。
- 产物默认保留 7 天。在 macOS 检查器的「产物」页点击「延长 7 天」可从原到期时间顺延。重复提交同一到期时间只生效一次。已过期文件无法续期或下载，清理器每 10 分钟检查一次。

运行 `make e2e` 可在本机用模拟模型验证后台唤醒、Todo、读写冲突、提交回滚、断线重发、审批和产物留存。故障注入仅操作测试进程和临时数据库。

### 模型、目标与工具（M01～M08）

升级时一起更新控制端、Worker 和 macOS 客户端。新增的协议字段、归档回查和运行中令牌刷新需要双方支持。

- 「设置 → 模型」统一读写 `harness-server` 的 SQLite 数据库（`server.db`），所有控制端在启动时（通过 `--server-url` 或 `HARNESS_SERVER_URL`）从 `harness-server` 拉取模型配置至内存中，不再持久化到控制端本地 `control.db`；模型在 `harness-server` 更新后也会自动通知在线控制端刷新内存缓存。
- 「设置 → 模型 → 从控制端迁移…」可将指定控制端历史 SQLite（`control.db`）中的全部模型配置（含 API 密钥、余额凭据与 ChatGPT 登录凭证）一键迁移并加密保存到 `harness-server` 的 SQLite 数据库中。
- 在「模型配置」编辑温度和额外请求头。请求头按普通配置保存，请将密钥填入专用密钥栏。保存后点「测试推理连接」，控制端会向配置的服务发送一次简短推理请求，可能产生费用。「获取模型列表」只查询元数据。任务推理仍由 Worker 直连模型服务。
- 在「设置 → 通用」选择通用辅助、专用压缩和评估器模型。配置通用辅助模型后，多条项目记忆会按当前请求筛选，轻量子任务用 `subagent(lightweight=true)`。压缩依次采用专用配置、同供应商压缩配置、通用辅助模型和主模型。未指定评估器时使用主模型，显式指定的评估器出错会报告目标未验证。
- 模型可调用 `compact`，在下一轮请求前统一压缩。摘要中的 `read_archive` 引用对应会话内从 1 开始的记录位置，`offset` 按字符从 0 开始。控制端在同一事务内保存原文和新历史。归档保留附件和工具结果，随会话占用存储。调用 `GetSession` 时提供 `archivePosition` 可取回一条原始消息。
- 目标栏可查询评估记录、暂停或恢复评估、清除目标。变更从下一次提交或继续生效，清除目标保留历史记录。每次运行默认连续阻止 8 次后暂停，可在通用设置调整。后台任务未结束时暂缓评估。Todo 按 6 轮提醒，仍有未完成项时，承诺下一步却停下会最多再提示两次。
- 高级工具开关只影响已注册工具。计划与只读模式隐藏写入工具并拦截越权调用。整组都是已授权的文件读取、搜索或隔离只读子任务时，最多并行 4 项并按请求顺序回送。混入写入、审批、Todo 等状态变更时逐一执行。

### 项目任务与团队（D01～D03）

同步更新控制端、Worker 和 macOS。队友只派发到声明 `collaboration=v1` 的 Worker。反向代理需转发 `POST /api/v1/collaboration`，沿用控制端的客户端访问限制。控制端用单进程调度和 SQLite 保存各项目的任务图、队友、消息及计划历史。

- 在「任务」新增项目任务、加依赖、重置或删除。编辑依赖前先重置已认领任务。下游任务已被认领时，从下游开始重置。主模型通过「设置」里的「启用任务图工具」访问任务，启用团队工具也包含这组工具。
- 在「团队」填写名称和职责，可指定工作树名、初始指令及是否先审计划。创建后队友会自动认领就绪任务，可能产生推理费用。填写了工作树名的任务只自动交给同名工作树的队友。每位队友使用专属会话和项目默认工作区，独立保存改动，非 Git 项目用私有临时目录和本地 Git 快照跨轮恢复。不会自动合并至主会话。
- 「团队」可发信、查历史和停止队友。空闲时不占 Worker 执行槽。队友来信在启用了团队工具的主模型下一轮请求中显示最近 8 条，完整记录可通过 `list_teammates` 查询。运行中断时可发信重试，停止会释放未完成任务。
- 在「团队」或「审批」查看计划、填写意见并批准或驳回。审批绑定队友、任务和提交版本。获批后由新一轮执行继续工作。计划阶段禁止命令、文件改写、委派和完成任务。

本地联调可运行 `python3 scripts/e2e_d01_d03.py`。默认使用 `bin/harness-control` 和 `bin/harnessd`，可通过 `HG_CONTROL` 和 `HG_WORKER` 指定路径。

### macOS 余额、语音输入和后台通知（U01～U03）

先更新控制端，再更新 macOS 客户端。本批不要求更新 Worker。远程控制端建议使用受信任的 HTTPS 地址。

- **余额查询**　在「设置 → 模型」中保存千问或 xAI 模型，再在该模型下单独保存余额凭据。千问使用阿里云 AccessKey ID 和 AccessKey Secret，显示阿里云账户可用金额。xAI 使用 Team ID 和 Management Key，按账单预览中的预付额度和已用额度计算剩余美元金额。请仅授予查询所需的读取权限。凭据在控制端按模型加密存储，可单独清除，更换服务地址、接口类型或删除模型时一并清除。打开输入框的模型菜单查看余额。未配置、查询不可用和零金额分别显示。
- **语音输入**　在控制端配置带 API 密钥的千问模型后点击输入框的麦克风。优先使用当前选中的千问模型，否则使用列表中第一个有密钥的千问配置。最长录制 3 分钟，停止后经控制端调用千问 `qwen-audio-3.1-asr-flash`。识别文字追加到草稿，需自行发送。静音和录音期间取消都不会上传音频。转写期间取消会终止等待并丢弃结果，已发出的请求可能已被处理。
- **文字辅助**　识别时会附带界面词、工作区名称、会话标题和部分草稿。可在「设置 → 通用 → 语音与通知」另行开启窗口辅助并授权 macOS 辅助功能。启用后会尝试读取上一个前台应用的窗口标题和选中文字，跳过可识别的敏感字段。请勿选中私密内容。未授权时跳过窗口文字，服务拒绝上下文时可退回仅音频转写。
- **后台通知**　在同一设置区开启并允许 macOS 通知。应用运行于后台时，已跟踪的任务完成或失败会通知，点击可返回原控制端、项目和会话。暂停和取消不通知。切换会话或端点后，客户端会定期查询仍在运行的任务。退出应用后不继续跟踪。

本地回归可运行 `(cd control-plane && go test ./...)` 和 `bash clients/apple/scripts/run_tests.sh`。macOS 上运行 `(cd control-plane && go test -count=1 -tags desktopintegration ./internal/rpc -run "^TestDesktopIntegration$" -v)` 可启动两个临时回环控制端，用 Swift 客户端验证余额、语音降级、取消和通知跳转。厂商请求使用模拟响应。

实机验收可试读「在 HarnessGroup 工作区运行 Go tests，再检查 SwiftUI 界面」，对比开启与拒绝窗口辅助时的草稿。另测试录音中取消、静音录制和切换会话。通知验收可分别提交成功与失败任务，切换端点后将应用移到后台，点击通知检查会话定位，再断线重连检查是否重复提醒。

### harness-server 自动发布

`.github/workflows/server-release.yml` 在 `main` 或 `release-server` 上目录服务、版本脚本或该工作流变更时自动运行，也可手动触发。执行 Go 检查和测试，交叉构建 macOS / Linux 的 arm64、amd64 包，并发布 `server-v*` GitHub Release、SHA-256、manifest 和 `latest-channels/HarnessGroup-server-latest.json`。`server/VERSION` 使用 `主.次` 自动递增补丁版本。由 `main` 发布成功后自动快进 `release-server`；若在发布分支单独改动，请先合回 `main`，以免产生分叉。

### macOS 客户端自动发布与在线更新

- 当 `clients/apple/**` 或 `proto/**` 更新并推送到 `main` 分支时，GitHub Actions（`.github/workflows/macos-ui-release.yml`）自动构建 Universal（`arm64` + `x86_64`）版本的 `HarnessGroup.app`，生成 `HarnessGroup-macos.zip` 及 SHA-256 清单发布至 GitHub Releases。
- 在 macOS 客户端顶部菜单栏点击 **`HarnessGroup` -> `检查版本更新…`**（或快捷键 `⇧⌘U` / 侧边栏底部版本号按钮），即可检测最新 Release 并一键下载更新重启。
