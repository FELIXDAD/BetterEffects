// press <key code> <down> <flags>: a key; without arguments: who is in front
#import <AppKit/AppKit.h>
int main(int n, char **a) { @autoreleasepool {
  if (n < 4) { printf("%d\n", [[NSWorkspace sharedWorkspace] frontmostApplication].processIdentifier); return 0; }
  CGEventSourceRef s = CGEventSourceCreate(kCGEventSourceStateHIDSystemState);
  CGEventRef e = CGEventCreateKeyboardEvent(s, atoi(a[1]), atoi(a[2])); CGEventSetFlags(e, strtoull(a[3], 0, 10)); CGEventPost(kCGHIDEventTap, e); usleep(20000); } return 0; }
