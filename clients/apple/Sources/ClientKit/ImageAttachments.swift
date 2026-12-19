import CoreGraphics
import CryptoKit
import Foundation
import ImageIO
import UniformTypeIdentifiers

/// An image attached to the composer, normalized like HarnessStudio's ImageStore.
struct ComposerAttachment: Identifiable, Equatable, Hashable, Sendable {
    var id: String
    var data: Data
    var mimeType: String
    var width: Int
    var height: Int
    var filename: String
}

struct ComposerImageError: Error, LocalizedError {
    var message: String
    init(_ m: String) { message = m }
    var errorDescription: String? { message }
}

enum ComposerImageStore {
    static let maxEdge = 1568
    static let maxBytes = 5 * 1024 * 1024
    static let fileExtensions: Set<String> = ["png", "jpg", "jpeg", "gif", "webp", "heic", "heif", "tiff", "tif", "bmp"]

    static func isImageFile(_ url: URL) -> Bool { fileExtensions.contains(url.pathExtension.lowercased()) }

    static func encode(_ image: CGImage, png: Bool) -> Data? {
        let data = NSMutableData()
        let type = (png ? "public.png" : "public.jpeg") as CFString
        guard let dest = CGImageDestinationCreateWithData(data as CFMutableData, type, 1, nil) else { return nil }
        let options = [kCGImageDestinationLossyCompressionQuality: 0.85] as CFDictionary
        CGImageDestinationAddImage(dest, image, options)
        return CGImageDestinationFinalize(dest) ? data as Data : nil
    }

    /// Normalizes size/format and identifies the image by content hash (duplicates compare equal).
    static func ingest(_ data: Data, filename: String = "") throws -> ComposerAttachment {
        guard let source = CGImageSourceCreateWithData(data as CFData, nil), CGImageSourceGetCount(source) > 0,
              let rawUTI = CGImageSourceGetType(source) as String?, !rawUTI.isEmpty, rawUTI != "com.adobe.pdf" else {
            throw ComposerImageError("无法识别的图片格式")
        }
        let props = CGImageSourceCopyPropertiesAtIndex(source, 0, nil) as? [CFString: Any] ?? [:]
        var width = (props[kCGImagePropertyPixelWidth] as? NSNumber)?.intValue ?? 0
        var height = (props[kCGImagePropertyPixelHeight] as? NSNumber)?.intValue ?? 0
        var bytes = data
        var mime = rawUTI == "public.png" ? "image/png" : "image/jpeg"

        let keepOriginal = (rawUTI == "public.png" || rawUTI == "public.jpeg") && width > 0 && height > 0
            && max(width, height) <= maxEdge && data.count <= maxBytes
        if !keepOriginal {
            let options: [CFString: Any] = [
                kCGImageSourceCreateThumbnailFromImageAlways: true,
                kCGImageSourceCreateThumbnailWithTransform: true,
                kCGImageSourceThumbnailMaxPixelSize: maxEdge,
            ]
            guard let image = CGImageSourceCreateThumbnailAtIndex(source, 0, options as CFDictionary) else {
                throw ComposerImageError("图片解码失败")
            }
            let opaque = [CGImageAlphaInfo.none, .noneSkipFirst, .noneSkipLast].contains(image.alphaInfo)
            var encoded = opaque ? nil : encode(image, png: true)
            mime = "image/png"
            if encoded == nil || encoded!.count > maxBytes {
                encoded = encode(image, png: false)
                mime = "image/jpeg"
            }
            guard let encoded else { throw ComposerImageError("图片编码失败") }
            bytes = encoded
            width = image.width
            height = image.height
        }
        let hash = SHA256.hash(data: bytes).map { String(format: "%02x", $0) }.joined()
        return ComposerAttachment(id: hash, data: bytes, mimeType: mime, width: width, height: height, filename: filename)
    }
}
