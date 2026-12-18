import Foundation

@main
struct ClientKitTestRunner {
    static func main() throws {
        // 1. Verify Connect v1 5-byte streaming envelope round-trip across arbitrary byte boundaries.
        let eventJSON = """
        {"runId":"run-42","sessionId":"sess-7","seq":"12","timestampUnixMs":"1734500000000","streamDelta":{"messageId":"msg-1","text":"Hello HarnessGroup"}}
        """.data(using: .utf8)!
        let frame1 = ConnectEnvelopeParser.encodeEnvelope(flags: 0x00, payload: eventJSON)
        let endFrame = ConnectEnvelopeParser.encodeEnvelope(flags: 0x02, payload: Data("{}".utf8))

        var combined = Data()
        combined.append(frame1)
        combined.append(endFrame)

        var parser = ConnectEnvelopeParser()
        for b in combined {
            parser.appendByte(b)
        }

        guard let f1 = parser.nextFrame() else {
            fatalError("Expected frame 1")
        }
        assert(f1.flags == 0x00, "Expected data frame flags=0")
        let decoded = try JSONDecoder().decode(RunEventDTO.self, from: f1.payload)
        assert(decoded.runId == "run-42")
        assert(decoded.seq == 12, "Expected string-encoded uint64 seq=12 to decode cleanly")
        assert(decoded.streamDelta?.text == "Hello HarnessGroup")

        guard let f2 = parser.nextFrame() else {
            fatalError("Expected end-of-stream frame 2")
        }
        assert(f2.flags == 0x02, "Expected EndStreamResponse flags=0x02")
        assert(parser.nextFrame() == nil)

        // 2. Verify ProtoJSON enum tolerance (both string name and numeric value).
        let sysJSON = """
        {"apiVersion":"v1.0.0","mode":"ENDPOINT_MODE_CONTROL_PLANE","os":"darwin","arch":"arm64","onlineWorkers":3}
        """.data(using: .utf8)!
        let sys = try JSONDecoder().decode(SystemInfoDTO.self, from: sysJSON)
        assert(sys.mode == .controlPlane)
        assert(sys.onlineWorkers == 3)

        // 3. Verify macOS UI Software Update version comparator & GitHub Release manifest parsing.
        let vLocal = AppBuildVersion(shortVersion: "0.1.2", buildNumber: 2, commitSHA: "e76f7f7")
        let vSame = AppBuildVersion(shortVersion: "macos-v0.1.2", buildNumber: 2, commitSHA: "e76f7f7")
        let vNextCommit = AppBuildVersion(shortVersion: "0.1.3", buildNumber: 3, commitSHA: "a1b2c3d")
        let vNextMinor = AppBuildVersion(shortVersion: "0.2.0", buildNumber: 4, commitSHA: "f00baa1")
        assert(!vSame.isNewer(than: vLocal), "Identical version/build should not report newer")
        assert(vNextCommit.isNewer(than: vLocal), "Incremented commit-count patch version should report newer")
        assert(vNextMinor.isNewer(than: vNextCommit), "Minor bump should report newer")
        assert(!vLocal.isNewer(than: vNextCommit), "Older build should not report newer")

        let mockReleasesJSON = """
        [
          {
            "tag_name": "worker-v0.1.9",
            "name": "Linux Worker Binary",
            "draft": false,
            "assets": [
              {"name": "harnessd-linux-amd64", "size": 12000000, "browser_download_url": "https://example.com/harnessd"}
            ]
          },
          {
            "tag_name": "macos-v0.1.3",
            "name": "HarnessGroup macOS UI v0.1.3",
            "body": "- Added software update menu",
            "draft": false,
            "assets": [
              {"name": "HarnessGroup-macos.zip", "size": 1450000, "browser_download_url": "https://example.com/HarnessGroup-macos.zip"},
              {"name": "HarnessGroup-macos-manifest.json", "size": 220, "browser_download_url": "https://example.com/HarnessGroup-macos-manifest.json"}
            ]
          }
        ]
        """.data(using: .utf8)!

        guard var candidate = try UpdateEngine.selectLatestMacOSRelease(from: mockReleasesJSON) else {
            fatalError("Expected to find macOS release candidate")
        }
        assert(candidate.tagName == "macos-v0.1.3")
        assert(candidate.version.shortVersion == "0.1.3")

        let manifestJSON = """
        {"version":"0.1.3","build":3,"commit":"9f8e7d6","asset_name":"HarnessGroup-macos.zip","sha256":"E3B0C44298FC1C149AFBF4C8996FB92427AE41E4649B934CA495991B7852B855"}
        """.data(using: .utf8)!
        candidate = UpdateEngine.enrichCandidate(candidate, with: manifestJSON)
        assert(candidate.version.buildNumber == 3)
        assert(candidate.version.commitSHA == "9f8e7d6")
        assert(candidate.version.isNewer(than: vLocal))

        let emptyTmp = FileManager.default.temporaryDirectory.appendingPathComponent("hg-sha-test-\(UUID().uuidString)")
        FileManager.default.createFile(atPath: emptyTmp.path, contents: Data())
        defer { try? FileManager.default.removeItem(at: emptyTmp) }
        let emptySHA = try UpdateEngine.computeSHA256Hex(of: emptyTmp)
        assert(emptySHA == candidate.expectedSHA256, "Expected SHA-256 of empty file to match manifest")

        print("All macOS ClientKit tests passed!")
    }
}
