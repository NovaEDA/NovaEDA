//! The language of the window. Its texts are in YAML files, of which the
//! English one is built in.

use nova_core::PenKind;
use serde::Deserialize;
use serde_yaml_ng::Value;

/// The default language.
const ENGLISH: &str = include_str!("../locales/en.yaml");

/// Makes a struct for each group of texts, so that a text that is missing in
/// the English file, or that the program does not use, is noticed.
macro_rules! texts {
    ($($group:ident: $name:ident { $($text:ident $(= $key:literal)?),* $(,)? })*) => {
        /// The texts of the window in one language.
        ///
        /// The default is English. What another language leaves out is in
        /// English too.
        ///
        /// # Examples
        ///
        /// ```
        /// use nova_app::Texts;
        ///
        /// assert!(Texts::parse("menu:\n  file: Datei\n").is_ok());
        /// assert!(Texts::parse("menu:\n  fiel: Datei\n").is_err());
        /// ```
        #[derive(Debug, Clone, Deserialize)]
        #[serde(deny_unknown_fields)]
        pub struct Texts {
            $(pub(crate) $group: $name,)*
        }

        $(
            #[derive(Debug, Clone, Deserialize)]
            #[serde(deny_unknown_fields)]
            pub(crate) struct $name {
                $($(#[serde(rename = $key)])? pub(crate) $text: String,)*
            }
        )*
    };
}

texts! {
    menu: Menu {
        file, new, open, import, recent, save, export_svg, export_pdf, export_netlist, close, quit,
        edit, undo, undo_step, redo, redo_step, cut, copy, paste, duplicate, delete, select_all,
        rotate, flip, view, zoom_in, zoom_out, zoom_to_fit, design, number, check, new_symbol,
        edit_symbol, save_symbol_as, close_symbol, new_footprint, edit_footprint,
        generate_footprint,
        save_footprint_as, close_footprint,
    }
    windows: WindowTexts { schematic, board, is_open, show_start, close }
    welcome: Welcome {
        new, open, import, recent, none, hint, not_saved, sheets, symbols, parts, layers, size,
    }
    library: LibraryTexts {
        ask, title, offer, load, later, asking, loading, unpacking, failed, again, here, newest, look, hide,
    }
    tools: Tools { select, symbol, wire, label, global_label, power, ground, port, no_connect, bus, block, highlight }
    sheet: Sheet {
        name, new, rename, delete, move_left, move_right, next, before, move_to, deleted,
    }
    heading: HeadingTexts {
        ask, paper, no_paper, own_size, width, height, upright, for_all, title, company, revision, date, notes,
        each_line,
    }
    artwork: ArtworkTexts {
        ask, files, placing, becomes, front_print, back_print, front_copper, back_copper, note,
        outline, takes_place, width, size, pen, spot, in_sight, as_in_file, top_left_at, fill,
        layers, no_size, place,
    }
    pieces: PieceTexts {
        ask, adding, amount, name, sheets, as_block, on_sheet, block_hint, sheet_hint, with_board,
        others, add, added, added_with_board, save, part,
    }
    block: BlockTexts {
        new, rename, sheet, new_sheet, draw, go_in, go_out, update, pins, up, down, across, no_sheet,
    }
    bus: BusTexts { title, no_nets, take_out }
    actions: Actions {
        undo, undo_history, redo, redo_history, rotate, flip, number, check, fit, net_name,
    }
    buttons: Buttons { save, save_as, discard, cancel, close, ok, place, create, edit, choose }
    properties: Properties {
        title, nothing, many, reference, value, different, footprint, name, kind, signal, global, port, power, ground, wire,
        no_connect, open_data_sheet,
    }
    problems: ProblemTexts {
        title, none, one, many, all, severity, error, warning, off, reason, reason_hint, accept,
        accepted, take_back, unused, remove_unused, changed, set_back,
    }
    variants: VariantTexts {
        ask, about, variant, none, shown, add, copy, copied, remove, up, down, fitted, leave_out,
        fit, change_symbol,
    }
    units: UnitTexts { title, unit, place, change, all, add, copy, delete, move_to }
    parts: PartTexts {
        ask, about, references, filter, together, alike, new_column, add, bad_name, none,
    }
    bom: BomTexts { ask, column, title, common, quantity, usual, count, save }
    net: NetTexts {
        title, no_pins, highlight, class, ask_class, class_of, no_class, new_class, no_net,
        still_in,
    }
    history: History { title, opened }
    files: Files {
        new_project, untitled, open_project, project, import, importable, export, opened, saved,
        wrote, save_changes, left_out, no_project, over_design, not_written, copied,
    }
    ruler: RulerTexts { measure, result }
    arrange: ArrangeTexts { title, left, center, right, top, middle, bottom, across, down }
    alike: AlikeTexts { title, value, footprint, net }
    group: GroupTexts { title, name, make, undo, too_few, none }
    pick: PickTexts {
        title, title_off, about, all, parts, locked_parts, references, tracks, vias, zones, keepouts,
        holes, drawings, dimensions, edges, symbols, wires, labels, blocks,
    }
    find: FindTexts { ask, title, what, hint, found, select_all, net, group }
    lost: LostTexts {
        title, closed, one_change, changes, kept, moment, minutes, hours, days, recover,
    }
    shapes: ShapeTexts { line, r#box = "box", arc, circle, polygon, text }
    values: Values {
        text, size, align, left, middle, right, turn, radius, filled, no_length, no_size, no_gap,
        no_angle, no_text, new_line,
    }
    repeat: RepeatTexts {
        title, arrange, put, copy, grid, circle, count, center_x, center_y, angle, all_around, turns,
        columns, rows, column_pitch, row_pitch, no_count,
    }
    numbering: NumberingTexts {
        ask, title, symbols_too, rows, columns, only, front, back, goes_on, together, number, nothing,
        one, many, becomes,
    }
    leads: LeadTexts {
        title, pins, end, open, with_part, length, as_needed, none, left,
    }
    symbol: SymbolTexts {
        canvas, pin, properties, many, shared, no_pins, prefix, maker, order_code, direction,
        right, left, up, down, length, edit_pins, all_pins, paste, side, top, bottom, new_pin,
        remove, new, save_as, library, libraries, group,
        groups, name, taken, missing,
    }
    footprint: FootprintTexts {
        canvas, properties, many, model, pad, pads, no_pads, through_pad, hole, courtyard, surface,
        back, through, shape, rectangle, round, oval, width, height, corner, hole_width,
        hole_height, line_width, grid, pick, choose, new, save_as, taken, missing, built_in,
    }
    make: MakeTexts {
        title, package, chip, two_sides, with_tab, four_sides, header, balls, on_each_side, beside,
        above, rows, columns, pitch, across, down, pad_width, pad_height, drill, body_width,
        body_height, middle_width, middle_height, tab_width, tab_height, without, no_places, polar,
    }
    board: BoardTexts {
        canvas, show_board, show_schematic, show_both, layers, shown, top, inner, bottom, thru, drill,
        ink_top, ink_bottom, courtyard_top, courtyard_bottom, note, edge, air, outline, reference,
        part, track, via, zone, keepout, area, bars_nothing, cut, many, side, layer, on_layer, from_layer, to_layer,
        print_reference, no_reference, clearance, least_width, pads, solid, thermal, apart, gap, spoke, rank,
        hatched, line_width, line_gap, line_turn,
        no_tracks, no_vias, no_pads, no_fill, no_parts, no_layer, same_layer, wide_hole, no_rank,
        lock, copy_layout, copy_layout_to, all_others, locked, held, all_held, route, route_pair, match_length, add_via, add_hole, dimension, measure_as, measures, level, upright,
        direct, radius, diameter, printed, away, letters, draw_as, print, a_note, track_width, by_rules, in_its_way, stop, go_around, push_aside, route_keys,
        bend, finish, complete, swap_pins, fan_out, fan_to_zones, none_to_fan, no_room_to_fan, front_layer, back_layer, next_layer, layer_before,
    }
    lengths: LengthTexts {
        title, all, none, row, free, open, parts, at_least, at_most, short, long, target, height,
        gap, twice, one_side, other_side, alone, alone_hint,
    }
    update: UpdateTexts {
        ask, title, removes, keeps_footprints, nothing, one, many, update,
    }
    setup: SetupTexts {
        ask, title, board, layers, limits, clearance, width, via, drill, ring, hole_gap,
        hole_clearance, edge_clearance, mask, defaults, add, remove, unnamed, name, nets,
        nets_hint, no_layers, used, no_name, taken, making, thickness, paste, open_vias,
        drops_at_pads, drops_at_vias, drop_length, drop_width, no_percent,
        pair_width, pair_gap, as_others,
    }
    rules: RulesTexts {
        title, add, remove, up, down, first, one, other, in_column, kinds, pairs, classes, parts, areas,
        uncoupled, length, skew, spread, at_most,
        layers, drawing, all, names_hint, least, usual, most, no_length, not_in_order, counting,
        nothing, at_least, from_to, usually, it_is, by_rule, by_class, by_limits,
    }
    settings: SettingsTexts {
        ask, ask_keys, title, general, colors, keys, files, drawing, theme, system, light, dark,
        grid_note, autosave, never, one_minute, minutes, trailing, in_the_way, ngspice, found, choose, dark_sheet, air, press, no_key,
        taken, fixed, reset, reset_all,
    }
    fab: FabTexts {
        ask, title, copper, mask_top, mask_bottom, paste_top, paste_bottom, holes, bom, positions,
        no_errors, one_error, errors, preview, pack, folder, wrote, gerber, ipc2581, odb,
        whole_ipc2581, whole_odb, whole_about,
    }
    paper: PaperTexts {
        ask, title, pdf, svg, apart, together, scale, true_size, fit, seen, from_front,
        back_from_back, from_back, black,
    }
    body: BodyTexts { ask, title, about, centered, boxes, left_out }
    plots: PlotTexts {
        open, open_folder, close, title, all, none, only, plated, unplated, holes, other, nothing,
        too_much,
    }
    scene: SceneTexts {
        title, close, front, back, tilted, parts, size, boxes, left_out, hint, nothing, no_graphics,
    }
    simulation: SimulationTexts {
        title, close, save, run, stop, running, stopped, failed, done, hint, results, curves,
        add, none, not_run, no_engine, old, notes, place, distance, extremes, kind, point, sweep,
        frequency, time, source, from, to, step, points, until, longest_step, by_itself, ground,
        by_label, probes, all_nets, choose, sources, sources_about, add_source, voltage, current,
        plus, minus, drive, steady, signal, sine, pulse, exponential, points_of_wave,
    }
    spice: SpiceTexts {
        title, role, automatic, nothing, resistor, capacitor, inductor, voltage, current, model,
        value, pins, by_name,
    }
    symbols: Symbols { title, search, nothing, footprint, standard, left_out }
    details: DetailTexts {
        ask, position, rotation, mirrored, swapped, yes, no, library_symbol, no_library_symbol,
        library_footprint, description, keywords, data_sheet, note, pins, no_pins, number,
        name, kind = "type", net, not_connected, marked,
    }
    pin_types: PinTypes {
        passive, input, output, bidirectional, power_input, power_output, open_drain, tri_state,
        unconnected,
    }
}

impl Default for Texts {
    fn default() -> Self {
        serde_yaml_ng::from_str(ENGLISH).expect("the built-in language is complete")
    }
}

impl ShapeTexts {
    /// What a pen draws.
    pub(crate) fn of(&self, kind: PenKind) -> &str {
        match kind {
            PenKind::Line => &self.line,
            PenKind::Arc => &self.arc,
            PenKind::Circle => &self.circle,
            PenKind::Box => &self.r#box,
            PenKind::Polygon => &self.polygon,
            PenKind::Text => &self.text,
        }
    }
}

impl ProblemTexts {
    /// How many there are.
    pub(crate) fn found(&self, count: usize) -> String {
        match count {
            0 => self.none.clone(),
            1 => self.one.clone(),
            count => self.many.replace("{count}", &count.to_string()),
        }
    }
}

impl Texts {
    /// Reads a language from a file like `locales/en.yaml`, which may leave
    /// texts out.
    ///
    /// # Errors
    ///
    /// Returns what is wrong: the text is not YAML, or it has something that
    /// is not in the English file or not of the same form there.
    pub fn parse(yaml: &str) -> Result<Self, String> {
        let translated: Value = serde_yaml_ng::from_str(yaml).map_err(|error| error.to_string())?;
        let mut texts: Value =
            serde_yaml_ng::from_str(ENGLISH).map_err(|error| error.to_string())?;
        translate(&mut texts, translated, "")?;
        serde_yaml_ng::from_value(texts).map_err(|error| error.to_string())
    }
}

/// Puts the translated texts in the place of the English ones. `path` says
/// where they are in the file.
fn translate(english: &mut Value, translated: Value, path: &str) -> Result<(), String> {
    match (english, translated) {
        (Value::Mapping(english), Value::Mapping(translated)) => {
            for (key, value) in translated {
                let name = match &key {
                    Value::String(name) => name.clone(),
                    other => (serde_yaml_ng::to_string(other).unwrap_or_default())
                        .trim_end()
                        .to_string(),
                };
                let path = match path {
                    "" => name,
                    _ => format!("{path}.{name}"),
                };
                match english.get_mut(&key) {
                    Some(text) => translate(text, value, &path)?,
                    None => return Err(format!("{path}: there is no such text")),
                }
            }
            Ok(())
        }
        (Value::Mapping(_), _) if path.is_empty() => Err("not a file of texts".to_string()),
        (Value::Mapping(_), _) => Err(format!("{path}: not a group of texts")),
        (Value::String(english), Value::String(translated)) => {
            if let Some(gap) = gaps(english).find(|gap| !translated.contains(gap)) {
                return Err(format!("{path}: `{gap}` is missing"));
            }
            *english = translated;
            Ok(())
        }
        _ => Err(format!("{path}: not a text")),
    }
}

/// The places of a text that the program fills in, such as `{count}`.
fn gaps(text: &str) -> impl Iterator<Item = &str> {
    (text.match_indices('{'))
        .filter_map(|(start, _)| Some(&text[start..=start + text[start..].find('}')?]))
}
