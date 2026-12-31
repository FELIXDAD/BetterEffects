import os,sys,time,json,ctypes as c
assert os.environ["GITHUB_ACTIONS"]=="true"
clock=time.perf_counter
lib=c.CDLL(None)
lib.pthread_set_qos_class_self_np(0x21,0)
g=c.CDLL('/System/Library/Frameworks/CoreGraphics.framework/CoreGraphics')
class P(c.Structure): _fields_=[("x",c.c_double),("y",c.c_double)]
g.CGEventCreateMouseEvent.argtypes=[c.c_void_p,c.c_uint32,P,c.c_uint32]
g.CGEventCreateMouseEvent.restype=c.c_void_p
g.CGEventPost.argtypes=[c.c_uint32,c.c_void_p]
cf=c.CDLL('/System/Library/Frameworks/CoreFoundation.framework/CoreFoundation')
cf.CFRelease.argtypes=[c.c_void_p]
def move(k,x,y):
    e=g.CGEventCreateMouseEvent(None,k,P(x,y),0)
    g.CGEventPost(0,e)
    cf.CFRelease(e)
a,z,y=map(int,sys.argv[1:])
move(5,a,y)
print('ready',flush=True)
start=float(input())
def wait(at):
    left=at-clock()
    if left>.001: time.sleep(left-.001)
    while clock()<at: pass
moves=[]
wait(start)
move(1,a,y)
try:
    for i in range(1,251):
        wait(start+i*.008)
        move(6,round(a+(z-a)*i/250),y)
        moves.append(clock()-start)
finally:
    move(2,z,y)
    moves.append(clock()-start)
print(json.dumps(moves),flush=True)
