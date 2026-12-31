"""Read the current cell, empty area and property cells of the fixed 1080p proof."""
import sys
def verify(at):
    now, empty, prev, other = (at(x,y) for x,y in [(1152,960),(1100,960),(1100,854),(1046,854)])
    print('cell',now,'empty',empty,'neighboring properties',prev,other,flush=True)
    assert abs(now-209)<=1 and abs(empty-234)<=1 and abs(prev-other)>=2 and min(prev,other)>now+10
if __name__=="__main__":
    if sys.argv[1]=="-":
        pixels=sys.stdin.buffer.read()
        verify(lambda x,y:pixels[(1920*y+x)*3])
    else:
        from PIL import Image
        im=Image.open(sys.argv[1])
        verify(lambda x,y:im.getpixel((x,y))[0])
