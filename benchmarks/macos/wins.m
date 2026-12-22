// Prints "pid x y w h" for on-screen normal windows (needs no permission).
#import <Cocoa/Cocoa.h>
int main(void) { @autoreleasepool {
    NSArray *list = CFBridgingRelease(CGWindowListCopyWindowInfo(kCGWindowListOptionOnScreenOnly, kCGNullWindowID));
    for (NSDictionary *w in list) {
        if ([w[(id)kCGWindowLayer] intValue] != 0) continue;
        CGRect r; CGRectMakeWithDictionaryRepresentation((CFDictionaryRef)w[(id)kCGWindowBounds], &r);
        if (r.size.width < 200) continue;
        printf("%d %.0f %.0f %.0f %.0f\n", [w[(id)kCGWindowOwnerPID] intValue], r.origin.x, r.origin.y, r.size.width, r.size.height);
    }
} return 0; }
