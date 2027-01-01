import hashlib,json,os
from pathlib import Path
assert os.environ["GITHUB_ACTIONS"]=="true"
base=Path.cwd()
def package(n):
    exe=base/'target/release/bae.exe'
    assert hashlib.sha256(exe.read_bytes()).hexdigest()=='6bb3fe092e266915015f023715273c537501760991deeed27154e6c25f3f7ae4'
    return exe
