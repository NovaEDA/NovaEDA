//! Buses: lines that stand for several nets.

mod common;

use common::Design;
use nova_core::{FindingKind, LabelKind, bus_members};

fn members(name: &str) -> Option<String> {
    bus_members(name).map(|members| members.join(" "))
}

#[test]
fn a_name_with_a_range_is_for_several_nets() {
    assert_eq!(members("D[0..3]").unwrap(), "D0 D1 D2 D3");
    assert_eq!(members("D[3..1]").unwrap(), "D1 D2 D3");
    assert_eq!(members("LANE[0..1]_N").unwrap(), "LANE0_N LANE1_N");
    assert_eq!(members("[0..1]").unwrap(), "0 1");
}

#[test]
fn a_group_names_its_nets_one_by_one() {
    assert_eq!(members("USB{DP DM}").unwrap(), "USB.DP USB.DM");
    assert_eq!(members("{SDA  SCL}").unwrap(), "SDA SCL");
    let memory = "MEM{A[0..1] CS IO{X Y}}";
    assert_eq!(
        members(memory).unwrap(),
        "MEM.A0 MEM.A1 MEM.CS MEM.IO.X MEM.IO.Y"
    );
}

#[test]
fn other_names_are_for_one_net() {
    for name in [
        "D0", "D[0]", "D[a..b]", "D[0..", "~{RESET}", "A{B", "A}B{", "", "{}", "X{}",
    ] {
        assert_eq!(members(name), None, "{name}");
    }
}

#[test]
fn a_name_does_not_stand_for_more_than_anyone_needs() {
    for name in [
        "D[0..4294967295]",
        "A{B[0..4000] C[0..4000]}",
        "D[0..99999999999999999999999]",
    ] {
        let count = bus_members(name).map_or(0, |members| members.len());
        assert!(count <= 4096, "{name}: {count}");
    }
    let deep = format!("{}X{}", "A{".repeat(100_000), "}".repeat(100_000));
    assert!(bus_members(&deep).is_none_or(|members| members.is_empty()));
    let long = format!("{}[0..4000]", "D".repeat(1_000_000));
    assert!(bus_members(&long).is_none_or(|members| members.len() < 4000));
}

/// `R1` and `R2` with a wire each to a bus, named by the labels.
fn on_a_bus(first: &str, second: &str) -> Design {
    let mut design = Design::new();
    for (number, x, name) in [(1, 0, first), (2, 100, second)] {
        design.resistor(&format!("R{number}"), (x, 0));
        design.wire((x, 2), (x, 10));
        if !name.is_empty() {
            design.label(name, LabelKind::Signal, (x, 5));
        }
    }
    design.bus((0, 10), (100, 10));
    design
}

#[test]
fn a_bus_joins_nothing_but_nets_of_one_name() {
    let mut design = on_a_bus("D0", "D0");
    design.label("D[0..7]", LabelKind::Signal, (50, 10));
    assert_eq!(design.joined(), ["D0: R1.2 R2.2"]);
    assert_eq!(design.erc(FindingKind::OffTheBus), [""; 0]);

    let mut design = on_a_bus("D0", "D1");
    design.label("D[0..7]", LabelKind::Signal, (50, 10));
    assert_eq!(design.joined(), [""; 0]);
    // The label of the bus is of no net.
    let nets = nova_core::nets(&design.project);
    assert_eq!(nets.iter().map(|net| net.labels.len()).sum::<usize>(), 2);
}

#[test]
fn a_bus_for_all_sheets_takes_its_nets_along() {
    let mut design = on_a_bus("D0", "D1");
    design.label("D[0..7]", LabelKind::Global, (50, 10));
    let power = design.sheet("Power");
    design.on(power);
    design.resistor("R3", (0, 0));
    design.label("D1", LabelKind::Global, (0, 2));
    assert_eq!(design.joined(), ["D1: R2.2 R3.2"]);
    // Also without another label for all sheets it is called as on the bus.
    let nets = nova_core::nets(&design.project);
    assert!(nets.iter().any(|net| net.name == "D0"));
}

#[test]
fn two_names_of_one_bus_go_together() {
    // By their place, as no name is the same.
    let mut design = on_a_bus("D0", "A1");
    design.label("D[0..1]", LabelKind::Signal, (50, 10));
    design.label("A[1..2]", LabelKind::Signal, (60, 10));
    assert_eq!(design.joined(), ["D0: R1.2 R2.2"]);

    // By name, if they have the same ones.
    let mut design = on_a_bus("D0", "D1");
    design.label("D[0..1]", LabelKind::Signal, (50, 10));
    design.label("{D1 D0}", LabelKind::Global, (60, 10));
    assert_eq!(design.joined(), [""; 0]);
}

#[test]
fn a_wire_leaves_a_bus_with_the_name_of_one_of_its_nets() {
    let mut design = on_a_bus("", "X");
    let told = |design: &Design| design.erc(FindingKind::OffTheBus);
    // Without a name for the bus only the names are missing.
    assert_eq!(
        told(&design),
        ["a wire leaves a bus without a name for its net"]
    );
    assert_eq!(
        design.erc(FindingKind::BusWithoutName),
        ["a bus has no name"]
    );
    design.label("D[0..7]", LabelKind::Signal, (50, 10));
    assert_eq!(
        told(&design),
        [
            "a wire leaves the bus D[0..7] without a name for its net",
            "X is no net of the bus D[0..7]",
        ]
    );
    assert_eq!(design.erc(FindingKind::BusWithoutName), [""; 0]);
}

#[test]
fn names_of_buses_belong_on_buses() {
    let mut design = on_a_bus("D0", "D1");
    design.label("D[0..7]", LabelKind::Signal, (50, 10));
    design.label("CLK", LabelKind::Signal, (60, 10));
    design.wire((0, 50), (50, 50));
    design.label("A[0..7]", LabelKind::Signal, (20, 50));
    assert_eq!(
        design.erc(FindingKind::MisplacedName),
        [
            "label CLK is on a bus, but stands for one net",
            "label A[0..7] stands for several nets, but is on no bus",
        ]
    );
}

#[test]
fn buses_of_unlike_sizes_are_told() {
    let mut design = on_a_bus("D0", "D1");
    design.label("D[0..7]", LabelKind::Signal, (50, 10));
    design.label("A[0..3]", LabelKind::Signal, (60, 10));
    assert_eq!(
        design.erc(FindingKind::BusMismatch),
        ["the bus D[0..7] of 8 nets is also A[0..3] of 4 nets"]
    );
}
