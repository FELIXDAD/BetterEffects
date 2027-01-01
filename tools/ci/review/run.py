"""Capture the same UI with the Windows system fonts at both physical scales."""
import os,subprocess,sys,struct
from pathlib import Path
assert os.name=="nt" and os.environ.get("GITHUB_ACTIONS")=="true"
base=Path("screenshots").resolve()
names=os.environ.get("SCENES","first timeline guides pen teams connect server invite issued paste join prepare members remove-member installed remove removed updates permission appearance skin motion").split()
problems=[]
for lang in ["zh","en"]:
    for scale in [1,2]:
        tag=f"{lang}-{scale}00"
        directory=base/tag
        directory.mkdir(parents=True,exist_ok=True)
        home=Path(os.environ["RUNNER_TEMP"])/("review-"+tag)
        home.mkdir(parents=True,exist_ok=True)
        env=dict(os.environ,BAE_LANG=lang,BAE_HOME=str(home),REVIEW_SCALE=str(scale),CAPTURE_DIR=str(directory),REVIEW_SET=" ".join(names))
        print("REVIEW",tag,flush=True)
        try:
            run=subprocess.run(["target/debug/bae.exe"],env=env,capture_output=True,timeout=140)
        except subprocess.TimeoutExpired:
            problems.append(tag+" timeout")
            continue
        log=(run.stdout+run.stderr).decode("utf-8","replace")
        for line in log.splitlines():
            if "REVIEW" in line or "RESULT" in line:print(line,flush=True)
        if run.returncode:
            print("EXIT",run.returncode, log[-2400:],flush=True)
            problems.append(tag+" exited")
        for scene in names:
            image=directory/(scene+".png")
            geom=directory/(scene+".txt")
            if not image.is_file() or image.stat().st_size<9000 or not geom.is_file():
                problems.append(tag+" "+scene+" not captured")
                continue
            with image.open("rb") as f:
                size=struct.unpack(">II",f.read(24)[16:])
            assert size==(1200*scale,820*scale),size
            data=geom.read_text(encoding="utf-8")
            if scene in {"first","teams","connect","server","invite","issued","paste","join","prepare","members","remove-member","remove","permission","appearance","skin","motion"} and "window " not in data:
                problems.append(tag+" "+scene+" no full dialog")
            if scene=="join":
                fields=[r.split(" ",9) for r in data.splitlines() if r.startswith("text ")]
                join=[f for f in fields if f[-1] in ("Join","加入")]
                cancel=[f for f in fields if f[-1] in ("Cancel","取消")]
                if not any(float(a[3])<float(b[1]) and abs(float(a[2])-float(b[2]))<=scale for a in join for b in cancel):
                    problems.append(tag+" Join was dismissed with Enter or was on the wrong side of Cancel")
            if scene in {"pen","guides","installed","updates","removed"}:
                for word in {"pen":["B-Spline Pen","B 样条钢笔"],"guides":["Vertical Safe Area","竖屏安全框"],"installed":["Frame Tools"],"updates":["Line Art"],"removed":["Line Art"]}[scene]:
                    if word in data:break
                else:problems.append(tag+" "+scene+" entry missing")
            print("RESULT",tag,scene,size, image.stat().st_size, [row for row in data.splitlines() if row.startswith("window ")],flush=True)
if problems:sys.exit(repr(problems))
