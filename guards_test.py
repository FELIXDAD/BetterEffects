"""Simulate foreground loss and operator intervention without generating any input."""
from pathlib import Path
import tempfile
import visible as v

def test():
    trace=[]
    v.front=lambda: 123
    v.pid=lambda h: 2048
    v.key_event=lambda key,up:trace.append((key,up))
    def attempt(pid,check):
        try:
            v.input_to(123,pid,check,[17,32])
        except RuntimeError as err:
            print(err)
            return
        raise AssertionError('unsafe input')
    attempt(2049,lambda:None)
    assert not trace
    def focus_changed():
        if trace: v.front=lambda: 456
    attempt(2048,focus_changed)
    assert trace==[(17,False),(17,True)]
    trace.clear()
    v.front=lambda:123
    with tempfile.TemporaryDirectory() as folder:
        monitor=v.Activity(Path(folder))
        def operator():
            if trace: monitor.halt.set()
            monitor.check()
        try:
            attempt(2048,operator)
            assert trace==[(17,False),(17,True)]
            assert (Path(folder)/'resume-after.txt').exists()
        finally:
            monitor.close()
    print('wrong pid, focus loss and human takeover OK')
test()
