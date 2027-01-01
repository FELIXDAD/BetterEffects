// AppKit runs these modal interactions on the shell's main thread.
#import <AppKit/AppKit.h>
#import <UniformTypeIdentifiers/UniformTypeIdentifiers.h>
#import <ColorSync/ColorSync.h>
#import <UserNotifications/UserNotifications.h>

// The saving key follows the display across sleep and connector changes.
void *bae_video_display_id(uint32_t display) {
    CFUUIDRef id = CGDisplayCreateUUIDFromDisplayID(display);
    if (!id) return NULL;
    CFStringRef text = CFUUIDCreateString(NULL, id);
    CFRelease(id);
    return (void *)text;
}

uint32_t bae_video_rate(NSScreen *screen) {
    if (@available(macOS 12.0, *)) return (uint32_t)screen.maximumFramesPerSecond * 1000;
    return 60000;
}

void bae_video_window(NSView *view, NSScreen *screen, bool half) {
    NSWindow *window = view.window;
    NSRect rect = screen.frame;
    if (half) {
        rect.size.width /= 2;
        rect.origin.x += rect.size.width;
    }
    window.ignoresMouseEvents = YES;
    window.hasShadow = NO;
    window.level = NSMainMenuWindowLevel + 1;
    window.collectionBehavior = NSWindowCollectionBehaviorCanJoinAllSpaces |
                                NSWindowCollectionBehaviorFullScreenAuxiliary |
                                NSWindowCollectionBehaviorIgnoresCycle;
    [window setFrame:rect display:NO];
    [window orderFront:nil];
}

@interface BAEImportOptions : NSObject <NSOpenSavePanelDelegate>
@property(strong) NSButton *sequence;
@property(strong) NSSet<NSString *> *compositions;
/// Still extension (lowercase) -> AE's format name, for "<Format> Sequence".
@property(strong) NSDictionary<NSString *, NSString *> *formats;
/// "{} Sequence" and "Sequence not available".
@property(strong) NSString *sequenceTemplate;
@property(strong) NSString *unavailable;
@property(strong) NSButton *order;
@property(strong) NSButton *create;
@property(strong) NSPopUpButton *kind;
/// Whether the one picture selected is one of a series (`import_options::in_series`).
@property(assign) bool (*inSeries)(const char *path);
@end

@implementation BAEImportOptions
- (void)updateOrder {
    self.order.enabled = self.sequence.enabled && self.sequence.state == NSControlStateValueOn;
}

- (void)panelSelectionDidChange:(NSOpenPanel *)panel {
    NSString *extension = panel.URL.pathExtension.lowercaseString;
    BOOL layered = NO;
    BOOL ordinary = NO;
    for (NSURL *url in panel.URLs) {
        NSString *ext = url.pathExtension.lowercaseString;
        if ([ext isEqualToString:@"psd"] || [ext isEqualToString:@"psb"] || [self.compositions containsObject:ext]) {
            layered = YES;
        } else {
            ordinary = YES;
        }
    }
    self.create.enabled = !layered || ordinary;
    if (!self.create.enabled) self.create.state = NSControlStateValueOff;
    self.kind.enabled = layered;
    if (!layered) [self.kind selectItemAtIndex:0];
    NSString *format = self.formats[extension ?: @""];
    self.sequence.enabled = format != nil;
    self.sequence.title = format ? [self.sequenceTemplate stringByReplacingOccurrencesOfString:@"{}" withString:format]
                                 : self.unavailable;
    BOOL series = self.sequence.enabled && panel.URLs.count == 1 && self.inSeries(panel.URL.fileSystemRepresentation);
    self.sequence.state = series ? NSControlStateValueOn : NSControlStateValueOff;
    [self updateOrder];
}
@end

// The ordinary picker has no per-file callback when no sidecars are known.
@interface BAESidecarOptions : BAEImportOptions
@property(strong) NSSet<NSString *> *auxiliary;
@end
@implementation BAESidecarOptions
- (BOOL)panel:(id)sender shouldEnableURL:(NSURL *)url {
    return url.hasDirectoryPath || ![self.auxiliary containsObject:url.pathExtension.lowercaseString];
}
@end

NSArray<NSURL *> *bae_import_panel(NSView *owner, bool multiple, NSArray<NSString *> *labels,
                                   NSArray<NSString *> *sequenceExtensions,
                                   NSArray<NSString *> *sequenceFormats, NSArray<NSString *> *auxiliary, NSArray<NSString *> *compositions, bool (*inSeries)(const char *path),
                                   bool *sequences, bool *alphabetical,
                                   bool *createComp, NSInteger *importKind) NS_RETURNS_RETAINED;
NSArray<NSURL *> *bae_import_panel(NSView *owner, bool multiple, NSArray<NSString *> *labels,
                                   NSArray<NSString *> *sequenceExtensions,
                                   NSArray<NSString *> *sequenceFormats, NSArray<NSString *> *auxiliary, NSArray<NSString *> *compositions, bool (*inSeries)(const char *path),
                                   bool *sequences, bool *alphabetical,
                                   bool *createComp, NSInteger *importKind) {
    NSOpenPanel *panel = NSOpenPanel.openPanel;
    panel.title = labels[0];
    // Not multiple: one file for an item that is there already, and only how
    // its sequence is read.
    panel.canChooseDirectories = multiple;
    panel.canChooseFiles = YES;
    panel.allowsMultipleSelection = multiple;
    NSButton *sequence = [NSButton checkboxWithTitle:labels[1] target:nil action:nil];
    sequence.state = NSControlStateValueOn;
    NSButton *create = [NSButton checkboxWithTitle:labels[2] target:nil action:nil];
    NSButton *order = [NSButton checkboxWithTitle:labels[3] target:nil action:nil];
    __attribute__((objc_precise_lifetime)) BAEImportOptions *delegate;
    if (auxiliary.count) {
        BAESidecarOptions *options = [BAESidecarOptions new];
        options.auxiliary = [NSSet setWithArray:auxiliary];
        delegate = options;
    } else {
        delegate = [BAEImportOptions new];
    }
    delegate.sequence = sequence;
    delegate.compositions = [NSSet setWithArray:compositions];
    delegate.formats = [NSDictionary dictionaryWithObjects:sequenceFormats forKeys:sequenceExtensions];
    delegate.sequenceTemplate = labels[8];
    delegate.unavailable = labels[1];
    delegate.inSeries = inSeries;
    delegate.order = order;
    delegate.create = create;
    sequence.target = delegate;
    sequence.action = @selector(updateOrder);
    panel.delegate = delegate;
    NSPopUpButton *kind = [NSPopUpButton new];
    [kind addItemsWithTitles:@[labels[5], labels[6], labels[7]]];
    delegate.kind = kind;
    [delegate panelSelectionDidChange:panel];
    NSStackView *kindRow = [NSStackView stackViewWithViews:@[[NSTextField labelWithString:labels[4]], kind]];
    NSStackView *options = [NSStackView stackViewWithViews:multiple ? @[kindRow, sequence, order, create]
                                                                        : @[sequence, order]];
    options.orientation = NSUserInterfaceLayoutOrientationVertical;
    options.alignment = NSLayoutAttributeLeading;
    options.edgeInsets = NSEdgeInsetsMake(6, 12, 6, 12);
    panel.accessoryView = options;
    panel.accessoryViewDisclosed = YES;
    if (owner.window) {
        [panel beginSheetModalForWindow:owner.window completionHandler:^(NSModalResponse result) { (void)result; }];
    }
    NSModalResponse result = [panel runModal];
    panel.delegate = nil;
    (void)delegate;
    if (result != NSModalResponseOK) return nil;
    *sequences = sequence.state == NSControlStateValueOn;
    *alphabetical = *sequences && order.state == NSControlStateValueOn;
    *createComp = create.state == NSControlStateValueOn;
    *importKind = kind.indexOfSelectedItem;
    return panel.URLs;
}

@interface BAEOutputOptions : NSObject
@property(strong) NSTextField *name;
@end

@implementation BAEOutputOptions
- (void)updateName:(NSButton *)toggle {
    self.name.enabled = toggle.state == NSControlStateValueOn;
}
@end

NSArray<NSString *> *bae_output_panel(NSView *owner, NSArray<NSString *> *fields, bool checked) NS_RETURNS_RETAINED;
NSArray<NSString *> *bae_output_panel(NSView *owner, NSArray<NSString *> *fields, bool checked) {
    NSSavePanel *panel = NSSavePanel.savePanel;
    panel.title = fields[0];
    panel.canCreateDirectories = YES;
    if (fields[3].length) panel.directoryURL = [NSURL fileURLWithPath:fields[3] isDirectory:YES];
    panel.nameFieldStringValue = fields[4];
    if (@available(macOS 11.0, *)) {
        UTType *type = [UTType typeWithFilenameExtension:fields[5]];
        if (type) panel.allowedContentTypes = @[type];
    }

    __attribute__((objc_precise_lifetime)) BAEOutputOptions *choice = [BAEOutputOptions new];
    NSButton *toggle = [NSButton checkboxWithTitle:fields[1] target:choice action:@selector(updateName:)];
    toggle.state = checked ? NSControlStateValueOn : NSControlStateValueOff;
    NSTextField *name = [NSTextField textFieldWithString:fields[2]];
    name.accessibilityLabel = fields[1];
    [name.widthAnchor constraintEqualToConstant:240].active = YES;
    choice.name = name;
    [choice updateName:toggle];
    [toggle sizeToFit];
    CGFloat inset = NSMinX([toggle.cell titleRectForBounds:toggle.bounds]);
    NSStackView *row = [NSStackView stackViewWithViews:@[name]];
    row.edgeInsets = NSEdgeInsetsMake(0, inset, 0, 0);
    NSStackView *options = [NSStackView stackViewWithViews:@[toggle, row]];
    options.orientation = NSUserInterfaceLayoutOrientationVertical;
    options.alignment = NSLayoutAttributeLeading;
    options.edgeInsets = NSEdgeInsetsMake(6, 12, 6, 12);
    panel.accessoryView = options;
    if (owner.window) {
        [panel beginSheetModalForWindow:owner.window completionHandler:^(NSModalResponse result) { (void)result; }];
    }
    NSModalResponse result = [panel runModal];
    if (result != NSModalResponseOK || !panel.URL.path) return nil;
    return toggle.state == NSControlStateValueOn ? @[panel.URL.path, name.stringValue] : @[panel.URL.path];
}

void bae_dock_progress(int percent) {
    NSApp.dockTile.badgeLabel = percent < 0 ? nil : [NSString stringWithFormat:@"%d%%", percent];
}

@interface BAERenderNotifications : NSObject <UNUserNotificationCenterDelegate>
@end
@implementation BAERenderNotifications
- (void)userNotificationCenter:(UNUserNotificationCenter *)center
       willPresentNotification:(UNNotification *)notification
         withCompletionHandler:(void (^)(UNNotificationPresentationOptions))completion {
    (void)center;
    (void)notification;
    completion(UNNotificationPresentationOptionBanner | UNNotificationPresentationOptionList);
}
@end

// Called by the shared low-priority warm-up thread. Never requests permission.
void bae_prepare_notifications(void) {
    @autoreleasepool {
        if (!NSBundle.mainBundle.bundleIdentifier) return;
        static BAERenderNotifications *delegate;
        static dispatch_once_t once;
        dispatch_once(&once, ^{
            delegate = [BAERenderNotifications new];
            UNUserNotificationCenter.currentNotificationCenter.delegate = delegate;
        });
    }
}

void bae_render_notification(NSString *title) {
    // Command-line and test executables have no notification identity.
    if (!NSBundle.mainBundle.bundleIdentifier) return;
    UNUserNotificationCenter *center = UNUserNotificationCenter.currentNotificationCenter;
    [center requestAuthorizationWithOptions:UNAuthorizationOptionAlert
                          completionHandler:^(BOOL allowed, NSError *error) {
        if (error) NSLog(@"Render notification authorization: %@", error.localizedDescription);
        if (!allowed) return;
        UNMutableNotificationContent *content = [UNMutableNotificationContent new];
        content.title = title;
        UNNotificationRequest *request = [UNNotificationRequest
            requestWithIdentifier:NSUUID.UUID.UUIDString content:content trigger:nil];
        [center addNotificationRequest:request withCompletionHandler:^(NSError *err) {
            if (err) NSLog(@"Render notification: %@", err.localizedDescription);
        }];
    }];
}

void bae_system_shortcuts(bool standard) {
    // Muda's system-owned Hide items target NSApplication directly.
    for (NSMenuItem *item in NSApp.mainMenu.itemArray.firstObject.submenu.itemArray) {
        if (item.action == @selector(hide:) || item.action == @selector(hideOtherApplications:)) {
            NSEventModifierFlags mods = NSEventModifierFlagCommand;
            if (item.action == @selector(hideOtherApplications:)) mods |= NSEventModifierFlagOption;
            if (!standard) mods |= NSEventModifierFlagControl;
            item.keyEquivalentModifierMask = mods;
        }
    }
}
