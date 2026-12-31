// Aurora Editor for macOS: runs the bundled local server and hosts the editor
// in a WebKit view. The page, player, and exports match the browser edition.
import AppKit
import UniformTypeIdentifiers
import WebKit

// Fixed, because WebKit stores the autosaved workspace per origin, and away from
// the 431xx ports that development servers use.
let port = 47829
let origin = "http://127.0.0.1:\(port)"

/// Clears a WebKit switch that has no public API. Does nothing if it is removed.
func turnOff(_ setter: String, on target: NSObject) {
    let selector = Selector((setter))
    if target.responds(to: selector) { target.perform(selector, with: nil) }
}

final class EditorWindow: NSObject, NSWindowDelegate, WKUIDelegate, WKNavigationDelegate, WKDownloadDelegate {
    let window: NSWindow
    let webView: WKWebView
    private var downloads: [ObjectIdentifier: PendingDownload] = [:]
    var closed: ((EditorWindow) -> Void)?
    var opened: ((EditorWindow) -> Void)?

    init(configuration: WKWebViewConfiguration, main: Bool) {
        window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 1480, height: 940),
            styleMask: [.titled, .closable, .miniaturizable, .resizable], backing: .buffered, defer: false)
        webView = WKWebView(frame: .zero, configuration: configuration)
        super.init()
        window.title = main ? "Aurora Editor" : "Aurora Editor – Preview"
        window.minSize = NSSize(width: 760, height: 520)
        window.appearance = NSAppearance(named: .darkAqua)
        window.backgroundColor = NSColor(red: 0.082, green: 0.086, blue: 0.098, alpha: 1)
        window.isReleasedWhenClosed = false
        window.contentView = webView
        window.delegate = self
        window.center()
        if main { window.setFrameAutosaveName("AuroraEditorMain") }
        webView.uiDelegate = self
        webView.navigationDelegate = self
        webView.underPageBackgroundColor = window.backgroundColor
        // Draw at full speed while an agent's terminal covers this window.
        turnOff("_setWindowOcclusionDetectionEnabled:", on: webView)
        window.makeKeyAndOrderFront(nil)
        window.makeFirstResponder(webView)
    }

    func windowWillClose(_ notification: Notification) { closed?(self) }

    // Pages opened by the editor (the sample preview) get their own window.
    func webView(_ webView: WKWebView, createWebViewWith configuration: WKWebViewConfiguration,
                 for action: WKNavigationAction, windowFeatures: WKWindowFeatures) -> WKWebView? {
        guard let url = action.request.url, isEditor(url) else { return nil }
        let child = EditorWindow(configuration: configuration, main: false)
        opened?(child)
        return child.webView
    }

    private func isEditor(_ url: URL) -> Bool {
        url.scheme == "http" && url.host == "127.0.0.1" && url.port == port
    }

    func webView(_ webView: WKWebView, decidePolicyFor action: WKNavigationAction,
                 decisionHandler: @escaping @MainActor (WKNavigationActionPolicy) -> Void) {
        if action.shouldPerformDownload { decisionHandler(.download); return }
        guard let url = action.request.url else { decisionHandler(.cancel); return }
        decisionHandler(isEditor(url) || url.absoluteString == "about:blank" ? .allow : .cancel)
    }

    func webView(_ webView: WKWebView, navigationAction: WKNavigationAction, didBecome download: WKDownload) {
        download.delegate = self
    }

    func webViewWebContentProcessDidTerminate(_ webView: WKWebView) { webView.reload() }

    func download(_ download: WKDownload, decideDestinationUsing response: URLResponse, suggestedFilename: String,
                  completionHandler: @escaping @MainActor (URL?) -> Void) {
        let panel = NSSavePanel()
        panel.nameFieldStringValue = suggestedFilename
        panel.beginSheetModal(for: window) { result in
            guard result == .OK, let url = panel.url else { completionHandler(nil); return }
            let pending = PendingDownload(destination: url)
            self.downloads[ObjectIdentifier(download)] = pending
            completionHandler(pending.staging)
        }
    }

    func downloadDidFinish(_ download: WKDownload) {
        guard let pending = downloads.removeValue(forKey: ObjectIdentifier(download)) else { return }
        do { try pending.finish() }
        catch {
            pending.discard()
            NSAlert(error: error).beginSheetModal(for: window)
        }
    }

    func download(_ download: WKDownload, didFailWithError error: Error, resumeData: Data?) {
        downloads.removeValue(forKey: ObjectIdentifier(download))?.discard()
        if (error as NSError).code == NSURLErrorCancelled { return }
        let alert = NSAlert(error: error)
        alert.beginSheetModal(for: window)
    }

    func webView(_ webView: WKWebView, runOpenPanelWith parameters: WKOpenPanelParameters,
                 initiatedByFrame frame: WKFrameInfo, completionHandler: @escaping @MainActor ([URL]?) -> Void) {
        let panel = NSOpenPanel()
        panel.allowsMultipleSelection = parameters.allowsMultipleSelection
        panel.beginSheetModal(for: window) { completionHandler($0 == .OK ? panel.urls : nil) }
    }

    func webView(_ webView: WKWebView, runJavaScriptAlertPanelWithMessage message: String,
                 initiatedByFrame frame: WKFrameInfo, completionHandler: @escaping @MainActor () -> Void) {
        let alert = NSAlert()
        alert.messageText = message
        alert.beginSheetModal(for: window) { _ in completionHandler() }
    }

    func webView(_ webView: WKWebView, runJavaScriptConfirmPanelWithMessage message: String,
                 initiatedByFrame frame: WKFrameInfo, completionHandler: @escaping @MainActor (Bool) -> Void) {
        let alert = NSAlert()
        alert.messageText = message
        alert.addButton(withTitle: "Continue")
        alert.addButton(withTitle: "Cancel")
        alert.beginSheetModal(for: window) { completionHandler($0 == .alertFirstButtonReturn) }
    }

    func webView(_ webView: WKWebView, runJavaScriptTextInputPanelWithPrompt prompt: String, defaultText: String?,
                 initiatedByFrame frame: WKFrameInfo, completionHandler: @escaping @MainActor (String?) -> Void) {
        let alert = NSAlert()
        alert.messageText = prompt
        alert.addButton(withTitle: "OK")
        alert.addButton(withTitle: "Cancel")
        let field = NSTextField(frame: NSRect(x: 0, y: 0, width: 260, height: 24))
        field.stringValue = defaultText ?? ""
        alert.accessoryView = field
        alert.window.initialFirstResponder = field
        alert.beginSheetModal(for: window) { completionHandler($0 == .alertFirstButtonReturn ? field.stringValue : nil) }
    }
}

final class AppDelegate: NSObject, NSApplicationDelegate {
    private let server = Process()
    private let serverInput = Pipe()  // Held open; the server exits when it closes.
    private let serverErrors = Pipe()
    private var main: EditorWindow?
    private var previews: [EditorWindow] = []
    private var quitting = false
    private var activity: NSObjectProtocol?

    func applicationDidFinishLaunching(_ notification: Notification) {
        // Keep App Nap from pausing the app while agents use it in the background.
        activity = ProcessInfo.processInfo.beginActivity(
            options: .userInitiatedAllowingIdleSystemSleep, reason: "Serving agent requests")
        buildMenu()
        startServer()
    }

    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool { true }

    func applicationWillTerminate(_ notification: Notification) {
        quitting = true
        if server.isRunning { server.terminate() }
    }

    private func startServer() {
        let contents = Bundle.main.bundleURL.appendingPathComponent("Contents")
        server.executableURL = contents.appendingPathComponent("Helpers/node")
        server.arguments = [contents.appendingPathComponent("Resources/editor/tools/aurora-editor/server.mjs").path]
        server.environment = ProcessInfo.processInfo.environment.merging([
            "AURORA_EDITOR_PORT": String(port), "AURORA_EDITOR_EXIT_WITH_PARENT": "1",
        ]) { $1 }
        let output = Pipe()
        server.standardInput = serverInput
        server.standardOutput = output
        server.standardError = serverErrors
        output.fileHandleForReading.readabilityHandler = { handle in
            let data = handle.availableData
            if data.isEmpty { handle.readabilityHandler = nil; return }
            // The server prints one line, once it is accepting connections.
            if String(decoding: data, as: UTF8.self).contains("Aurora Editor") {
                DispatchQueue.main.async { self.showEditor() }
            }
        }
        server.terminationHandler = { process in
            DispatchQueue.main.async { self.serverStopped(status: process.terminationStatus) }
        }
        do { try server.run() } catch { fail("Aurora Editor could not start.", error.localizedDescription) }
    }

    private func serverStopped(status: Int32) {
        if quitting { return }
        if status == 98 {
            fail("Port \(port) is in use.", "Quit the other program or copy of Aurora Editor using it, then open Aurora Editor again.")
        } else {
            let detail = String(decoding: serverErrors.fileHandleForReading.availableData.suffix(400), as: UTF8.self)
            fail("Aurora Editor stopped working.", "Your workspace was autosaved. Open Aurora Editor again.\n\n\(detail)")
        }
    }

    private func fail(_ title: String, _ detail: String) {
        quitting = true
        let alert = NSAlert()
        alert.alertStyle = .critical
        alert.messageText = title
        alert.informativeText = detail
        alert.runModal()
        NSApp.terminate(nil)
    }

    private func showEditor() {
        guard main == nil else { return }
        let configuration = WKWebViewConfiguration()
        configuration.mediaTypesRequiringUserActionForPlayback = []
        configuration.preferences.inactiveSchedulingPolicy = .none
        configuration.preferences.javaScriptCanOpenWindowsAutomatically = true
        // WebKit slows a hidden page's timers to one per second, which would make
        // agents crawl whenever the app is hidden or minimized.
        for setting in ["_setPageVisibilityBasedProcessSuppressionEnabled:", "_setHiddenPageDOMTimerThrottlingEnabled:",
                        "_setHiddenPageDOMTimerThrottlingAutoIncreases:"] {
            turnOff(setting, on: configuration.preferences)
        }
        let editor = EditorWindow(configuration: configuration, main: true)
        editor.opened = { [weak self] child in
            self?.previews.append(child)
            child.closed = { closing in self?.previews.removeAll { $0 === closing } }
        }
        main = editor
        editor.webView.load(URLRequest(url: URL(string: "\(origin)/")!))
        NSApp.activate(ignoringOtherApps: true)
    }

    // MARK: Menu bar

    @objc private func editorCommand(_ sender: NSMenuItem) {
        guard let name = sender.representedObject as? String else { return }
        let target = previews.first { $0.window.isKeyWindow } ?? main
        target?.webView.evaluateJavaScript("window.auroraMenu?.('\(name)')")
    }

    private func buildMenu() {
        let bar = NSMenu()
        func menu(_ title: String, _ build: (NSMenu) -> Void) {
            let item = NSMenuItem()
            item.submenu = NSMenu(title: title)
            build(item.submenu!)
            bar.addItem(item)
        }
        func command(_ menu: NSMenu, _ title: String, _ name: String, _ key: String = "", _ flags: NSEvent.ModifierFlags = .command) {
            let item = menu.addItem(withTitle: title, action: #selector(editorCommand), keyEquivalent: key)
            item.target = self
            item.representedObject = name
            item.keyEquivalentModifierMask = flags
        }
        menu("Aurora Editor") {
            $0.addItem(withTitle: "About Aurora Editor", action: #selector(NSApplication.orderFrontStandardAboutPanel(_:)), keyEquivalent: "")
            $0.addItem(.separator())
            command($0, "Connect Agents…", "agents")
            $0.addItem(.separator())
            $0.addItem(withTitle: "Hide Aurora Editor", action: #selector(NSApplication.hide(_:)), keyEquivalent: "h")
            $0.addItem(withTitle: "Quit Aurora Editor", action: #selector(NSApplication.terminate(_:)), keyEquivalent: "q")
        }
        menu("File") {
            command($0, "New Project…", "new", "n")
            command($0, "Open Project…", "open", "o")
            command($0, "Save Project…", "save", "s")
            $0.addItem(.separator())
            command($0, "Import glTF…", "import", "i")
            command($0, "Import Sound…", "import_sound")
            $0.addItem(.separator())
            command($0, "Project Audit…", "audit")
            command($0, "Export Mac App…", "export_native", "e")
            command($0, "Export for Web…", "export_web", "e", [.command, .shift])
            command($0, "Export Single Web Page…", "export_page", "")
            $0.addItem(.separator())
            $0.addItem(withTitle: "Close Window", action: #selector(NSWindow.performClose(_:)), keyEquivalent: "w")
        }
        menu("Edit") {
            // No key equivalents on scene undo: text fields and the viewport handle ⌘Z themselves.
            command($0, "Undo Scene Edit", "undo")
            command($0, "Redo Scene Edit", "redo")
            $0.addItem(.separator())
            $0.addItem(withTitle: "Cut", action: #selector(NSText.cut(_:)), keyEquivalent: "x")
            $0.addItem(withTitle: "Copy", action: #selector(NSText.copy(_:)), keyEquivalent: "c")
            $0.addItem(withTitle: "Paste", action: #selector(NSText.paste(_:)), keyEquivalent: "v")
            $0.addItem(withTitle: "Select All", action: #selector(NSText.selectAll(_:)), keyEquivalent: "a")
        }
        menu("Scene") {
            command($0, "Find Object…", "find", "k")
            command($0, "Play or Stop", "play", "p")
        }
        menu("Window") {
            $0.addItem(withTitle: "Minimize", action: #selector(NSWindow.performMiniaturize(_:)), keyEquivalent: "m")
            $0.addItem(withTitle: "Enter Full Screen", action: #selector(NSWindow.toggleFullScreen(_:)), keyEquivalent: "f").keyEquivalentModifierMask = [.command, .control]
            NSApp.windowsMenu = $0
        }
        menu("Help") {
            command($0, "Editor Tour…", "tour")
            command($0, "Keyboard Shortcuts", "shortcuts", "/")
        }
        NSApp.mainMenu = bar
    }
}

let application = NSApplication.shared
let delegate = AppDelegate()
application.delegate = delegate
application.setActivationPolicy(.regular)
application.run()
