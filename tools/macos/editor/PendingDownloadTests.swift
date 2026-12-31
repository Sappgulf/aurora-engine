// swiftc PendingDownload.swift PendingDownloadTests.swift -o /tmp/aurora-download-tests
import Foundation

@main
struct PendingDownloadTests {
    static func main() throws {
        let files = FileManager.default
        let folder = files.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try files.createDirectory(at: folder, withIntermediateDirectories: false)
        defer { try? files.removeItem(at: folder) }
        let file = folder.appendingPathComponent("Game.aurora.json")
        let first = PendingDownload(destination: file)
        let concurrent = PendingDownload(destination: file)
        try Data("original".utf8).write(to: first.staging)
        try first.finish()
        try Data("other".utf8).write(to: concurrent.staging)
        do { try concurrent.finish(); fatalError("Overwrote a concurrent save") }
        catch { concurrent.discard() }

        let cancelled = PendingDownload(destination: file)
        try Data("partial".utf8).write(to: cancelled.staging)
        cancelled.discard()
        do { try cancelled.finish(); fatalError("Committed a missing file") }
        catch { cancelled.discard() }
        let original = try Data(contentsOf: file)
        precondition(original == Data("original".utf8))

        let completed = PendingDownload(destination: file)
        try Data("complete".utf8).write(to: completed.staging)
        try completed.finish()
        let updated = try Data(contentsOf: file)
        precondition(updated == Data("complete".utf8))
        let remaining = try files.contentsOfDirectory(atPath: folder.path)
        precondition(remaining == [file.lastPathComponent])
        print("New, concurrent, cancelled, missing and replacement downloads passed")
    }
}
