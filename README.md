<p align="center">
  <img src="clients/apple/Resources/HarnessGroup.png" alt="HarnessGroup" width="128">
</p>

<h1 align="center">HarnessGroup</h1>

控制面与工作面分离的三层无状态智能体集群系统（演进自单机版 HarnessStudio）。所有 UI 客户端操作均统一经过控制层下发与持久化。

## 三层架构概览

1. **协议契约层（`proto/` -> `gen/`）**：基于 Protobuf v3 与 ConnectRPC 统一定义接口契约，通过 `make proto`（`buf generate`）一键生成 **Go、Rust、TypeScript（Web 与鸿蒙共用）、Swift、Kotlin、C#** 六套强类型客户端/服务端代码。
2. **控制层（`control-plane/` — Go `harness-control`）**：单实例控制层，单端口（HTTP/2 `h2c`）同时兼容 gRPC、ConnectRPC（Proto/JSON）、大产物 HTTP 流传输与轻量 Web 状态页；内嵌纯 Go SQLite（WAL 读写分离），统一管理加密密钥库、Project/Memory/Skill/MCP 装配、Worker 反向隧道调度、SSH 远程部署与 K8s 环境模板。**控制层不做 LLM 代理网关**，仅在任务下发包内存态下发密钥由工作层直连模型厂商。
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

### 控制端访问、鉴权与单实例故障恢复边界

- 控制端默认接受回环地址、`localhost` 和 `--public-url` 中的主机名。远程部署时设置实际访问地址，例如 `--public-url https://control.example.com`，并让反向代理转发该 Host。
- **全链路鉴权（非回环部署必选）**：通过 `--auth-token`（或 `HARNESS_AUTH_TOKEN`）启用客户端/管理接口 Bearer Token 鉴权，通过 `--worker-auth-token`（或 `HARNESS_WORKER_AUTH_TOKEN`）校验 Worker 隧道握手 `WorkerHello.auth_token`。
- **单实例运行与恢复边界**：当前控制层的 Worker 反向隧道连接表、内存等待队列与 `EventBus` 均为单进程内存态，配合本地 SQLite WAL 实现单实例部署；控制层重启后会自动从 SQLite 恢复未完成任务状态并与重连的 Worker 对账，但**暂不支持多副本并发主动接管**（高可用多副本租约路由属于后续规划）。
- 默认拒绝带非空 `Origin` 的请求。浏览器接入时用 `--cors-allowed-origins https://app.example.com,https://admin.example.com` 逐个列出允许的来源，包含协议和非默认端口。原生客户端无需此参数。控制端尚未提供完整的用户鉴权，请限制网络访问并保护 Worker 隧道。
- 控制端、Worker 与 macOS 客户端需配套升级。QUIC 按会话、节点和用途签发 60 秒的连接票据，已有连接不受票据过期影响。端口映射为每条新连接重新取票。
- 升级前缺少工作区归属的检查点及换绑前的检查点保留为只读历史。切换项目或更换默认仓库会重置会话的 Git 工作区状态，请先保存未交付的改动。恢复时如缺少所需旧内容，整批写入会在派发前停止。

### 按用户 ID 恢复会话（macOS）

每次启动输入用户 ID。下次打开或升级客户端后，输入相同的 ID 即可恢复上次使用的控制端、项目和会话。ID 区分大小写，忽略首尾空白；它仅用于区分使用位置，不提供登录或访问隔离。请勿输入密码。

- 客户端保留原有控制端列表，启动时并行查询已配置的控制端。每个控制端在自己的 SQLite 数据库中按 ID 摘要保存会话引用和打开时间，客户端选择最近的一条并加载会话当前所属的项目。换设备时需先配置相同的控制端。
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

- 「设置 → 模型 → 多端对齐」可勾选至少两个已连接的控制端。按配置 ID 和唯一同名配置合并，保留各端已有 ID，不删除其他模型。冲突时逐项选用某个控制端的配置；多个默认模型需另选一个。点击「同步」后按端回读核对，若部分失败，处理提示后重新整合即可补齐差异。
- 对齐不会复制 API Key、ChatGPT 登录或计费凭据；新配置须在目标端单独设置密钥或登录。额外请求头会随配置复制，只应同步到可信控制端。
- 在「模型配置」编辑温度和额外请求头。请求头按普通配置保存，请将密钥填入专用密钥栏。保存后点「测试推理连接」，控制端会向配置的服务发送一次简短推理请求，可能产生费用。「获取模型列表」只查询元数据。任务推理仍由 Worker 直连模型服务。
- 在「设置 → 通用」选择通用辅助、专用压缩和评估器模型。配置通用辅助模型后，多条项目记忆会按当前请求筛选，轻量子任务用 `subagent(lightweight=true)`。压缩依次采用专用配置、同供应商压缩配置、通用辅助模型和主模型。未指定评估器时使用主模型，显式指定的评估器出错会报告目标未验证。
- 模型可调用 `compact`，在下一轮请求前统一压缩。摘要中的 `read_archive` 引用对应会话内从 1 开始的记录位置，`offset` 按字符从 0 开始。控制端在同一事务内保存原文和新历史。归档保留附件和工具结果，随会话占用存储。调用 `GetSession` 时提供 `archivePosition` 可取回一条原始消息。
- 目标栏可查询评估记录、暂停或恢复评估、清除目标。变更从下一次提交或继续生效，清除目标保留历史记录。每次运行默认连续阻止 8 次后暂停，可在通用设置调整。后台任务未结束时暂缓评估。Todo 按 6 轮提醒，仍有未完成项时，承诺下一步却停下会最多再提示两次。
- 高级工具开关只影响已注册工具。默认在计划与只读模式隐藏写入工具并拦截越权调用。整组都是已授权的文件读取、搜索或隔离只读子任务时，最多并行 4 项并按请求顺序回送。混入写入、审批、Todo 等状态变更时逐一执行。

### 模型缓存灰度开关

WebSocket 异常连接清理、团队来信增量投递、缓存熔断后的提醒分支修正和禁用子任务时的 ACP 配置剥离默认生效。其余候选项由服务进程的环境变量独立控制。设置为 `1` 启用，取消设置或改为 `0` 后重启相应进程可回退。切换前先等在途任务结束，团队投递确认需要配套更新控制端和 Worker。

| 进程 | 环境变量 | 启用后的行为 |
|---|---|---|
| Worker | `HG_CACHE_09`、`HG_CACHE_17` | 分别统一子任务角色别名、在预算耗尽且仍有待执行工具时本地暂停交接 |
| 控制端 | `HG_CACHE_22` | 按有效路由和请求参数复用工作流步骤，辅助推理按协议传递温度。首次切换会使旧版步骤键失效 |
| Worker | `HG_CACHE_32`、`HG_CACHE_33` | 分别校验 WS 增量中的上一轮输出、按模型配置和会话隔离重放元数据 |
| Worker | `HG_CACHE_34`、`HG_CACHE_35` | 分别排除冷启动和未报告的缓存读取、在超预算时优先裁去旧任务 |
| Worker | `HG_CACHE_37`、`HG_CACHE_38` | 分别记住已确认失效的加密推理项、保留纯图任务锚点 |
| Worker | `HG_CACHE_63` | 配置产物服务时提前分配工具日志 ID，同轮本地读取，交付成功后可跨轮下载 |
| Worker | `HG_CACHE_64`、`HG_CACHE_64_FREEZE` | 分别稳定记忆排序并隐藏 MCP 错误详情、冻结会话首块目录并继续用实时列表召回 |
| Worker | `HG_CACHE_65` | 旧版 Responses 与 Gemini 在前缀保护期间按状态变化追加目标和计划提示 |
| 控制端和 Worker | `HG_CACHE_66_PLAN` | 主会话规划和执行阶段使用相同的初始工具表，写操作仍受只读门禁约束。MCP 改为按需连接，规划期仅传服务 ID 和名称 |
| Worker | `HG_CACHE_66_BATCH` | Anthropic 和 Chat Completions 对旧工具结果按高低水位批量压缩 |

在仓库根目录运行 `python3 scripts/batch5_replay.py` 可逐项回放本地模拟请求。运行 `python3 scripts/batch5_usage.py <Worker日志路径>` 可按模型、调用类型、输入长度和轮次汇总单份诊断日志。对照同配置的真实用量后再扩大范围，发现无合理解释的调用增加、历史前缀提前变化或未缓存输入上升时关闭对应开关。

### 项目任务与团队（D01～D03）

同步更新控制端、Worker 和 macOS。队友只派发到声明 `collaboration=v1` 的 Worker。反向代理需转发 `POST /api/v1/collaboration`，沿用控制端的客户端访问限制。控制端用单进程调度和 SQLite 保存各项目的任务图、队友、消息及计划历史。

- 在「任务」新增项目任务、加依赖、重置或删除。编辑依赖前先重置已认领任务。下游任务已被认领时，从下游开始重置。主模型通过「设置」里的「启用任务图工具」访问任务，启用团队工具也包含这组工具。
- 在「团队」填写名称和职责，可指定工作树名、初始指令及是否先审计划。创建后队友会自动认领就绪任务，可能产生推理费用。填写了工作树名的任务只自动交给同名工作树的队友。每位队友使用专属会话和项目默认工作区，独立保存改动，非 Git 项目用私有临时目录和本地 Git 快照跨轮恢复。不会自动合并至主会话。
- 「团队」可发信、查历史和停止队友。空闲时不占 Worker 执行槽。启用团队工具后，每轮按主会话取最多 8 条未确认来信，确认进度保存在项目看板中，完整记录可通过 `list_teammates` 查询。运行中断时可发信重试，停止会释放未完成任务。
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

### macOS 客户端自动发布与在线更新

- 当 `clients/apple/**` 或 `proto/**` 更新并推送到 `main` 分支时，GitHub Actions（`.github/workflows/macos-ui-release.yml`）自动构建 Apple Silicon（`arm64`）版本的 `HarnessGroup.app`，生成 `HarnessGroup-macos.zip` 及 SHA-256 清单发布至 GitHub Releases。
- 在 macOS 客户端顶部菜单栏点击 **`HarnessGroup` -> `检查版本更新…`**（或快捷键 `⇧⌘U` / 侧边栏底部版本号按钮），即可检测最新 Release 并一键下载更新重启。
