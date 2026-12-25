//! From where a scene is looked at.

use std::f32::consts::{FRAC_PI_2, PI};

use crate::Bounds;
use crate::vector::{Vector, cross, dot, minus, plus, times};

/// Half of the angle that the shorter side of the picture shows, as how far
/// that is to the side for each step away.
const HALF: f32 = 0.3;

/// How much larger than what is on it a picture is.
const MARGIN: f32 = 1.08;

/// How near and how far one can go, in millimeters.
const DISTANCES: (f32, f32) = (0.2, 20_000.0);

/// Looks at a place from somewhere around it. Up in the picture is never
/// below, so that the board does not seem to tilt.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Camera {
    /// The place in the middle of the picture.
    pub target: [f32; 3],
    /// The turn around the board, counter-clockwise as seen from the front.
    turn: f32,
    /// How far above the board it is, as an angle, or below if it is negative.
    height: f32,
    distance: f32,
}

impl Default for Camera {
    /// From before the board and above it.
    fn default() -> Self {
        Camera {
            target: [0.0; 3],
            turn: -0.45,
            height: 0.85,
            distance: 200.0,
        }
    }
}

impl Camera {
    /// Straight down on the front.
    pub fn front() -> Self {
        Camera {
            turn: 0.0,
            height: FRAC_PI_2,
            ..Camera::default()
        }
    }

    /// Straight on the back, as if the board was turned over like a page.
    pub fn back() -> Self {
        Camera {
            turn: PI,
            height: -FRAC_PI_2,
            ..Camera::default()
        }
    }

    /// From the middle of the picture to the camera.
    fn away(&self) -> Vector {
        let (sin, cos) = self.turn.sin_cos();
        let (above, beside) = self.height.sin_cos();
        [sin * beside, -cos * beside, above]
    }

    /// To the right and up in the picture.
    fn sides(&self) -> (Vector, Vector) {
        let (sin, cos) = self.turn.sin_cos();
        let right = [cos, sin, 0.0];
        (right, cross(self.away(), right))
    }

    /// Where the camera is.
    pub fn place(&self) -> [f32; 3] {
        plus(self.target, times(self.away(), self.distance))
    }

    /// Where the light comes from: from the camera, a little above its left.
    pub fn light(&self) -> [f32; 3] {
        let (right, up) = self.sides();
        let side = plus(times(right, -0.35), times(up, 0.45));
        crate::vector::unit(plus(side, self.away()))
    }

    /// How far to the side one can see for each step away, in a picture of
    /// this width and height.
    fn reach(size: [f32; 2]) -> [f32; 2] {
        let shorter = size[0].min(size[1]).max(1.0);
        size.map(|side| HALF * side.max(1.0) / shorter)
    }

    /// Brings all of the scene into a picture of a width and a height.
    pub fn fit(&mut self, bounds: &Bounds, size: [f32; 2]) {
        self.target = bounds.middle();
        let (right, up) = self.sides();
        let away = self.away();
        let reach = Self::reach(size);
        let corners = bounds.corners().map(|corner| {
            let corner = minus(corner, self.target);
            let [x, y] = [dot(right, corner).abs(), dot(up, corner).abs()];
            dot(away, corner) + (x / reach[0]).max(y / reach[1]) * MARGIN
        });
        self.set_distance(corners.into_iter().fold(0.0, f32::max));
    }

    fn set_distance(&mut self, distance: f32) {
        self.distance = distance.clamp(DISTANCES.0, DISTANCES.1);
    }

    /// Turns the scene as if it was dragged so far to the right and down, in
    /// parts of the picture's shorter side.
    pub fn turn(&mut self, x: f32, y: f32) {
        self.turn = (self.turn - x * PI).rem_euclid(2.0 * PI);
        self.height = (self.height + y * PI).clamp(-FRAC_PI_2, FRAC_PI_2);
    }

    /// How much of the scene is in one step of the picture, at the distance of
    /// its middle.
    fn step(&self, size: [f32; 2]) -> f32 {
        2.0 * HALF * self.distance / size[0].min(size[1]).max(1.0)
    }

    /// Moves the scene so far to the right and down in the picture.
    pub fn shift(&mut self, x: f32, y: f32, size: [f32; 2]) {
        let step = self.step(size);
        let (right, up) = self.sides();
        let to_side = times(right, -x * step);
        self.target = plus(plus(self.target, to_side), times(up, y * step));
    }

    /// Goes nearer by a factor. What is so far right of and below the middle
    /// of the picture stays where it is.
    pub fn zoom(&mut self, factor: f32, x: f32, y: f32, size: [f32; 2]) {
        self.shift(-x, -y, size);
        self.set_distance(self.distance / factor.max(f32::MIN_POSITIVE));
        self.shift(x, y, size);
    }

    /// What turns places into those in a picture of a width and a height, one
    /// column after the other. What is nearer is larger in the third part,
    /// which is 1 right before the camera and 0 endlessly far away.
    pub fn matrix(&self, size: [f32; 2]) -> [[f32; 4]; 4] {
        let (right, up) = self.sides();
        let away = self.away();
        let reach = Self::reach(size);
        let (right, up) = (times(right, 1.0 / reach[0]), times(up, 1.0 / reach[1]));
        let nearest = self.distance / 100.0;
        let column = |at: usize| [right[at], up[at], 0.0, -away[at]];
        [
            column(0),
            column(1),
            column(2),
            [
                -dot(right, self.target),
                -dot(up, self.target),
                nearest,
                self.distance + dot(away, self.target),
            ],
        ]
    }

    /// Where a place is in a picture, from its upper left corner. Nothing if
    /// it is behind the camera.
    pub fn seen(&self, place: [f32; 3], size: [f32; 2]) -> Option<[f32; 2]> {
        let matrix = self.matrix(size);
        let part = |row: usize| {
            let parts = place.iter().zip(&matrix).map(|(x, column)| x * column[row]);
            parts.sum::<f32>() + matrix[3][row]
        };
        let depth = part(3);
        (depth > 0.0).then(|| {
            let [x, y] = [part(0) / depth, part(1) / depth];
            [(1.0 + x) / 2.0 * size[0], (1.0 - y) / 2.0 * size[1]]
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: [f32; 2] = [800.0, 600.0];

    fn board() -> Bounds {
        Bounds {
            from: [-50.0, -30.0, -0.8],
            to: [50.0, 30.0, 6.0],
        }
    }

    fn is_near(a: [f32; 2], b: [f32; 2]) -> bool {
        (a[0] - b[0]).abs() < 0.05 && (a[1] - b[1]).abs() < 0.05
    }

    #[test]
    fn the_front_and_the_back_are_seen_the_right_way_around() {
        let see = |camera: Camera, place| camera.seen(place, SIZE).unwrap();
        let front = Camera::front();
        assert!(is_near(see(front, [0.0; 3]), [400.0, 300.0]));
        let [x, y] = see(front, [10.0, 5.0, 0.0]);
        assert!(x > 400.0 && y < 300.0, "{x} {y}");
        // What is left on the front is right on the back, and up stays up.
        let [x, y] = see(Camera::back(), [10.0, 5.0, 0.0]);
        assert!(x < 400.0 && y < 300.0, "{x} {y}");
        // From before and above, what is out of the front is up.
        let [x, y] = see(Camera::default(), [0.0, 0.0, 10.0]);
        assert!((x - 400.0).abs() < 0.05 && y < 300.0, "{x} {y}");
    }

    #[test]
    fn all_of_a_scene_fits_into_the_picture_and_fills_it() {
        for mut camera in [Camera::front(), Camera::back(), Camera::default()] {
            for size in [SIZE, [300.0, 900.0], [1600.0, 200.0]] {
                camera.fit(&board(), size);
                let seen = board()
                    .corners()
                    .map(|corner| camera.seen(corner, size).unwrap());
                let within =
                    |[x, y]: [f32; 2]| (0.0..=size[0]).contains(&x) && (0.0..=size[1]).contains(&y);
                assert!(seen.into_iter().all(within), "{camera:?} {size:?} {seen:?}");
                let most = |of: usize| {
                    let from_middle = seen.map(|at| (at[of] / size[of] - 0.5).abs());
                    from_middle.into_iter().fold(0.0, f32::max)
                };
                let filled = most(0).max(most(1));
                assert!(filled > 0.4, "{camera:?} {size:?} {filled}");
            }
        }
    }

    #[test]
    fn what_is_dragged_follows_the_pointer() {
        let mut camera = Camera::front();
        let place = camera.target;
        camera.shift(120.0, -45.0, SIZE);
        assert!(is_near(camera.seen(place, SIZE).unwrap(), [520.0, 255.0]));
    }

    #[test]
    fn what_is_under_the_pointer_stays_there_as_it_gets_larger() {
        let mut camera = Camera::front();
        let place = [30.0, 12.0, 0.0];
        let before = camera.seen(place, SIZE).unwrap();
        camera.zoom(3.0, before[0] - 400.0, before[1] - 300.0, SIZE);
        assert!(is_near(camera.seen(place, SIZE).unwrap(), before));
        // Neither too near nor too far.
        camera.zoom(f32::INFINITY, 0.0, 0.0, SIZE);
        assert_eq!(camera.distance, DISTANCES.0);
        camera.zoom(0.0, 0.0, 0.0, SIZE);
        assert_eq!(camera.distance, DISTANCES.1);
    }

    #[test]
    fn turning_does_not_go_over_the_top() {
        let mut camera = Camera::default();
        camera.turn(0.3, 5.0);
        assert_eq!(camera.height, FRAC_PI_2);
        camera.turn(100.0, -9.0);
        assert_eq!(camera.height, -FRAC_PI_2);
        assert!((0.0..=2.0 * PI).contains(&camera.turn));
        // Dragged to the right, what is in front goes to the right.
        let mut camera = Camera::default();
        let place = [0.0, -20.0, 0.0];
        let before = camera.seen(place, SIZE).unwrap();
        camera.turn(0.05, 0.0);
        assert!(camera.seen(place, SIZE).unwrap()[0] > before[0]);
    }
}
