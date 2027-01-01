// A self-contained test plug-in. It brings up its first window without
// activating the host, so that a missing host activation stays visible.
#import <AppKit/AppKit.h>
#import <unistd.h>

static void record(NSString *message) {
    FILE *f = fopen(getenv("BAE_PROBE_LOG"), "a");
    if (f) {
        fprintf(f, "%d %d %s\n", getpid(), getppid(), message.UTF8String);
        fclose(f);
    }
}

static void permission(const char *variable) {
    record([NSString stringWithFormat:@"before %s", variable]);
    FILE *f = fopen(getenv(variable), "r");
    int first = f ? fgetc(f) : -1;
    if (f) fclose(f);
    record([NSString stringWithFormat:@"after %s %d", variable, first]);
}

int PluginDataEntryFunction2(void *data, void *registration, void *suites,
                             const char *host, const char *version) {
    @autoreleasepool {
        NSApplication *app = [NSApplication sharedApplication];
        record([NSString stringWithFormat:@"policy %ld %@", (long)app.activationPolicy,
                NSBundle.mainBundle.bundleIdentifier ?: @"none"]);
        if (!getenv("BAE_PROBE_PANEL")) {
            permission("BAE_PROBE_DOCUMENT");
            permission("BAE_PROBE_DOWNLOAD");
            return 0;
        }
        NSWindow *window = [[NSWindow alloc] initWithContentRect:NSMakeRect(0,0,380,100)
            styleMask:NSWindowStyleMaskTitled | NSWindowStyleMaskClosable
            backing:NSBackingStoreBuffered defer:NO];
        window.releasedWhenClosed = NO;
        window.title = @"Test plug-in";
        NSTextField *field = [[NSTextField alloc] initWithFrame:NSMakeRect(24,36,332,28)];
        field.placeholderString = @"Type here";
        [window.contentView addSubview:field];
        [window center];
        [window makeKeyAndOrderFront:nil];
        [window makeFirstResponder:field];
        NSDate *end = [NSDate dateWithTimeIntervalSinceNow:45];
        NSString *previous = nil;
        while (window.visible && end.timeIntervalSinceNow > 0) {
            NSEvent *event = [app nextEventMatchingMask:NSEventMaskAny
                untilDate:[NSDate dateWithTimeIntervalSinceNow:0.05]
                inMode:NSDefaultRunLoopMode dequeue:YES];
            if (event) [app sendEvent:event];
            [app updateWindows];
            NSString *state = [NSString stringWithFormat:@"panel %d key %d text %@",
                                app.active, window.keyWindow, field.stringValue];
            if (![state isEqual:previous]) record(state);
            previous = state;
        }
    }
    return 0;
}
