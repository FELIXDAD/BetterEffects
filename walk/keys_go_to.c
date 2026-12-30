// keys_go_to: the program the keys go to (its number), 0 when the system does not say. For mac_guard.py: asked from Python itself, Python becomes a program with a Dock icon and comes to the front.
#include <ApplicationServices/ApplicationServices.h>
#include <stdio.h>
#pragma clang diagnostic ignored "-Wdeprecated-declarations"
int main(void) { ProcessSerialNumber n = {0, 0}; pid_t p = 0; if (GetFrontProcess(&n) || GetProcessPID(&n, &p)) p = 0; printf("%d\n", p); return 0; }
