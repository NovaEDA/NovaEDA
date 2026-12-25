//! Reading the models of parts from STEP files.

use std::collections::HashMap;
use std::f64::consts::PI;

use nova_vision::{Mesh, Model, ModelError};

type Place = [f64; 3];

const X: Place = [1.0, 0.0, 0.0];
const Y: Place = [0.0, 1.0, 0.0];
const Z: Place = [0.0, 0.0, 1.0];

/// A file that is being written.
#[derive(Default)]
struct Text {
    records: String,
    last: usize,
    vertices: HashMap<String, usize>,
    edges: HashMap<[usize; 2], usize>,
}

/// An edge by its number, and whether it is gone along the way that it goes.
type Along = (usize, bool);

fn list(numbers: &[usize]) -> String {
    let numbers = numbers.iter().map(|number| format!("#{number}"));
    format!("({})", numbers.collect::<Vec<_>>().join(","))
}

fn three([x, y, z]: Place) -> String {
    format!("({x:?},{y:?},{z:?})")
}

fn yes(is: bool) -> &'static str {
    if is { ".T." } else { ".F." }
}

impl Text {
    fn add(&mut self, record: &str) -> usize {
        self.last += 1;
        self.records += &format!("#{}={record};\n", self.last);
        self.last
    }

    fn point(&mut self, at: Place) -> usize {
        self.add(&format!("CARTESIAN_POINT('',{})", three(at)))
    }

    fn direction(&mut self, along: Place) -> usize {
        self.add(&format!("DIRECTION('',{})", three(along)))
    }

    fn frame(&mut self, at: Place, z: Place, x: Place) -> usize {
        let (at, z, x) = (self.point(at), self.direction(z), self.direction(x));
        self.add(&format!("AXIS2_PLACEMENT_3D('',#{at},#{z},#{x})"))
    }

    fn vertex(&mut self, at: Place) -> usize {
        if let Some(known) = self.vertices.get(&three(at)) {
            return *known;
        }
        let point = self.point(at);
        let vertex = self.add(&format!("VERTEX_POINT('',#{point})"));
        self.vertices.insert(three(at), vertex);
        vertex
    }

    fn edge(&mut self, from: Place, to: Place, curve: usize) -> usize {
        let (from, to) = (self.vertex(from), self.vertex(to));
        self.add(&format!("EDGE_CURVE('',#{from},#{to},#{curve},.T.)"))
    }

    /// The straight edge between two places, which is the same both ways.
    fn line(&mut self, from: Place, to: Place) -> Along {
        let ends = [self.vertex(from), self.vertex(to)];
        if let Some(edge) = self.edges.get(&[ends[1], ends[0]]) {
            return (*edge, false);
        }
        let point = self.point(from);
        let along = self.direction([0, 1, 2].map(|at| to[at] - from[at]));
        let vector = self.add(&format!("VECTOR('',#{along},1.)"));
        let curve = self.add(&format!("LINE('',#{point},#{vector})"));
        let edge = self.edge(from, to, curve);
        self.edges.insert(ends, edge);
        (edge, true)
    }

    /// A circle that begins at `x` and goes around `z`.
    fn circle(&mut self, at: Place, z: Place, x: Place, radius: f64) -> usize {
        let frame = self.frame(at, z, x);
        let curve = self.add(&format!("CIRCLE('',#{frame},{radius:?})"));
        let start = [0, 1, 2].map(|axis| at[axis] + x[axis] * radius);
        self.edge(start, start, curve)
    }

    fn face(&mut self, surface: usize, is_same: bool, rings: &[&[Along]]) -> usize {
        let bounds = rings.iter().map(|ring| {
            let edges = ring.iter().map(|(edge, is_along)| {
                let is_along = yes(*is_along);
                self.add(&format!("ORIENTED_EDGE('',*,*,#{edge},{is_along})"))
            });
            let edges = list(&edges.collect::<Vec<_>>());
            let ring = self.add(&format!("EDGE_LOOP('',{edges})"));
            self.add(&format!("FACE_BOUND('',#{ring},.T.)"))
        });
        let bounds = list(&bounds.collect::<Vec<_>>());
        let is_same = yes(is_same);
        self.add(&format!("ADVANCED_FACE('',{bounds},#{surface},{is_same})"))
    }

    fn flat(&mut self, at: Place, z: Place, x: Place, rings: &[&[Along]]) -> usize {
        let frame = self.frame(at, z, x);
        let plane = self.add(&format!("PLANE('',#{frame})"));
        self.face(plane, true, rings)
    }

    fn solid(&mut self, faces: &[usize]) -> usize {
        let shell = self.add(&format!("CLOSED_SHELL('',{})", list(faces)));
        self.add(&format!("MANIFOLD_SOLID_BREP('',#{shell})"))
    }

    /// The faces of a box from the origin.
    fn sides(&mut self, size: Place) -> [usize; 6] {
        let corner = |x: f64, y: f64, z: f64| [x * size[0], y * size[1], z * size[2]];
        [
            [
                [0.0, 0.0, 0.0],
                [0.0, 1.0, 0.0],
                [1.0, 1.0, 0.0],
                [1.0, 0.0, 0.0],
            ],
            [
                [0.0, 0.0, 1.0],
                [1.0, 0.0, 1.0],
                [1.0, 1.0, 1.0],
                [0.0, 1.0, 1.0],
            ],
            [
                [0.0, 0.0, 0.0],
                [1.0, 0.0, 0.0],
                [1.0, 0.0, 1.0],
                [0.0, 0.0, 1.0],
            ],
            [
                [1.0, 0.0, 0.0],
                [1.0, 1.0, 0.0],
                [1.0, 1.0, 1.0],
                [1.0, 0.0, 1.0],
            ],
            [
                [1.0, 1.0, 0.0],
                [0.0, 1.0, 0.0],
                [0.0, 1.0, 1.0],
                [1.0, 1.0, 1.0],
            ],
            [
                [0.0, 1.0, 0.0],
                [0.0, 0.0, 0.0],
                [0.0, 0.0, 1.0],
                [0.0, 1.0, 1.0],
            ],
        ]
        .map(|corners| {
            let corners = corners.map(|[x, y, z]| corner(x, y, z));
            let ring = [0, 1, 2, 3].map(|at| self.line(corners[at], corners[(at + 1) % 4]));
            let [a, b, c, _] = corners;
            let [u, v] = [[a, b], [b, c]].map(|[a, b]| [0, 1, 2].map(|at| b[at] - a[at]));
            let z = [
                u[1] * v[2] - u[2] * v[1],
                u[2] * v[0] - u[0] * v[2],
                u[0] * v[1] - u[1] * v[0],
            ];
            self.flat(a, z, u, &[&ring])
        })
    }

    fn block(&mut self, size: Place) -> usize {
        let sides = self.sides(size);
        self.solid(&sides)
    }

    /// A round bar along `z`, all around which one face goes.
    fn bar(&mut self, radius: f64, height: f64) -> [usize; 3] {
        let top = [0.0, 0.0, height];
        let [low, high] = [[0.0; 3], top].map(|at| self.circle(at, Z, X, radius));
        let seam = self.line([radius, 0.0, 0.0], [radius, 0.0, height]).0;
        let frame = self.frame([0.0; 3], Z, X);
        let around = self.add(&format!("CYLINDRICAL_SURFACE('',#{frame},{radius:?})"));
        let ring = [(low, true), (seam, true), (high, false), (seam, false)];
        let down = [0.0, 0.0, -1.0];
        [
            self.face(around, true, &[&ring]),
            self.flat([0.0; 3], down, X, &[&[(low, false)]]),
            self.flat(top, Z, X, &[&[(high, true)]]),
        ]
    }

    fn shape(&mut self, items: &[usize], units: usize) -> usize {
        let items = list(items);
        self.add(&format!("SHAPE_REPRESENTATION('',{items},#{units})"))
    }

    fn units(&mut self, length: &str) -> usize {
        let length = self.add(&format!("(LENGTH_UNIT()NAMED_UNIT(*)SI_UNIT({length}))"));
        self.context(length)
    }

    fn context(&mut self, length: usize) -> usize {
        let angle = self.add("(NAMED_UNIT(*)PLANE_ANGLE_UNIT()SI_UNIT($,.RADIAN.))");
        self.add(&format!(
            "(GEOMETRIC_REPRESENTATION_CONTEXT(3)
            GLOBAL_UNIT_ASSIGNED_CONTEXT((#{length},#{angle}))REPRESENTATION_CONTEXT('',''))"
        ))
    }

    /// Reads the file with some solids in it, in millimeters.
    fn with(mut self, items: &[usize]) -> Model {
        let units = self.units(".MILLI.,.METRE.");
        self.shape(items, units);
        self.read().unwrap()
    }

    fn read(&self) -> Result<Model, ModelError> {
        let Text { records, .. } = self;
        let text = format!(
            "ISO-10303-21;\nHEADER;\nFILE_NAME('a','',(''),(''),'','','');\nENDSEC;\n\
            DATA;\n{records}ENDSEC;\nEND-ISO-10303-21;\n"
        );
        Model::read("chip.step", text.as_bytes())
    }
}

/// How much is inside, and how far the surface is from being closed.
fn measure(mesh: &Mesh) -> (f64, f64) {
    let (mut volume, mut open) = (0.0, [0.0; 3]);
    for triangle in &mesh.triangles {
        let corners = triangle.map(|corner| mesh.corners[corner as usize]);
        let [a, b, c] = corners.map(|corner| corner.place.map(f64::from));
        let [u, v] = [b, c].map(|to| [0, 1, 2].map(|at| to[at] - a[at]));
        let area = [
            (u[1] * v[2] - u[2] * v[1]) / 2.0,
            (u[2] * v[0] - u[0] * v[2]) / 2.0,
            (u[0] * v[1] - u[1] * v[0]) / 2.0,
        ];
        let normal = corners[0].normal.map(f64::from);
        let along: f64 = [0, 1, 2].iter().map(|at| area[*at] * normal[*at]).sum();
        assert!(
            along > -1e-6,
            "a piece faces the other way than its corners"
        );
        for at in 0..3 {
            volume += a[at] * area[at] / 3.0;
            open[at] += area[at];
        }
    }
    (volume, open.into_iter().map(f64::abs).fold(0.0, f64::max))
}

/// Checks that a model is closed, and how much is inside, up to a part of it.
#[track_caller]
fn check(model: &Model, expected: f64, part: f64) {
    let (volume, open) = measure(&model.mesh);
    let off = (volume - expected).abs();
    assert!(off <= expected * part, "{volume} and not {expected}");
    assert!(open < 1e-3 * expected, "it is open by {open}");
    assert_eq!(model.left_out, 0);
}

#[track_caller]
fn check_box(model: &Model, from: [f32; 3], to: [f32; 3]) {
    let bounds = model.mesh.bounds().unwrap();
    let is_near = |a: [f32; 3], b: [f32; 3]| (0..3).all(|at| (a[at] - b[at]).abs() < 0.02);
    assert!(
        is_near(bounds.from, from) && is_near(bounds.to, to),
        "{bounds:?}"
    );
}

#[test]
fn a_block_has_the_size_and_the_units_of_the_file() {
    let mut text = Text::default();
    let block = text.block([3.0, 2.0, 0.5]);
    let model = text.with(&[block]);
    assert_eq!(model.mesh.triangles.len(), 12);
    check(&model, 3.0, 1e-6);
    check_box(&model, [0.0; 3], [3.0, 2.0, 0.5]);

    let mut text = Text::default();
    let block = text.block([1.0, 1.0, 1.0]);
    let mm = text.add("(LENGTH_UNIT()NAMED_UNIT(*)SI_UNIT(.MILLI.,.METRE.))");
    let inch = text.add(&format!(
        "LENGTH_MEASURE_WITH_UNIT(LENGTH_MEASURE(25.4),#{mm})"
    ));
    let size = text.add("DIMENSIONAL_EXPONENTS(1.,0.,0.,0.,0.,0.,0.)");
    let inch = text.add(&format!(
        "(CONVERSION_BASED_UNIT('INCH',#{inch})LENGTH_UNIT()NAMED_UNIT(#{size}))"
    ));
    let units = text.context(inch);
    text.shape(&[block], units);
    check_box(&text.read().unwrap(), [0.0; 3], [25.4; 3]);
}

#[test]
fn colors_are_those_of_the_faces_before_those_of_the_solid() {
    let mut text = Text::default();
    let sides = text.sides([1.0, 1.0, 1.0]);
    let solid = text.solid(&sides);
    for (color, thing) in [
        ("COLOUR_RGB('',0.2,0.4,1.)", solid),
        ("DRAUGHTING_PRE_DEFINED_COLOUR('red')", sides[1]),
    ] {
        let line = text.add("COLOUR_RGB('',0.,0.,0.)");
        let line = text.add(&format!(
            "CURVE_STYLE('',$,POSITIVE_LENGTH_MEASURE(0.1),#{line})"
        ));
        let color = text.add(color);
        let color = text.add(&format!("FILL_AREA_STYLE_COLOUR('',#{color})"));
        let fill = text.add(&format!("FILL_AREA_STYLE('',(#{color}))"));
        let fill = text.add(&format!("SURFACE_STYLE_FILL_AREA(#{fill})"));
        let side = text.add(&format!("SURFACE_SIDE_STYLE('',(#{fill}))"));
        let usage = text.add(&format!("SURFACE_STYLE_USAGE(.BOTH.,#{side})"));
        let style = text.add(&format!(
            "PRESENTATION_STYLE_ASSIGNMENT((#{line},#{usage}))"
        ));
        text.add(&format!("STYLED_ITEM('',(#{style}),#{thing})"));
    }
    let model = text.with(&[solid]);
    for corner in &model.mesh.corners {
        let expected = match corner.normal == [0.0, 0.0, 1.0] {
            true => [0xff, 0x00, 0x00],
            false => [0x33, 0x66, 0xff],
        };
        assert_eq!(corner.color[..3], expected);
    }
}

#[test]
fn round_bars_and_holes_are_round() {
    let mut text = Text::default();
    let faces = text.bar(2.0, 5.0);
    let bar = text.solid(&faces);
    let model = text.with(&[bar]);
    check(&model, PI * 4.0 * 5.0, 0.01);
    check_box(&model, [-2.0, -2.0, 0.0], [2.0, 2.0, 5.0]);
    // Around it, corners face outward and not along the flat pieces.
    let round = model
        .mesh
        .corners
        .iter()
        .filter(|corner| corner.normal[2] == 0.0);
    for corner in round {
        let [x, y, _] = corner.place;
        let [a, b, _] = corner.normal;
        assert!((x * a + y * b - 2.0).abs() < 1e-3, "{corner:?}");
    }

    // A plate with a hole, of which the face looks to the middle.
    let mut text = Text::default();
    let mut sides = text.sides([4.0, 4.0, 1.0]);
    let [low, high] = [0.0, 1.0].map(|z| text.circle([2.0, 2.0, z], Z, X, 1.0));
    for (side, z, hole) in [(0, [0.0, 0.0, -1.0], (low, true)), (1, Z, (high, false))] {
        let corners = [[0.0, 0.0], [4.0, 0.0], [4.0, 4.0], [0.0, 4.0]];
        let mut corners = corners.map(|[x, y]| [x, y, side as f64]);
        if side == 0 {
            corners.reverse();
        }
        let ring = [0, 1, 2, 3].map(|at| text.line(corners[at], corners[(at + 1) % 4]));
        sides[side] = text.flat(corners[0], z, X, &[&ring, &[hole]]);
    }
    let seam = text.line([3.0, 2.0, 0.0], [3.0, 2.0, 1.0]).0;
    let frame = text.frame([2.0, 2.0, 0.0], Z, X);
    let around = text.add(&format!("CYLINDRICAL_SURFACE('',#{frame},1.)"));
    let ring = [(seam, true), (high, true), (seam, false), (low, false)];
    let hole = text.face(around, false, &[&ring]);
    let plate = text.solid(&[&sides[..], &[hole]].concat());
    check(&text.with(&[plate]), 16.0 - PI, 0.01);
}

#[test]
fn balls_rings_and_tips_need_no_lines_around_them() {
    // A ball that has only a place on it, and one with a line down its side.
    let mut text = Text::default();
    let frame = text.frame([0.0; 3], Z, X);
    let ball = text.add(&format!("SPHERICAL_SURFACE('',#{frame},2.)"));
    let vertex = text.vertex([0.0, 0.0, 2.0]);
    let ring = text.add(&format!("VERTEX_LOOP('',#{vertex})"));
    let bound = text.add(&format!("FACE_BOUND('',#{ring},.T.)"));
    let face = text.add(&format!("ADVANCED_FACE('',(#{bound}),#{ball},.T.)"));
    let solid = text.solid(&[face]);
    let model = text.with(&[solid]);
    check(&model, 4.0 / 3.0 * PI * 8.0, 0.02);
    check_box(&model, [-2.0; 3], [2.0; 3]);

    // A ring, on which two lines are where the face meets itself.
    let mut text = Text::default();
    let frame = text.frame([0.0; 3], Z, X);
    let ring = text.add(&format!("TOROIDAL_SURFACE('',#{frame},3.,1.)"));
    let long = text.circle([0.0; 3], Z, X, 4.0);
    let short = text.circle([3.0, 0.0, 0.0], [0.0, -1.0, 0.0], X, 1.0);
    let lines = [(long, true), (short, true), (long, false), (short, false)];
    let face = text.face(ring, true, &[&lines]);
    let solid = text.solid(&[face]);
    check(&text.with(&[solid]), 2.0 * PI * PI * 3.0, 0.02);

    // A cone up to its tip, with an angle in degrees.
    let mut text = Text::default();
    let base = text.circle([0.0; 3], Z, X, 1.0);
    let frame = text.frame([0.0; 3], [0.0, 0.0, -1.0], X);
    let cone = text.add(&format!("CONICAL_SURFACE('',#{frame},1.,45.)"));
    let side = text.line([1.0, 0.0, 0.0], [0.0, 0.0, 1.0]).0;
    let around = text.face(cone, true, &[&[(base, true), (side, true), (side, false)]]);
    let bottom = text.flat([0.0; 3], [0.0, 0.0, -1.0], X, &[&[(base, false)]]);
    let solid = text.solid(&[around, bottom]);
    let mm = text.add("(LENGTH_UNIT()NAMED_UNIT(*)SI_UNIT(.MILLI.,.METRE.))");
    let radian = text.add("(NAMED_UNIT(*)PLANE_ANGLE_UNIT()SI_UNIT($,.RADIAN.))");
    let degree = text.add(&format!(
        "PLANE_ANGLE_MEASURE_WITH_UNIT(PLANE_ANGLE_MEASURE(0.017453292519943),#{radian})"
    ));
    let degree = text.add(&format!(
        "(CONVERSION_BASED_UNIT('DEGREE',#{degree})NAMED_UNIT(*)PLANE_ANGLE_UNIT())"
    ));
    let units = text.add(&format!(
        "(GEOMETRIC_REPRESENTATION_CONTEXT(3)
        GLOBAL_UNIT_ASSIGNED_CONTEXT((#{mm},#{degree}))REPRESENTATION_CONTEXT('',''))"
    ));
    text.shape(&[solid], units);
    let model = text.read().unwrap();
    check(&model, PI / 3.0, 0.03);
    check_box(&model, [-1.0, -1.0, 0.0], [1.0, 1.0, 1.0]);
}

/// A round bar with a rounded edge at the top, and whether the lines around
/// the rounding go the right way.
fn rounded(is_right: bool) -> Model {
    let mut text = Text::default();
    let low = text.circle([0.0; 3], Z, X, 2.0);
    let middle = text.circle([0.0, 0.0, 2.0], Z, X, 2.0);
    let high = text.circle([0.0, 0.0, 3.0], Z, X, 1.0);
    let frame = text.frame([0.0; 3], Z, X);
    let around = text.add(&format!("CYLINDRICAL_SURFACE('',#{frame},2.)"));
    let around = text.face(around, true, &[&[(low, true)], &[(middle, false)]]);
    let frame = text.frame([0.0, 0.0, 2.0], Z, X);
    let ring = text.add(&format!("TOROIDAL_SURFACE('',#{frame},1.,1.)"));
    let lines = [(middle, is_right), (high, !is_right)];
    let ring = text.face(ring, true, &[&lines[..1], &lines[1..]]);
    let bottom = text.flat([0.0; 3], [0.0, 0.0, -1.0], X, &[&[(low, false)]]);
    let top = text.flat([0.0, 0.0, 3.0], Z, X, &[&[(high, true)]]);
    let solid = text.solid(&[around, ring, bottom, top]);
    text.with(&[solid])
}

#[test]
fn a_face_with_lines_that_go_the_wrong_way_is_known_by_those_beside_it() {
    // Below the rounding there is a bar, and in it a quarter of a ring around
    // a thinner bar.
    let expected = PI * 8.0 + PI + 2.0 * PI * (PI / 4.0 + 1.0 / 3.0);
    let model = rounded(true);
    check(&model, expected, 0.02);
    check_box(&model, [-2.0, -2.0, 0.0], [2.0, 2.0, 3.0]);
    let wrong = rounded(false);
    check(&wrong, expected, 0.02);
    assert_eq!(wrong.mesh.bounds(), model.mesh.bounds());
}

#[test]
fn surfaces_pulled_by_points_keep_to_their_weights() {
    // A quarter of a round bar with the radius 2 and the height 3. All its
    // lines are pulled by points too.
    let mut text = Text::default();
    let corner = 0.5f64.sqrt();
    let pulls = [[2.0, 0.0], [2.0, 2.0], [0.0, 2.0]];
    let mut rows = Vec::new();
    for [x, y] in pulls {
        let row = [0.0, 3.0].map(|z| text.point([x, y, z]));
        rows.push(row);
    }
    let all: Vec<String> = rows.iter().map(|row| list(row)).collect();
    let around = text.add(&format!(
        "(BOUNDED_SURFACE()B_SPLINE_SURFACE(2,1,({}),.UNSPECIFIED.,.F.,.F.,.F.)
        B_SPLINE_SURFACE_WITH_KNOTS((3,3),(2,2),(0.,1.),(0.,1.),.UNSPECIFIED.)
        GEOMETRIC_REPRESENTATION_ITEM()
        RATIONAL_B_SPLINE_SURFACE(((1.,1.),({corner:?},{corner:?}),(1.,1.)))
        REPRESENTATION_ITEM('')SURFACE())",
        all.join(",")
    ));
    let arcs = [0, 1].map(|level| {
        let points = list(&[rows[0][level], rows[1][level], rows[2][level]]);
        let curve = text.add(&format!(
            "(BOUNDED_CURVE()B_SPLINE_CURVE(2,{points},.UNSPECIFIED.,.F.,.F.)
            B_SPLINE_CURVE_WITH_KNOTS((3,3),(0.,1.),.UNSPECIFIED.)CURVE()
            GEOMETRIC_REPRESENTATION_ITEM()RATIONAL_B_SPLINE_CURVE((1.,{corner:?},1.))
            REPRESENTATION_ITEM(''))"
        ));
        let z = level as f64 * 3.0;
        text.edge([2.0, 0.0, z], [0.0, 2.0, z], curve)
    });
    let (a, b) = ([2.0, 0.0], [0.0, 2.0]);
    let at = |[x, y]: [f64; 2], z: f64| [x, y, z];
    let o = [0.0; 2];
    let up = [a, b, o].map(|side| text.line(at(side, 0.0), at(side, 3.0)).0);
    let [low, high] = [0.0, 3.0].map(|z| {
        [
            text.line(at(o, z), at(a, z)).0,
            text.line(at(b, z), at(o, z)).0,
        ]
    });
    let faces = [
        text.face(
            around,
            true,
            &[&[
                (arcs[0], true),
                (up[1], true),
                (arcs[1], false),
                (up[0], false),
            ]],
        ),
        text.flat(
            [0.0; 3],
            [0.0, 0.0, -1.0],
            X,
            &[&[(low[1], false), (arcs[0], false), (low[0], false)]],
        ),
        text.flat(
            [0.0, 0.0, 3.0],
            Z,
            X,
            &[&[(high[0], true), (arcs[1], true), (high[1], true)]],
        ),
        text.flat(
            [0.0; 3],
            [0.0, -1.0, 0.0],
            X,
            &[&[
                (low[0], true),
                (up[0], true),
                (high[0], false),
                (up[2], false),
            ]],
        ),
        text.flat(
            [0.0; 3],
            [-1.0, 0.0, 0.0],
            Y,
            &[&[
                (low[1], true),
                (up[2], true),
                (high[1], false),
                (up[1], false),
            ]],
        ),
    ];
    let solid = text.solid(&faces);
    let model = text.with(&[solid]);
    check(&model, PI * 3.0, 0.01);
    check_box(&model, [0.0; 3], [2.0, 2.0, 3.0]);
}

/// A file with a block that is used twice in a whole, once turned. `is_turned`
/// is whether the file names the whole before the block.
fn assembly(is_turned: bool) -> Text {
    let mut text = Text::default();
    let block = text.block([2.0, 1.0, 1.0]);
    let units = text.units(".MILLI.,.METRE.");
    // The whole is in centimeters.
    let other = text.units(".CENTI.,.METRE.");
    let origin = text.frame([0.0; 3], Z, X);
    let here = text.frame([1.0, 0.0, 0.0], Z, X);
    let there = text.frame([0.0, 2.0, 0.5], Z, Y);
    // The block is a shape of its own, which is said to be the one of the part.
    let part = text.shape(&[origin], units);
    let same = text.add(&format!(
        "ADVANCED_BREP_SHAPE_REPRESENTATION('',(#{block}),#{units})"
    ));
    text.add(&format!(
        "SHAPE_REPRESENTATION_RELATIONSHIP('','',#{part},#{same})"
    ));
    let whole = text.shape(&[here, there], other);
    let [part_of, whole_of] = [part, whole].map(|shape| {
        let product = text.add("PRODUCT_DEFINITION('','',$,$)");
        let about = text.add(&format!("PRODUCT_DEFINITION_SHAPE('','',#{product})"));
        text.add(&format!(
            "SHAPE_DEFINITION_REPRESENTATION(#{about},#{shape})"
        ));
        product
    });
    for place in [here, there] {
        let (mut shapes, mut frames) = ([part, whole], [origin, place]);
        if is_turned {
            shapes.reverse();
            frames.reverse();
        }
        let way = text.add(&format!(
            "ITEM_DEFINED_TRANSFORMATION('','',#{},#{})",
            frames[0], frames[1]
        ));
        let relation = text.add(&format!(
            "(REPRESENTATION_RELATIONSHIP('','',#{},#{})
            REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION(#{way})
            SHAPE_REPRESENTATION_RELATIONSHIP())",
            shapes[0], shapes[1]
        ));
        let usage = text.add(&format!(
            "NEXT_ASSEMBLY_USAGE_OCCURRENCE('1','','',#{whole_of},#{part_of},$)"
        ));
        let usage = text.add(&format!("PRODUCT_DEFINITION_SHAPE('','',#{usage})"));
        text.add(&format!(
            "CONTEXT_DEPENDENT_SHAPE_REPRESENTATION(#{relation},#{usage})"
        ));
    }
    text
}

#[test]
fn parts_of_an_assembly_are_where_it_puts_them() {
    for is_turned in [false, true] {
        let model = assembly(is_turned).read().unwrap();
        assert_eq!(model.mesh.triangles.len(), 24, "turned: {is_turned}");
        check(&model, 4.0, 1e-5);
        // One goes from 10 to 12 millimeters to the right. The other is turned
        // so that its longest side goes to the back.
        check_box(&model, [-1.0, 0.0, 0.0], [12.0, 22.0, 6.0]);
    }
}

#[test]
fn a_shape_can_be_shown_in_another_one() {
    let mut text = Text::default();
    let block = text.block([1.0, 1.0, 1.0]);
    let units = text.units(".MILLI.,.METRE.");
    let part = text.shape(&[block], units);
    let origin = text.frame([0.0; 3], Z, X);
    let map = text.add(&format!("REPRESENTATION_MAP(#{origin},#{part})"));
    let shown = [0.0, 4.0].map(|x| {
        let there = text.frame([x, 0.0, 0.0], Z, X);
        text.add(&format!("MAPPED_ITEM('',#{map},#{there})"))
    });
    text.shape(&shown, units);
    let model = text.read().unwrap();
    check(&model, 2.0, 1e-5);
    check_box(&model, [0.0; 3], [5.0, 1.0, 1.0]);
}

#[test]
fn faces_that_cannot_be_shown_are_counted() {
    let mut text = Text::default();
    let mut sides = text.sides([1.0, 1.0, 1.0]);
    let strange = text.add("OFFSET_SURFACE('',#1,1.,.F.)");
    sides[1] = text.face(strange, true, &[]);
    let block = text.solid(&sides);
    let model = text.with(&[block]);
    assert_eq!((model.left_out, model.mesh.triangles.len()), (1, 10));

    let mut text = Text::default();
    let strange = text.add("OFFSET_SURFACE('',#1,1.,.F.)");
    let face = text.face(strange, true, &[]);
    let solid = text.solid(&[face]);
    let units = text.units(".MILLI.,.METRE.");
    text.shape(&[solid], units);
    let error = text.read().unwrap_err().to_string();
    assert_eq!(error, format!("#{strange}: a face on OFFSET_SURFACE"));
}

#[test]
fn files_that_make_no_sense_are_refused() {
    let read = |text: &str| Model::read("a.stp", text.as_bytes());
    let error = |text: &str| read(text).unwrap_err().to_string();
    assert_eq!(error("solid part"), "this is not a STEP file");
    assert_eq!(read("ISO-10303-21;"), Err(ModelError::Empty));
    assert_eq!(read("ISO-10303-21;#1=A('"), Err(ModelError::Empty));

    let head = "ISO-10303-21;DATA;";
    let gone = format!("{head}#1=SHAPE_REPRESENTATION('',(#2),#3);");
    assert_eq!(error(&gone), "there is no record #2");
    let own = format!("{head}#1=SHAPE_REPRESENTATION('',(#2),$);#2=CLOSED_SHELL('',(#2));");
    assert_eq!(error(&own), "#2 is in itself");

    // A whole that is in one of its parts, below one that is in nothing.
    let mut text = Text::default();
    let units = text.units(".MILLI.,.METRE.");
    let origin = text.frame([0.0; 3], Z, X);
    let shapes = [0, 1, 2].map(|_| text.shape(&[origin], units));
    let way = text.add(&format!(
        "ITEM_DEFINED_TRANSFORMATION('','',#{origin},#{origin})"
    ));
    for [from, to] in [[1, 0], [2, 1], [1, 2]] {
        text.add(&format!(
            "(REPRESENTATION_RELATIONSHIP('','',#{},#{})
            REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION(#{way})
            SHAPE_REPRESENTATION_RELATIONSHIP())",
            shapes[from], shapes[to]
        ));
    }
    let error = text.read().unwrap_err().to_string();
    assert_eq!(error, "an assembly is in itself");
}

#[test]
fn a_small_file_cannot_make_endlessly_much_of_a_block() {
    // Each shape has the one before twice, so the last has many millions.
    let mut text = Text::default();
    let block = text.block([1.0, 1.0, 1.0]);
    let units = text.units(".MILLI.,.METRE.");
    let origin = text.frame([0.0; 3], Z, X);
    let mut shape = text.shape(&[block], units);
    for _ in 0..40 {
        let map = text.add(&format!("REPRESENTATION_MAP(#{origin},#{shape})"));
        let twice = [0, 1].map(|_| text.add(&format!("MAPPED_ITEM('',#{map},#{origin})")));
        shape = text.shape(&twice, units);
    }
    assert_eq!(text.read(), Err(ModelError::TooLarge));
}

#[test]
fn numbers_of_a_file_do_not_say_how_much_is_made() {
    // A curve and a surface with a degree of many millions, of which there
    // cannot be as many points.
    for (kind, degree, points) in [
        ("QUASI_UNIFORM_CURVE", "900000000", "(#1,#2)"),
        ("BEZIER_CURVE", "900000000", "(#1,#2)"),
        ("QUASI_UNIFORM_SURFACE", "900000000,1", "((#1,#2),(#1,#2))"),
        ("BEZIER_SURFACE", "1,900000000", "((#1,#2),(#1,#2))"),
    ] {
        let mut text = Text::default();
        text.point([0.0; 3]);
        text.point([1.0, 0.0, 0.0]);
        let ends = [[0.0; 3], X].map(|at| text.vertex(at));
        let form = ".UNSPECIFIED.,.F.,.F.,.F.";
        let pulled = text.add(&format!("{kind}('',{degree},{points},{form})"));
        let is_curve = kind.ends_with("CURVE");
        let curve = if is_curve {
            pulled
        } else {
            text.line([0.0; 3], X).0
        };
        let edge = match is_curve {
            true => text.add(&format!(
                "EDGE_CURVE('',#{},#{},#{curve},.T.)",
                ends[0], ends[1]
            )),
            false => curve,
        };
        let ring = [(edge, true)];
        let face = match is_curve {
            true => text.flat([0.0; 3], Z, X, &[&ring]),
            false => text.face(pulled, true, &[&ring]),
        };
        let solid = text.solid(&[face]);
        let units = text.units(".MILLI.,.METRE.");
        text.shape(&[solid], units);
        let error = text.read().unwrap_err().to_string();
        assert_eq!(error, "a spline that cannot be drawn", "{kind}");
    }
}

#[test]
fn many_ways_around_the_same_edges_do_not_take_long() {
    // Two faces that share all of their many edges, half of them in the wrong
    // direction, and many shapes that are all said to be the same.
    let mut text = Text::default();
    let edges: Vec<_> = (0..20_000)
        .map(|x| text.line([x as f64, 0.0, 0.0], [x as f64, 1.0, 0.0]).0)
        .collect();
    let around = |turned: usize| {
        let edges = edges.iter().enumerate();
        let edges = edges.map(|(at, edge)| (*edge, at % 2 == turned || at % 3 == 0));
        edges.collect::<Vec<_>>()
    };
    let (a, b) = (around(0), around(1));
    let faces = [&a, &b].map(|ring| text.flat([0.0; 3], Z, X, &[ring]));
    let solid = text.solid(&faces);
    let units = text.units(".MILLI.,.METRE.");
    let shapes: Vec<_> = (0..20_000).map(|_| text.shape(&[], units)).collect();
    for pair in shapes.windows(2).rev() {
        text.add(&format!(
            "SHAPE_REPRESENTATION_RELATIONSHIP('','',#{},#{})",
            pair[0], pair[1]
        ));
    }
    text.shape(&[solid], units);
    let start = std::time::Instant::now();
    let _ = text.read();
    assert!(start.elapsed().as_secs() < 20, "{:?}", start.elapsed());
}
