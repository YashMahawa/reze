// A temporary 1920x1080 virtual monitor for benchmarks; gone when this exits.
#import <Cocoa/Cocoa.h>
@interface CGVirtualDisplayDescriptor : NSObject
@property(retain) NSString *name; @property unsigned int maxPixelsWide, maxPixelsHigh, vendorID, productID, serialNum;
@property CGSize sizeInMillimeters; @property(retain) dispatch_queue_t queue;
@end
@interface CGVirtualDisplayMode : NSObject
- (instancetype)initWithWidth:(unsigned int)w height:(unsigned int)h refreshRate:(double)r;
@end
@interface CGVirtualDisplaySettings : NSObject
@property unsigned int hiDPI; @property(retain) NSArray *modes;
@end
@interface CGVirtualDisplay : NSObject
- (instancetype)initWithDescriptor:(CGVirtualDisplayDescriptor *)d;
- (BOOL)applySettings:(CGVirtualDisplaySettings *)s;
@property(readonly) CGDirectDisplayID displayID;
@end
int main(void) { @autoreleasepool {
    CGVirtualDisplayDescriptor *d = [CGVirtualDisplayDescriptor new];
    d.name = @"Reze bench"; d.maxPixelsWide = 1920; d.maxPixelsHigh = 1080; d.sizeInMillimeters = CGSizeMake(530, 300);
    d.vendorID = 0x1234; d.productID = 0x5678; d.serialNum = 1; d.queue = dispatch_get_main_queue();
    CGVirtualDisplay *v = [[CGVirtualDisplay alloc] initWithDescriptor:d];
    CGVirtualDisplaySettings *s = [CGVirtualDisplaySettings new];
    s.hiDPI = 0; s.modes = @[[[CGVirtualDisplayMode alloc] initWithWidth:1920 height:1080 refreshRate:60]];
    if (!v || ![v applySettings:s]) { puts("failed"); return 1; }
    [[NSRunLoop currentRunLoop] runUntilDate:[NSDate dateWithTimeIntervalSinceNow:2]];
    CGRect r = CGDisplayBounds(v.displayID);
    printf("display %u at %.0f,%.0f %.0fx%.0f\n", v.displayID, r.origin.x, r.origin.y, r.size.width, r.size.height);
    fflush(stdout);
    [[NSRunLoop currentRunLoop] runUntilDate:[NSDate dateWithTimeIntervalSinceNow:5400]];
} return 0; }
