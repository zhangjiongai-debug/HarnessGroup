import Foundation

/// Validation, frontmatter parsing, and package import (`SKILL.md`, directory, `.zip`)
/// for remote skills managed in HarnessGroup (F09 / F10).
enum SkillDocument {
    static let maxBundledFiles = 64
    static let maxBundledFileBytes = 2 * 1024 * 1024
    static let maxTotalBundledBytes = 10 * 1024 * 1024
    static let maxSkillMdBytes = 1 * 1024 * 1024

    static func template(name: String, description: String = "一句话说明何时使用这个技能") -> String {
        let safe = (try? validatedName(name)) ?? name
        return "---\nname: \(safe)\ndescription: \(description)\n---\n\n# \(safe)\n\n在这里写详细步骤。\n"
    }

    /// Accepts ASCII letters, digits, hyphen and underscore; must start with a letter.
    static func validatedName(_ raw: String) throws -> String {
        let name = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        if name.isEmpty {
            throw SkillDocumentError.invalidName("请填写技能名")
        }
        guard let first = name.unicodeScalars.first,
              (first.value >= 65 && first.value <= 90) || (first.value >= 97 && first.value <= 122) else {
            throw SkillDocumentError.invalidName("技能名只能用英文字母、数字、连字符和下划线，并以字母开头")
        }
        let ok = name.unicodeScalars.allSatisfy { s in
            (s.value >= 65 && s.value <= 90)
                || (s.value >= 97 && s.value <= 122)
                || (s.value >= 48 && s.value <= 57)
                || s == "-" || s == "_"
        }
        guard ok else {
            throw SkillDocumentError.invalidName("技能名只能用英文字母、数字、连字符和下划线，并以字母开头")
        }
        return name
    }

    static func parseFrontmatter(_ text: String) -> (meta: [String: String], body: String, hasFrontmatter: Bool) {
        let normalized = text.replacingOccurrences(of: "\r\n", with: "\n")
        let lines = normalized.components(separatedBy: "\n")
        guard lines.first?.trimmingCharacters(in: .whitespaces) == "---" else {
            return ([:], text, false)
        }
        guard let close = lines.dropFirst().firstIndex(where: { $0.trimmingCharacters(in: .whitespaces) == "---" }) else {
            return ([:], text, false)
        }
        var meta: [String: String] = [:]
        for line in lines[1..<close] {
            guard let colon = line.firstIndex(of: ":") else { continue }
            let key = line[..<colon].trimmingCharacters(in: .whitespaces)
            var value = line[line.index(after: colon)...].trimmingCharacters(in: .whitespaces)
            if value.count >= 2,
               (value.hasPrefix("\"") && value.hasSuffix("\""))
                || (value.hasPrefix("'") && value.hasSuffix("'")) {
                value = String(value.dropFirst().dropLast())
            }
            if !key.isEmpty { meta[key] = value }
        }
        let body = lines[(close + 1)...].joined(separator: "\n").trimmingCharacters(in: .whitespacesAndNewlines)
        return (meta, body, true)
    }

    /// Returns a Chinese error message, or `nil` if the `SKILL.md` document is valid.
    static func validateMarkdown(_ text: String) -> String? {
        if text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            return "内容不能为空"
        }
        if text.utf8.count > maxSkillMdBytes {
            return "SKILL.md 超过大小上限（1 MiB）"
        }
        let normalized = text.replacingOccurrences(of: "\r\n", with: "\n")
        let lines = normalized.components(separatedBy: "\n")
        guard lines.first?.trimmingCharacters(in: .whitespaces) == "---" else {
            return "缺少 YAML 头（文件需以 --- 开头）"
        }
        guard lines.dropFirst().contains(where: { $0.trimmingCharacters(in: .whitespaces) == "---" }) else {
            return "YAML 头没有结束的 ---"
        }
        let (meta, _, _) = parseFrontmatter(text)
        let name = (meta["name"] ?? "").trimmingCharacters(in: .whitespaces)
        if name.isEmpty { return "头信息里需要 name 字段" }
        do { _ = try validatedName(name) } catch {
            return "头信息里的 name 无效：\(error.localizedDescription)"
        }
        let desc = (meta["description"] ?? "").trimmingCharacters(in: .whitespaces)
        if desc.isEmpty { return "头信息里需要 description 字段（一句话说明何时使用）" }
        return nil
    }

    /// Validates and normalizes a bundled file relative path, returning `(normalized, nil)` or `(nil, error)`.
    static func normalizeBundledRelPath(_ raw: String) -> Result<String, SkillDocumentError> {
        let trimmed = raw
            .replacingOccurrences(of: "\\", with: "/")
            .trimmingCharacters(in: .whitespacesAndNewlines)
        if trimmed.isEmpty {
            return .failure(.invalidBundledFile("附属文件路径不能为空"))
        }
        if trimmed.hasPrefix("/") {
            return .failure(.invalidBundledFile("附属文件路径不能为绝对路径：\(raw)"))
        }
        let segments = trimmed.split(separator: "/", omittingEmptySubsequences: true).map(String.init)
        if segments.isEmpty || segments.contains("..") || segments.contains(".") {
            return .failure(.invalidBundledFile("无效的附属文件路径：\(raw)"))
        }
        let joined = segments.joined(separator: "/")
        if joined.caseInsensitiveCompare("SKILL.md") == .orderedSame {
            return .failure(.invalidBundledFile("附属文件路径不能覆盖 SKILL.md"))
        }
        return .success(joined)
    }

    static func buildBundle(
        id: String = "",
        scope: String,
        skillMd: String,
        bundledFiles: [SkillFileDTO]
    ) throws -> SkillBundleDTO {
        if let err = validateMarkdown(skillMd) {
            throw SkillDocumentError.invalidDocument(err)
        }
        let (meta, _, _) = parseFrontmatter(skillMd)
        let name = try validatedName(meta["name"] ?? "")
        let desc = (meta["description"] ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
        let normalizedFiles = try validateBundledFiles(bundledFiles)
        return SkillBundleDTO(
            id: id,
            scope: scope == "global" ? "global" : "project",
            name: name,
            description: desc,
            skillMd: skillMd,
            bundledFiles: normalizedFiles
        )
    }

    static func validateBundledFiles(_ files: [SkillFileDTO]) throws -> [SkillFileDTO] {
        if files.count > maxBundledFiles {
            throw SkillDocumentError.invalidBundledFile("附属文件数量超过上限（最多 \(maxBundledFiles) 个）")
        }
        var seen: Set<String> = []
        var total = 0
        var out: [SkillFileDTO] = []
        for f in files {
            let clean: String
            switch normalizeBundledRelPath(f.relPath) {
            case .success(let p): clean = p
            case .failure(let e): throw e
            }
            let key = clean.lowercased()
            if !seen.insert(key).inserted {
                throw SkillDocumentError.invalidBundledFile("存在重复的附属文件路径：\(clean)")
            }
            if f.content.count > maxBundledFileBytes {
                throw SkillDocumentError.invalidBundledFile("附属文件「\(clean)」超过单文件大小上限（2 MiB）")
            }
            total += f.content.count
            if total > maxTotalBundledBytes {
                throw SkillDocumentError.invalidBundledFile("附属文件总大小超过上限（10 MiB）")
            }
            out.append(SkillFileDTO(relPath: clean, content: f.content, executable: f.executable))
        }
        return out.sorted { $0.relPath < $1.relPath }
    }

    static func readBundledFile(from url: URL, relPath: String) throws -> SkillFileDTO {
        let clean: String
        switch normalizeBundledRelPath(relPath) {
        case .success(let p): clean = p
        case .failure(let e): throw e
        }
        let data = try Data(contentsOf: url)
        if data.count > maxBundledFileBytes {
            throw SkillDocumentError.invalidBundledFile("文件「\(clean)」超过单文件大小上限（2 MiB）")
        }
        let attrs = try? FileManager.default.attributesOfItem(atPath: url.path)
        let posix = (attrs?[.posixPermissions] as? NSNumber)?.uint16Value ?? 0
        let executable = (posix & 0o111) != 0
        return SkillFileDTO(relPath: clean, content: data, executable: executable)
    }

    /// Imports a skill from a `SKILL.md` file, a skill directory, or a `.zip` skill archive.
    static func importPackage(from url: URL, scope: String = "project") throws -> SkillBundleDTO {
        let fm = FileManager.default
        var isDir: ObjCBool = false
        guard fm.fileExists(atPath: url.path, isDirectory: &isDir) else {
            throw SkillDocumentError.importFailed("找不到所选文件或目录")
        }
        if isDir.boolValue {
            return try importDirectory(url, scope: scope)
        }
        if url.pathExtension.lowercased() == "zip" {
            return try importZipArchive(url, scope: scope)
        }
        guard let text = try? String(contentsOf: url, encoding: .utf8) else {
            throw SkillDocumentError.importFailed("无法以 UTF-8 读取文件：\(url.lastPathComponent)")
        }
        return try buildBundle(scope: scope, skillMd: text, bundledFiles: [])
    }

    private static func importDirectory(_ dir: URL, scope: String) throws -> SkillBundleDTO {
        let fm = FileManager.default
        let manifest = dir.appendingPathComponent("SKILL.md")
        guard fm.fileExists(atPath: manifest.path),
              let skillMd = try? String(contentsOf: manifest, encoding: .utf8) else {
            throw SkillDocumentError.importFailed("目录中缺少可读的 SKILL.md 文件")
        }
        let rootCanonical = dir.standardizedFileURL.resolvingSymlinksInPath().path
        let prefix = rootCanonical.hasSuffix("/") ? rootCanonical : rootCanonical + "/"

        var bundled: [SkillFileDTO] = []
        if let enumerator = fm.enumerator(
            at: dir,
            includingPropertiesForKeys: [.isRegularFileKey, .isDirectoryKey, .isSymbolicLinkKey],
            options: [.skipsHiddenFiles]
        ) {
            for case let fileURL as URL in enumerator {
                let name = fileURL.lastPathComponent
                if name == "__MACOSX" || name == ".DS_Store" {
                    enumerator.skipDescendants()
                    continue
                }
                let vals = try? fileURL.resourceValues(forKeys: [.isRegularFileKey, .isSymbolicLinkKey])
                if vals?.isSymbolicLink == true { continue }
                guard vals?.isRegularFile == true else { continue }
                let resolved = fileURL.standardizedFileURL.resolvingSymlinksInPath().path
                guard resolved.hasPrefix(prefix) else { continue }
                let rel = String(resolved.dropFirst(prefix.count))
                if rel.caseInsensitiveCompare("SKILL.md") == .orderedSame { continue }
                bundled.append(try readBundledFile(from: fileURL, relPath: rel))
            }
        }
        return try buildBundle(scope: scope, skillMd: skillMd, bundledFiles: bundled)
    }

    private static func importZipArchive(_ zipURL: URL, scope: String) throws -> SkillBundleDTO {
        let fm = FileManager.default
        let tempRoot = fm.temporaryDirectory.appendingPathComponent("hg-skill-zip-\(UUID().uuidString)")
        try fm.createDirectory(at: tempRoot, withIntermediateDirectories: true)
        defer { try? fm.removeItem(at: tempRoot) }

        let proc = Process()
        proc.executableURL = URL(fileURLWithPath: "/usr/bin/ditto")
        proc.arguments = ["-x", "-k", zipURL.path, tempRoot.path]
        let errPipe = Pipe()
        proc.standardError = errPipe
        try proc.run()
        proc.waitUntilExit()
        if proc.terminationStatus != 0 {
            let errText = String(data: errPipe.fileHandleForReading.readDataToEndOfFile(), encoding: .utf8) ?? ""
            throw SkillDocumentError.importFailed("解压 ZIP 失败：\(errText.trimmingCharacters(in: .whitespacesAndNewlines))")
        }

        // Locate SKILL.md at root or inside a single top-level wrapper folder.
        if fm.fileExists(atPath: tempRoot.appendingPathComponent("SKILL.md").path) {
            return try importDirectory(tempRoot, scope: scope)
        }
        let children = ((try? fm.contentsOfDirectory(at: tempRoot, includingPropertiesForKeys: [.isDirectoryKey])) ?? [])
            .filter { !$0.lastPathComponent.hasPrefix(".") && $0.lastPathComponent != "__MACOSX" }
        if children.count == 1,
           (try? children[0].resourceValues(forKeys: [.isDirectoryKey]).isDirectory) == true,
           fm.fileExists(atPath: children[0].appendingPathComponent("SKILL.md").path) {
            return try importDirectory(children[0], scope: scope)
        }
        throw SkillDocumentError.importFailed("ZIP 包根目录（或唯一顶层文件夹）中未找到 SKILL.md")
    }
}

enum SkillDocumentError: LocalizedError, Equatable {
    case invalidName(String)
    case invalidDocument(String)
    case invalidBundledFile(String)
    case importFailed(String)

    var errorDescription: String? {
        switch self {
        case .invalidName(let m), .invalidDocument(let m), .invalidBundledFile(let m), .importFailed(let m):
            return m
        }
    }
}
