// mbar <pid> <menu> [<item> ...]: presses an item of the menu bar of the program <pid>, by its whole name (or that with "…"). The Apple menu, the first
// one, is neither read nor pressed: "Log Out" and "Shut Down" are in it. Only for a BAE of these walks. Prints "ok", or what is missing and what is there.
#import <AppKit/AppKit.h>
#import <ApplicationServices/ApplicationServices.h>
#include <libproc.h>
static id get(AXUIElementRef e, CFStringRef k) { CFTypeRef v = 0; AXUIElementCopyAttributeValue(e, k, &v); return CFBridgingRelease(v); }
static NSString *name(id e) { id t = get((__bridge AXUIElementRef)e, kAXTitleAttribute); return [t isKindOfClass:NSString.class] ? t : @""; }
static NSArray *children(id e) { id c = get((__bridge AXUIElementRef)e, kAXChildrenAttribute); return [c isKindOfClass:NSArray.class] ? c : @[]; }
int main(int n, char **v) { @autoreleasepool {
  if (n < 3) return 2;
  pid_t pid = atoi(v[1]); char path[PROC_PIDPATHINFO_MAXSIZE] = {0};
  if (proc_pidpath(pid, path, sizeof path) <= 0 || !getenv("BAE_WALK_EXE") || strcmp(path, getenv("BAE_WALK_EXE"))) { printf("not ours: %d %s\n", pid, path); return 9; }
  AXUIElementRef app = AXUIElementCreateApplication(pid); AXUIElementSetMessagingTimeout(app, 8);
  id bar = get(app, kAXMenuBarAttribute); if (!bar) { printf("no menu bar\n"); return 1; }
  NSArray *all = children(bar); all = all.count ? [all subarrayWithRange:NSMakeRange(1, all.count - 1)] : @[]; id found = nil;
  for (int i = 2; i < n; i++) {
    NSString *want = @(v[i]); found = nil;
    for (id one in all) { NSString *t = name(one); if ([t isEqual:want] || [t isEqual:[want stringByAppendingString:@"…"]] || [t isEqual:[want stringByAppendingString:@"..."]]) { found = one; break; } }
    pid_t whose = 0; if (found) AXUIElementGetPid((__bridge AXUIElementRef)found, &whose);
    if (!found || whose != pid) { printf("missing %s; there: ", v[i]); for (id one in all) printf("%s | ", name(one).UTF8String); printf("\n"); return 1; }
    if (i + 1 < n) { NSMutableArray *in = [NSMutableArray new]; for (id menu in children(found)) [in addObjectsFromArray:children(menu)]; all = in; }
  }
  if (n < 4) { printf("ok, only looked\n"); return 0; }
  id on = get((__bridge AXUIElementRef)found, kAXEnabledAttribute); int r = AXUIElementPerformAction((__bridge AXUIElementRef)found, kAXPressAction);
  printf("ok %d enabled=%s\n", r, [[on description] UTF8String]); return 0;
} }
