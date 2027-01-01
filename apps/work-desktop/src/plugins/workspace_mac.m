#import <AppKit/AppKit.h>
#import <WebKit/WebKit.h>
#import <math.h>

// The isolated observer reports only the fact of an edit. No text, script calls
// or credentials are passed between the editor and the host.
@class WorkWorkspaceView;
@interface WorkWorkspaceEdits : NSObject <WKScriptMessageHandler>
@property(nonatomic, weak) WorkWorkspaceView *view;
@end

// A provider is never attached to a browser tab, the panel bridge, or its data store.
@interface WorkWorkspaceView : WKWebView <WKNavigationDelegate, WKUIDelegate, NSWindowDelegate>
@property(nonatomic, weak) NSView *owner;
@property(nonatomic, strong) NSWindow *detached;
@property(nonatomic) NSRect dockFrame;
@property(nonatomic) NSRect lastWindowFrame;
- (void)dock:(BOOL)show;
- (void)fitScreen;
- (BOOL)composing;
@property(nonatomic, strong) NSURL *origin;
@property(nonatomic) BOOL failed;
@property(nonatomic) BOOL loaded;
@property(nonatomic) BOOL polling;
@property(nonatomic) BOOL sleeping;
@property(nonatomic) BOOL checkingIdle;
@property(nonatomic) NSUInteger mountGeneration;
@property(nonatomic) NSTimeInterval hiddenSince;
@property(nonatomic) NSTimeInterval nextIdleCheck;
@property(nonatomic) int editorState;
@property(nonatomic) NSUInteger editGeneration;
@property(nonatomic) BOOL started;
@property(nonatomic) BOOL retired;
@property(nonatomic, strong) id dropMonitor;
@property(nonatomic) BOOL trackingDrop;
@property(nonatomic) BOOL movedDrop;
@property(nonatomic) NSPoint dropPoint;
@property(nonatomic) NSRect dropFrame;
@property(nonatomic) NSRect inputArea;
@property(nonatomic) BOOL mayReadDrop;
@property(nonatomic) NSTimeInterval dropTime;
- (void)resetDrop;
@end

@implementation WorkWorkspaceEdits
- (void)userContentController:(WKUserContentController *)controller didReceiveScriptMessage:(WKScriptMessage *)message {
    WorkWorkspaceView *view = self.view;
    if (!view || view.retired || message.webView != view || !message.frameInfo.mainFrame) return;
    view.editGeneration++;
    view.editorState = 3;
}
@end

@implementation WorkWorkspaceView
- (void)resetDrop {
    self.trackingDrop = NO;
    self.movedDrop = NO;
    self.dropTime = 0;
    self.mayReadDrop = NO;
}
// Only this native view can move between its original owner and the single
// window it creates. The web content receives neither handles nor a new URL.
- (void)dock:(BOOL)show {
    [self resetDrop];
    NSWindow *window = self.detached;
    if (!window) return;
    if (!self.retired) [self evaluateJavaScript:@"window.dispatchEvent(new Event('workrpi-presentation'))" completionHandler:nil];
    self.lastWindowFrame = window.frame;
    window.delegate = nil;
    self.detached = nil;
    [self removeFromSuperview];
    [window orderOut:nil];
    [window close];
    self.autoresizingMask = NSViewNotSizable;
    NSView *owner = self.owner;
    self.hidden = !show || !owner.window || self.retired;
    if (!self.retired && owner) {
        self.frame = self.dockFrame;
        [owner addSubview:self];
        if (!self.hidden) [owner.window makeFirstResponder:self];
    }
}
- (BOOL)composing {
    id responder = self.window.firstResponder;
    return [responder respondsToSelector:@selector(hasMarkedText)] && [(id<NSTextInputClient>)responder hasMarkedText];
}
- (BOOL)windowShouldClose:(NSWindow *)sender {
    if (self.composing) { NSBeep(); return NO; }
    if (sender == self.detached) [self dock:YES];
    return NO;
}
- (void)fitScreen {
    NSWindow *window = self.detached;
    NSScreen *screen = window.screen ?: self.owner.window.screen ?: NSScreen.mainScreen;
    if (!window || !screen || window.miniaturized) return;
    NSRect frame = window.frame, visible = screen.visibleFrame;
    frame.size.width = MIN(frame.size.width, NSWidth(visible));
    frame.size.height = MIN(frame.size.height, NSHeight(visible));
    frame.origin.x = MAX(NSMinX(visible), MIN(frame.origin.x, NSMaxX(visible)-NSWidth(frame)));
    frame.origin.y = MAX(NSMinY(visible), MIN(frame.origin.y, NSMaxY(visible)-NSHeight(frame)));
    if (!NSEqualRects(frame,window.frame)) [window setFrame:frame display:YES];
}
- (void)ownerVisibilityChanged:(NSNotification *)note {
    NSWindow *owner = self.owner.window;
    if (self.detached && (!owner.visible || owner.miniaturized)) [self dock:NO];
}
- (void)screenListChanged:(NSNotification *)note { [self fitScreen]; }
- (void)webView:(WKWebView *)webView decidePolicyForNavigationAction:(WKNavigationAction *)action
 decisionHandler:(void (^)(WKNavigationActionPolicy))decide {
    NSURL *url = action.request.URL;
    BOOL same = [url.scheme isEqual:self.origin.scheme] && [url.host isEqual:self.origin.host] &&
        [url.port isEqual:self.origin.port] && !url.user && !url.password;
    // No redirects, additional top-level documents, file access or popups.
    BOOL entry = !self.started && [url isEqual:self.origin] && action.targetFrame.isMainFrame;
    if (entry) self.started = YES;
    BOOL allow = !self.retired && same && action.targetFrame && (entry || !action.targetFrame.isMainFrame);
    decide(allow ? WKNavigationActionPolicyAllow : WKNavigationActionPolicyCancel);
}
- (void)webView:(WKWebView *)webView didFinishNavigation:(WKNavigation *)navigation { self.loaded = YES; }
- (void)webViewWebContentProcessDidTerminate:(WKWebView *)webView { self.failed = YES; }
- (void)webView:(WKWebView *)view didFailNavigation:(WKNavigation *)nav withError:(NSError *)error { self.failed = YES; }
- (void)webView:(WKWebView *)view didFailProvisionalNavigation:(WKNavigation *)nav withError:(NSError *)error { self.failed = YES; }
- (NSDragOperation)draggingEntered:(id<NSDraggingInfo>)sender { return NSDragOperationNone; }
- (BOOL)performDragOperation:(id<NSDraggingInfo>)sender { return NO; }
@end

void *work_workspace_create(void *parent, unsigned short port, const char *key, const char *secret) {
    if (!parent || !key || !secret || port < 1024) return NULL;
    NSURL *url = [NSURL URLWithString:[NSString stringWithFormat:@"http://127.0.0.1:%hu/", port]];
    NSString *header = [NSString stringWithFormat:@"%s=%s; Path=/; HttpOnly; SameSite=Strict", key, secret];
    NSHTTPCookie *cookie = [NSHTTPCookie cookiesWithResponseHeaderFields:@{@"Set-Cookie":header} forURL:url].firstObject;
    if (!cookie || !cookie.HTTPOnly) return NULL;
    WKWebViewConfiguration *config = [WKWebViewConfiguration new];
    config.websiteDataStore = WKWebsiteDataStore.nonPersistentDataStore;
    if (@available(macOS 14.0, *)) {
        config.preferences.inactiveSchedulingPolicy = WKInactiveSchedulingPolicySuspend;
    }
    config.preferences.javaScriptCanOpenWindowsAutomatically = NO;
    WorkWorkspaceView *view = [[WorkWorkspaceView alloc] initWithFrame:NSZeroRect configuration:config];
    view.origin = url;
    WorkWorkspaceEdits *edits = [WorkWorkspaceEdits new];
    edits.view = view;
    WKContentWorld *observer = [WKContentWorld worldWithName:@"work.workspace.edits"];
    WKUserContentController *controller = view.configuration.userContentController;
    [controller addScriptMessageHandler:edits contentWorld:observer name:@"modified"];
    NSString *watch = @"addEventListener('input',()=>webkit.messageHandlers.modified.postMessage(true),true)";
    [controller addUserScript:[[WKUserScript alloc] initWithSource:watch injectionTime:WKUserScriptInjectionTimeAtDocumentStart forMainFrameOnly:YES inContentWorld:observer]];
    view.owner = (__bridge NSView *)parent;
    [NSNotificationCenter.defaultCenter addObserver:view selector:@selector(ownerVisibilityChanged:) name:NSWindowDidChangeOcclusionStateNotification object:view.owner.window];
    [NSNotificationCenter.defaultCenter addObserver:view selector:@selector(screenListChanged:) name:NSApplicationDidChangeScreenParametersNotification object:nil];
    view.navigationDelegate = view;
    view.UIDelegate = view;
    NSString *pattern = [NSString stringWithFormat:@"^http://127\\.0\\.0\\.1:%hu/",port];
    NSArray *rules = @[
        @{@"trigger":@{@"url-filter":@".*"},@"action":@{@"type":@"block"}},
        @{@"trigger":@{@"url-filter":pattern},@"action":@{@"type":@"ignore-previous-rules"}},
        @{@"trigger":@{@"url-filter":[pattern stringByReplacingOccurrencesOfString:@"http:" withString:@"ws:"]},@"action":@{@"type":@"ignore-previous-rules"}},
        @{@"trigger":@{@"url-filter":@"^blob:"},@"action":@{@"type":@"ignore-previous-rules"}},
        @{@"trigger":@{@"url-filter":@"^data:"},@"action":@{@"type":@"ignore-previous-rules"}}
    ];
    NSString *source = [[NSString alloc] initWithData:[NSJSONSerialization dataWithJSONObject:rules options:0 error:NULL] encoding:NSUTF8StringEncoding];
    NSString *identifier = [@"work-local-workspace-" stringByAppendingString:NSUUID.UUID.UUIDString];
    WKContentRuleListStore *store = WKContentRuleListStore.defaultStore;
    [store compileContentRuleListForIdentifier:identifier encodedContentRuleList:source completionHandler:^(WKContentRuleList *list, NSError *error) {
        if (error || !list) { view.failed = YES; return; }
        [view.configuration.userContentController addContentRuleList:list];
        [store removeContentRuleListForIdentifier:identifier completionHandler:^(NSError *err) { (void)err; }];
        if (view.retired) return;
        [config.websiteDataStore.httpCookieStore setCookie:cookie completionHandler:^{
            if (!view.retired) [view loadRequest:[NSURLRequest requestWithURL:url]];
        }];
    }];
    return (__bridge_retained void *)view;
}

void work_workspace_mount(void *raw, void *host, double x, double y, double width, double height) {
    WorkWorkspaceView *view = (__bridge WorkWorkspaceView *)raw;
    NSView *parent = (__bridge NSView *)host;
    if (!parent || parent != view.owner || width <= 0 || height <= 0 || !isfinite(x+y+width+height)) {
        if (!view.hidden) {
            view.hiddenSince = NSProcessInfo.processInfo.systemUptime;
            view.mountGeneration++;
        }
        [view dock:NO];
        if (!view.hidden && view.window.firstResponder == view) [view.window makeFirstResponder:view.owner];
        view.hidden = YES;
        return;
    }
    NSRect b = parent.bounds;
    NSRect frame = NSMakeRect(NSMinX(b)+x,parent.flipped ? NSMinY(b)+y : NSMaxY(b)-y-height,width,height);
    if (view.hidden) {
        view.mountGeneration++;
        view.hiddenSince = 0;
        view.nextIdleCheck = 0;
        if (view.sleeping) {
            view.sleeping = NO;
            view.editorState = 1;
        }
    }
    view.dockFrame = frame;
    if (view.detached) return;
    if (!NSEqualRects(view.frame,frame)) view.frame = frame;
    if (view.superview != parent) [parent addSubview:view];
    view.hidden = NO;
}

// Only observe this application's left-button gestures. Keep no file names,
// screen history or pasteboard data. Only the owning workbench can consume it.
void work_workspace_watch_drop(void *raw) {
    WorkWorkspaceView *view = (__bridge WorkWorkspaceView *)raw;
    if (view.dropMonitor || view.retired) return;
    __weak WorkWorkspaceView *weakView = view;
    view.dropMonitor = [NSEvent addLocalMonitorForEventsMatchingMask:
        NSEventMaskLeftMouseDown | NSEventMaskLeftMouseDragged | NSEventMaskLeftMouseUp
        handler:^NSEvent *(NSEvent *event) {
            WorkWorkspaceView *v = weakView;
            if (!v || v.retired || v.hidden || v.sleeping || !v.loaded || !v.window) return event;
            NSWindow *owner = v.owner.window;
            if (event.type == NSEventTypeLeftMouseDown) {
                [v resetDrop];
                if (event.window == v.window) {
                    NSPoint start = [v convertPoint:event.locationInWindow fromView:nil];
                    v.trackingDrop = NSPointInRect(start,v.visibleRect);
                }
            } else if (v.trackingDrop && event.type == NSEventTypeLeftMouseDragged) {
                v.movedDrop = YES;
            } else if (v.trackingDrop && event.type == NSEventTypeLeftMouseUp) {
                v.trackingDrop = NO;
                if (!v.movedDrop || !NSApp.active || !owner.visible || owner.miniaturized ||
                    owner.attachedSheet || !event.window || event.window != v.window) return event;
                NSPoint screen = [event.window convertPointToScreen:event.locationInWindow];
                if ([NSWindow windowNumberAtPoint:screen belowWindowWithWindowNumber:0] != owner.windowNumber) return event;
                NSPoint point = [v.owner convertPoint:[owner convertPointFromScreen:screen] fromView:nil];
                NSRect b = v.owner.bounds;
                if (!NSPointInRect(point,v.owner.visibleRect)) return event;
                v.dropPoint = NSMakePoint(point.x - NSMinX(b), v.owner.flipped ? point.y - NSMinY(b) : NSMaxY(b) - point.y);
                if (!NSPointInRect(v.dropPoint, v.inputArea)) return event;
                v.dropFrame = owner.frame;
                v.dropTime = NSProcessInfo.processInfo.systemUptime;
            }
            return event;
        }];
}

static BOOL consumeWorkspaceDrop(WorkWorkspaceView *view, NSRect target, NSTimeInterval now) {
    NSTimeInterval released = view.dropTime;
    NSRect prior = view.inputArea;
    view.inputArea = target;
    view.dropTime = 0;
    return released > 0 && now >= released && now - released <= 2.5 &&
        NSEqualRects(prior,target) && NSPointInRect(view.dropPoint,target);
}

int work_workspace_take_drop(void *raw, double x, double y, double width, double height) {
    WorkWorkspaceView *view = (__bridge WorkWorkspaceView *)raw;
    NSWindow *owner = view.owner.window;
    NSRect target = isfinite(x+y+width+height) && width > 0 && height > 0 ? NSMakeRect(x,y,width,height) : NSZeroRect;
    view.mayReadDrop = consumeWorkspaceDrop(view,target,NSProcessInfo.processInfo.systemUptime) &&
        view.dropMonitor && !view.retired && !view.hidden && !view.sleeping && view.loaded &&
        NSApp.active && owner.visible && !owner.miniaturized && !owner.attachedSheet &&
        NSEqualRects(view.dropFrame,owner.frame);
    return view.mayReadDrop;
}

int work_workspace_detached(void *raw) {
    return ((__bridge WorkWorkspaceView *)raw).detached != nil;
}

int work_workspace_separate_focus(void *raw) {
    WorkWorkspaceView *view = (__bridge WorkWorkspaceView *)raw;
    return !view.retired && !view.hidden && NSApp.active && view.owner.window.visible &&
        !view.owner.window.miniaturized && view.detached.keyWindow && view.window == view.detached;
}

int work_workspace_toggle_window(void *raw, void *host, const char *title) {
    WorkWorkspaceView *view = (__bridge WorkWorkspaceView *)raw;
    NSView *parent = (__bridge NSView *)host;
    if (!parent.window || view.owner != parent || view.retired || view.hidden ||
        !view.loaded || view.failed || view.composing || !title || view.editorState < 2) return 0;
    if (view.detached) { [view dock:YES]; return 1; }
    if (view.superview != parent) return 0;
    NSRect area = parent.window.screen.visibleFrame;
    if (NSIsEmptyRect(area)) return 0;
    NSRect frame = view.lastWindowFrame;
    if (NSIsEmptyRect(frame)) {
        frame.size = NSMakeSize(MIN(1100,NSWidth(area)),MIN(800,NSHeight(area)));
        frame.origin = NSMakePoint(NSMidX(area)-NSWidth(frame)/2,NSMidY(area)-NSHeight(frame)/2);
    }
    NSWindowStyleMask style = NSWindowStyleMaskTitled | NSWindowStyleMaskClosable |
        NSWindowStyleMaskResizable | NSWindowStyleMaskMiniaturizable;
    NSWindow *window = [[NSWindow alloc] initWithContentRect:[NSWindow contentRectForFrameRect:frame styleMask:style]
        styleMask:style backing:NSBackingStoreBuffered defer:NO];
    if (!window.contentView) return 0;
    window.title = [NSString stringWithUTF8String:title] ?: @"";
    window.releasedWhenClosed = NO;
    window.restorable = NO;
    window.excludedFromWindowsMenu = YES;
    window.tabbingMode = NSWindowTabbingModeDisallowed;
    window.collectionBehavior = NSWindowCollectionBehaviorFullScreenNone;
    window.contentMinSize = NSMakeSize(420,320);
    window.delegate = view;
    [view evaluateJavaScript:@"window.dispatchEvent(new Event('workrpi-presentation'))" completionHandler:nil];
    [view resetDrop];
    view.detached = window;
    [view fitScreen];
    [view removeFromSuperview];
    view.frame = window.contentView.bounds;
    view.autoresizingMask = NSViewWidthSizable | NSViewHeightSizable;
    [window.contentView addSubview:view];
    [window makeKeyAndOrderFront:nil];
    [window makeFirstResponder:view];
    return 1;
}

int work_workspace_sleep_supported(void) {
    if (@available(macOS 14.0, *)) return 1;
    return 0;
}

int work_workspace_sleeping(void *raw) {
    return ((__bridge WorkWorkspaceView *)raw).sleeping;
}

// Called only by the authorized host watchdog. Keep the service alive. WebKit
// controls actual suspension and resumption once the idle view leaves its window.
static const NSTimeInterval workspaceIdleDelay = 45;
static const NSTimeInterval workspaceIdleRetry = 15;
void work_workspace_check_idle(void *raw) {
    WorkWorkspaceView *view = (__bridge WorkWorkspaceView *)raw;
    NSTimeInterval now = NSProcessInfo.processInfo.systemUptime;
    if (!work_workspace_sleep_supported() || !view.loaded || view.failed || view.retired ||
        view.sleeping || view.checkingIdle || !view.hidden || view.detached || !view.owner ||
        view.editorState != 2 || !view.hiddenSince || now < view.hiddenSince+workspaceIdleDelay ||
        now < view.nextIdleCheck) return;
    view.checkingIdle = YES;
    view.nextIdleCheck = now + workspaceIdleRetry;
    NSUInteger mount = view.mountGeneration, edits = view.editGeneration;
    [view callAsyncJavaScript:@"return (await window.workrpiIdleReady?.())===true && window.workrpiWorkspace?.()==='ready';"
        arguments:@{} inFrame:nil inContentWorld:WKContentWorld.pageWorld completionHandler:^(id result, NSError *error) {
            view.checkingIdle = NO;
            if (error || ![result isEqual:@YES] || view.retired || view.failed || view.sleeping ||
                view.detached || !view.hidden || !view.owner || view.mountGeneration != mount ||
                view.editGeneration != edits || view.editorState != 2) return;
            view.sleeping = YES;
            view.editorState = 1;
            [view removeFromSuperview];
        }];
}

int work_workspace_state(void *raw) {
    WorkWorkspaceView *view = (__bridge WorkWorkspaceView *)raw;
    if (view.sleeping) return view.failed ? -1 : 1;
    if (view.loaded && !view.polling && !view.retired && !view.failed) {
        view.polling = YES;
        NSUInteger generation = view.editGeneration;
        [view evaluateJavaScript:@"window.workrpiWorkspace?.()" completionHandler:^(id value, NSError *error) {
            view.polling = NO;
            if (view.retired || view.sleeping || generation != view.editGeneration) return;
            if (error || ![value isKindOfClass:NSString.class]) view.editorState = 0;
            else if ([value isEqual:@"dirty"]) view.editorState = 3;
            else if ([value isEqual:@"ready"]) view.editorState = 2;
            else view.editorState = 1;
        }];
    }
    return view.failed ? -1 : view.editorState;
}

void work_workspace_event(void *raw, const char *json) {
    WorkWorkspaceView *view = (__bridge WorkWorkspaceView *)raw;
    if (view.retired || view.sleeping || !view.loaded || !json) return;
    [view callAsyncJavaScript:@"window.dispatchEvent(new CustomEvent('workrpi-open',{detail:JSON.parse(payload)}))"
        arguments:@{@"payload":[NSString stringWithUTF8String:json]} inFrame:nil inContentWorld:WKContentWorld.pageWorld completionHandler:nil];
}

void work_workspace_destroy(void *raw) {
    WorkWorkspaceView *view = (__bridge_transfer WorkWorkspaceView *)raw;
    view.retired = YES;
    if (view.dropMonitor) [NSEvent removeMonitor:view.dropMonitor];
    view.dropMonitor = nil;
    [NSNotificationCenter.defaultCenter removeObserver:view name:NSApplicationDidChangeScreenParametersNotification object:nil];
    [NSNotificationCenter.defaultCenter removeObserver:view name:NSWindowDidChangeOcclusionStateNotification object:nil];
    [view dock:NO];
    view.navigationDelegate = nil;
    view.UIDelegate = nil;
    [view stopLoading];
    [view removeFromSuperview];
}

// The host can pull a bounded snapshot or a user-selected excerpt. The page
// cannot initiate a host command or access the destination session.
typedef void (*WorkspaceReply)(void *, const char *, size_t);
void work_workspace_read(void *raw, int kind, const char *file, void *context, WorkspaceReply reply) {
    WorkWorkspaceView *view = (__bridge WorkWorkspaceView *)raw;
    BOOL allowDrop = view.mayReadDrop;
    view.mayReadDrop = NO;
    if (view.retired || view.sleeping || !view.loaded || kind < 0 || kind > 6 || (kind == 6 && !allowDrop) || (kind == 5 && !file) || (kind && view.hidden)) {
        reply(context, NULL, 0);
        return;
    }
    NSString *path = file ? [NSString stringWithUTF8String:file] : @"";
    if (!path) { reply(context, NULL, 0); return; }
    NSString *request = @"const v = kind===6 ? window.workrpiDroppedPaths?.() : kind===5 ? await window.workrpiRecovery?.(file) : kind===0 ? window.workrpiSnapshot?.() : kind===3 ? window.workrpiReview?.() : kind===4 ? window.workrpiEditorContext?.() : window.workrpiExcerpt?.(kind===1?'selection':'diagnostics');"
                        "return typeof v==='string' && v.length<=15360 ? v : null;";
    [view callAsyncJavaScript:request arguments:@{@"kind":@(kind), @"file":path} inFrame:nil inContentWorld:WKContentWorld.pageWorld
        completionHandler:^(id value, NSError *error) {
            if (error || view.retired || view.sleeping || (kind && view.hidden) || ![value isKindOfClass:NSString.class]) {
                reply(context, NULL, 0);
                return;
            }
            NSData *bytes = [value dataUsingEncoding:NSUTF8StringEncoding];
            if (bytes.length > (kind == 5 ? 12288 : kind ? 4096 : 15360)) reply(context, NULL, 0);
            else reply(context, bytes.bytes, bytes.length);
        }];
}

void work_workspace_context(void *raw, const char *json) {
    WorkWorkspaceView *view = (__bridge WorkWorkspaceView *)raw;
    if (view.retired || view.sleeping || !view.loaded || !json) return;
    [view resetDrop];
    [view callAsyncJavaScript:@"window.dispatchEvent(new CustomEvent('workrpi-context',{detail:JSON.parse(payload)}))"
        arguments:@{@"payload":[NSString stringWithUTF8String:json]} inFrame:nil inContentWorld:WKContentWorld.pageWorld completionHandler:nil];
}
