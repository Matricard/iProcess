//! What AppKit knows about running applications, and their icons.

use objc2::AnyThread;
use objc2::rc::autoreleasepool;
use objc2_app_kit::{
    NSApplicationActivationPolicy, NSBitmapImageRep, NSCompositingOperation, NSDeviceRGBColorSpace,
    NSGraphicsContext, NSRunningApplication, NSWorkspace,
};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};
use std::collections::HashMap;

/// PID → display name of the apps that show in the Dock.
pub fn running_apps() -> HashMap<i32, String> {
    autoreleasepool(|_| {
        NSWorkspace::sharedWorkspace()
            .runningApplications()
            .iter()
            .filter(|app| app.activationPolicy() == NSApplicationActivationPolicy::Regular)
            .map(|app| {
                let name = app
                    .localizedName()
                    .map(|n| n.to_string())
                    .unwrap_or_default();
                (app.processIdentifier(), name)
            })
            .collect()
    })
}

/// Asks an app to quit, as Cmd+Q does, or makes it quit at once.
/// False when `pid` is not an app or refused the request.
pub fn quit_app(pid: i32, force: bool) -> bool {
    autoreleasepool(|_| {
        NSRunningApplication::runningApplicationWithProcessIdentifier(pid).is_some_and(|app| {
            if force {
                app.forceTerminate()
            } else {
                app.terminate()
            }
        })
    })
}

/// Outermost bundle in a path: helpers live inside their app's own bundle.
pub fn bundle_of(path: &str) -> Option<&str> {
    path.find(".app/").map(|at| &path[..at + 4])
}

/// Icon of a file as premultiplied RGBA, `size` × `size` pixels.
pub fn icon(path: &str, size: usize) -> Option<Vec<u8>> {
    autoreleasepool(|_| unsafe {
        let image = NSWorkspace::sharedWorkspace().iconForFile(&NSString::from_str(path));
        let side = size as isize;
        let bitmap = NSBitmapImageRep::initWithBitmapDataPlanes_pixelsWide_pixelsHigh_bitsPerSample_samplesPerPixel_hasAlpha_isPlanar_colorSpaceName_bytesPerRow_bitsPerPixel(
            NSBitmapImageRep::alloc(),
            std::ptr::null_mut(),
            side,
            side,
            8,
            4,
            true,
            false,
            NSDeviceRGBColorSpace,
            side * 4,
            32,
        )?;
        let context = NSGraphicsContext::graphicsContextWithBitmapImageRep(&bitmap)?;
        NSGraphicsContext::saveGraphicsState_class();
        NSGraphicsContext::setCurrentContext(Some(&context));
        let target = NSRect::new(NSPoint::ZERO, NSSize::new(size as f64, size as f64));
        image.drawInRect_fromRect_operation_fraction(
            target,
            NSRect::ZERO,
            NSCompositingOperation::Copy,
            1.0,
        );
        NSGraphicsContext::restoreGraphicsState_class();
        let data = bitmap.bitmapData();
        (!data.is_null()).then(|| std::slice::from_raw_parts(data, size * size * 4).to_vec())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outermost_bundle() {
        let helper = "/Applications/A.app/Contents/Frameworks/B.app/Contents/MacOS/B";
        assert_eq!(bundle_of(helper), Some("/Applications/A.app"));
        assert_eq!(bundle_of("/usr/bin/top"), None);
    }
}
