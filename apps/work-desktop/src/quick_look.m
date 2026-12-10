#import <Cocoa/Cocoa.h>
#import <QuickLookUI/QuickLookUI.h>

void *work_file_preview_create(const char *path) {
    NSURL *url = [NSURL fileURLWithFileSystemRepresentation:path isDirectory:NO relativeToURL:nil];
    if (!url) return NULL;
    QLPreviewView *view = [[QLPreviewView alloc] initWithFrame:NSZeroRect style:QLPreviewViewStyleNormal];
    view.shouldCloseWithWindow = NO;
    view.autostarts = NO;
    view.previewItem = url;
    return (__bridge_retained void *)view;
}

void work_file_preview_mount(void *raw, void *parent, double x, double y, double width, double height, bool dark) {
    QLPreviewView *view = (__bridge QLPreviewView *)raw;
    NSView *host = (__bridge NSView *)parent;
    if (width <= 0 || height <= 0) { view.hidden = YES; return; }
    NSRect bounds = host.bounds;
    NSRect frame = NSMakeRect(NSMinX(bounds) + x, host.flipped ? NSMinY(bounds) + y : NSMaxY(bounds) - y - height, width, height);
    if (!NSEqualRects(view.frame, frame)) view.frame = frame;
    if (view.superview != host) [host addSubview:view];
    NSAppearanceName appearance = dark ? NSAppearanceNameDarkAqua : NSAppearanceNameAqua;
    if (![view.appearance.name isEqualToString:appearance]) view.appearance = [NSAppearance appearanceNamed:appearance];
    view.hidden = NO;
}

void work_file_preview_hide(void *raw) {
    QLPreviewView *view = (__bridge QLPreviewView *)raw;
    if (!view.hidden) view.hidden = YES;
}

void work_file_preview_destroy(void *raw) {
    QLPreviewView *view = (__bridge_transfer QLPreviewView *)raw;
    [view close];
    [view removeFromSuperview];
}
