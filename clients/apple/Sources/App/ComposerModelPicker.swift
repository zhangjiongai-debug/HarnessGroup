import SwiftUI

struct ModelButtonBounds: PreferenceKey {
    static let defaultValue: Anchor<CGRect>? = nil
    static func reduce(value: inout Anchor<CGRect>?, nextValue: () -> Anchor<CGRect>?) {
        value = nextValue() ?? value
    }
}

private extension ModelProfileDTO {
    var showsReasoning: Bool { kind.supportsReasoning }
}

struct ComposerModelButton: View {
    @EnvironmentObject private var store: EndpointStore
    @Binding var isPresented: Bool
    @State private var hovering = false

    var body: some View {
        let profile = store.modelProfiles.first { $0.id == store.selectedModelProfileID }
        let title = profile?.pickerTitle(endpointID: store.modelCacheScope()) ?? "选择模型"
        Button {
            withAnimation(.easeOut(duration: 0.12)) { isPresented.toggle() }
        } label: {
            HStack(spacing: 6) {
                HStack(spacing: 5) {
                    if store.priorityOverride == true {
                        Image(systemName: "bolt.fill").foregroundStyle(.yellow).accessibilityLabel("Priority")
                    }
                    Text(title).truncationMode(.middle)
                    if let profile, profile.showsReasoning {
                        Text(store.reasoningLevel(for: profile).title).foregroundStyle(.secondary).fixedSize()
                    }
                }
                Image(systemName: "chevron.down").font(.system(size: 9, weight: .semibold)).foregroundStyle(.secondary)
            }
            .font(.callout).lineLimit(1)
            .padding(.horizontal, 10).padding(.vertical, 5)
            .background(Color.primary.opacity(hovering || isPresented ? 0.08 : 0), in: Capsule())
            .contentShape(Capsule())
        }
        .buttonStyle(.plain)
        .anchorPreference(key: ModelButtonBounds.self, value: .bounds) { $0 }
        .onHover { hovering = $0 }
        .disabled(!store.isConnected || store.loadingSession)
        .accessibilityIdentifier("composer-model-button")
        .help(profile.map {
            "当前模型：\($0.name) · \(title)" + ($0.showsReasoning ? " · 思考级别 \(store.reasoningLevel(for: $0).title)" : "")
                + (store.priorityOverride == true ? " · Priority" : "")
        } ?? "选择模型")
    }
}

private struct PickerCard: ViewModifier {
    func body(content: Content) -> some View {
        let shape = RoundedRectangle(cornerRadius: 12, style: .continuous)
        content
            .background(
                shape.fill(Color(red: 28 / 255, green: 28 / 255, blue: 30 / 255))
                    .shadow(color: .black.opacity(0.45), radius: 18, y: 8)
            )
            .overlay(shape.strokeBorder(.white.opacity(0.12)).allowsHitTesting(false))
    }
}

private struct PickerRow: ButtonStyle {
    var selected = false
    var highlighted = false
    var height: CGFloat = 36
    @State private var hovering = false

    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .padding(.horizontal, 10)
            .frame(height: height)
            .background(
                .white.opacity(selected ? 0.11 : (hovering || highlighted ? 0.08 : 0)),
                in: RoundedRectangle(cornerRadius: 8)
            )
            .contentShape(Rectangle())
            .onHover { hovering = $0 }
            .padding(.horizontal, 6)
    }
}

struct ComposerModelPicker: View {
    @EnvironmentObject private var store: EndpointStore
    let availableWidth: CGFloat
    let close: () -> Void
    @State private var activeID: String?
    @State private var overFlyout = false
    @State private var overModelID: String?
    @State private var keyboardLevel: ReasoningLevel?
    @FocusState private var focused: Bool
    @State private var balances: [String: String] = [:]

    private func refreshBalances() async {
        balances = [:]
        guard let client = store.modelQueryClient else { return }
        await withTaskGroup(of: (String, String).self) { group in
            for profile in store.modelProfiles where profile.supportsModelBalance && (profile.hasApiKey || profile.billingVendor != nil) {
                let id = profile.id
                group.addTask {
                    let value = try? await client.providerBalance(profileID: id)
                    return (id, value ?? "不可用")
                }
            }
            for await (id, value) in group {
                guard !Task.isCancelled, client === store.modelQueryClient else { return }
                balances[id] = value
            }
        }
    }

    private func balanceText(_ profile: ModelProfileDTO) -> String? {
        guard profile.supportsModelBalance else { return nil }
        return profile.hasApiKey || profile.billingVendor != nil ? balances[profile.id] ?? "…" : "未配置"
    }

    private let secondary = Color(white: 0.56)
    private let rowHeight: CGFloat = 38
    private let levelHeight: CGFloat = 36
    private let headerHeight: CGFloat = 34
    private let footerHeight: CGFloat = 53
    private let flyoutWidth: CGFloat = 172
    private let gap: CGFloat = 6

    private var listWidthLimit: CGFloat {
        max(200, availableWidth - flyoutWidth - gap - 12)
    }

    private var activeProfile: ModelProfileDTO? {
        store.modelProfiles.first { $0.id == activeID }
    }

    var body: some View {
        ScrollViewReader { proxy in
            VStack(alignment: .leading, spacing: 0) {
                header("模型")
                if store.modelProfiles.isEmpty {
                    Text("还没有模型，请先在设置里添加")
                        .foregroundStyle(secondary).padding(.horizontal, 16).padding(.vertical, 10)
                } else if store.modelProfiles.count > 8 {
                    ScrollView { modelRows }.frame(height: rowHeight * 8)
                } else {
                    modelRows
                }
                Rectangle().fill(.white.opacity(0.09)).frame(height: 1).padding(.vertical, 5)
                if let profile = store.selectedModelProfile, profile.kind == .chatGPT {
                    prioritySwitch(for: profile)
                }
                ModelSettingsButton(beforeOpen: close) {
                    HStack(spacing: 10) {
                        Image(systemName: "gearshape").foregroundStyle(secondary).frame(width: 20)
                        Text("模型设置…")
                        Spacer(minLength: 16)
                    }
                }
                .buttonStyle(PickerRow())
                .padding(.bottom, 6)
            }
            .frame(minWidth: 200, maxWidth: listWidthLimit, alignment: .leading)
            .fixedSize()
            .modifier(PickerCard())
            .task(id: store.selectedEndpointID) { await refreshBalances() }
            .task(id: store.selectedEndpointID) { await store.refreshReasoningCatalogs() }
            .overlayPreferenceValue(ModelButtonBounds.self) { bounds in
                if let bounds, let profile = activeProfile, profile.showsReasoning {
                    GeometryReader { proxy in
                        let row = proxy[bounds]
                        if row.midY > headerHeight && row.midY < proxy.size.height - footerHeight {
                            reasoningCard(for: profile)
                                .offset(
                                    x: -(flyoutWidth + gap),
                                    y: min(max(0, row.minY - 6), proxy.size.height - reasoningHeight(for: profile)))
                        }
                    }
                }
            }
            .font(.callout).foregroundStyle(.white).environment(\.colorScheme, .dark)
            .focusable().focusEffectDisabled().focused($focused)
            .onAppear {
                focused = true
                proxy.scrollTo(store.selectedModelProfileID)
            }
            .onExitCommand(perform: close)
            .onKeyPress(keys: [.upArrow, .downArrow, .leftArrow, .rightArrow, .return]) { press in
                guard press.modifiers.intersection([.command, .control, .option]).isEmpty else { return .ignored }
                return navigate(press.key, proxy: proxy)
            }
            // Leave time to cross from a model into the adjacent card.
            .task(id: overModelID != nil || overFlyout) {
                guard activeID != nil, overModelID == nil, !overFlyout else { return }
                try? await Task.sleep(for: .milliseconds(250))
                if !Task.isCancelled, keyboardLevel == nil { activeID = nil }
            }
        }
    }

    private func prioritySwitch(for profile: ModelProfileDTO) -> some View {
        let support = store.reasoningOptions(for: profile).supportsPriority
        let detail = support == false ? "当前模型不支持" : (support == nil ? "可尝试，可能消耗更多额度" : "可能消耗更多额度")
        return Toggle(isOn: Binding(get: { store.priorityOverride == true }, set: { store.setPriority($0) })) {
            HStack(spacing: 10) {
                Image(systemName: "bolt.fill").foregroundStyle(store.priorityOverride == true ? Color.yellow : secondary).frame(width: 20)
                VStack(alignment: .leading, spacing: 2) {
                    Text("Priority")
                    Text(detail).font(.caption).foregroundStyle(secondary)
                }
                Spacer(minLength: 8)
            }
        }
        .toggleStyle(.switch).controlSize(.small)
        .padding(.horizontal, 16).padding(.vertical, 6)
        .disabled(support == false)
        .accessibilityIdentifier("composer-priority-switch")
        .help("仅对当前会话的 ChatGPT 主模型请求优先处理，不改变思考级别。实际可用性和速度取决于账号及模型。")
    }

    private func header(_ title: String, hint: String? = nil) -> some View {
        HStack {
            Text(title)
            Spacer(minLength: 8)
            if let hint { Image(systemName: "info.circle").help(hint) }
        }
        .font(.subheadline).foregroundStyle(secondary)
        .padding(.horizontal, 16).frame(height: headerHeight).offset(y: 3)
    }

    private func checkmark(_ selected: Bool) -> some View {
        Image(systemName: "checkmark").font(.system(size: 13, weight: .semibold))
            .frame(width: 14).opacity(selected ? 1 : 0)
    }

    private var modelRows: some View {
        VStack(spacing: 0) {
            ForEach(store.modelProfiles) { profile in
                let title = profile.pickerTitle(endpointID: store.modelCacheScope())
                let selected = store.selectedModelProfileID == profile.id
                let active = activeID == profile.id
                Button {
                    choose(profile)
                } label: {
                    HStack(spacing: 10) {
                        HStack(spacing: 6) {
                            Text(title).lineLimit(1).truncationMode(.middle)
                            if let amount = balanceText(profile) {
                                Text(amount).font(.caption).monospacedDigit().foregroundStyle(secondary)
                                    .lineLimit(1).minimumScaleFactor(0.85)
                                    .frame(width: 64, alignment: .leading).layoutPriority(1)
                            }
                            if profile.showsReasoning {
                                Text(store.reasoningLevel(for: profile).title).foregroundStyle(secondary).fixedSize()
                            }
                        }
                        Spacer(minLength: 8)
                        if profile.showsReasoning {
                            Image(systemName: "chevron.right").font(.system(size: 11, weight: .semibold))
                                .foregroundStyle(secondary)
                        }
                        checkmark(selected)
                    }
                }
                .buttonStyle(PickerRow(highlighted: active, height: rowHeight))
                .accessibilityAddTraits(selected ? .isSelected : [])
                .accessibilityIdentifier("model-row-\(title)")
                .help(([profile.name, profile.model, profile.kind.displayName] + [profile.credentialStatusHint, balanceText(profile).map { "余额 " + $0 }].compactMap { $0 })
                    .filter { !$0.isEmpty }.joined(separator: " · "))
                .anchorPreference(key: ModelButtonBounds.self, value: .bounds) { active ? $0 : nil }
                .onHover { inside in
                    if inside {
                        keyboardLevel = nil
                        activeID = profile.id
                        overModelID = profile.id
                    } else if overModelID == profile.id {
                        overModelID = nil
                    }
                }
            }
        }
    }

    private func reasoningLevels(for profile: ModelProfileDTO) -> (ReasoningOptions, [ReasoningLevel]) {
        let options = store.reasoningOptions(for: profile)
        return (options, options.pickerLevels(including: store.reasoningLevel(for: profile)))
    }

    private func reasoningHeight(for profile: ModelProfileDTO) -> CGFloat { headerHeight + CGFloat(reasoningLevels(for: profile).1.count) * levelHeight + 6 }

    private func reasoningCard(for profile: ModelProfileDTO) -> some View {
        VStack(spacing: 0) {
            header("思考级别", hint: "对应 Responses 接口的 reasoning.effort；选“默认”则不发送该参数")
            let (options, levels) = reasoningLevels(for: profile)
            let currentLevel = store.reasoningLevel(for: profile)
            ForEach(levels) { level in
                let selected = level == currentLevel
                Button {
                    choose(profile, level: level)
                } label: {
                    HStack {
                        Text(options.title(level))
                        Spacer()
                        checkmark(selected)
                    }
                }
                .buttonStyle(PickerRow(selected: selected, highlighted: keyboardLevel == level, height: levelHeight))
                .help(options.detail(level))
                .accessibilityAddTraits(selected ? .isSelected : [])
            }
        }
        .padding(.bottom, 6).frame(width: flyoutWidth)
        .modifier(PickerCard())
        .padding(.trailing, gap).contentShape(Rectangle())
        .onHover { inside in
            overFlyout = inside
            if inside { keyboardLevel = nil }
        }
    }

    private func choose(_ profile: ModelProfileDTO, level: ReasoningLevel? = nil) {
        store.selectModel(profile.id, level: level)
        close()
    }

    private func navigate(_ key: KeyEquivalent, proxy: ScrollViewProxy) -> KeyPress.Result {
        let profiles = store.modelProfiles
        guard
            let profile = activeProfile ?? profiles.first(where: { $0.id == store.selectedModelProfileID })
                ?? profiles.first
        else { return .ignored }
        activeID = profile.id
        switch key {
        case .return: choose(profile, level: keyboardLevel)
        case .leftArrow, .rightArrow:
            if profile.showsReasoning { keyboardLevel = keyboardLevel == nil ? store.reasoningLevel(for: profile) : nil }
        default:
            let step = key == .upArrow ? -1 : 1
            let levels = reasoningLevels(for: profile).1
            if let keyboardLevel, let index = levels.firstIndex(of: keyboardLevel) {
                self.keyboardLevel = levels[(index + step + levels.count) % levels.count]
            } else if let index = profiles.firstIndex(where: { $0.id == profile.id }) {
                let next = profiles[(index + step + profiles.count) % profiles.count]
                activeID = next.id
                proxy.scrollTo(next.id)
            }
        }
        return .handled
    }
}
