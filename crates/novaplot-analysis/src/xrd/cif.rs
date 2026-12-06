//! Read a single CIF 1.x data block and calculate a kinematic powder pattern.
//! Coordinates are fractional, lengths are in ångströms, and angles are in degrees.

mod groups;
mod powder;
mod scattering;
mod symmetry;
#[cfg(test)]
mod tests;

pub use powder::{powder_pattern, try_powder_pattern};
use scattering::Factor;
use std::collections::BTreeMap;
use std::f64::consts::PI;
use symmetry::{Operation, Symmetry};

/// A unit cell and its occupied sites expanded by the CIF symmetry operations.
pub struct Structure {
    /// Powder phase name, chemical name or formula, or data block name.
    pub phase: String,
    lengths: [f64; 3],
    angles: [f64; 3],
    sites: Vec<Site>,
}

struct Site {
    factor: &'static Factor,
    positions: Vec<[f64; 3]>,
    occupancy: f64,
    b_iso: f64,
}

/// Recognise a CIF data block after an optional byte order mark, blank lines and comments.
pub fn is_cif(text: &str) -> bool {
    text.trim_start_matches('\u{feff}')
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty() && !l.starts_with('#'))
        .and_then(|l| l.get(..5))
        .is_some_and(|p| p.eq_ignore_ascii_case("data_"))
}

#[derive(Clone, Copy)]
struct Token<'a> {
    value: &'a str,
    quoted: bool,
}

impl Token<'_> {
    fn tag(self) -> bool {
        !self.quoted && self.value.starts_with('_')
    }
    fn block(self) -> bool {
        !self.quoted
            && self
                .value
                .get(..5)
                .is_some_and(|s| s.eq_ignore_ascii_case("data_"))
    }
    fn keyword(self, word: &str) -> bool {
        !self.quoted && self.value.eq_ignore_ascii_case(word)
    }
    fn control(self) -> bool {
        self.tag() || self.block() || self.keyword("loop_") || self.keyword("stop_")
    }
}

/// CIF quoted words end at a matching quote followed by whitespace or end of line.
/// A semicolon in column one delimits a multiline field, including unrelated metadata.
fn tokens(text: &str) -> Result<Vec<Token<'_>>, String> {
    let text = text.trim_start_matches('\u{feff}');
    let mut out = vec![];
    let mut start = None;
    let mut offset = 0;
    for line in text.split_inclusive('\n') {
        if line.starts_with(';') {
            if let Some(from) = start.take() {
                let value: &str = &text[from..offset];
                out.push(Token {
                    value: value.trim_end_matches(['\r', '\n']),
                    quoted: true,
                });
            } else {
                start = Some(offset + 1);
            }
        } else if start.is_none() {
            let mut rest = line.trim();
            while !rest.is_empty() && !rest.starts_with('#') {
                if rest.starts_with(['\'', '"']) {
                    let quote = rest.as_bytes()[0] as char;
                    rest = &rest[1..];
                    let end = rest
                        .match_indices(quote)
                        .map(|(i, _)| i)
                        .find(|i| {
                            rest[i + 1..].is_empty()
                                || rest[i + 1..].starts_with(char::is_whitespace)
                        })
                        .ok_or("unterminated quoted CIF value")?;
                    out.push(Token {
                        value: &rest[..end],
                        quoted: true,
                    });
                    rest = rest[end + 1..].trim_start();
                } else {
                    let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
                    out.push(Token {
                        value: &rest[..end],
                        quoted: false,
                    });
                    rest = rest[end..].trim_start();
                }
            }
        }
        offset += line.len();
    }
    if start.is_some() {
        return Err("unterminated CIF text field".into());
    }
    Ok(out)
}

type Fields<'a> = BTreeMap<String, Vec<&'a str>>;

fn fields(text: &str) -> Result<(&str, Fields<'_>), String> {
    let words = tokens(text)?;
    let mut iter = words.into_iter().peekable();
    let data = iter
        .next()
        .filter(|t| t.block())
        .ok_or("expected a CIF data_ block")?;
    let mut fields = Fields::new();
    while let Some(t) = iter.next() {
        if t.block() {
            return Err("supply one CIF data block per reference pattern".into());
        }
        if t.keyword("loop_") {
            let mut keys = vec![];
            while let Some(tag) = iter.next_if(|t| t.tag()) {
                keys.push(tag.value.to_ascii_lowercase());
            }
            if keys.is_empty() {
                return Err("CIF loop has no column names".into());
            }
            let mut cols = vec![vec![]; keys.len()];
            let mut n = 0;
            while let Some(value) = iter.next_if(|t| !t.control()) {
                cols[n % keys.len()].push(value.value);
                n += 1;
            }
            if n == 0 || n % keys.len() != 0 {
                return Err(format!("incomplete CIF loop at {}", keys[0]));
            }
            for (key, col) in keys.into_iter().zip(cols) {
                if fields.insert(key.clone(), col).is_some() {
                    return Err(format!("duplicate CIF field {key}"));
                }
            }
        } else if t.tag() {
            let value = iter
                .next_if(|t| !t.control())
                .ok_or_else(|| format!("missing CIF value for {}", t.value))?;
            if fields
                .insert(t.value.to_ascii_lowercase(), vec![value.value])
                .is_some()
            {
                return Err(format!("duplicate CIF field {}", t.value));
            }
        } else if !t.keyword("stop_") {
            return Err(format!("unexpected CIF token '{}'", t.value));
        }
    }
    Ok((&data.value[5..], fields))
}

/// Numeric values can carry an uncertainty in parentheses before the exponent.
fn number(s: &str) -> Option<f64> {
    let value = if let Some((a, b)) = s.split_once('/') {
        a.parse::<f64>().ok()? / b.parse::<f64>().ok()?
    } else if let Some((mantissa, suffix)) = s.split_once('(') {
        let (esd, exp) = suffix.split_once(')')?;
        if esd.is_empty()
            || !esd.bytes().all(|b| b.is_ascii_digit())
            || !(exp.is_empty() || exp.starts_with(['e', 'E']))
        {
            return None;
        }
        format!("{mantissa}{exp}").parse().ok()?
    } else {
        s.parse().ok()?
    };
    value.is_finite().then_some(value)
}

fn known(value: &&str) -> bool {
    !matches!(*value, "?" | "." | "")
}

/// Parse the cell, symmetry and fractional sites of a crystal. Explicit operations take
/// precedence over Hall and Hermann–Mauguin symbols, respectively. If symmetry is omitted,
/// coordinates are taken as a complete P1 cell. For an unspecified origin choice, site
/// multiplicities disambiguate the two settings where possible, otherwise choice 1 is
/// used. Unspecified occupancy is one and B is zero.
pub fn read_cif(text: &str) -> Result<Structure, String> {
    // Files from Windows (CRLF), old Mac tools (CR) or edited on several systems (mixed).
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let (block, fields) = fields(&text)?;
    let scalar = |tag: &str| fields.get(tag)?.first().copied().filter(known);
    let cell = |tag: &str| {
        scalar(tag)
            .and_then(number)
            .ok_or_else(|| format!("missing or invalid CIF {tag}"))
    };
    let lengths = [
        cell("_cell_length_a")?,
        cell("_cell_length_b")?,
        cell("_cell_length_c")?,
    ];
    let angles = [
        cell("_cell_angle_alpha")?,
        cell("_cell_angle_beta")?,
        cell("_cell_angle_gamma")?,
    ];
    if lengths.iter().any(|a| *a <= 0.)
        || angles.iter().any(|a| *a <= 0. || *a >= 180.)
        || powder::reciprocal_basis(lengths, angles).is_none()
    {
        return Err("invalid CIF cell lengths or angles".into());
    }
    let phase = [
        "_pd_phase_name",
        "_chemical_name_mineral",
        "_chemical_name_common",
        "_chemical_name_systematic",
        "_chemical_formula_sum",
        "_chemical_formula_structural",
    ]
    .into_iter()
    .find_map(scalar)
    .unwrap_or(block)
    .trim()
    .to_owned();
    let operations = [
        "_space_group_symop_operation_xyz",
        "_symmetry_equiv_pos_as_xyz",
    ]
    .iter()
    .filter_map(|k| fields.get(*k))
    .find(|v| v.iter().any(known));
    let mut second_origin = None;
    let sym = if let Some(ops) = operations {
        Symmetry {
            operations: ops
                .iter()
                .map(|s| Operation::xyz(s))
                .collect::<Result<_, _>>()?,
            generators: false,
        }
    } else if let Some(symbol) =
        scalar("_space_group_name_hall").or_else(|| scalar("_symmetry_space_group_name_hall"))
    {
        symmetry::hall(symbol)?
    } else if let Some(name) = [
        "_space_group_name_h-m_alt",
        "_symmetry_space_group_name_h-m",
        "_space_group_name_h-m_ref",
    ]
    .into_iter()
    .find_map(scalar)
    {
        let setting = scalar("_space_group_it_coordinate_system_code");
        if setting.is_none() && !name.contains(':') {
            second_origin = groups::hall_symbol(name, Some("2"));
        }
        let hall = groups::hall_symbol(name, setting).ok_or_else(|| {
            format!(
                "unsupported space group '{name}'; supply a Hall symbol or CIF symmetry operations"
            )
        })?;
        symmetry::hall(hall)?
    } else {
        if ["_space_group_it_number", "_symmetry_int_tables_number"]
            .into_iter()
            .filter_map(scalar)
            .any(|s| s != "1")
        {
            return Err("supply a space group symbol or CIF symmetry operations".into());
        }
        symmetry::hall("P 1")?
    };

    let xs = fields
        .get("_atom_site_fract_x")
        .ok_or("missing CIF fractional atom sites")?;
    let mut sites = vec![];
    let mut asymmetric_positions = vec![];
    for i in 0..xs.len() {
        let at = |key: &str| fields.get(key)?.get(i).copied().filter(known);
        let num = |key: &str, default: Option<f64>| match at(key) {
            Some(v) => {
                number(v).ok_or_else(|| format!("invalid {key} '{v}' at atom site {}", i + 1))
            }
            None => default.ok_or_else(|| format!("missing {key} at atom site {}", i + 1)),
        };
        let symbol = at("_atom_site_type_symbol")
            .or_else(|| at("_atom_site_label"))
            .ok_or("missing CIF atom type or label")?;
        let element = &symbol[..symbol
            .find(|c: char| !c.is_ascii_alphabetic())
            .unwrap_or(symbol.len())];
        let factor = scattering::lookup(element)
            .ok_or_else(|| format!("unknown CIF atom type '{symbol}'"))?;
        let point = [
            num("_atom_site_fract_x", None)?,
            num("_atom_site_fract_y", None)?,
            num("_atom_site_fract_z", None)?,
        ];
        let b_iso = if at("_atom_site_b_iso_or_equiv").is_some() {
            num("_atom_site_b_iso_or_equiv", None)?
        } else {
            8. * PI * PI * num("_atom_site_u_iso_or_equiv", Some(0.))?
        };
        let occupancy = num("_atom_site_occupancy", Some(1.))?;
        if occupancy < 0. {
            return Err(format!("negative occupancy at CIF atom site {}", i + 1));
        }
        let multiplicity = at("_atom_site_site_symmetry_multiplicity")
            .or_else(|| at("_atom_site_symmetry_multiplicity"))
            .map(|s| {
                s.parse::<usize>()
                    .map_err(|_| format!("invalid CIF site multiplicity '{s}'"))
            })
            .transpose()?;
        asymmetric_positions.push((point, multiplicity));
        sites.push(Site {
            factor,
            positions: Vec::new(),
            occupancy,
            b_iso,
        });
    }
    let mut expand = |sym: &Symmetry| -> Result<(), String> {
        for (i, (site, &(point, multiplicity))) in
            sites.iter_mut().zip(&asymmetric_positions).enumerate()
        {
            let orbit = sym.orbit(point)?;
            if multiplicity.is_some_and(|m| m != orbit.len()) {
                return Err(format!(
                    "CIF symmetry disagrees with the multiplicity of atom site {}; check the setting or supply symmetry operations",
                    i + 1
                ));
            }
            site.positions = orbit;
        }
        Ok(())
    };
    if let Err(e) = expand(&sym) {
        let hall = second_origin.ok_or(e)?;
        expand(&symmetry::hall(hall)?)?;
    }
    Ok(Structure {
        phase,
        lengths,
        angles,
        sites,
    })
}
