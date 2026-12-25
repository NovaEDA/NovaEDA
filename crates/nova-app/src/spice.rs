//! What a part is in a simulation, as it is typed beside its other values.

use nova_core::{Plain, Role, Spice};

use crate::language::Texts;
use crate::panels::{Reader, Rows};

/// What a part can be, in the order it is listed. One with a model is the
/// first of these, with the name of its model below.
const ROLES: [Role; 7] = [
    Role::Automatic,
    Role::Nothing,
    Role::Plain(Plain::Resistor),
    Role::Plain(Plain::Capacitor),
    Role::Plain(Plain::Inductor),
    Role::Plain(Plain::Voltage),
    Role::Plain(Plain::Current),
];

/// Adds the values of a part. What it does not say, `inherited` says, which is
/// shown as a hint.
pub(crate) fn add_rows(rows: &mut Rows, spice: &Spice, inherited: &Spice, texts: &Texts) {
    fn model(spice: &Spice) -> &str {
        match &spice.role {
            Role::Model(name) => name,
            _ => "",
        }
    }
    let words = &texts.spice;
    let role = match &spice.role {
        Role::Model(_) => &Role::Automatic,
        role => role,
    };
    rows.choice(&words.role, role, &ROLES, |role| match role {
        Role::Automatic | Role::Model(_) => &words.automatic,
        Role::Nothing => &words.nothing,
        Role::Plain(Plain::Resistor) => &words.resistor,
        Role::Plain(Plain::Capacitor) => &words.capacitor,
        Role::Plain(Plain::Inductor) => &words.inductor,
        Role::Plain(Plain::Voltage) => &words.voltage,
        Role::Plain(Plain::Current) => &words.current,
    });
    rows.hinted(&words.model, model(spice), model(inherited));
    let value = |spice: &Spice| spice.value.clone().unwrap_or_default();
    rows.hinted(&words.value, value(spice), &value(inherited));
    let pins = match inherited.pins.join(" ") {
        pins if pins.is_empty() => words.by_name.clone(),
        pins => pins,
    };
    rows.hinted(&words.pins, spice.pins.join(" "), &pins);
}

/// Reads them again.
pub(crate) fn read(form: &mut Reader) -> Spice {
    let role = form.choice(&ROLES);
    let model = form.given();
    Spice {
        role: match (role, model) {
            (Role::Automatic, Some(name)) => Role::Model(name),
            // Another choice needs no model.
            (role, _) => role,
        },
        value: form.given(),
        pins: form.text().split_whitespace().map(String::from).collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read_back(spice: &Spice) -> Spice {
        let texts = Texts::default();
        let mut rows = Rows::default();
        add_rows(&mut rows, spice, &Spice::default(), &texts);
        read(&mut rows.read(&texts))
    }

    #[test]
    fn what_a_part_is_is_read_as_it_is_shown() {
        let mut roles = ROLES.to_vec();
        roles.push(Role::Model("1N4148".to_string()));
        for role in roles {
            let spice = Spice {
                role,
                value: Some("W=2u L=180n".to_string()),
                pins: vec!["2".to_string(), "1".to_string()],
            };
            assert_eq!(read_back(&spice), spice);
        }
        assert_eq!(read_back(&Spice::default()), Spice::default());
    }
}
