// Added by Velo.
//! Tests of `fast/glide.rs`, on scenes alone.

use crate::{
    Bounds, ContentMask, Glide, Hsla, Point, Quad, ScaledPixels, Scene,
    fast::{
        glide::Still,
        rounded_clip::{ClipOperation, record},
    },
    point, size,
};

fn at(y: f32, height: f32) -> Bounds<ScaledPixels> {
    Bounds {
        origin: point(ScaledPixels(0.), ScaledPixels(y)),
        size: size(ScaledPixels(100.), ScaledPixels(height)),
    }
}

/// A scene with a quad outside the glide and one at `y` inside.
fn scene(glide: &Glide, y: f32) -> Scene {
    let quad = |bounds| Quad {
        bounds,
        content_mask: ContentMask {
            bounds: at(0., 100.),
        },
        background: Hsla::red().into(),
        ..Default::default()
    };
    let mut scene = Scene::default();
    scene.insert_primitive(quad(at(90., 10.)));
    scene.add_glide(glide);
    let id = glide.id();
    record(
        &mut scene,
        ClipOperation::Glide {
            id,
            area: at(0., 100.),
        },
    );
    scene.insert_primitive(quad(at(y, 10.)));
    record(&mut scene, ClipOperation::End);
    scene.finish();
    scene
}

fn tops(scene: &Scene) -> Vec<f32> {
    let mut tops: Vec<f32> = scene.quads.iter().map(|q| q.bounds.origin.y.0).collect();
    tops.sort_by(f32::total_cmp);
    tops
}

fn down(y: f32) -> Point<ScaledPixels> {
    point(ScaledPixels(0.), ScaledPixels(y))
}

#[test]
fn a_glide_moves_its_content_and_the_still_and_nothing_else() {
    let glide = Glide::default();
    let old = scene(&glide, 20.);
    assert_eq!(tops(&old), [20., 90.]);

    glide.leave(Still::of(&old, &glide, true).unwrap());
    glide.set_in_device_pixels(down(60.), down(-40.));
    // The old quad is above the area by now, and so not drawn.
    assert_eq!(tops(&scene(&glide, 5.)), [65., 90.]);
    glide.set_in_device_pixels(down(85.), down(-15.));
    let between = scene(&glide, 5.);
    assert_eq!(tops(&between), [5., 90., 90.]);
    assert!(
        between
            .quads
            .iter()
            .all(|quad| quad.content_mask.bounds == at(0., 100.))
    );

    glide.rest();
    assert!(!glide.has_still());
    assert_eq!(tops(&scene(&glide, 5.)), [5., 90.]);
}

#[test]
fn a_still_taken_on_the_way_is_what_stood_on_screen() {
    let glide = Glide::default();
    glide.leave(Still::of(&scene(&glide, 20.), &glide, true).unwrap());
    glide.set_in_device_pixels(down(50.), down(-10.));
    let between = scene(&glide, 5.);
    let whole = Still::of(&between, &glide, true).unwrap();
    let content = Still::of(&between, &glide, false).unwrap();

    for (still, expected) in [(whole, vec![11., 56., 90.]), (content, vec![56., 90.])] {
        glide.leave(still);
        // The new content is still outside.
        glide.set_in_device_pixels(down(100.), down(1.));
        assert_eq!(tops(&scene(&glide, 5.)), expected);
    }
}

#[test]
fn a_replayed_stretch_moves_as_it_did() {
    let glide = Glide::default();
    let source = scene(&glide, 5.);
    glide.set_in_device_pixels(down(30.), down(0.));
    let mut replayed = Scene::default();
    replayed.replay(0..source.len(), &source);
    replayed.finish();
    assert_eq!(tops(&replayed), [35., 90.]);
    // The operations keep the resting place, for the next replay.
    let mut again = Scene::default();
    again.replay(0..replayed.len(), &replayed);
    again.finish();
    assert_eq!(tops(&again), [35., 90.]);
}
