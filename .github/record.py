"""Only add diagnostics before and after the existing foreground assertions."""
from pathlib import Path
src = Path('tools/windows/plugin_windows.py')
text = src.read_text()
begin = text.index("        goes_away(results, bae, said, seen, asks, box[1])")
end = text.index("\ndef goes_away(",begin)
block = text[begin:end]
block = '''        U.GetShellWindow.restype = W.HWND
        print("shell", about(U.GetShellWindow()), "before stuck", front.seen[-4:])
        checkpoint = max(0, len(front.seen)-1)
''' + block.replace("    # What it asks", """        print("after stuck", front.seen[checkpoint:], "foreground", about(U.GetForegroundWindow()))

    # What it asks""").replace('        print(bae.tool("script_run"', '''        print("before", what, front.seen[since:], "foreground", about(U.GetForegroundWindow()))
        print(bae.tool("script_run"''').replace("        others = front.others(since, pid)", """        print("after", what, front.seen[since:], "foreground", about(U.GetForegroundWindow()))
        others = front.others(since, pid)""")
patched=text[:begin]+block+text[end:]
assert patched.count("results.add(")==text.count("results.add(")
assert "after stuck" in patched and "before stuck" in patched
compile(patched,str(src),"exec")
src.write_text(patched)
