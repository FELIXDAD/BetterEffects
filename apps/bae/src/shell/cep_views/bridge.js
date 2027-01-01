// Installed at document start. No peer connections bypass the origin list.
(() => {
    for (const name of ["RTCPeerConnection", "webkitRTCPeerConnection"])
        Object.defineProperty(window, name, {value: undefined, configurable: false, writable: false});
    const fail = (code, message) => Object.assign(Error(message), {code});
    const binary = async (path, body) => {
        const response = await fetch(location.protocol + "//" + location.host + path,
            {method: "POST", body});
        if (!response.ok) throw fail("unavailable", "Panel unavailable");
        if (response.headers.get("content-type") === "application/octet-stream")
            return response.arrayBuffer();
        const {error, result, code, line, column} = await response.json();
        if (error !== undefined) throw Object.assign(fail(code, error), {line, column});
        return result;
    };
    const encode = text => new TextEncoder().encode(text);
    const request = data => {
        const body = JSON.stringify(data);
        if (body.length > 1048576 || encode(body).length > 1048576)
            return Promise.reject(fail("limit", "Panel request exceeds 1 MiB"));
        return binary("/__bae", body);
    };
    const listeners = new Map();
    function on(name, callback) {
        if (!["projectChanged", "selectionChanged", "timeChanged", "appearanceChanged"].includes(name)
            || typeof callback !== "function") throw fail("invalid", "Unknown panel event or listener");
        const listener = event => callback(event.detail);
        addEventListener(name, listener);
        listeners.set(name, (listeners.get(name) || 0) + 1);
        let active = true;
        const stop = () => {
            if (!active) return;
            active = false;
            removeEventListener(name, listener);
            const left = listeners.get(name) - 1;
            listeners.set(name, left);
            if (!left) request({op: "listen", name, enabled: false}).catch(() => {});
        };
        request({op: "listen", name, enabled: true}).catch(error => {
            stop();
            console.error(error);
        });
        return stop;
    }
    let dragging = false;
    let pending = Promise.resolve();
    function drag(phase, steps) {
        const promise = pending.then(async () => {
            const result = await request({op: "drag", phase, steps});
            dragging = phase === "begin" || phase === "update";
            return result;
        });
        pending = promise.catch(() => {});
        return promise;
    }
    addEventListener("keydown", event => {
        if (event.key === "Escape" && dragging) {
            event.preventDefault();
            drag("cancel").catch(() => {});
        }
    });
    async function openFile() {
        const bytes = await request({op: "open"});
        if (!bytes.byteLength) return null;
        const len = new DataView(bytes).getUint32(0, true);
        return {name: new TextDecoder().decode(new Uint8Array(bytes, 4, len)), bytes: bytes.slice(4 + len)};
    }
    async function saveFile(name, bytes) {
        const file = encode(name);
        if (!(bytes instanceof ArrayBuffer) && !ArrayBuffer.isView(bytes))
            throw fail("invalid", "Expected an ArrayBuffer or typed array");
        if (file.length > 255 || bytes.byteLength > 16777216)
            throw fail("limit", "File exceeds 16 MiB or name exceeds 255 bytes");
        const body = new Uint8Array(4 + file.length + bytes.byteLength);
        new DataView(body.buffer).setUint32(0, file.length, true);
        body.set(file, 4);
        body.set(ArrayBuffer.isView(bytes) ? new Uint8Array(bytes.buffer, bytes.byteOffset, bytes.byteLength)
            : new Uint8Array(bytes), 4 + file.length);
        return binary("/__save", body);
    }
    window.bae = Object.freeze({
        SECOND: 705600000,
        query: (name, params = {}) => request({op: "query", name, params}),
        run: steps => request({op: "run", steps}),
        drag, on, openFile, saveFile,
        play: () => request({op: "play"}),
        pause: () => request({op: "pause"}),
        seek: time => request({op: "seek", time}),
        appearance: () => request({op: "appearance"}),
        defineEffect: spec => request({op: "defineEffect", spec}),
        store: Object.freeze({
            get: async (key, scope) => (await request({op: "store", action: "get", key, scope})).value,
            set: (key, value, scope) => request({op: "store", action: "set", key, value, scope}),
            remove: (key, scope) => request({op: "store", action: "remove", key, scope})
        })
    });
    const focus = active => fetch(location.protocol + "//" + location.host + "/__focus",
        {method: "POST", body: String(active)});
    addEventListener("focusin", ({target}) =>
        focus(target.isContentEditable || target.matches("input,textarea,select")));
    addEventListener("focusout", () => focus(false));
})();
