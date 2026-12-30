import AppKit
import WebKit

// Reproduce wry's custom scheme with a plain WKWebView configuration.
final class Probe: NSObject, WKURLSchemeHandler, WKScriptMessageHandler, WKNavigationDelegate, WKUIDelegate {
    let mode: String
    var done = false
    init(_ mode: String) { self.mode = mode }
    func webView(_ view: WKWebView, start task: WKURLSchemeTask) {
        let url = task.request.url!
        let a = "http://127.0.0.1:39147"
        let b = "http://127.0.0.1:39148"
        let site = mode == "one" ? a : ""
        let csp = "default-src 'none'; script-src bae-panel:; connect-src bae-panel: \(site); img-src bae-panel: \(site); frame-src 'none'; worker-src 'none'; base-uri 'none'; form-action 'none'"
        var headers = ["Access-Control-Allow-Origin": "*", "Cache-Control": "no-store"]
        if mode != "base" { headers["Content-Security-Policy"] = csp }
        let body: String
        switch url.path {
        case "/index.html":
            headers["Content-Type"] = "text/html; charset=utf-8"
            body = "<!doctype html><body><script src='/test.js'></script></body>"
        case "/test.js":
            headers["Content-Type"] = "text/javascript"
            body = """
            const log = s => webkit.messageHandlers.probe.postMessage(s);
            addEventListener("securitypolicyviolation", e => log("CSP "+e.effectiveDirective+" "+e.blockedURI));
            (async () => {
                log("rtc "+typeof RTCPeerConnection+" "+typeof webkitRTCPeerConnection);
                try {
                    const res = await fetch("bae-panel://test.local/bridge", {method:"POST",body:"test"});
                    log("rpc "+await res.text());
                } catch (e) {log("rpc failed "+e)}
                const work = [];
                for (const root of ["\(a)", "\(b)"]) {
                    const site = root + "/\(mode)/";
                    const image = new Image();
                    image.src = site+"image";
                    document.body.append(image);
                    work.push(fetch(site+"fetch").then(r=>r.text()).then(s=>log(site+s)).catch(()=>log(site+"denied")));
                    if ("\(mode)"!=="base") {
                        const frame = document.createElement("iframe");
                        frame.src = site+"frame";
                        document.body.append(frame);
                    }
                }
                await Promise.all(work);
                if ("\(mode)"!=="base") {
                    window.open("\(b)/\(mode)/popup");
                    location.href = "\(b)/\(mode)/jump";
                }
                setTimeout(()=>log("done"),650);
            })().catch(e=>log("error "+e));
            """
        case "/bridge":
            headers["Content-Type"] = "text/plain"
            let request = task.request
            let bytes = request.httpBody ?? Data()
            print(mode, "bridge", request.httpMethod ?? "-", bytes.count, request.httpBodyStream != nil)
            body = request.httpMethod == "POST" ? "ok" : "bad"
        default:
            headers["Content-Type"] = "text/plain"
            body = "other"
        }
        let data = Data(body.utf8)
        headers["Content-Length"] = String(data.count)
        let response = HTTPURLResponse(url: url, statusCode: 200, httpVersion: "HTTP/1.1", headerFields: headers)!
        task.didReceive(response)
        task.didReceive(data)
        task.didFinish()
    }
    func webView(_ view: WKWebView, stop task: WKURLSchemeTask) {}
    func userContentController(_ controller: WKUserContentController, didReceive message: WKScriptMessage) {
        print(mode, message.body)
        if message.body as? String == "done" { done = true }
    }
    func webView(_ view: WKWebView, decidePolicyFor action: WKNavigationAction,
                 decisionHandler: @escaping (WKNavigationActionPolicy) -> Void) {
        let url = action.request.url!
        let ours = url.scheme == "bae-panel" && url.host == "test.local"
        if !ours { print(mode, "navigation blocked", url.absoluteString) }
        decisionHandler(ours ? .allow : .cancel)
    }
    func webView(_ view: WKWebView, createWebViewWith configuration: WKWebViewConfiguration,
                 for action: WKNavigationAction, windowFeatures: WKWindowFeatures) -> WKWebView? {
        print(mode, "popup blocked")
        return nil
    }
}

let app = NSApplication.shared
app.setActivationPolicy(.accessory)
app.finishLaunching()
for mode in ["base", "none", "one"] {
    let config = WKWebViewConfiguration()
    config.websiteDataStore = .nonPersistent()
    config.preferences.javaScriptCanOpenWindowsAutomatically = true
    let probe = Probe(mode)
    config.setURLSchemeHandler(probe, forURLScheme: "bae-panel")
    let removeRTC = """
        for (const name of ["RTCPeerConnection","webkitRTCPeerConnection"])
          Object.defineProperty(globalThis,name,{value:undefined,writable:false,configurable:false});
        """
    config.userContentController.addUserScript(WKUserScript(source: removeRTC, injectionTime: .atDocumentStart, forMainFrameOnly: false))
    config.userContentController.add(probe, name: "probe")
    let rect = NSRect(x: 0, y: 0, width: 380, height: 240)
    let window = NSWindow(contentRect: rect, styleMask: [.titled], backing: .buffered, defer: false)
    let view = WKWebView(frame: rect, configuration: config)
    view.navigationDelegate = probe
    view.uiDelegate = probe
    window.contentView = view
    window.orderFrontRegardless()
    view.load(URLRequest(url: URL(string: "bae-panel://test.local/index.html")!))
    let deadline = Date().addingTimeInterval(15)
    while !probe.done && Date() < deadline {
        RunLoop.main.run(until: Date().addingTimeInterval(0.10))
    }
    if !probe.done { print(mode, "timeout") }
    view.stopLoading()
    window.orderOut(nil)
}
