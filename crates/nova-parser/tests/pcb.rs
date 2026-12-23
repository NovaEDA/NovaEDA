use std::fs;

use nova_parser::parser::pcb_parser::{
    Board, Side, parse_pcb, parse_pcb_str, save_pcb, serialize_pcb,
};
use nova_parser::parser::sexpr::FileError;
use uuid::Uuid;

const EXAMPLE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../example/files/demo-pcb.nva_pcb"
);
const ID1: &str = "44444444-4444-4444-8444-444444444444";

fn part(id: &str) -> String {
    format!("(part \"{id}\" :ref \"H1\" :at 0mm 0mm :turn 0deg :side bottom)")
}

fn track(id: &str) -> String {
    format!("(track \"{id}\" :from 0mm 0mm :to 1mm 0mm :width 0.2mm :side top)")
}

fn board(body: &str) -> String {
    format!("(board\n  (format 1)\n  {body})\n")
}

#[test]
fn reads_the_example() {
    let board = parse_pcb(EXAMPLE).unwrap();
    assert_eq!((board.parts.len(), board.tracks.len()), (2, 1));
    assert_eq!(board.outline.unwrap().to.x, 20_000_000);
    let part = &board.parts[&ID1.parse().unwrap()];
    assert_eq!(part.footprint.as_deref(), Some("R_0603"));
    assert_eq!(
        part.symbol.unwrap().to_string(),
        "11111111-1111-4111-8111-111111111111"
    );
    assert_eq!((part.reference.as_str(), part.side), ("R1", Side::Top));
    assert_eq!(board.tracks.values().next().unwrap().width, 250_000);
}

#[test]
fn writes_the_example_back_byte_for_byte() {
    let text = fs::read_to_string(EXAMPLE).unwrap();
    assert_eq!(serialize_pcb(&parse_pcb_str(&text).unwrap()).unwrap(), text);
}

#[test]
fn writes_an_empty_board_like_a_new_project() {
    let text = serialize_pcb(&Board::default()).unwrap();
    assert_eq!(text, "(board\n  (format 1))\n");
}

#[test]
fn allows_a_part_without_symbol_or_footprint() {
    let text = board(&part(ID1));
    let parsed = parse_pcb_str(&text).unwrap();
    assert_eq!(serialize_pcb(&parsed).unwrap(), text);
}

#[test]
fn rejects_mistakes() {
    let outline = "(outline :from 0mm 0mm :to 1mm 1mm)";
    for (body, expected) in [
        (format!("{} {}", part(ID1), track(ID1)), "used twice"),
        (format!("{outline} {outline}"), "only once"),
        (part(ID1).replace("bottom", "left"), "top, bottom"),
        (part(ID1).replace(":ref", ":symbol \"R1\" :ref"), "UUID"),
        (track(ID1).replace("0.2mm", "0mm"), "more than zero"),
        (track(ID1).replace(":side top", ""), "needs `:side`"),
        ("(via)".into(), "unknown"),
    ] {
        match parse_pcb_str(&board(&body)) {
            Err(FileError::Parse(error)) => {
                assert_eq!(error.line, 3, "{body}: {error}");
                assert!(error.message.contains(expected), "{body}: {error}");
            }
            other => panic!("{body}: {other:?}"),
        }
    }
    assert!(parse_pcb_str("(schematic (format 1))").is_err());
}

#[test]
fn saves_and_reloads() {
    let path = std::env::temp_dir().join(format!("nova-{}.nva_pcb", Uuid::new_v4()));
    let mut board = parse_pcb(EXAMPLE).unwrap();
    save_pcb(&path, &board).unwrap();
    assert_eq!(parse_pcb(&path).unwrap(), board);

    for track in board.tracks.values_mut() {
        track.width = 0;
    }
    assert!(matches!(
        save_pcb(&path, &board),
        Err(FileError::Invalid(_))
    ));
    fs::remove_file(path).unwrap();
}
