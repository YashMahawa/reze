//! GPUI leaves the Metal layer without a colour space, so macOS shows its
//! sRGB values in the display's own gamut: on a wide-gamut screen every
//! theme comes out stronger than designed. Tag the layers sRGB.

#[cfg(target_os = "macos")]
pub fn use_srgb() {
    use std::ffi::c_void;

    use objc2::runtime::{AnyObject, Bool};
    use objc2::{msg_send, sel, Encoding, MainThreadMarker, RefEncode};
    use objc2_app_kit::{NSApplication, NSView};

    #[repr(C)]
    struct ColorSpace {
        _opaque: [u8; 0],
    }
    // SAFETY: the encoding Objective-C gives a CGColorSpaceRef.
    unsafe impl RefEncode for ColorSpace {
        const ENCODING_REF: Encoding = Encoding::Pointer(&Encoding::Struct("CGColorSpace", &[]));
    }

    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        static kCGColorSpaceSRGB: *const c_void;
        fn CGColorSpaceCreateWithName(name: *const c_void) -> *mut ColorSpace;
    }

    fn tag(view: &NSView, space: *mut ColorSpace) {
        // SAFETY: `layer` is a property of every NSView; the colour space is
        // only set on a layer that takes one (CAMetalLayer), which keeps it.
        unsafe {
            let layer: *mut AnyObject = msg_send![view, layer];
            if !layer.is_null() {
                let takes: Bool = msg_send![layer, respondsToSelector: sel!(setColorspace:)];
                if takes.as_bool() {
                    let _: () = msg_send![layer, setColorspace: space];
                }
            }
        }
        for child in view.subviews().iter() {
            tag(&child, space);
        }
    }

    let Some(mtm) = MainThreadMarker::new() else { return };
    // SAFETY: a constant name; the space lives as long as the app.
    let space = unsafe { CGColorSpaceCreateWithName(kCGColorSpaceSRGB) };
    if space.is_null() {
        return;
    }
    for window in NSApplication::sharedApplication(mtm).windows().iter() {
        if let Some(view) = window.contentView() {
            tag(&view, space);
        }
    }
}

#[cfg(not(target_os = "macos"))]
pub fn use_srgb() {}
