"""Loopback only. Serialize each TCP direction independently of both product endpoints."""
import asyncio
import itertools
import random
import sys, os, threading
from pathlib import Path
import time

target = int(sys.argv[1])
started = time.monotonic()
connections = {}
impaired = False
count = itertools.count()
wire = [0, 0]
delivered = [0, 0]
retry = [0, 0]
cuts = closed = packets = retries = 0


async def pump(reader, writer, direction, number):
    global packets, retries
    queue = asyncio.Queue(32)
    rng = random.Random(78341291 + number * 2 + direction)
    # Pipeline the bandwidth-delay product. A lost packet is retried once,
    # charged to the link and delays delivery by one RTT in TCP order.
    async def receive():
        global packets, retries
        free = 0.
        while True:
            data = await reader.read(16384)
            if not data:
                await queue.put(None)
                return
            if not impaired:
                wire[direction] += len(data)
                await queue.put((time.monotonic(), data))
                continue
            extra = 0
            for i in range(0, len(data), 1460):
                packets += 1
                if rng.randrange(50) == 0:
                    retries += 1
                    extra += min(1460, len(data)-i)
            free = max(free, time.monotonic()) + (len(data)+extra)/1_250_000
            await asyncio.sleep(max(0, free-time.monotonic()))
            wire[direction] += len(data)
            retry[direction] += extra
            await queue.put((free + 0.1 + (0.2 if extra else 0), data))

    task = asyncio.create_task(receive())
    try:
        while True:
            item = await queue.get()
            if item is None:
                return
            at, data = item
            await asyncio.sleep(max(0, at-time.monotonic()))
            writer.write(data)
            await writer.drain()
            delivered[direction] += len(data)
    finally:
        task.cancel()
        await asyncio.gather(task, return_exceptions=True)


async def connection(reader, writer):
    number = next(count)
    me = asyncio.current_task()
    connections[me] = number
    upstream = None
    tasks = []
    try:
        remote, upstream = await asyncio.open_connection("127.0.0.1", target)
        tasks = [asyncio.create_task(pump(reader, upstream, 0, number)),
                 asyncio.create_task(pump(remote, writer, 1, number))]
        await asyncio.wait(tasks, return_when=asyncio.FIRST_COMPLETED)
    finally:
        connections.pop(me, None)
        for t in tasks:
            t.cancel()
        for w in (writer, upstream):
            if w:
                w.transport.abort()
        await asyncio.gather(*tasks, return_exceptions=True)


def probe(n, i):
    path = Path(os.environ["SMB_MOUNTS"]) / str(i) / f"mount-{os.environ['CASE_NAME']}-{n}-{i}"
    data = bytes([n, i])
    t = time.monotonic()
    try:
        with path.open("xb") as f:
            f.write(data)
            f.flush()
            os.fsync(f.fileno())
        assert path.read_bytes() == data
        result = "passed"
    except Exception as e:
        result = repr(e)
    print(f"MOUNT cut={n} actor={i} ms={round((time.monotonic()-t)*1000)} {result}",file=sys.stderr,flush=True)

async def main():
    global cuts, closed, impaired
    server = await asyncio.start_server(connection, "127.0.0.1", 0)
    port = server.sockets[0].getsockname()[1]
    mount = await asyncio.create_subprocess_exec("bash", str(Path(__file__).with_name("mount.sh")), str(port),stdin=asyncio.subprocess.DEVNULL,stdout=sys.stderr)
    assert await mount.wait() == 0 and len(connections)==2
    print(port, flush=True)
    async with server:
        while cmd := await asyncio.to_thread(sys.stdin.readline):
            if cmd.strip() in ('begin','cut','end'):
                print(f"TRACE {cmd.strip()} ns={time.monotonic_ns()}",file=sys.stderr,flush=True)
            if cmd.strip() == 'begin':
                impaired = True
                print('BEGIN 10Mbps RTT=200ms loss=2%',file=sys.stderr,flush=True)
            if cmd.strip() == 'cut':
                tasks = list(connections)
                cuts += 1
                closed += len(tasks)
                for t in tasks:
                    t.cancel()
                await asyncio.gather(*tasks, return_exceptions=True)
                for i in (0, 1):
                    threading.Thread(target=probe, args=(cuts,i),daemon=True).start()
            print(*wire, *delivered, sum(retry), packets, retries, cuts, closed,
                  len(connections), round((time.monotonic()-started)*1000),flush=True)

asyncio.run(main())
