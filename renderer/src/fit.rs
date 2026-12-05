//! Mapping of source content onto a surface (fit modes and crop).

use livewall_protocol::{Crop, FitMode};

/// Transform from surface UV (0..1) to cropped-source UV (0..1). Values
/// outside 0..1 after the transform are letterbox areas.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UvTransform {
    pub scale: [f32; 2],
    pub offset: [f32; 2],
}

pub fn compute(
    fit: FitMode,
    source_size: (u32, u32),
    crop: Crop,
    target_size: (u32, u32),
) -> UvTransform {
    let crop = crop.sanitized();
    let sw = (source_size.0.max(1) as f32 * crop.width).max(1.0);
    let sh = (source_size.1.max(1) as f32 * crop.height).max(1.0);
    let tw = target_size.0.max(1) as f32;
    let th = target_size.1.max(1) as f32;

    let (displayed_w, displayed_h) = match fit {
        FitMode::Stretch => (tw, th),
        FitMode::Fill => {
            let s = (tw / sw).max(th / sh);
            (sw * s, sh * s)
        }
        FitMode::Fit => {
            let s = (tw / sw).min(th / sh);
            (sw * s, sh * s)
        }
        FitMode::Center => (sw, sh),
    };

    let scale = [tw / displayed_w, th / displayed_h];
    UvTransform {
        scale,
        offset: [(1.0 - scale[0]) * 0.5, (1.0 - scale[1]) * 0.5],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn approx(a: [f32; 2], b: [f32; 2]) -> bool {
        (a[0] - b[0]).abs() < 1e-4 && (a[1] - b[1]).abs() < 1e-4
    }

    #[test]
    fn stretch_is_identity() {
        let t = compute(FitMode::Stretch, (640, 480), Crop::default(), (1920, 1080));
        assert!(approx(t.scale, [1.0, 1.0]) && approx(t.offset, [0.0, 0.0]));
    }

    #[test]
    fn fill_crops_overflow() {
        // 4:3 source on 16:9 target: full width, vertical overflow.
        let t = compute(FitMode::Fill, (1600, 1200), Crop::default(), (1920, 1080));
        assert!(approx([t.scale[0], t.offset[0]], [1.0, 0.0]));
        assert!(t.scale[1] < 1.0 && t.offset[1] > 0.0);
    }

    #[test]
    fn fit_letterboxes() {
        let t = compute(FitMode::Fit, (1600, 1200), Crop::default(), (1920, 1080));
        assert!(t.scale[0] > 1.0 && t.offset[0] < 0.0);
        assert!(approx([t.scale[1], t.offset[1]], [1.0, 0.0]));
    }

    #[test]
    fn center_uses_native_size() {
        let t = compute(FitMode::Center, (960, 540), Crop::default(), (1920, 1080));
        assert!(approx(t.scale, [2.0, 2.0]));
        assert!(approx(t.offset, [-0.5, -0.5]));
    }
}
