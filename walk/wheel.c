// wheel <x> <y> <lines>: scrolls where the pointer is put, up with more than 0. The caller has asked the guard before.
#include <ApplicationServices/ApplicationServices.h>
int main(int n, char **v) {
  if (n < 4) return 2;
  CGPoint p = CGPointMake(atof(v[1]), atof(v[2])); int k = atoi(v[3]), s = k > 0 ? 1 : -1;
  CGEventRef m = CGEventCreateMouseEvent(0, kCGEventMouseMoved, p, 0); CGEventPost(kCGHIDEventTap, m); CFRelease(m); usleep(120000);
  for (int i = 0; i < abs(k); i++) { CGEventRef e = CGEventCreateScrollWheelEvent(0, kCGScrollEventUnitLine, 1, 3 * s); CGEventSetLocation(e, p); CGEventPost(kCGHIDEventTap, e); CFRelease(e); usleep(60000); }
  return 0;
}
