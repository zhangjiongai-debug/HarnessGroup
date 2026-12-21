import SwiftUI

/// 项目选择器：从输入框上方按钮向上弹出的深色卡片（搜索 + 新建项目 + 项目列表），与 HarnessStudio 的工作区选择器一致。
struct ComposerProjectPopover: View {
    @EnvironmentObject private var store: EndpointStore
    var selectedEndpointID: String
    var selectedProjectID: String?
    var isChatOnly: Bool = false
    var onSelectChatOnly: (() -> Void)? = nil
    var onSelect: (String, String) -> Void
    var onCreateProject: () -> Void
    var onClose: () -> Void

    @State private var searchText = ""
    @FocusState private var searchFocused: Bool

    private static let rowHeight: CGFloat = 36
    private static let maxVisibleRows = 8
    private static let pickerText = Color.white
    private static let pickerSecondary = Color(white: 0.56)

    private var filteredProjects: [ScopedProject] {
        let visible = store.allVisibleProjects
        let keyword = searchText.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !keyword.isEmpty else { return visible }
        return visible.filter {
            $0.project.name.localizedCaseInsensitiveContains(keyword)
                || $0.endpointName.localizedCaseInsensitiveContains(keyword)
        }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            searchField
            hairline.padding(.vertical, 6)
            if let onSelectChatOnly {
                chatOnlyRow(onSelectChatOnly)
                hairline.padding(.vertical, 6)
            }
            newProjectRow
            hairline.padding(.vertical, 6)
            projectList
        }
        .padding(14)
        .frame(width: 320)
        .background(
            RoundedRectangle(cornerRadius: 12, style: .continuous)
                .fill(Color(red: 0x1C / 255, green: 0x1C / 255, blue: 0x1E / 255))
                .shadow(color: .black.opacity(0.45), radius: 18, y: 8)
        )
        .overlay(
            RoundedRectangle(cornerRadius: 12, style: .continuous)
                .strokeBorder(Color.white.opacity(0.12), lineWidth: 1)
        )
        .environment(\.colorScheme, .dark)
        .onExitCommand { onClose() }
    }

    private var hairline: some View {
        Rectangle().fill(Color.white.opacity(0.09)).frame(height: 1)
    }

    private var searchField: some View {
        HStack(spacing: 8) {
            Image(systemName: "magnifyingglass")
                .font(.system(size: 13))
                .foregroundStyle(Self.pickerSecondary)
            TextField("搜索项目", text: $searchText)
                .textFieldStyle(.plain)
                .font(.callout)
                .foregroundStyle(Self.pickerText)
                .focused($searchFocused)
                .onExitCommand { onClose() }
        }
        .padding(.horizontal, 10)
        .frame(height: 32)
        .background(RoundedRectangle(cornerRadius: 8, style: .continuous).fill(Color.white.opacity(0.06)))
        .padding(.bottom, 4)
        .onAppear { searchFocused = true }
    }

    private func chatOnlyRow(_ action: @escaping () -> Void) -> some View {
        Button(action: action) {
            HStack(spacing: 10) {
                Image(systemName: isChatOnly ? "bubble.left.fill" : "bubble.left")
                    .font(.system(size: 13, weight: .medium))
                    .foregroundStyle(isChatOnly ? Color.white : Self.pickerSecondary)
                    .frame(width: 20)
                VStack(alignment: .leading, spacing: 1) {
                    Text("纯聊天（不绑定项目）")
                        .font(.callout)
                        .foregroundStyle(Self.pickerText)
                    Text("不载入工具、仓库、规则、技能、记忆与 MCP")
                        .font(.caption2)
                        .foregroundStyle(Self.pickerSecondary)
                }
                Spacer(minLength: 8)
                if isChatOnly {
                    Image(systemName: "checkmark")
                        .font(.system(size: 11, weight: .semibold))
                        .foregroundStyle(Color.white)
                }
            }
            .padding(.horizontal, 10)
            .padding(.vertical, 6)
            .background(
                RoundedRectangle(cornerRadius: 7, style: .continuous)
                    .fill(isChatOnly ? Color.white.opacity(0.11) : .clear)
            )
            .contentShape(Rectangle())
            .hoverFill(RoundedRectangle(cornerRadius: 7, style: .continuous), opacity: 0.08)
        }
        .buttonStyle(.plain)
    }

    private var newProjectRow: some View {
        Button(action: onCreateProject) {
            HStack(spacing: 10) {
                Image(systemName: "folder.badge.plus")
                    .font(.system(size: 13, weight: .medium))
                    .foregroundStyle(Self.pickerSecondary)
                    .frame(width: 20)
                Text("新建项目")
                    .font(.callout)
                    .foregroundStyle(Self.pickerText)
                Spacer(minLength: 8)
            }
            .padding(.horizontal, 10)
            .frame(height: Self.rowHeight)
            .contentShape(Rectangle())
            .hoverFill(RoundedRectangle(cornerRadius: 7, style: .continuous), opacity: 0.08)
        }
        .buttonStyle(.plain)
    }

    @ViewBuilder private var projectList: some View {
        let projects = filteredProjects
        if projects.isEmpty {
            Text(searchText.trimmingCharacters(in: .whitespaces).isEmpty ? "还没有项目" : "没有匹配的项目")
                .font(.callout)
                .foregroundStyle(Self.pickerSecondary)
                .padding(.horizontal, 10)
                .padding(.vertical, 10)
        } else if projects.count > Self.maxVisibleRows {
            ScrollView {
                VStack(alignment: .leading, spacing: 0) {
                    ForEach(projects) { projectRow($0) }
                }
            }
            .frame(height: Self.rowHeight * CGFloat(Self.maxVisibleRows))
        } else {
            VStack(alignment: .leading, spacing: 0) {
                ForEach(projects) { projectRow($0) }
            }
        }
    }

    private func projectRow(_ scoped: ScopedProject) -> some View {
        let project = scoped.project
        let selected = selectedEndpointID == scoped.endpointID && selectedProjectID == project.id
        return Button {
            onSelect(scoped.endpointID, project.id)
        } label: {
            HStack(spacing: 10) {
                Image(systemName: selected ? "folder.fill" : "folder")
                    .font(.system(size: 13, weight: .medium))
                    .foregroundStyle(selected ? Color.white : Self.pickerSecondary)
                    .frame(width: 20)
                Text(project.name)
                    .font(.callout)
                    .foregroundStyle(Self.pickerText)
                    .lineLimit(1)
                    .truncationMode(.middle)
                Spacer(minLength: 8)
                if store.endpoints.count > 1 {
                    Text(scoped.endpointName)
                        .font(.caption2)
                        .foregroundStyle(Self.pickerSecondary)
                        .lineLimit(1)
                }
                if selected {
                    Image(systemName: "checkmark")
                        .font(.system(size: 11, weight: .semibold))
                        .foregroundStyle(Color.white)
                }
            }
            .padding(.horizontal, 10)
            .frame(height: Self.rowHeight)
            .background(
                RoundedRectangle(cornerRadius: 7, style: .continuous)
                    .fill(selected ? Color.white.opacity(0.11) : .clear)
            )
            .hoverFill(RoundedRectangle(cornerRadius: 7, style: .continuous), opacity: 0.08)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
    }
}
