#import <Cocoa/Cocoa.h>
#import <WebKit/WebKit.h>
static void pump(double seconds){
    NSDate *deadline = [NSDate dateWithTimeIntervalSinceNow:seconds];
    while([deadline timeIntervalSinceNow]>0) {
        NSEvent* e=[NSApp nextEventMatchingMask:NSEventMaskAny untilDate:[NSDate dateWithTimeIntervalSinceNow:.01] inMode:NSDefaultRunLoopMode dequeue:YES];
        if(e) [NSApp sendEvent:e];
    }
}
static id js(WKWebView *view, NSString *code){
    __block id answer=nil;
    [view evaluateJavaScript:code completionHandler:^(id value, NSError* error) {answer=value?:@"error";if(error) NSLog(@"%@",error);}];
    for(int i=0;i<100 && !answer;i++) pump(.03);
    return answer;
}
static void submit(CGEventSourceRef src, CGEventType type, CGFloat x, CGFloat y){
    if(![NSApp isActive]) exit(7);
    CGEventRef event=CGEventCreateMouseEvent(src,type,CGPointMake(x,y),kCGMouseButtonLeft);
    CGEventSetIntegerValueField(event,kCGMouseEventClickState,type==kCGEventMouseMoved?0:1);
    CGEventSetFlags(event,0);
    CGEventPost(kCGHIDEventTap,event);
    CFRelease(event);
    pump(.35);
}
int main(){@autoreleasepool{
    [NSApplication sharedApplication];
    [NSApp setActivationPolicy:NSApplicationActivationPolicyRegular];
    [NSApp finishLaunching];
    NSRect frame=NSMakeRect(0,0,490,250);
    NSWindow *win=[[NSWindow alloc] initWithContentRect:frame styleMask:NSWindowStyleMaskTitled backing:NSBackingStoreBuffered defer:NO];
    WKWebView *view=[[WKWebView alloc] initWithFrame:frame configuration:[WKWebViewConfiguration new]];
    win.contentView=view;
    [win center];[win makeKeyAndOrderFront:nil];
    [NSApp activateIgnoringOtherApps:YES];
    [view loadHTMLString:@"<input id='amount' style='width:360px;position:absolute;left:40px;top:80px;margin:0' type='range' min='0' max='2' step='0.01' value='1'><script>const item=document.getElementById('amount');let events=[];for(const type of ['pointermove','pointerdown','pointerup','mousemove','input','change','lostpointercapture'])document.addEventListener(type,e=>events.push([type,e.clientX,e.buttons,e.isTrusted,item.value].join('-')),true);</script>" baseURL:nil];
    pump(2);
    CGEventSourceRef src=CGEventSourceCreate(kCGEventSourceStateHIDSystemState);
    for (int cap=1;cap>=0;--cap){
        NSArray* pt=js(view,cap?@"events=[];item.value=1;item.onpointerdown=e=>item.setPointerCapture(e.pointerId);var r=item.getBoundingClientRect();[r.x+r.width/2,r.y+r.height/2]":@"events=[];item.value=1;item.onpointerdown=null;var r=item.getBoundingClientRect();[r.x+r.width/2,r.y+r.height/2]");
        NSLog(@"location=%@",pt);
        NSPoint p=[win convertPointToScreen:NSMakePoint([pt[0] doubleValue],250-[pt[1] doubleValue])];
        p.y=NSScreen.mainScreen.frame.size.height-p.y;
        submit(src,kCGEventMouseMoved,p.x,p.y);submit(src,kCGEventLeftMouseDown,p.x,p.y);
        for(int i=1;i<=4;i++) submit(src,kCGEventLeftMouseDragged,p.x-i*35,p.y);
        submit(src,kCGEventLeftMouseUp,p.x-140,p.y);
        NSLog(@"Capture %d %@",cap,js(view,@"events.join(', ')"));
    }
    CFRelease(src);
    return 0;
}}