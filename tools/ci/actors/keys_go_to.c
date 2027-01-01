// Report the process with keyboard focus without activating a new application.
#include <Carbon/Carbon.h>
#include <stdio.h>

int main(void) {
    ProcessSerialNumber process = {0, 0};
    pid_t pid = 0;
    if (GetFrontProcess(&process) != noErr ||
        GetProcessPID(&process, &pid) != noErr || pid <= 0) {
        return 1;
    }
    printf("%d\n", (int)pid);
    return 0;
}
