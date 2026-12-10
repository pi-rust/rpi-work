// Run with an AppKit session. Pass the production gesture script and an HTTP test page
// with a button at (20, 20) and at least two viewport heights of scrollable content.
#import "browser_mac.m"
#import <objc/runtime.h>
#include <assert.h>

static NSURL *opened;
static NSData *captured;
static BOOL completed, succeeded;

static BOOL recordOpen(id workspace, SEL command, NSURL *url) {
    opened = url;
    return YES;
}

static void finish(void *context, bool success, const uint8_t *bytes, size_t length) {
    NSData *data = bytes ? [NSData dataWithBytes:bytes length:length] : nil;
    dispatch_async(dispatch_get_main_queue(), ^{
        captured = data;
        succeeded = success;
        completed = YES;
    });
}

static void waitFor(BOOL (^ready)(void)) {
    NSDate *deadline = [NSDate dateWithTimeIntervalSinceNow:12];
    while (!ready() && deadline.timeIntervalSinceNow > 0) {
        [NSRunLoop.mainRunLoop runUntilDate:[NSDate dateWithTimeIntervalSinceNow:0.02]];
    }
    assert(ready());
}

static void gesture(void *view, NSString *script, NSString *args) {
    completed = NO;
    work_browser_gesture(view, [NSString stringWithFormat:@"%@(%@)", script, args].UTF8String, NULL, finish);
    waitFor(^BOOL { return completed; });
    assert(succeeded);
}

static NSData *snapshot(void *view) {
    completed = NO;
    work_browser_snapshot(view, NULL, finish);
    waitFor(^BOOL { return completed; });
    assert(succeeded && captured.length > 100);
    return captured;
}

int main(int argc, const char **argv) {
    assert(argc == 3);
    @autoreleasepool {
        NSApplication *app = NSApplication.sharedApplication;
        [app setActivationPolicy:NSApplicationActivationPolicyAccessory];
        [app finishLaunching];
        NSWindow *window = [[NSWindow alloc] initWithContentRect:NSMakeRect(0, 0, 640, 480)
            styleMask:NSWindowStyleMaskTitled backing:NSBackingStoreBuffered defer:NO];
        window.title = @"WorkrPi browser regression";
        [window orderFront:nil];
        void *view = work_browser_create(NULL, NULL);
        WorkBrowser *browser = (__bridge WorkBrowser *)view;
        void *host = (__bridge void *)window.contentView;
        for (NSNumber *size in @[@220, @320, @430, @640]) {
            CGFloat width = size.doubleValue;
            work_browser_mount(view, host, 0, 0, width, 480, false, 1, true);
            [browser layoutSubtreeIfNeeded];
            assert(browser.more.hidden == (width >= 570));
            assert(NSWidth(browser.address.frame) >= 72);
            assert(NSMinY(browser.page.frame) == NSMaxY(browser.toolbar.frame));
            for (NSView *a in browser.toolbar.subviews) {
                if (a.hidden || a == browser.divider) continue;
                assert(NSContainsRect(browser.toolbar.bounds, a.frame));
                for (NSView *b in browser.toolbar.subviews) {
                    if (a != b && !b.hidden && b != browser.divider) assert(!NSIntersectsRect(a.frame, b.frame));
                }
            }
        }
        uint32_t width = 0, height = 0;
        assert(!work_browser_page_size(view, &width, &height) && !work_browser_open_external(view));
        NSURL *url = [NSURL URLWithString:@(argv[2])];
        work_browser_navigate(view, argv[2]);
        waitFor(^BOOL { return browser.hasLoadedPage; });
        assert(work_browser_page_size(view, &width, &height) && width == 640 && height == 440);
        work_browser_set_mobile(view, true);
        assert(work_browser_page_size(view, &width, &height) && width == 390 && height == 440);
        Method method = class_getInstanceMethod(NSWorkspace.class, @selector(openURL:));
        IMP original = method_setImplementation(method, (IMP)recordOpen);
        assert(work_browser_open_external(view) && [opened isEqual:url]);
        method_setImplementation(method, original);
        NSString *script = [NSString stringWithContentsOfFile:@(argv[1]) encoding:NSUTF8StringEncoding error:NULL];
        assert(script);
        NSData *first = snapshot(view);
        gesture(view, script, @"{kind:'click',x:20,y:20,width:390,height:440}");
        gesture(view, script, @"{kind:'scroll',dx:0,dy:900}");
        NSData *second = snapshot(view);
        assert(![first isEqual:second]);
        assert(work_browser_annotation(view, true, 1) && browser.annotationToken);
        assert(work_browser_annotation(view, false, 1) && !browser.annotationToken);
        work_browser_set_mobile(view, false);
        assert(work_browser_page_size(view, &width, &height) && width == 640);
        work_browser_hide(view);
        assert(!work_browser_page_size(view, &width, &height));
        work_browser_destroy(view);
        NSLog(@"Passed browser layout at four widths, external URL, mobile snapshot, gestures, annotation and hide");
    }
}
