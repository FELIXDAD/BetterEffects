"""Stands in for github.com for ONE program: a proxy (HTTPS_PROXY) that answers for github.com itself, with a certificate of its
own that only that program is told of (CURL_CA_BUNDLE; on a throw-away Windows machine the machine's store). So the released BAE is walked unchanged.
    github.py cert <folder>                               makes the certificate
    github.py serve <folder with cert> <packages> [port]  /releases/latest leads to the newest version in <packages>"""
import http.server, os, re, socket, socketserver, ssl, subprocess, sys, threading, time
OURS = "/FELIXDAD/BetterEffects/releases"
ASKED = []


def cert(folder, crl="http://127.0.0.1:8129/ca.crl"):
    os.makedirs(folder, exist_ok=True)
    run = lambda *a: subprocess.run(["openssl", *a], cwd=folder, check=True, capture_output=True)
    open(os.path.join(folder, "x.cnf"), "w").write(f"""[req]
distinguished_name=d
[d]
[ca]
basicConstraints=critical,CA:TRUE
keyUsage=critical,keyCertSign,cRLSign
subjectKeyIdentifier=hash
[leaf]
basicConstraints=CA:FALSE
subjectAltName=DNS:github.com
extendedKeyUsage=serverAuth
crlDistributionPoints=URI:{crl}
[one]
database=index.txt
default_md=sha256
default_crl_days=30
""")
    run("req", "-x509", "-newkey", "rsa:2048", "-nodes", "-keyout", "ca.key", "-out", "ca.pem", "-days", "30", "-subj", "/CN=BAE update test", "-config", "x.cnf", "-extensions", "ca")
    run("req", "-newkey", "rsa:2048", "-nodes", "-keyout", "leaf.key", "-out", "leaf.csr", "-subj", "/CN=github.com", "-config", "x.cnf")
    run("x509", "-req", "-in", "leaf.csr", "-CA", "ca.pem", "-CAkey", "ca.key", "-CAcreateserial", "-out", "leaf.pem", "-days", "30", "-extfile", "x.cnf", "-extensions", "leaf")
    open(os.path.join(folder, "index.txt"), "w").close()
    run("ca", "-gencrl", "-name", "one", "-config", "x.cnf", "-keyfile", "ca.key", "-cert", "ca.pem", "-out", "crl.pem")
    run("crl", "-in", "crl.pem", "-outform", "DER", "-out", "ca.crl")
    open(os.path.join(folder, "chain.pem"), "w").write(open(os.path.join(folder, "leaf.pem")).read() + open(os.path.join(folder, "ca.pem")).read())


def newest(packages):
    if not isinstance(packages, str): return packages.latest
    found = [re.fullmatch(r"BAE-(\d+\.\d+\.\d+)-(?!from).*\.(dmg|zip)", n) for n in os.listdir(packages)]
    return max((m[1] for m in found if m), key=lambda v: [int(p) for p in v.split(".")])


def answer(sock, packages):
    file = sock.makefile("rb")
    while True:
        line = file.readline().decode("latin-1")
        if not line.strip(): return
        method, path, _ = line.split(" ", 2); head = {}
        while (one := file.readline().decode("latin-1")).strip():
            name, _, value = one.partition(":"); head[name.lower()] = value.strip()
        say = lambda status, more="", body=b"": sock.sendall(f"HTTP/1.1 {status}\r\nContent-Length: {len(body)}\r\n{more}\r\n".encode() + (body if method != "HEAD" else b""))
        ASKED.append(path); print(time.strftime("%H:%M:%S"), "asked:", method, path, "by", head.get("user-agent"), head.get("range", ""), flush=True)
        name = path.split("?")[0].rsplit("/", 1)[-1]; there = os.path.join(packages, name) if isinstance(packages, str) else packages.packages.get(name, "")
        if not isinstance(packages, str): packages.asked.append((path, head))
        if path == OURS + "/latest": say("302 Found", f"Location: https://github.com{OURS}/tag/v{newest(packages)}\r\n")
        elif path.startswith(OURS + "/tag/"): say("200 OK", body=b"<html>release</html>")
        elif path.startswith(f"{OURS}/download/v{newest(packages)}/") and os.path.isfile(there):
            data = open(there, "rb").read(); m = re.match(r"bytes=(\d+)-", head.get("range", "")); begin = int(m[1]) if m else 0
            more = f"Content-Range: bytes {begin}-{len(data) - 1}/{len(data)}\r\n" if m else ""
            sock.sendall(f"HTTP/1.1 {'206 Partial Content' if m else '200 OK'}\r\nContent-Length: {len(data) - begin}\r\n{more}\r\n".encode())
            for i in range(begin, len(data), 1200000): sock.sendall(data[i:i + 1200000]); time.sleep(0.1 if len(data) > 1000000 else 0)
        else: say("404 Not Found")


class Proxy(socketserver.StreamRequestHandler):
    def handle(self):
        line = self.rfile.readline().decode("latin-1"); path = line.split(" ")[1] if " " in line else ""
        while self.rfile.readline().strip(): pass
        if line.startswith("CONNECT"):
            if path != "github.com:443":
                print("refused:", path, flush=True); self.wfile.write(b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\n\r\n"); return
            self.wfile.write(b"HTTP/1.1 200 Connection established\r\n\r\n"); self.wfile.flush()
            try:
                with self.server.tls.wrap_socket(self.connection, server_side=True) as sock: answer(sock, self.server.packages)
            except (ssl.SSLError, OSError) as e: print("tls:", e, flush=True)
        elif path.endswith("ca.crl"):
            data = open(self.server.crl, "rb").read(); self.wfile.write(b"HTTP/1.1 200 OK\r\nContent-Type: application/pkix-crl\r\nContent-Length: %d\r\n\r\n" % len(data) + data)
        else: self.wfile.write(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n")


class Server(socketserver.ThreadingTCPServer):
    allow_reuse_address = True; daemon_threads = True


def serve(folder, packages, port=8129, wait=False):
    server = Server(("127.0.0.1", port), Proxy); server.packages, server.crl = packages, os.path.join(folder, "ca.crl")
    server.tls = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER); server.tls.load_cert_chain(os.path.join(folder, "chain.pem"), os.path.join(folder, "leaf.key"))
    if wait: server.serve_forever()
    threading.Thread(target=server.serve_forever, daemon=True).start(); return server


def env(folder, port=8129):
    """What the one program is started with."""
    return {"HTTPS_PROXY": f"http://127.0.0.1:{port}", "CURL_CA_BUNDLE": os.path.join(folder, "ca.pem"), "SSL_CERT_FILE": os.path.join(folder, "ca.pem"), "NO_PROXY": "127.0.0.1"}


if __name__ == "__main__":
    if sys.argv[1] == "cert": cert(sys.argv[2])
    else: serve(sys.argv[2], sys.argv[3], int((sys.argv[4:] or [8129])[0]), wait=True)
