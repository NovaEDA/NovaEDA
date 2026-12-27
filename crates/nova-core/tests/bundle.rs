//! Groups of things that go together.

use nova_core::{
    Bundle, BundleNames, Bundles, Command, Id, Object, Point, Project, Schematic, Wire,
};

fn id(number: u128) -> Id {
    Id::from_u128(number)
}

fn group(name: &str, members: &[u128]) -> Bundle {
    Bundle {
        name: name.into(),
        members: members.iter().map(|member| id(*member)).collect(),
        ..Bundle::default()
    }
}

#[test]
fn things_leave_their_groups() {
    let groups = Bundles::from([
        (id(10), group("A", &[1, 2, 3])),
        (id(11), group("B", &[4, 5])),
        (id(12), group("C", &[6, 7])),
    ]);
    // 5 is not there any more, so nothing is left of B without 4.
    let is_there = |member| member != id(5);
    let ids = [1, 4].map(id).into();
    let commands = Bundle::left_by(&groups, &ids, is_there, Object::BoardGroup);
    let left = Object::BoardGroup(group("A", &[2, 3]));
    let expected = [Command::Replace(id(10), left), Command::Remove(id(11))];
    assert_eq!(commands, expected);
    assert_eq!(Bundle::of(&groups, id(7)), Some(id(12)));
    assert_eq!(Bundle::of(&groups, id(8)), None);
}

#[test]
fn groups_are_objects_of_a_design() {
    let mut project = Project::default();
    let on = |sheet| Bundle {
        sheet,
        ..group("A", &[1])
    };
    let wire = Wire {
        sheet: id(20),
        from: Point { x: 0, y: 0 },
        to: Point { x: 5, y: 0 },
    };
    project.schematic.wires.insert(id(1), wire);
    let add = Command::Add(id(10), Object::Group(on(id(20))));
    assert_eq!(add.name(&project), "Add group A");
    let back = add.apply(&mut project).unwrap();
    // They are a part of the sheet that they are on.
    let schematic = &project.schematic;
    assert_eq!(schematic.page(id(20)).groups[&id(10)], on(id(20)));
    assert!(schematic.page(id(0)).groups.is_empty());
    assert_eq!(schematic.sheet_of(id(1)), Some(id(20)));
    assert_eq!(schematic.sheet_of(id(2)), None);
    let mut other = Schematic::default();
    other.add_page(id(21), schematic.page(id(20)));
    assert_eq!(other.groups[&id(10)], on(id(21)));

    back.apply(&mut project).unwrap();
    assert!(project.schematic.groups.is_empty());
}

#[test]
fn names_go_on_after_the_largest_numbers() {
    let mut names = BundleNames::default();
    let largest = [u64::from(u32::MAX), u64::MAX].map(|number| format!("Group {number}"));
    for name in &largest {
        assert_eq!(&names.take(name), name);
    }
    assert_eq!(names.take(&largest[0]), "Group 4294967296");
    assert_eq!(names.take(&largest[1]), format!("{} 2", largest[1]));
    assert_eq!(names.take(&largest[1]), format!("{} 3", largest[1]));
    assert_eq!(names.take(""), "");
    assert_eq!(names.take(""), "");
}
