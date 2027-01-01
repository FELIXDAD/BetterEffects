"""Confirm that the MCP entry point and access checks match the baseline verbatim."""
from pathlib import Path
import sys

def unchanged(path):
    source = Path(path).read_text()
    prefix, rest = source.split("pub fn read_request(",1)
    suffix = rest.split("    let chunked = headers",1)[1].split("#[cfg(test)]\nmod tests",1)[0]
    assert all(value in prefix + suffix for value in (
        'TcpListener::bind(("127.0.0.1", port))', 'fn authorized', 'fn loopback',
        'fn same', 'req.header("host")', 'req.header("origin")',
        'req.header("authorization")', 'if !authorized(shared, req)',
    ))
    return prefix,suffix

assert unchanged(sys.argv[1]) == unchanged(sys.argv[2])
print("PASS: identical loopback binding, Host, Origin, authorization, body limits and dispatch")
