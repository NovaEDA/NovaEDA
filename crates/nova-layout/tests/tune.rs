//! Nets that are to be as long as others, and making them so.

mod common;

use common::{Bench, MM, is_led, is_neat, length, mm, random, track, via, wall};
use nova_core::{CustomRule, Layer, Object, Point, Quantity, Span, Track, Which};
use nova_layout::{BoardTool, NetRow, Rule, Standing, Tuning, drc};

/// Adds a rule for nets, or for the pairs with that name.
fn rule(bench: &mut Bench, name: &str, is_pair: bool, quantity: Quantity, span: Span) {
    let names = vec![name.to_string()];
    let (nets, pairs) = match is_pair {
        true => (Vec::new(), names),
        false => (names, Vec::new()),
    };
    let mut rule = CustomRule {
        name: format!("{name} {}", quantity.name()),
        one: Which {
            nets,
            pairs,
            ..Which::default()
        },
        ..CustomRule::default()
    };
    rule.set(quantity, span);
    bench.rule(|rules| rules.custom.push(rule));
}

/// From where to where, in millimeters.
fn between(least: i64, most: i64) -> Span {
    Span {
        least: Some(least * MM),
        most: Some(most * MM),
        ..Span::default()
    }
}

/// In tenths of a millimeter.
fn most(length: i64) -> Span {
    Span {
        most: Some(length * MM / 10),
        ..Span::default()
    }
}

fn row(bench: &Bench, net: &str) -> NetRow {
    let rows = bench.editor.scene().net_rows(&bench.project);
    let mut rows = rows.into_iter();
    rows.find(|row| row.net == net).expect("the net is listed")
}

fn tune(bench: &mut Bench, how: Tuning) {
    bench.editor.set_tool(BoardTool::Tune { how, from: None });
}

/// A board with the net `CLK` from 10, 30 to 50, 30, which is to be 50 mm long.
fn clock(others: Vec<Object>) -> Bench {
    let mut objects = vec![track("CLK", mm(10, 30), mm(50, 30))];
    objects.extend(others);
    let mut bench = Bench::around(objects);
    rule(&mut bench, "CLK", false, Quantity::Length, between(49, 51));
    tune(&mut bench, Tuning::default());
    bench
}

/// How long a net is, in millimeters.
fn long(bench: &Bench, net: &str) -> f64 {
    length(&bench.of(net))
}

fn is_long(bench: &Bench, net: &str, wanted: f64) {
    let long = long(bench, net);
    assert!(
        (long - wanted).abs() < 0.000_2,
        "{long} instead of {wanted}"
    );
}

#[test]
fn rules_say_how_long_nets_should_be() {
    let mut bench = Bench::around(vec![
        track("CLK", mm(10, 30), mm(50, 30)),
        track("D0", mm(10, 32), mm(40, 32)),
        track("D1", mm(10, 34), mm(35, 34)),
        track("P+", mm(10, 36), mm(30, 36)),
        track("P-", mm(10, 37), mm(28, 37)),
        track("GND", mm(10, 25), mm(20, 25)),
    ]);
    rule(&mut bench, "CLK", false, Quantity::Length, between(20, 30));
    rule(&mut bench, "D*", false, Quantity::Spread, most(10));
    rule(&mut bench, "P", true, Quantity::Skew, most(1));
    let wanted = |net: &str| {
        let row = row(&bench, net);
        let goal = row.goal.expect("a rule is for it");
        (goal.least, goal.target, goal.most, row.standing())
    };
    let clock = (
        Some(20 * MM),
        Some(25 * MM),
        Some(30 * MM),
        Standing::Long(10 * MM),
    );
    assert_eq!(wanted("CLK"), clock);
    // The longest one is what the others come up to.
    let (least, longest) = (Some(29 * MM), Some(30 * MM));
    let first = (least, longest, longest, Standing::Fine);
    assert_eq!(wanted("D0"), first);
    let second = (least, longest, longest, Standing::Short(4 * MM));
    assert_eq!(wanted("D1"), second);
    let near = |net: &str| {
        let (_, target, _, standing) = wanted(net);
        (target, standing)
    };
    assert_eq!(near("P+"), (Some(20 * MM), Standing::Fine));
    let missing = Standing::Short(19 * MM / 10);
    assert_eq!(near("P-"), (Some(20 * MM), missing));
    let ground = row(&bench, "GND");
    assert_eq!((ground.goal, ground.standing()), (None, Standing::Fine));
    assert_eq!(ground.length.total(), 10 * MM);
    assert!(!ground.is_open);
}

#[test]
fn a_net_becomes_as_long_as_a_rule_wants_it() {
    let mut bench = clock(Vec::new());
    let note = |bench: &Bench, at| bench.editor.preview(&bench.project, at, 0).note;
    let before = note(&bench, mm(20, 30));
    assert_eq!(before.as_deref(), Some("CLK: 40mm of 50mm"));
    assert_eq!(note(&bench, mm(20, 5)), None);
    assert_eq!(bench.click(mm(12, 30)), Ok(None));
    // A short way is not enough for all of it.
    let preview = bench.editor.preview(&bench.project, mm(15, 30), 0);
    assert!(preview.note.unwrap().ends_with("of 50mm"));
    assert_eq!(preview.gone.len(), 1);
    assert!(preview.marks.len() > 4);
    let after = note(&bench, mm(48, 31));
    assert_eq!(after.as_deref(), Some("CLK: 50mm of 50mm"));
    let step = bench.click(mm(48, 31)).unwrap();
    assert_eq!(step.as_deref(), Some("Match length of CLK"));
    is_long(&bench, "CLK", 50.0);
    assert!(is_led(&bench, "CLK", mm(10, 30), mm(50, 30)));
    assert!(bench.of("CLK").into_iter().all(is_neat));
    bench.check();
    // It goes out to both sides, and no farther than it should.
    let ys: Vec<i64> = bench.of("CLK").iter().map(|track| track.to.y).collect();
    let (up, down) = (ys.iter().min().unwrap(), ys.iter().max().unwrap());
    assert!((29 * MM..30 * MM).contains(up) && (30 * MM + 1..=31 * MM).contains(down));
    // Now there is nothing left to do.
    let message = "CLK is long enough: 50mm of 50mm";
    assert_eq!(bench.click(mm(11, 30)), Err(message.into()));
    let is_told = |fault: &nova_layout::Fault| fault.rule == Rule::Length;
    assert!(!drc(&bench.project).iter().any(is_told));
}

#[test]
fn a_little_more_is_one_small_bend() {
    let mut bench = clock(Vec::new());
    tune(
        &mut bench,
        Tuning {
            target: Some(40 * MM + MM / 10),
            ..Tuning::default()
        },
    );
    bench.click(mm(20, 30)).unwrap();
    bench.click(mm(40, 30)).unwrap();
    is_long(&bench, "CLK", 40.1);
    assert!(bench.of("CLK").len() <= 5);
    assert!(bench.of("CLK").into_iter().all(is_neat));
}

#[test]
fn bends_can_be_all_on_one_side_and_as_high_as_wanted() {
    for is_other in [false, true] {
        let mut bench = clock(Vec::new());
        let how = Tuning {
            height: 2 * MM,
            gap: Some(MM),
            is_one_sided: true,
            ..Tuning::default()
        };
        tune(&mut bench, how);
        if is_other {
            bench.editor.bend_otherwise();
        }
        bench.click(mm(12, 30)).unwrap();
        bench.click(mm(48, 30)).unwrap();
        is_long(&bench, "CLK", 50.0);
        let ys = bench.of("CLK").into_iter();
        let ys: Vec<i64> = ys.flat_map(|track| [track.from.y, track.to.y]).collect();
        let (least, most) = (*ys.iter().min().unwrap(), *ys.iter().max().unwrap());
        assert_eq!(least == 30 * MM, most != 30 * MM);
        assert!(most - least > MM && most - least <= 2 * MM);
        // The upright parts are as far apart as it was said.
        let upright = bench.of("CLK").into_iter();
        let upright = upright.filter(|track| track.from.x == track.to.x);
        let mut xs: Vec<i64> = upright.map(|track| track.from.x).collect();
        xs.sort_unstable();
        let mut apart = xs.windows(2).map(|xs| xs[1] - xs[0]);
        assert!(apart.all(|apart| apart == MM + MM / 4));
    }
}

#[test]
fn slanted_tracks_and_corners_are_bent_too() {
    let mut bench = Bench::around(vec![
        track("CLK", mm(20, 5), mm(40, 25)),
        track("CLK", mm(40, 25), mm(55, 25)),
    ]);
    let target = 85 * MM;
    tune(
        &mut bench,
        Tuning {
            target: Some(target),
            ..Tuning::default()
        },
    );
    // From the end to the beginning.
    bench.click(mm(54, 25)).unwrap();
    bench.click(mm(22, 7)).unwrap();
    is_long(&bench, "CLK", 85.0);
    assert!(is_led(&bench, "CLK", mm(20, 5), mm(55, 25)));
    assert!(bench.of("CLK").into_iter().all(is_neat));
    bench.check();
    let slanted = |track: &&Track| track.from.x != track.to.x && track.from.y != track.to.y;
    let above = |track: &&Track| track.to.x < 39 * MM && !slanted(track);
    assert!(bench.of("CLK").iter().any(above));
}

#[test]
fn bends_stay_clear_of_others() {
    // Above there is no room, and below less of it.
    let mut bench = clock(vec![
        wall(mm(5, 29), mm(55, 29)),
        wall(mm(20, 32), mm(30, 32)),
    ]);
    bench.click(mm(12, 30)).unwrap();
    bench.click(mm(48, 30)).unwrap();
    is_long(&bench, "CLK", 50.0);
    bench.check();
    assert!(bench.of("CLK").iter().all(|track| track.to.y >= 30 * MM));
}

#[test]
fn what_is_connected_stays_so() {
    let mut bench = clock(vec![
        track("CLK", mm(20, 30), mm(20, 36)),
        via("CLK", mm(30, 30)),
    ]);
    bench.click(mm(12, 30)).unwrap();
    bench.click(mm(48, 30)).unwrap();
    assert_eq!(bench.open("CLK"), 0);
    is_long(&bench, "CLK", 50.0);
    // The bends stay away from them as well.
    for track in bench.of("CLK") {
        for at in [track.from, track.to] {
            let is_beside = at.y != 30 * MM && at.y < 34 * MM;
            assert!(!is_beside || (at.x - 30 * MM).abs() >= MM, "{track:?}");
        }
    }
}

#[test]
fn what_does_not_fit_is_said() {
    let mut bench = clock(vec![
        wall(mm(5, 29), mm(55, 29)),
        wall(mm(5, 31), mm(55, 31)),
    ]);
    bench.click(mm(12, 30)).unwrap();
    let message = "There is no room for bends here";
    assert_eq!(bench.click(mm(48, 30)), Err(message.into()));
    bench.editor.cancel();
    let tool = BoardTool::Tune {
        how: Tuning::default(),
        from: None,
    };
    assert_eq!(*bench.editor.tool(), tool);
    // Where there is some room it becomes longer than before.
    let mut bench = clock(Vec::new());
    bench.click(mm(12, 30)).unwrap();
    assert!(bench.click(mm(14, 30)).unwrap().is_some());
    let long = long(&bench, "CLK");
    assert!(long > 41.0 && long < 49.0, "{long}");
}

#[test]
fn something_has_to_say_how_long_a_net_should_be() {
    let mut bench = Bench::around(vec![track("X", mm(10, 30), mm(50, 30))]);
    tune(&mut bench, Tuning::default());
    let message = "No rule says that X should be longer";
    assert_eq!(bench.click(mm(20, 30)), Err(message.into()));
    let message = "There is no track here";
    assert_eq!(bench.click(mm(20, 5)), Err(message.into()));
}

/// Two nets of a pair 0.45 mm apart. `P-` is 40 mm long, and `P+` starts later.
/// The gap between them may be this many tenths of a millimeter.
fn pair(later: i64, gap: i64) -> Bench {
    let at = |x: i64, y: i64| Point {
        x: x * MM / 100,
        y: y * MM / 100,
    };
    let mut bench = Bench::around(vec![
        track("P+", at(1000 + later, 3000), at(5000, 3000)),
        track("P-", at(1000, 3045), at(5000, 3045)),
    ]);
    bench.rule(|rules| rules.defaults.pair_gap = Some(MM / 5));
    rule(&mut bench, "P", true, Quantity::PairGap, most(gap));
    rule(&mut bench, "P", true, Quantity::Skew, most(1));
    tune(&mut bench, Tuning::default());
    bench
}

fn faults(bench: &Bench) -> Vec<String> {
    let faults = drc(&bench.project).into_iter();
    let faults = faults.filter(|fault| {
        matches!(
            fault.rule,
            Rule::Clearance
                | Rule::Short
                | Rule::PairGap
                | Rule::Uncoupled
                | Rule::Length
                | Rule::Skew
        )
    });
    faults.map(|fault| fault.message).collect()
}

#[test]
fn both_nets_of_a_pair_become_longer_together() {
    let mut bench = pair(0, 3);
    rule(&mut bench, "P", true, Quantity::Uncoupled, most(5));
    rule(&mut bench, "P", true, Quantity::Length, between(49, 51));
    assert_eq!(faults(&bench).len(), 2);
    bench.click(mm(12, 30)).unwrap();
    let step = bench.click(mm(48, 30)).unwrap();
    assert_eq!(step.as_deref(), Some("Match length of P"));
    is_long(&bench, "P+", 50.0);
    is_long(&bench, "P-", 50.0);
    assert_eq!(faults(&bench), [""; 0]);
    bench.check();
    for net in ["P+", "P-"] {
        assert!(bench.of(net).into_iter().all(is_neat));
    }
}

#[test]
fn the_shorter_net_of_a_pair_comes_up_to_the_other() {
    let mut bench = pair(40, 7);
    assert_eq!(faults(&bench).len(), 1);
    // The other one is as long as it should be.
    let message = "P- is long enough: 40mm of 40mm";
    assert_eq!(
        bench.click(Point {
            x: 20 * MM,
            y: 3_045 * MM / 100
        }),
        Err(message.into())
    );
    bench.click(mm(12, 30)).unwrap();
    let step = bench.click(mm(48, 30)).unwrap();
    assert_eq!(step.as_deref(), Some("Match length of P+"));
    is_long(&bench, "P+", 40.0);
    is_long(&bench, "P-", 40.0);
    bench.check();
    assert_eq!(faults(&bench), [""; 0]);
    assert!(bench.of("P+").len() <= 9);
    // Many small bends stay nearer to the other one.
    let mut bench = pair(40, 3);
    let how = Tuning {
        height: MM / 10,
        ..Tuning::default()
    };
    tune(&mut bench, how);
    bench.click(mm(12, 30)).unwrap();
    bench.click(mm(48, 30)).unwrap();
    is_long(&bench, "P+", 40.0);
    assert!(bench.of("P+").len() > 15);
    assert_eq!(faults(&bench), [""; 0]);
}

#[test]
fn bends_keep_to_the_rules_wherever_they_are() {
    let mut seed = 5;
    let mut done = 0;
    for round in 0..60 {
        let mut others = Vec::new();
        for _ in 0..12 {
            let from = mm(10 + random(&mut seed, 36), 26 + random(&mut seed, 11));
            let way = [mm(0, 2), mm(4, 0), mm(2, 2)][random(&mut seed, 3) as usize];
            let to = Point {
                x: from.x + way.x,
                y: from.y + way.y,
            };
            if to.y < 30 * MM || from.y > 30 * MM {
                others.push(track("E", from, to));
            }
        }
        let mut bench = clock(others);
        bench.click(mm(12, 30)).unwrap();
        if bench.click(mm(48, 30)).is_err() {
            continue;
        }
        bench.check();
        assert!(is_led(&bench, "CLK", mm(10, 30), mm(50, 30)), "{round}");
        assert!(bench.of("CLK").into_iter().all(is_neat));
        let long = long(&bench, "CLK");
        assert!(long > 40.5 && long < 50.001, "{long}");
        done += usize::from(long > 49.999);
    }
    assert!(done >= 50, "{done} of 60");
}

#[test]
fn what_touches_a_track_from_the_side_stays_connected() {
    // It ends beside the middle of the track, and between two bends.
    let wide = |from, to, width| {
        Object::Track(Track {
            from,
            to,
            width,
            layer: Layer::Top,
            net: Some("CLK".into()),
        })
    };
    let at = |x: i64, y: i64| Point {
        x: x * MM / 100,
        y: y * MM / 100,
    };
    let mut bench = Bench::around(vec![
        wide(mm(10, 30), mm(50, 30), MM),
        wide(at(1304, 3055), at(1304, 3400), MM / 5),
    ]);
    let open = bench.editor.scene().air.len();
    let how = Tuning {
        target: Some(60 * MM),
        gap: Some(3 * MM / 10),
        is_one_sided: true,
        ..Tuning::default()
    };
    tune(&mut bench, how);
    bench.click(mm(12, 30)).unwrap();
    let step = bench.click(mm(48, 30)).unwrap();
    assert_eq!(step.as_deref(), Some("Match length of CLK"));
    assert_eq!(bench.editor.scene().air.len(), open);
}
