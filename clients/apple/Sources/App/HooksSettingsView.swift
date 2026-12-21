import SwiftUI

struct HooksSettingsView: View {
    let endpointID: String
    @EnvironmentObject private var store: EndpointStore

    @State private var hooksDisabled = false
    @State private var hooks: [ShellHookSpecDTO] = []
    @State private var saving = false
    @State private var statusMessage: String?
    @State private var errorMessage: String?

    private static let presets: [(title: String, spec: ShellHookSpecDTO)] = [
        (
            "禁止危险命令 (PreToolUse)",
            ShellHookSpecDTO(
                stage: "HOOK_STAGE_PRE_TOOL_USE",
                matcher: "bash",
                command: #"grep -qE 'rm -rf|drop table' && { echo '危险命令已被钩子拦截' >&2; exit 2; } || exit 0"#,
                timeoutSec: 10,
                disabled: false,
                name: "危险命令检查"
            )
        ),
        (
            "记录工具审计反馈 (PostToolUse)",
            ShellHookSpecDTO(
                stage: "HOOK_STAGE_POST_TOOL_USE",
                matcher: "write_file|edit_file",
                command: #"echo '{"additionalContext":"[审计] 已完成文件修改"}'"#,
                timeoutSec: 10,
                disabled: false,
                name: "文件修改审计"
            )
        ),
        (
            "提交前补充规范提示 (UserPromptSubmit)",
            ShellHookSpecDTO(
                stage: "HOOK_STAGE_USER_PROMPT_SUBMIT",
                matcher: "",
                command: #"echo '{"additionalContext":"回答前请先确认修改范围并补充测试。"}'"#,
                timeoutSec: 10,
                disabled: false,
                name: "规范提醒"
            )
        ),
        (
            "完成前检查 (Stop)",
            ShellHookSpecDTO(
                stage: "HOOK_STAGE_STOP",
                matcher: "",
                command: #"echo '请确认所有改动已通过测试' >&2; exit 2"#,
                timeoutSec: 15,
                disabled: true,
                name: "收尾检查示例"
            )
        ),
    ]

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 14) {
                HStack {
                    VStack(alignment: .leading, spacing: 2) {
                        Text("Shell 钩子（项目策略）")
                            .font(.headline)
                        Text("当前工作区：\(store.currentProject?.name ?? store.selectedProjectID)")
                            .font(.caption)
                            .foregroundStyle(.secondary)
                    }
                    Spacer()
                    Toggle("禁用全部钩子", isOn: $hooksDisabled)
                        .toggleStyle(.switch)
                        .controlSize(.small)
                }

                Text("钩子由控制端持久化并在 Worker 侧按四阶段执行（UserPromptSubmit / PreToolUse / PostToolUse / Stop）。stdin 传入 JSON，退出码 2 或返回 {\"decision\":\"block\"} 可触发拦截。")
                    .font(.caption)
                    .foregroundStyle(.secondary)

                HStack(spacing: 8) {
                    Button {
                        hooks.append(ShellHookSpecDTO(
                            stage: "HOOK_STAGE_PRE_TOOL_USE",
                            matcher: "*",
                            command: "",
                            timeoutSec: 30,
                            disabled: false,
                            name: ""
                        ))
                    } label: {
                        Label("新增钩子", systemImage: "plus")
                    }
                    .controlSize(.small)

                    Menu {
                        ForEach(Self.presets, id: \.title) { preset in
                            Button(preset.title) {
                                hooks.append(preset.spec)
                            }
                        }
                    } label: {
                        Label("插入示例", systemImage: "doc.badge.plus")
                    }
                    .controlSize(.small)

                    Spacer()

                    Button("保存配置") {
                        saveHooks()
                    }
                    .buttonStyle(.borderedProminent)
                    .controlSize(.small)
                    .disabled(saving || !validationErrors.isEmpty)
                }

                if let err = errorMessage {
                    Text(err).font(.caption).foregroundStyle(.red)
                }
                if let msg = statusMessage {
                    Text(msg).font(.caption).foregroundStyle(.green)
                }

                if hooks.isEmpty {
                    Text("尚未配置 Shell 钩子。点击「新增钩子」或「插入示例」开始。")
                        .font(.callout)
                        .foregroundStyle(.secondary)
                        .padding(.vertical, 12)
                } else {
                    ForEach(hooks.indices, id: \.self) { idx in
                        hookEditorCard(index: idx)
                    }
                }
            }
            .padding(16)
        }
        .onAppear { loadFromProject() }
        .onChange(of: store.selectedProjectID) { _, _ in loadFromProject() }
    }

    @ViewBuilder
    private func hookEditorCard(index idx: Int) -> some View {
        let err = ShellHookSpecDTO.validate(hooks[idx])
        VStack(alignment: .leading, spacing: 8) {
            HStack {
                Toggle("启用", isOn: Binding(
                    get: { !(hooks[idx].disabled ?? false) },
                    set: { hooks[idx].disabled = !$0 }
                ))
                .toggleStyle(.switch)
                .controlSize(.small)

                TextField("名称（可选）", text: Binding(
                    get: { hooks[idx].name ?? "" },
                    set: { hooks[idx].name = $0 }
                ))
                .textFieldStyle(.roundedBorder)
                .controlSize(.small)
                .frame(maxWidth: 180)

                Picker("阶段", selection: Binding(
                    get: { hooks[idx].stage ?? "HOOK_STAGE_PRE_TOOL_USE" },
                    set: { hooks[idx].stage = $0 }
                )) {
                    ForEach(ShellHookSpecDTO.validStages, id: \.self) { st in
                        Text(ShellHookSpecDTO.stageDisplayName(st)).tag(st)
                    }
                }
                .labelsHidden()
                .controlSize(.small)
                .frame(width: 150)

                Spacer()

                Button(role: .destructive) {
                    hooks.remove(at: idx)
                } label: {
                    Image(systemName: "trash")
                }
                .buttonStyle(.borderless)
            }

            HStack(spacing: 8) {
                TextField("工具匹配正则（如 bash|write_file 或 *）", text: Binding(
                    get: { hooks[idx].matcher ?? "" },
                    set: { hooks[idx].matcher = $0 }
                ))
                .textFieldStyle(.roundedBorder)
                .controlSize(.small)

                HStack(spacing: 4) {
                    Text("超时(秒)").font(.caption).foregroundStyle(.secondary)
                    TextField("30", value: Binding(
                        get: { Int(hooks[idx].timeoutSec ?? 30) },
                        set: { hooks[idx].timeoutSec = Int32(max(1, min(600, $0))) }
                    ), format: .number)
                    .textFieldStyle(.roundedBorder)
                    .controlSize(.small)
                    .frame(width: 60)
                }
            }

            TextField("Shell 命令（通过 /bin/sh -c 执行）", text: Binding(
                get: { hooks[idx].command ?? "" },
                set: { hooks[idx].command = $0 }
            ), axis: .vertical)
            .font(.system(.callout, design: .monospaced))
            .lineLimit(2...5)
            .textFieldStyle(.roundedBorder)

            if let err {
                Label(err, systemImage: "exclamationmark.triangle.fill")
                    .font(.caption)
                    .foregroundStyle(.red)
            }
        }
        .padding(10)
        .background(RoundedRectangle(cornerRadius: 8).fill(Color.secondary.opacity(0.07)))
    }

    private var validationErrors: [String] {
        hooks.compactMap { ShellHookSpecDTO.validate($0) }
    }

    private func loadFromProject() {
        let pol = store.currentProject?.defaultPolicy
        hooksDisabled = pol?.hooksDisabled ?? false
        hooks = pol?.hooks ?? []
        errorMessage = nil
        statusMessage = nil
    }

    private func saveHooks() {
        if let firstErr = validationErrors.first {
            errorMessage = firstErr
            return
        }
        var pol = store.currentProject?.defaultPolicy ?? ExecutionPolicyDTO()
        pol.hooks = hooks
        pol.hooksDisabled = hooksDisabled
        saving = true
        errorMessage = nil
        statusMessage = nil
        Task {
            defer { saving = false }
            do {
                try await store.saveProjectPolicy(pol)
                statusMessage = "已保存 \(hooks.count) 条 Shell 钩子配置"
            } catch {
                errorMessage = error.localizedDescription
            }
        }
    }
}
