//! Reading the models of parts.

use nova_vision::{Model, ModelError};

fn read(name: &str, text: &str) -> Result<Model, ModelError> {
    Model::read(name, text.as_bytes())
}

/// What is said about a file that cannot be read.
fn error(name: &str, text: &str) -> String {
    read(name, text).unwrap_err().to_string()
}

/// A file of numbers with a triangle for each three corners.
fn numbers(triangles: &[[[f32; 3]; 3]]) -> Vec<u8> {
    // Some programs begin these with the word for a file of text.
    let mut bytes = b"solid part".to_vec();
    bytes.resize(80, b' ');
    bytes.extend((triangles.len() as u32).to_le_bytes());
    for triangle in triangles {
        bytes.extend([0; 12]);
        let parts = triangle.iter().flatten();
        bytes.extend(parts.flat_map(|part| part.to_le_bytes()));
        bytes.extend([0; 2]);
    }
    bytes
}

fn places(model: &Model) -> Vec<[f32; 3]> {
    let corners = model.mesh.corners.iter();
    corners.map(|corner| corner.place).collect()
}

fn wrl(rest: &str) -> String {
    format!("#VRML V2.0 utf8\n{rest}")
}

const TRIANGLE: &str = "IndexedFaceSet { coord Coordinate { point [0 0 0, 1 0 0, 0 1 0] }
    coordIndex [0, 1, 2, -1] }";

#[test]
fn both_kinds_of_stl_files_are_the_same_model() {
    let corners = [[0.0, 0.0, 1.5], [2.0, 0.0, 1.5], [0.0, -3.0, 1.5]];
    let model = Model::read("a.stl", &numbers(&[corners])).unwrap();
    assert_eq!(places(&model), corners);
    // Counter-clockwise is up, and this one goes the other way around.
    assert_eq!(model.mesh.corners[0].normal, [0.0, 0.0, -1.0]);
    let text = "solid part\n facet normal 0 0 -1\n  outer loop\n   vertex 0 0 1.5\n
        vertex 2.0e0 0 1.5\n   vertex 0 -3 1.5\n  endloop\n endfacet\nendsolid part\n";
    assert_eq!(read("a.stl", text).unwrap(), model);
}

#[test]
fn what_is_wrong_with_an_stl_file_is_said() {
    let bytes = numbers(&[[[0.0; 3], [1.0; 3], [2.0; 3]]]);
    let cut = Model::read("a.stl", &bytes[..bytes.len() - 1]);
    // It begins like a text, in which there is nothing.
    assert_eq!(cut, Err(ModelError::Empty));
    let mut bytes = bytes;
    bytes[0] = 0;
    let cut = Model::read("a.stl", &bytes[..100]).unwrap_err();
    assert_eq!(cut.to_string(), "the file ends too soon");
    let far = numbers(&[[[f32::NAN, 0.0, 0.0], [1.0; 3], [2.0; 3]]]);
    assert!(matches!(
        Model::read("a.stl", &far),
        Err(ModelError::Broken(_))
    ));
    assert_eq!(error("a.stl", ""), "the file ends too soon");
    let two = "solid outer loop vertex 0 0 0 vertex 1 1 1 endloop";
    assert_eq!(error("a.stl", two), "a facet that is not a triangle");
    let word = "solid outer loop vertex 0 zero 0 endloop";
    assert_eq!(error("a.stl", word), "`vertex` without three numbers");
}

#[test]
fn every_format_that_a_footprint_can_name_is_known() {
    for ending in nova_core::SOLID_ENDINGS {
        let read = Model::read(&format!("chip.{ending}"), b"");
        assert!(!matches!(read, Err(ModelError::Unknown(_))), "{ending}");
    }
}

#[test]
fn other_formats_are_not_known() {
    let text = "models in the format `iges` cannot be shown yet";
    assert_eq!(error("chip.IGES", ""), text);
    assert_eq!(
        error("chip", ""),
        "models in the format `` cannot be shown yet"
    );
}

#[test]
fn a_vrml_file_has_colors_and_is_in_tenths_of_an_inch() {
    let text = wrl("# A chip
        Shape {
            appearance Appearance { material DEF BLACK Material {
                ambientIntensity 0.2 diffuseColor 0.2 0.4 1 specularColor 0.5 0.1 0
                shininess 0.4 transparency 0 } }
            geometry IndexedFaceSet {
                solid FALSE creaseAngle 0.5
                normal Normal { vector [0 0 1] } normalPerVertex FALSE
                coord Coordinate { point [ 0 0 0, 1 0 0, 1 1 0, 0 1 0 ] }
                coordIndex [ 0, 1, 2, 3, -1 0 1 -1 ]
            }
        }");
    let model = read("chip.wrl", &text).unwrap();
    // A face with four corners is two triangles, and one with two is nothing.
    assert_eq!(model.mesh.triangles.len(), 2);
    let bounds = model.mesh.bounds().unwrap();
    assert_eq!(bounds.to, [2.54, 2.54, 0.0]);
    assert_eq!(model.mesh.corners[0].color, [51, 102, 255, 128]);
}

#[test]
fn groups_move_what_is_in_them_and_nodes_are_used_again() {
    let text = wrl(&format!(
        "WorldInfo {{ title \"a }} in a \\\" text\" info [\"x\", \"]\"] }}
        NavigationInfo {{ type [\"EXAMINE\"] }}
        DEF ONE Shape {{ appearance NULL geometry {TRIANGLE} }}
        Transform {{
            translation 10 0 0 rotation 0 0 1 1.5707964 scale 2 1 1
            children [ USE ONE Group {{ children USE ONE }} ]
        }}
        ROUTE A.b TO C.d"
    ));
    let model = read("chip.wrl", &text).unwrap();
    assert_eq!(model.mesh.triangles.len(), 3);
    // Twice as long, then turned, and then moved.
    let moved = places(&model)[4].map(|part| part / 2.54);
    let wanted = [10.0, 2.0, 0.0];
    let is_there = moved.iter().zip(wanted).all(|(a, b)| (a - b).abs() < 1e-4);
    assert!(is_there, "{moved:?}");
}

#[test]
fn what_is_wrong_with_a_vrml_file_is_said() {
    assert_eq!(
        error("a.wrl", "#VRML V1.0 ascii\n"),
        "this is not a VRML 2 file"
    );
    for (text, wanted) in [
        ("Shape {", "the file ends too soon"),
        ("Shape [", "`{` expected, but found `[`"),
        ("USE NAME", "there is no node `NAME` to use"),
        ("PROTO P [] {}", "nodes of its own kind cannot be read"),
        (
            "Transform { translation 1 x 0 }",
            "a number expected, but found `x`",
        ),
        (
            "Shape { geometry IndexedFaceSet { coordIndex [0 1 2] } }",
            "there is no point 0 for a face to go over",
        ),
        ("Background { skyColor 0 0 0 }", "there is no surface in it"),
        ("", "there is no surface in it"),
    ] {
        assert_eq!(error("a.wrl", &wrl(text)), wanted, "{text}");
    }
    let deep = "Group { children ".repeat(100_000);
    let wanted = "the nodes are too deep in each other";
    assert_eq!(error("a.wrl", &wrl(&deep)), wanted);
}

#[test]
fn surfaces_that_are_not_shown_count_too() {
    let face = "0 1 2 ".repeat(400);
    let surface = format!(
        "extra DEF A IndexedFaceSet {{ coord Coordinate {{ point [0 0 0, 1 0 0, 0 1 0] }}
        coordIndex [{face}] }}\n"
    );
    let text = wrl(&format!("Shape {{ {} }}", surface.repeat(1700)));
    assert_eq!(read("a.wrl", &text), Err(ModelError::TooLarge));
}

#[test]
fn a_small_file_cannot_make_endlessly_many_triangles() {
    let mut text = format!("DEF N0 Shape {{ geometry {TRIANGLE} }}\n");
    for number in 1..60 {
        let last = number - 1;
        text.push_str(&format!(
            "DEF N{number} Group {{ children [USE N{last} USE N{last}] }}\n"
        ));
    }
    assert_eq!(read("a.wrl", &wrl(&text)), Err(ModelError::TooLarge));
}
