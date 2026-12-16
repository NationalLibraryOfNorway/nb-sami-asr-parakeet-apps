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
