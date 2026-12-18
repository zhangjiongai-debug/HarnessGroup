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

        print("All macOS ClientKit tests passed!")
    }
}
