import Darwin
import Foundation

/// WebKit needs a nonexistent path. Keep the previous file until the entire
/// download is ready, then commit on the same volume in a single rename.
struct PendingDownload {
    let destination: URL
    let staging: URL
    private let replacing: Bool

    init(destination: URL) {
        self.destination = destination
        replacing = FileManager.default.fileExists(atPath: destination.path)
        staging = destination.deletingLastPathComponent()
            .appendingPathComponent(".aurora-\(UUID().uuidString).partial")
    }

    func finish() throws {
        if replacing {
            guard rename(staging.path, destination.path) == 0 else {
                throw POSIXError(POSIXErrorCode(rawValue: errno) ?? .EIO)
            }
        } else {
            // A different save may have claimed this name since the panel closed.
            try FileManager.default.moveItem(at: staging, to: destination)
        }
    }

    func discard() {
        do { try FileManager.default.removeItem(at: staging) }
        catch CocoaError.fileNoSuchFile { /* WebKit already cleaned up. */ }
        catch { NSLog("Could not remove an unfinished Aurora download (%ld)", (error as NSError).code) }
    }
}
