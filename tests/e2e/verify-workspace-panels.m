// Compile and run through tests/e2e/plugin-workspace.py in an AppKit session.
#import "panel_mac.m"

static void *notes, *events;
static BOOL configured, loaded, subscribed;

static void receive(const void *context, const uint8_t *bytes, size_t length) {
    if (!bytes) exit(10);
    NSData *data = [NSData dataWithBytes:bytes length:length];
    NSDictionary *request = [NSJSONSerialization JSONObjectWithData:data options:0 error:NULL];
    NSString *action = request[@"action"];
    NSDictionary *args = request[@"arguments"];
    NSDictionary *value;
    if (context == notes && [action isEqual:@"config"] && !configured) {
        configured = YES;
        value = @{@"revision":@0,@"values":@{@"label":@"Example"}};
    } else if (context == notes && configured && [action isEqual:@"get"] && [args[@"key"] isEqual:@"notes"]) {
        loaded = YES;
        value = @{@"revision":@0,@"found":@NO,@"value":[NSNull null]};
    } else if (context == events && [action isEqual:@"git"] && !subscribed) {
        subscribed = YES;
        value = @{@"subscription":@"fixture"};
    } else {
        exit(11);
    }
    NSData *result = [NSJSONSerialization dataWithJSONObject:@{@"id":request[@"id"],@"value":value} options:0 error:NULL];
    work_panel_reply((void *)context, result.bytes, result.length);
    if (loaded && subscribed) {
        dispatch_async(dispatch_get_main_queue(), ^{
            WorkInspectorPanel *first = (__bridge WorkInspectorPanel *)notes;
            WorkInspectorPanel *second = (__bridge WorkInspectorPanel *)events;
            if (!first.page || !second.page || first.page == second.page) exit(12);
            work_panel_destroy(notes);
            if (first.superview || !second.superview || !second.page) exit(13);
            const char *event = "{\"type\":\"hostState\",\"field\":\"projectEvent\",\"value\":{\"subscription\":\"fixture\",\"event\":{\"kind\":\"git\",\"dirty\":true}}}";
            work_panel_event(events,(const uint8_t *)event,strlen(event));
            work_panel_destroy(events);
            if (second.superview) exit(14);
            NSLog(@"Installed center and bottom panels used independent ports and lifetimes");
            exit(0);
        });
    }
}

static void *mount(void *host, NSData *bridge, NSString *html, double y) {
    NSData *body = [html dataUsingEncoding:NSUTF8StringEncoding];
    void *panel = work_panel_create(host,body.bytes,body.length,bridge.bytes,bridge.length,NULL,receive);
    if (!panel) exit(2);
    ((__bridge WorkInspectorPanel *)panel).context = panel;
    work_panel_mount(panel,host,0,y,640,240);
    return panel;
}

int main(int argc, const char *argv[]) {
    if (argc != 3) return 1;
    @autoreleasepool {
        NSApplication *app = NSApplication.sharedApplication;
        [app setActivationPolicy:NSApplicationActivationPolicyAccessory];
        NSWindow *window = [[NSWindow alloc] initWithContentRect:NSMakeRect(100,100,640,480)
            styleMask:NSWindowStyleMaskTitled backing:NSBackingStoreBuffered defer:NO];
        NSData *bridge = [NSData dataWithContentsOfFile:@(argv[1])];
        NSDictionary *bundle = [NSJSONSerialization JSONObjectWithData:[NSData dataWithContentsOfFile:@(argv[2])] options:0 error:NULL];
        void *host = (__bridge void *)window.contentView;
        notes = mount(host,bridge,bundle[@"files"][@"notes.html"],0);
        events = mount(host,bridge,bundle[@"files"][@"events.html"],240);
        [window orderFront:nil];
        dispatch_after(dispatch_time(DISPATCH_TIME_NOW,12*NSEC_PER_SEC),dispatch_get_main_queue(),^{ exit(15); });
        [app run];
    }
}
