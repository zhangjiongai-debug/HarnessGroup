import Foundation

struct LocalDaemonDiscovery: Codable {
    var pid: UInt32
    var socketPath: String
    var httpUrl: String
    var token: String
    var apiVersion: String

    enum CodingKeys: String, CodingKey {
        case pid
        case socketPath = "socket_path"
        case httpUrl = "http_url"
        case token
        case apiVersion = "api_version"
    }
}

/// Supervises the bundled or local `harnessd local` Rust daemon on macOS so desktop users
/// enjoy zero-config local workspace execution without routing through any Control Plane.
final class LocalDaemonSupervisor {
    static let shared = LocalDaemonSupervisor()

    private var childProcess: Process?
    private let lock = NSLock()

    private var discoveryFileURL: URL {
        FileManager.default.homeDirectoryForCurrentUser
            .appendingPathComponent(".harness/run/local.json")
    }

    /// Ensures `harnessd local` is running and returns an authenticated Connect client to it.
    func ensureRunningAndConnect() async throws -> HarnessConnectClient {
        if let existing = try await probeExistingDaemon() {
            return existing
        }

        guard let binaryURL = locateHarnessdBinary() else {
            throw NSError(
                domain: "HarnessGroup",
                code: 404,
                userInfo: [NSLocalizedDescriptionKey: "未找到本机工作层程序 harnessd（请先构建 worker 或使用内置打包的 HarnessGroup.app）"]
            )
        }

        try spawnDaemon(binaryURL: binaryURL)

        for _ in 0..<40 {
            try await Task.sleep(nanoseconds: 125_000_000) // 125ms * 40 = 5s max
            if let ready = try await probeExistingDaemon() {
                return ready
            }
        }

        throw NSError(
            domain: "HarnessGroup",
            code: 504,
            userInfo: [NSLocalizedDescriptionKey: "启动本机 harnessd local 超时"]
        )
    }

    func shutdownIfOwned() {
        lock.lock()
        let proc = childProcess
        childProcess = nil
        lock.unlock()
        if let proc, proc.isRunning {
            proc.terminate()
        }
    }

    private func probeExistingDaemon() async throws -> HarnessConnectClient? {
        guard let data = try? Data(contentsOf: discoveryFileURL),
              let meta = try? JSONDecoder().decode(LocalDaemonDiscovery.self, from: data),
              !meta.httpUrl.isEmpty,
              !meta.token.isEmpty else {
            return nil
        }
        let client = HarnessConnectClient(baseURL: meta.httpUrl, localToken: meta.token)
        do {
            _ = try await client.getSystemInfo()
            return client
        } catch {
            return nil
        }
    }

    private func spawnDaemon(binaryURL: URL) throws {
        lock.lock()
        defer { lock.unlock() }
        if let cur = childProcess, cur.isRunning {
            return
        }
        let proc = Process()
        proc.executableURL = binaryURL
        proc.arguments = ["local"]
        proc.standardInput = FileHandle.nullDevice
        let logDir = FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent(".harness/logs")
        try? FileManager.default.createDirectory(at: logDir, withIntermediateDirectories: true)
        let logFile = logDir.appendingPathComponent("local-daemon.log")
        if !FileManager.default.fileExists(atPath: logFile.path) {
            FileManager.default.createFile(atPath: logFile.path, contents: nil)
        }
        if let fh = try? FileHandle(forWritingTo: logFile) {
            _ = try? fh.seekToEnd()
            proc.standardOutput = fh
            proc.standardError = fh
        }
        try proc.run()
        childProcess = proc
    }

    private func locateHarnessdBinary() -> URL? {
        let fm = FileManager.default
        var candidates: [URL] = []

        if let envPath = ProcessInfo.processInfo.environment["HARNESSD_PATH"], !envPath.isEmpty {
            candidates.append(URL(fileURLWithPath: envPath))
        }
        if let mainExec = Bundle.main.executableURL {
            candidates.append(mainExec.deletingLastPathComponent().appendingPathComponent("harnessd"))
        }
        let cwd = URL(fileURLWithPath: fm.currentDirectoryPath)
        candidates.append(cwd.appendingPathComponent("bin/harnessd"))
        candidates.append(cwd.appendingPathComponent("../../bin/harnessd"))
        candidates.append(cwd.appendingPathComponent("worker/target/release/harnessd"))
        candidates.append(cwd.appendingPathComponent("../../worker/target/release/harnessd"))
        candidates.append(fm.homeDirectoryForCurrentUser.appendingPathComponent(".harness/bin/harnessd"))

        for url in candidates {
            let path = url.standardizedFileURL.path
            if fm.isExecutableFile(atPath: path) {
                return URL(fileURLWithPath: path)
            }
        }
        return nil
    }
}
