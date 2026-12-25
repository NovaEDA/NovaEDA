//! A board and its parts in three dimensions.

mod common;

use std::collections::BTreeSet;

use common::look;
use nova_core::Project;
use nova_layout::Look;
use nova_vision::{Body, Mesh, Model, Scene};

fn is_near(a: [f32; 3], b: [f32; 3]) -> bool {
    a.iter().zip(b).all(|(a, b)| (a - b).abs() < 0.002)
}

/// How large all triangles that face up or down there are together.
fn area(mesh: &Mesh, height: f32) -> f32 {
    let triangles = mesh.triangles.iter().map(|corners| {
        let corners = corners.map(|corner| mesh.corners[corner as usize]);
        let is_there = |corner: &nova_vision::Corner| {
            corner.normal[2].abs() > 0.5 && (corner.place[2] - height).abs() < 1e-4
        };
        if !corners.iter().all(is_there) {
            return 0.0;
        }
        let [a, b, c] = corners.map(|corner| corner.place);
        ((b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1])).abs() / 2.0
    });
    triangles.sum()
}

fn parts(scene: &Scene) -> Vec<&Body> {
    scene.bodies.iter().filter(|body| body.is_part).collect()
}

#[test]
fn a_board_has_its_size_and_its_middle_at_the_origin() {
    let scene = Scene::new(&look(), Vec::new(), |_| None);
    let board = &scene.bodies[0];
    assert!(!board.is_part);
    let bounds = board.mesh.bounds().unwrap();
    // The solder mask is above the copper, which is as thick as the board says.
    assert!(is_near(bounds.from, [-20.0, -10.0, -0.8]), "{bounds:?}");
    assert!(is_near(bounds.to, [20.0, 10.0, 0.8]), "{bounds:?}");
    let base = 0.8 - 0.035;
    let wanted = 40.0 * 20.0 - std::f32::consts::PI * 4.0;
    for height in [base, -base] {
        let area = area(&board.mesh, height);
        // The pieces go over each other a little.
        assert!((-0.1..2.0).contains(&(area - wanted)), "{height}: {area}");
    }
}

#[test]
fn walls_face_away_from_the_board() {
    let scene = Scene::new(&look(), Vec::new(), |_| None);
    let mesh = &scene.bodies[0].mesh;
    let is_wall = |corner: &&nova_vision::Corner| {
        let [_, _, z] = corner.place;
        corner.normal[2].abs() < 0.1 && z.abs() < 0.79
    };
    let (mut outside, mut inside) = (0, 0);
    for corner in mesh.corners.iter().filter(is_wall) {
        let [x, y, _] = corner.place;
        let outward = x * corner.normal[0] + y * corner.normal[1];
        match x.hypot(y) < 2.1 {
            true => {
                inside += 1;
                assert!(outward < 0.0, "{corner:?}");
            }
            false if x.abs() > 19.9 || y.abs() > 9.9 => {
                outside += 1;
                assert!(outward > 0.0, "{corner:?}");
            }
            false => {}
        }
    }
    assert!(outside >= 16 && inside > 40, "{outside} {inside}");
}

#[test]
fn a_part_without_a_model_is_a_box_on_its_side_of_the_board() {
    let scene = Scene::new(&look(), Vec::new(), |_| None);
    let [boxes] = &parts(&scene)[..] else {
        panic!("{:?}", parts(&scene).len());
    };
    assert_eq!(boxes.poses.len(), 2);
    let corners = |number: usize| {
        let corners = boxes.mesh.corners.iter();
        let places = corners.map(|corner| boxes.poses[number].place(corner.place));
        nova_vision::Bounds::around(places).unwrap()
    };
    // The lands go from -2.5 mm to 2.5 mm. The first part is turned by a
    // quarter.
    let front = corners(0);
    assert!(is_near(front.from, [-11.0, 2.5, 0.8]), "{front:?}");
    assert!((front.to[0] + 9.0).abs() < 0.002 && (front.to[1] - 7.5).abs() < 0.002);
    let back = corners(1);
    assert!(is_near(back.to, [12.5, -4.0, -0.8]), "{back:?}");
    assert!(back.from[2] < -1.0);
}

#[test]
fn a_model_is_turned_and_mirrored_as_its_footprint() {
    // Longer to the right than to the back, and out of the board.
    let text = "solid\nfacet normal 0 0 1\nouter loop\nvertex 3 0 0\nvertex 0 1 0\n\
                vertex 0 0 2\nendloop\nendfacet\nendsolid";
    let model = Model::read("models/R.STL", text.as_bytes()).unwrap();
    let scene = Scene::new(&look(), vec![model], |_| Some(0));
    let [body] = &parts(&scene)[..] else {
        panic!("only one model");
    };
    let seen = |number: usize, corner: usize| {
        let pose = &body.poses[number];
        pose.place(body.mesh.corners[corner].place)
    };
    // By a quarter counter-clockwise, right becomes back and back left.
    assert!(is_near(seen(0, 0), [-10.0, 8.0, 0.8]), "{:?}", seen(0, 0));
    assert!(is_near(seen(0, 1), [-11.0, 5.0, 0.8]), "{:?}", seen(0, 1));
    assert!(is_near(seen(0, 2), [-10.0, 5.0, 2.8]), "{:?}", seen(0, 2));
    // On the back, right is left as seen from the front.
    assert!(is_near(seen(1, 0), [7.0, -5.0, -0.8]), "{:?}", seen(1, 0));
    assert!(is_near(seen(1, 1), [10.0, -4.0, -0.8]), "{:?}", seen(1, 1));
    assert!(is_near(seen(1, 2), [10.0, -5.0, -2.8]), "{:?}", seen(1, 2));
    // One that there is none of is a box.
    let scene = Scene::new(&look(), Vec::new(), |_| Some(3));
    assert_eq!(parts(&scene)[0].poses.len(), 2);
}

#[test]
fn nothing_is_a_scene_without_bounds() {
    let look = Look::new(&Project::default(), &BTreeSet::new());
    let scene = Scene::new(&look, Vec::new(), |_| None);
    assert_eq!((scene.bodies.len(), scene.bounds()), (0, None));
}
