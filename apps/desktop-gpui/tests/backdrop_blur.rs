//! Headless check for the vendored Metal renderer's frosted-panel pass.
//!
//! The app itself does not draw a backdrop blur on demand; this test builds a
//! scene with one and verifies that the pixels under it really change.

use std::sync::Arc;

use gpui::{
    point, rgb, size, solid_background, transparent_black, BackdropBlur, Bounds, Corners,
    DevicePixels, Edges, Quad, ScaledPixels, Scene, Shadow,
};
use gpui_apple::metal_renderer::{InstanceBufferPool, MetalRenderer};
use parking_lot::Mutex;

fn viewport() -> Bounds<ScaledPixels> {
    Bounds {
        origin: point(ScaledPixels(0.), ScaledPixels(0.)),
        size: size(ScaledPixels(400.), ScaledPixels(400.)),
    }
}

fn half(left: bool) -> Bounds<ScaledPixels> {
    Bounds {
        origin: point(ScaledPixels(if left { 0. } else { 200. }), ScaledPixels(0.)),
        size: size(ScaledPixels(200.), ScaledPixels(400.)),
    }
}

fn quad(bounds: Bounds<ScaledPixels>, color: gpui::Hsla) -> Quad {
    Quad {
        order: 0,
        border_style: Default::default(),
        bounds,
        content_mask: gpui::ContentMask { bounds: viewport() },
        background: solid_background(color),
        border_color: transparent_black(),
        corner_radii: Corners::default(),
        border_widths: Edges::default(),
    }
}

fn halves(scene: &mut Scene) {
    scene.insert_primitive(quad(half(true), rgb(0x000000).into()));
    scene.insert_primitive(quad(half(false), rgb(0xffffff).into()));
}

fn render(scene: &mut Scene) -> image::RgbaImage {
    scene.finish();
    let mut renderer =
        MetalRenderer::new_headless(Arc::new(Mutex::new(InstanceBufferPool::default())))
            .expect("creating headless Metal renderer");
    renderer
        .render_scene_to_image(scene, size(DevicePixels(400), DevicePixels(400)))
        .expect("rendering scene")
}

#[test]
fn frosted_region_blends_the_pixels_beneath_it() {
    let mut plain = Scene::default();
    halves(&mut plain);
    let plain = render(&mut plain);

    let mut frosted = Scene::default();
    halves(&mut frosted);
    let blur_bounds = Bounds {
        origin: point(ScaledPixels(150.), ScaledPixels(150.)),
        size: size(ScaledPixels(100.), ScaledPixels(100.)),
    };
    frosted.push_layer(blur_bounds);
    frosted.insert_primitive(Shadow {
        order: 0,
        blur_radius: ScaledPixels(0.),
        bounds: blur_bounds,
        corner_radii: Corners::default(),
        content_mask: gpui::ContentMask { bounds: viewport() },
        color: transparent_black(),
        element_bounds: blur_bounds,
        element_corner_radii: Corners::default(),
        inset: 0,
        pad: 0,
    });
    frosted.insert_backdrop_blur(BackdropBlur {
        order: 0,
        blur_radius: ScaledPixels(16.),
        bounds: blur_bounds,
        content_mask: gpui::ContentMask { bounds: viewport() },
        corner_radii: Corners::default(),
    });
    frosted.pop_layer();
    let frosted = render(&mut frosted);

    let before = plain.get_pixel(198, 200)[0];
    let after = frosted.get_pixel(198, 200)[0];
    assert!(
        after.abs_diff(before) > 12,
        "the frosted pass did not change the pixels at its centre: {before} -> {after}"
    );
}
