"""Private Hub launcher and fixed upstream relay. No public bind or system changes."""
import argparse
import asyncio
import contextlib
import ipaddress
import json
import os
from pathlib import Path
import secrets
import signal
import socket
import subprocess
import sys
import time

from guard import Watch, isolated, log, only_ours, preflight

TAIL = ipaddress.ip_network("100.64.0.0/10")


def local_tail():
    for binary in ("tailscale", "/Applications/Tailscale.app/Contents/MacOS/Tailscale"):
        try:
            ip = subprocess.check_output([binary, "ip", "-4"], timeout=8,
                                         stderr=subprocess.DEVNULL).decode().splitlines()[0].strip()
            if ipaddress.ip_address(ip) in TAIL:
                return ip
        except (OSError, ValueError, IndexError, subprocess.SubprocessError):
            continue
    raise RuntimeError("no local tail address")


def put_secret(file, value):
    with open(os.open(file, os.O_CREAT | os.O_EXCL | os.O_WRONLY, 0o600), "w") as out:
        json.dump(value, out)


class Relay:
    def __init__(self, address, rate):
        self.target = address
        self.limit = rate
        self.tasks = set()
        self.blocked = 0
        self.counts = [0, 0]
        self.free = 0

    def close_connections(self):
        for task in list(self.tasks):
            task.cancel()

    def cut(self, duration):
        self.blocked = time.monotonic() + duration
        self.close_connections()
        log("cut", seconds=duration)

    async def pump(self, src, dest, direction):
        while True:
            buf = await src.read(16384)
            if not buf:
                break
            now = time.monotonic()
            self.free = max(self.free, now) + len(buf) / self.limit
            await asyncio.sleep(self.free - now)
            if time.monotonic() < self.blocked:
                return
            dest.write(buf)
            await dest.drain()
            self.counts[direction] += len(buf)

    async def connection(self, reader, writer):
        this = asyncio.current_task()
        self.tasks.add(this)
        upstream = None
        jobs = []
        try:
            if time.monotonic() < self.blocked or len(self.tasks) > 12:
                return
            remote, upstream = await asyncio.wait_for(asyncio.open_connection(*self.target), 5)
            jobs = [asyncio.create_task(self.pump(reader, upstream, 0)),
                    asyncio.create_task(self.pump(remote, writer, 1))]
            await asyncio.wait(jobs, return_when=asyncio.FIRST_COMPLETED)
        except (OSError, asyncio.TimeoutError):
            pass
        finally:
            self.tasks.discard(this)
            for task in jobs:
                task.cancel()
            for sock in (writer, upstream):
                if sock is not None:
                    sock.transport.abort()
            await asyncio.gather(*jobs, return_exceptions=True)


async def host(args):
    base = args.state.resolve()
    base.mkdir(exist_ok=False, parents=True, mode=0o700)
    preflight(args.role, base)
    if os.name == "nt":
        raise RuntimeError("outbound only")
    if args.server == "auto":
        bind = local_tail()
    elif args.server == "loopback":
        bind = "127.0.0.1"
    else:
        raise RuntimeError("invalid mode")
    # Hub listens only at the local Tailscale IPv4. Loopback is for a
    # pre-authorized SSH forward, never for publishing another listener.
    if args.hub and bind == "127.0.0.1":
        raise RuntimeError("Hub needs a private address")
    if not args.hub and bind != "127.0.0.1":
        raise RuntimeError("forwarding is loopback-only")
    hub = watch = server = None
    relay = Relay((bind, args.port), args.limit)
    link = base / "link.json"
    try:
        if args.hub:
            token = secrets.token_urlsafe(32)
            env = isolated(base / "isolated")
            env.update(BAE_HUB_TOKEN=token, BAE_HUB_ANONYMOUS="none",
                       BAE_HUB_LISTEN="%s:%s" % relay.target,
                       BAE_HUB_DATA=str(base / "hub-data"), BAE_HUB_LOG="error")
            hub = subprocess.Popen([str(args.hub.resolve(strict=True))], env=env, cwd=base,
                                   stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL,
                                   stderr=subprocess.DEVNULL)
            watch = Watch(hub, args.role, base)
            log("hub", pid=hub.pid)
            for _ in range(50):
                if hub.poll() is not None:
                    raise RuntimeError("private hub failed")
                try:
                    with socket.create_connection(relay.target, timeout=.2) as sock:
                        sock.sendall(b"GET /healthz HTTP/1.1\r\nHost: local\r\nConnection: close\r\n\r\n")
                        if b" 200 " in sock.recv(256):
                            break
                except OSError:
                    pass
                await asyncio.sleep(.2)
            else:
                raise RuntimeError("hub did not start")
        else:
            token = args.key.read_text().strip()
        server = await asyncio.start_server(relay.connection, bind, args.listen)
        put_secret(link, {"address": "%s:%d" % (bind, args.listen), "token": token})
        log("ready", bytes_per_sec=relay.limit)
        stop = asyncio.Event()
        loop = asyncio.get_running_loop()
        for sig in (signal.SIGTERM, signal.SIGINT):
            loop.add_signal_handler(sig, stop.set)
        last = start = time.monotonic()
        down = False
        while not stop.is_set() and not (base / "STOP").exists():
            now = time.monotonic()
            if hub is not None and hub.poll() is not None:
                raise RuntimeError("private hub exited")
            if now - start >= args.lifetime or sum(relay.counts) >= args.budget:
                log("stop", reason="time or traffic limit")
                break
            request = base / "cut"
            if request.is_file():
                secs = int(request.read_text().strip())
                request.unlink()
                if secs not in (5, 60, 300) or down:
                    raise RuntimeError("invalid cut")
                relay.cut(secs)
                down = True
            if down and now >= relay.blocked:
                log("restored")
                down = False
            if now - last >= 5:
                log("wire", active=len(relay.tasks), up=relay.counts[0], down=relay.counts[1],
                    peak=watch.peak if watch else 0)
                last = now
            await asyncio.sleep(.08)
    finally:
        if server:
            server.close()
            await server.wait_closed()
        relay.close_connections()
        if relay.tasks:
            await asyncio.gather(*list(relay.tasks), return_exceptions=True)
        if link.exists():
            link.unlink()
        only_ours(hub)
        log("closed", up=relay.counts[0], down=relay.counts[1])
        if watch:
            watch.close()


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--hub", type=Path)
    parser.add_argument("--key", type=Path)
    parser.add_argument("--server", choices=["auto", "loopback"], default="auto")
    parser.add_argument("--role", choices=["milan", "us", "linux"], default="milan")
    parser.add_argument("--state", required=True, type=Path)
    parser.add_argument("--limit", type=int, default=3_000_000)
    parser.add_argument("--port", type=int, default=17431)
    parser.add_argument("--listen", type=int, default=17432)
    parser.add_argument("--lifetime", type=int, default=1800)
    parser.add_argument("--budget", type=int, default=3_000_000_000)
    args = parser.parse_args()
    if not 0 < args.limit <= 3_000_000 or args.port == args.listen:
        parser.error("invalid transport settings")
    try:
        asyncio.run(host(args))
    except Exception as e:
        log("failure", kind=type(e).__name__)
        sys.exit(1)


if __name__ == "__main__":
    main()
