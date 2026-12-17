#import <AVFoundation/AVFoundation.h>

// Called only on the capture worker, leaving the main thread free for the prompt.
int request_microphone(void) {
    @autoreleasepool {
        AVAuthorizationStatus state = [AVCaptureDevice authorizationStatusForMediaType:AVMediaTypeAudio];
        if (state == AVAuthorizationStatusAuthorized) return 1;
        if (state != AVAuthorizationStatusNotDetermined) return 0;
        dispatch_semaphore_t done = dispatch_semaphore_create(0);
        __block BOOL granted = NO;
        [AVCaptureDevice requestAccessForMediaType:AVMediaTypeAudio completionHandler:^(BOOL ok) {
            granted = ok;
            dispatch_semaphore_signal(done);
        }];
        dispatch_semaphore_wait(done, DISPATCH_TIME_FOREVER);
        return granted;
    }
}

// The application menu and the Dock's Quit action must pass through the same
// unsaved-work checks. Tao installs its own delegate at launch. Add only the
// optional method it leaves unimplemented, retaining the rest of that delegate.
#import <AppKit/AppKit.h>
#import <objc/runtime.h>
static void (*requestQuit)(void);
static NSApplicationTerminateReply scribeShouldTerminate(id self, SEL selector, NSApplication *sender) {
    (void)self; (void)selector; (void)sender;
    requestQuit();
    return NSTerminateCancel;
}

void guard_dock_quit(void (*callback)(void)) {
    requestQuit = callback;
    id delegate = NSApp.delegate;
    if (delegate) {
        class_addMethod(object_getClass(delegate), @selector(applicationShouldTerminate:),
                        (IMP)scribeShouldTerminate, "Q@:@");
    }
}
