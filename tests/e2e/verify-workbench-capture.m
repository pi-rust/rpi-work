// Isolated test windows, no desktop capture or approval automation.
#import "macos.m"

static NSWindow *sample, *cover;
static void report(const char *message, int status) {
    fprintf(stderr, "%s\n", message);
    exit(status);
}

static void hidden(void *context, const uint8_t *bytes, size_t length) {
    if (bytes || length) report("Unexpected capture of a hidden window", 4);
    report("PASS covered target, sRGB JPEG and hidden-window refusal", 0);
}

static void captured(void *context, const uint8_t *bytes, size_t length) {
    if (!bytes || length < 4 || bytes[0] != 0xff || bytes[1] != 0xd8 ||
        bytes[length - 2] != 0xff || bytes[length - 1] != 0xd9)
        report("Missing JPEG. Check visibility, screen lock and capture permission.", 2);
    NSData *data = [NSData dataWithBytes:bytes length:length];
    dispatch_async(dispatch_get_main_queue(), ^{
        NSBitmapImageRep *image = [NSBitmapImageRep imageRepWithData:data];
        if (!image || image.pixelsWide < 300 || image.pixelsHigh < 200 ||
            image.pixelsWide > 1920 || image.pixelsHigh > 1920)
            report("Invalid capture size", 3);
        NSColor *center = [[image colorAtX:image.pixelsWide / 2 y:image.pixelsHigh / 2]
            colorUsingColorSpace:NSColorSpace.sRGBColorSpace];
        printf("%ld x %ld, %zu bytes, center sRGB %.3f %.3f %.3f\n",
            image.pixelsWide, image.pixelsHigh, length, center.redComponent,
            center.greenComponent, center.blueComponent);
        // A desktop crop would show the red window in the center. Allow small
        // rounding errors from converting and compressing the target green.
        if (!center || center.greenComponent < 0.9 || center.redComponent > 0.1 || center.blueComponent > 0.1)
            report("Wrong window or color space", 5);
        [sample orderOut:nil];
        work_mac_capture_window((__bridge void *)sample.contentView, NULL, hidden);
    });
}

int main(void) {
    @autoreleasepool {
        if (!CGPreflightScreenCaptureAccess()) report("This test requires prior capture permission", 77);
        NSApplication *app = NSApplication.sharedApplication;
        [app setActivationPolicy:NSApplicationActivationPolicyAccessory];
        [app finishLaunching];
        sample = [[NSWindow alloc] initWithContentRect:NSMakeRect(60, 60, 380, 240)
            styleMask:NSWindowStyleMaskTitled backing:NSBackingStoreBuffered defer:NO];
        sample.title = @"WorkrPi capture fixture";
        sample.backgroundColor = NSColor.greenColor;
        [sample orderFront:nil];
        cover = [[NSWindow alloc] initWithContentRect:NSInsetRect(sample.frame, 95, 60)
            styleMask:NSWindowStyleMaskBorderless backing:NSBackingStoreBuffered defer:NO];
        cover.backgroundColor = NSColor.redColor;
        [cover orderWindow:NSWindowAbove relativeTo:sample.windowNumber];
        dispatch_after(dispatch_time(DISPATCH_TIME_NOW, NSEC_PER_SEC), dispatch_get_main_queue(), ^{
            if (!sample.visible || !cover.visible || !NSPointInRect(NSMakePoint(NSMidX(sample.frame), NSMidY(sample.frame)), cover.frame))
                report("Expected visible overlapping test windows", 6);
            work_mac_capture_window((__bridge void *)sample.contentView, NULL, captured);
        });
        dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 12 * NSEC_PER_SEC), dispatch_get_main_queue(), ^{
            report("Window capture timed out", 7);
        });
        [app run];
    }
}
