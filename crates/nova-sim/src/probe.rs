//! What is looked at in a simulation.

/// Something to look at: a voltage or a current.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Probe {
    /// `V(OUT)`, the voltage of a net, or `V(A,B)`, that between two nets.
    Voltage {
        /// The net.
        plus: String,
        /// The net it is measured from, if that is not the ground.
        minus: Option<String>,
    },
    /// `I(R1)`, the current into the first pin of a part, or `I(U1,3)`, that
    /// into a pin of a number. Of a [`Source`](nova_core::Source), the current
    /// that it gives.
    Current {
        /// The reference of the part, or the name of the source.
        of: String,
        /// The number of the pin.
        pin: Option<String>,
    },
}

impl Probe {
    /// Reads what is to be looked at. The name of a net alone stands for its
    /// voltage. `is_known` says whether a net or a part has a name, as names
    /// can have a comma too.
    ///
    /// # Errors
    ///
    /// Returns what is wrong, to show to the user.
    ///
    /// # Examples
    ///
    /// ```
    /// use nova_sim::Probe;
    ///
    /// let plus = "A".to_string();
    /// let minus = Some("B".to_string());
    /// assert_eq!(Probe::read("V(A, B)", |_| false)?, Probe::Voltage { plus, minus });
    /// assert!(Probe::read("P(R1)", |_| false).is_err());
    /// # Ok::<(), String>(())
    /// ```
    pub fn read(text: &str, is_known: impl Fn(&str) -> bool) -> Result<Probe, String> {
        let text = text.trim();
        let whole = |plus: &str| Probe::Voltage {
            plus: plus.to_string(),
            minus: None,
        };
        if is_known(text) {
            return Ok(whole(text));
        }
        let inside = text.split_once('(').and_then(|(kind, rest)| {
            let inside = rest.strip_suffix(')')?.trim();
            (!inside.is_empty()).then_some((kind.trim(), inside))
        });
        let Some((kind, inside)) = inside else {
            return Err(format!(
                "{text:?} is neither a net nor like `V(OUT)` or `I(R1)`"
            ));
        };
        let parts = match is_known(inside) {
            true => None,
            false => inside.rsplit_once(','),
        };
        let first = parts.map_or(inside, |(first, _)| first.trim());
        let second = parts.map(|(_, second)| second.trim().to_string());
        match kind {
            "V" | "v" => Ok(Probe::Voltage {
                plus: first.to_string(),
                minus: second,
            }),
            "I" | "i" => Ok(Probe::Current {
                of: first.to_string(),
                pin: second,
            }),
            _ => Err(format!("{text:?} is neither like `V(OUT)` nor `I(R1)`")),
        }
    }
}
