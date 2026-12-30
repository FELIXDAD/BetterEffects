from pathlib import Path
import os,subprocess,re,time
temp=Path(os.environ["RUNNER_TEMP"])
out=temp/"deflate"
out.mkdir(exist_ok=True)
probe=temp/"deflate-rs"
(probe/"src").mkdir(parents=True)
(probe/"src/lib.rs").touch()
(probe/"build.rs").write_text(Path("deflate-probe.rs").read_text())
(probe/"build_js.rs").write_text(Path("crates/bae-script/build_js.rs").read_text())
groups=[]
for crate in ("bae-anim","bae-cep","bae-script","bae-interop-ae"):
    path=Path("crates")/crate
    for value in re.findall(r'"([^"]+\.js(?:x)?(?:\.deflate)?)"',(path/"build.rs").read_text()):
        if value.endswith(".deflate"):groups.append([crate+"/"+value])
        else:groups[-1].append(str((path/value).resolve()))
assert len(groups)==8
(probe/"groups").write_text("".join("\t".join(group)+"\n" for group in groups))
(probe/"Cargo.toml").write_text("""
[package]
name = "deflate-probe"
version = "0.1.0"
edition = "2024"
[features]
dense = ["dep:zopfli"]
[build-dependencies]
flate2 = { version = "=1.1.11", default-features = false, features = ["zlib-rs"] }
zopfli = { version = "=0.8.4", default-features = false, features = ["std"], optional = true }
[profile.release.package.zopfli]
opt-level = 3
[profile.release.build-override]
opt-level = 3
""")
env=dict(os.environ,PROBE_OUT=str(out))
def run(*args):
    subprocess.run(["cargo",*args],check=True,cwd=probe,env=env)
run("fetch")
run("build","--release","--locked")
start=time.monotonic()
run("build","--release","--features","dense","--locked")
(out/"build.txt").write_text("incremental release build including probe checks and timings: %.3f seconds\n"%(time.monotonic()-start))
for p in out.glob("*.txt"):print(p.name,p.read_text())
