import SwiftUI

struct StorageCleanupSheet: View {
    @EnvironmentObject private var store: EndpointStore
    @Environment(\.dismiss) private var dismiss

    let endpoint: EndpointConfig

    @State private var stats: StorageStatsDTO?
    @State private var loading = false
    @State private var cleaning = false
    @State private var errorMessage: String?
    @State private var lastResult: StorageCleanupResultDTO?

    @State private var cleanFinishedRunEvents = true
    @State private var cleanOrphanBlobs = true
    @State private var cleanExpiredArtifacts = true
    @State private var cleanAllCheckpoints = false
    @State private var vacuum = true

    private var hasAnyOptionSelected: Bool {
        cleanFinishedRunEvents || cleanOrphanBlobs || cleanExpiredArtifacts || cleanAllCheckpoints || vacuum
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack {
                VStack(alignment: .leading, spacing: 2) {
                    Text("清理控制层存储").font(.headline)
                    Text("\(endpoint.name) · \(endpoint.baseURL)")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                        .truncationMode(.middle)
                }
                Spacer()
                Button {
                    Task { await loadStats() }
                } label: {
                    Image(systemName: "arrow.clockwise")
                }
                .buttonStyle(.borderless)
                .disabled(loading || cleaning)
                .help("刷新统计")
            }
            .padding(.horizontal, 20)
            .padding(.vertical, 14)

            Divider()

            ScrollView {
                VStack(alignment: .leading, spacing: 14) {
                    if loading && stats == nil {
                        HStack(spacing: 10) {
                            ProgressView().controlSize(.small)
                            Text("正在读取控制层存储占用…").foregroundStyle(.secondary)
                        }
                        .frame(maxWidth: .infinity, alignment: .center)
                        .padding(.vertical, 32)
                    } else if let stats {
                        summarySection(stats)
                        cleanupOptionsSection(stats)
                    }

                    if let lastResult {
                        resultBanner(lastResult)
                    }

                    if let errorMessage {
                        Label(errorMessage, systemImage: "exclamationmark.triangle.fill")
                            .font(.callout)
                            .foregroundStyle(.red)
                            .textSelection(.enabled)
                    }
                }
                .padding(20)
            }

            Divider()

            HStack {
                Text("不会删除会话对话记录、项目配置、记忆或技能。")
                    .font(.caption)
                    .foregroundStyle(.secondary)
                Spacer()
                Button("关闭") { dismiss() }
                    .keyboardShortcut(.cancelAction)
                Button {
                    Task { await runCleanup() }
                } label: {
                    if cleaning {
                        HStack(spacing: 6) {
                            ProgressView().controlSize(.small)
                            Text("清理中…")
                        }
                    } else {
                        Text("开始清理")
                    }
                }
                .buttonStyle(.borderedProminent)
                .disabled(cleaning || loading || stats == nil || !hasAnyOptionSelected)
            }
            .padding(.horizontal, 20)
            .padding(.vertical, 12)
        }
        .frame(width: 520, height: 480)
        .task { await loadStats() }
    }

    @ViewBuilder
    private func summarySection(_ stats: StorageStatsDTO) -> some View {
        GroupBox("当前占用") {
            VStack(alignment: .leading, spacing: 6) {
                statRow("数据库总大小（含 WAL）", formatBytes(stats.totalDBBytes), bold: true)
                statRow("主库 / WAL", "\(formatBytes(stats.dbBytes)) / \(formatBytes(stats.walBytes))")
                statRow("会话记录（保留）", "\(stats.sessionsCount) 个会话 · \(formatBytes(stats.sessionsBytes))")
                if stats.activeRunEventsCount > 0 {
                    statRow("运行中任务事件（保留）", "\(stats.activeRunEventsCount) 条")
                }
            }
            .padding(.vertical, 4)
        }
    }

    @ViewBuilder
    private func cleanupOptionsSection(_ stats: StorageStatsDTO) -> some View {
        GroupBox("清理项目") {
            VStack(alignment: .leading, spacing: 10) {
                Toggle(isOn: $cleanFinishedRunEvents) {
                    VStack(alignment: .leading, spacing: 2) {
                        HStack {
                            Text("已完成任务的事件明细（run_events）")
                            Spacer()
                            Text("\(stats.finishedRunEventsCount) 条 · \(formatBytes(stats.finishedRunEventsBytes))")
                                .font(.caption.monospacedDigit())
                                .foregroundStyle(.secondary)
                        }
                        Text("最终结果已保存在会话中，清理不影响跨设备查看历史对话。")
                            .font(.caption)
                            .foregroundStyle(.secondary)
                    }
                }

                Toggle(isOn: $cleanOrphanBlobs) {
                    VStack(alignment: .leading, spacing: 2) {
                        HStack {
                            Text("孤立的文件快照块（orphan checkpoint_blobs）")
                            Spacer()
                            Text("\(stats.orphanCheckpointBlobsCount) 个 · \(formatBytes(stats.orphanCheckpointBlobsBytes))")
                                .font(.caption.monospacedDigit())
                                .foregroundStyle(.secondary)
                        }
                        Text("清理不再被任何检查点引用的残留文件内容。")
                            .font(.caption)
                            .foregroundStyle(.secondary)
                    }
                }
                .disabled(cleanAllCheckpoints)

                Toggle(isOn: $cleanExpiredArtifacts) {
                    VStack(alignment: .leading, spacing: 2) {
                        HStack {
                            Text("已过期的产物记录与文件（artifacts）")
                            Spacer()
                            Text("\(stats.expiredArtifactsCount) 个 · \(formatBytes(stats.expiredArtifactsBytes))")
                                .font(.caption.monospacedDigit())
                                .foregroundStyle(.secondary)
                        }
                        Text("立即回收已过期的临时产物，无需等待后台定时任务。")
                            .font(.caption)
                            .foregroundStyle(.secondary)
                    }
                }

                Divider()

                Toggle(isOn: $cleanAllCheckpoints) {
                    VStack(alignment: .leading, spacing: 2) {
                        HStack {
                            Text("清空全部历史文件检查点")
                            Spacer()
                            Text("\(stats.checkpointsCount) 个 · \(formatBytes(stats.checkpointBlobsBytes))")
                                .font(.caption.monospacedDigit())
                                .foregroundStyle(.orange)
                        }
                        Text("可选：释放文件修改回退快照占用的空间，不影响对话记录，但清空后无法通过检查点回退旧文件。")
                            .font(.caption)
                            .foregroundStyle(.secondary)
                    }
                }

                Toggle(isOn: $vacuum) {
                    VStack(alignment: .leading, spacing: 2) {
                        Text("压缩并回收磁盘空间（VACUUM + WAL 截断）")
                        Text("将删除记录后的空闲页真正归还给磁盘（本地与 Fly.io 卷均生效）。")
                            .font(.caption)
                            .foregroundStyle(.secondary)
                    }
                }
            }
            .padding(.vertical, 4)
        }
    }

    @ViewBuilder
    private func resultBanner(_ res: StorageCleanupResultDTO) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            Label("清理完成：释放 \(formatBytes(res.freedBytes))，当前数据库 \(formatBytes(res.after.totalDBBytes))", systemImage: "checkmark.circle.fill")
                .font(.callout.weight(.medium))
                .foregroundStyle(.green)
            Text("已删除事件 \(res.deletedRunEvents) 条、检查点 \(res.deletedCheckpoints) 个、快照块 \(res.deletedCheckpointBlobs) 个、过期产物 \(res.deletedArtifacts) 个。")
                .font(.caption)
                .foregroundStyle(.secondary)
            if let vacErr = res.vacuumError, !vacErr.isEmpty {
                Text("VACUUM 提示：\(vacErr)")
                    .font(.caption)
                    .foregroundStyle(.orange)
            }
        }
        .padding(10)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(Color.green.opacity(0.08), in: RoundedRectangle(cornerRadius: 8))
    }

    private func statRow(_ title: String, _ value: String, bold: Bool = false) -> some View {
        HStack {
            Text(title).foregroundStyle(.secondary)
            Spacer()
            Text(value)
                .font(bold ? .callout.monospacedDigit().weight(.semibold) : .callout.monospacedDigit())
        }
        .font(.callout)
    }

    private func formatBytes(_ bytes: Int64) -> String {
        ByteCountFormatter.string(fromByteCount: max(0, bytes), countStyle: .file)
    }

    private func loadStats() async {
        guard let client = store.client(for: endpoint.id) else {
            errorMessage = "控制层未连接，无法获取存储状态。"
            return
        }
        loading = true
        errorMessage = nil
        defer { loading = false }
        do {
            stats = try await client.fetchStorageStats()
        } catch let ConnectClientError.serverError(_, _, status) where status == 404 || status == 405 {
            errorMessage = "当前控制层版本尚未支持在线清理接口，请先升级该控制层后再试。"
        } catch {
            errorMessage = "获取存储状态失败：\(error.localizedDescription)"
        }
    }

    private func runCleanup() async {
        guard let client = store.client(for: endpoint.id) else {
            errorMessage = "控制层未连接，无法执行清理。"
            return
        }
        cleaning = true
        errorMessage = nil
        defer { cleaning = false }
        do {
            let options = StorageCleanupOptionsDTO(
                cleanFinishedRunEvents: cleanFinishedRunEvents,
                cleanOrphanBlobs: cleanOrphanBlobs,
                cleanExpiredArtifacts: cleanExpiredArtifacts,
                cleanAllCheckpoints: cleanAllCheckpoints,
                vacuum: vacuum
            )
            let result = try await client.cleanupStorage(options)
            lastResult = result
            stats = result.after
        } catch let ConnectClientError.serverError(_, _, status) where status == 404 || status == 405 {
            errorMessage = "当前控制层版本尚未支持在线清理接口，请先升级该控制层后再试。"
        } catch {
            errorMessage = "清理失败：\(error.localizedDescription)"
        }
    }
}
