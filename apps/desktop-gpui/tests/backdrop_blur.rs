//! Headless check for the vendored Metal renderer's frosted-panel pass.
//!
//! The app itself does not draw a backdrop blur on demand; this test builds a
//! scene with one and verifies that the pixels under it really change.

use std::sync::Arc;

use gpui::{
    point, rgb, size, solid_background, transparent_black, BackdropBlur, Bounds, Corners,
    DevicePixels, Edges, Quad, ScaledPixels, Scene, Shadow, Underline,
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
    frosted.push_layer();
    frosted.insert_primitive(Shadow {
        order: 0,
        blur_radius: ScaledPixels(0.),
        bounds: blur_bounds,
        corner_radii: Corners::default(),
        content_mask: gpui::ContentMask { bounds: viewport() },
        color: transparent_black(),
        shape_bounds: blur_bounds,
        shape_corner_radii: Corners::default(),
        inset: false.into(),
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

#[test]
fn opaque_overlay_above_backdrop_blur_hides_content_underneath() {
    let rect = |x: f32, y: f32, w: f32, h: f32| Bounds {
        origin: point(ScaledPixels(x), ScaledPixels(y)),
        size: size(ScaledPixels(w), ScaledPixels(h)),
    };

    let mut scene = Scene::default();

    let mut window_bg: gpui::Hsla = rgb(0xeeeeec).into();
    window_bg.a = 0.79;
    scene.insert_primitive(quad(viewport(), window_bg));

    // High-contrast halves on the right side for the backdrop blur pass.
    scene.insert_primitive(quad(rect(220., 0., 90., 400.), rgb(0x000000).into()));
    scene.insert_primitive(quad(rect(310., 0., 90., 400.), rgb(0xffffff).into()));

    // Contrasting rounded badge + underline on the left (mirroring a sidebar/editor row).
    let mut badge_color: gpui::Hsla = rgb(0x7c3aed).into();
    badge_color.a = 0.5;
    scene.insert_primitive(Quad {
        order: 0,
        border_style: Default::default(),
        bounds: rect(40., 100., 100., 80.),
        content_mask: gpui::ContentMask { bounds: viewport() },
        background: solid_background(badge_color),
        border_color: transparent_black(),
        corner_radii: Corners::all(ScaledPixels(6.)),
        border_widths: Edges::default(),
    });
    scene.insert_primitive(Underline {
        order: 0,
        pad: 0,
        bounds: rect(40., 130., 100., 4.),
        content_mask: gpui::ContentMask { bounds: viewport() },
        color: rgb(0xef4444).into(),
        thickness: ScaledPixels(4.),
        wavy: false.into(),
    });

    // Frosted region over the right-side halves (mirroring a code editor gutter).
    let blur_bounds = rect(260., 80., 100., 200.);
    scene.push_layer();
    scene.insert_primitive(Shadow {
        order: 0,
        blur_radius: ScaledPixels(0.),
        bounds: blur_bounds,
        corner_radii: Corners::default(),
        content_mask: gpui::ContentMask { bounds: viewport() },
        color: transparent_black(),
        shape_bounds: blur_bounds,
        shape_corner_radii: Corners::default(),
        inset: false.into(),
        pad: 0,
    });
    scene.insert_backdrop_blur(BackdropBlur {
        order: 0,
        blur_radius: ScaledPixels(16.),
        bounds: blur_bounds,
        content_mask: gpui::ContentMask { bounds: viewport() },
        corner_radii: Corners::default(),
    });
    scene.pop_layer();

    // Opaque cream overlays painted above both the badge/underline and the blur.
    let cream = rgb(0xf8f7f0);
    scene.insert_primitive(quad(rect(20., 80., 160., 160.), cream.into()));
    scene.insert_primitive(quad(rect(240., 200., 140., 80.), cream.into()));

    let rendered = render(&mut scene);
    let expected = [0xf8u8, 0xf7u8, 0xf0u8, 255u8];

    for (label, x, y) in [
        ("overlay over badge/underline", 90u32, 140u32),
        ("overlay over backdrop blur", 300u32, 240u32),
    ] {
        let px = rendered.get_pixel(x, y);
        assert!(
            px[0].abs_diff(expected[0]) <= 2
                && px[1].abs_diff(expected[1]) <= 2
                && px[2].abs_diff(expected[2]) <= 2
                && px[3] == expected[3],
            "{label} at ({x}, {y}) bled through: got {:?}, expected {:?}",
            px.0,
            expected
        );
    }

    // Uncovered center of the blurred region near the x=310 seam must still blur.
    let blur_px = rendered.get_pixel(308, 120);
    assert!(
        blur_px[0] > 12 && blur_px[0] < 243,
        "uncovered blurred region at (308, 120) was not blurred: got {:?}",
        blur_px.0
    );
}
