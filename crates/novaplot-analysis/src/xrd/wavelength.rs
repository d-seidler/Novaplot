//! Characteristic X-ray wavelengths of the common anodes and reading them from metadata.
//!
//! Wavelengths are in Å. Sources: International Tables for Crystallography Vol. C
//! (Table 4.2.2.1) and Hölzer et al., Phys. Rev. A 56, 4554 (1997); the values are the
//! defaults of common diffractometer software and agree with these tables to better than
//! 5·10⁻⁵ Å (the tables differ among each other by a similar amount). The Kα2/Kα1 intensity ratio is taken as 0.5 for all anodes (the value used for
//! Kα2 stripping; measured ratios are 0.50–0.53).

/// An X-ray tube anode material.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Anode {
    /// Copper.
    Cu,
    /// Cobalt.
    Co,
    /// Molybdenum.
    Mo,
    /// Chromium.
    Cr,
    /// Iron.
    Fe,
    /// Silver.
    Ag,
}

/// The characteristic emission lines of an anode.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Wavelengths {
    /// Kα1 wavelength (Å).
    pub ka1: f64,
    /// Kα2 wavelength (Å).
    pub ka2: f64,
    /// Kβ (Kβ1) wavelength (Å); NaN if unknown.
    pub kb: f64,
    /// Intensity ratio I(Kα2) / I(Kα1); 0 if there is no Kα2 (monochromatic radiation).
    pub ka2_ratio: f64,
}

impl Anode {
    /// All anodes, in the order of the enum.
    pub const ALL: [Anode; 6] = [
        Anode::Cu,
        Anode::Co,
        Anode::Mo,
        Anode::Cr,
        Anode::Fe,
        Anode::Ag,
    ];

    /// The element symbol, e.g. `"Cu"`.
    pub fn symbol(self) -> &'static str {
        match self {
            Anode::Cu => "Cu",
            Anode::Co => "Co",
            Anode::Mo => "Mo",
            Anode::Cr => "Cr",
            Anode::Fe => "Fe",
            Anode::Ag => "Ag",
        }
    }

    /// The anode's Kα1, Kα2 and Kβ wavelengths (see the module documentation for sources).
    pub fn lines(self) -> Wavelengths {
        let (ka1, ka2, kb) = match self {
            Anode::Cu => (1.540593, 1.544414, 1.392250),
            Anode::Co => (1.788965, 1.792850, 1.620790),
            Anode::Mo => (0.709317, 0.713607, 0.632303),
            Anode::Cr => (2.289760, 2.293663, 2.084920),
            Anode::Fe => (1.936042, 1.939980, 1.756610),
            Anode::Ag => (0.559421, 0.563813, 0.497082),
        };
        Wavelengths {
            ka1,
            ka2,
            kb,
            ka2_ratio: 0.5,
        }
    }

    /// The anode whose Kα1 lies within 0.005 Å of `ka1`, if any.
    pub fn from_ka1(ka1: f64) -> Option<Anode> {
        Anode::ALL
            .into_iter()
            .find(|a| (a.lines().ka1 - ka1).abs() < 0.005)
    }
}

impl Wavelengths {
    /// Intensity-weighted mean Kα wavelength `(ka1 + r·ka2) / (1 + r)` with
    /// `r = ka2_ratio` (with r = 0.5 the usual 2:1 weighting, Cu: 1.541867 Å).
    pub fn ka_mean(&self) -> f64 {
        (self.ka1 + self.ka2_ratio * self.ka2) / (1.0 + self.ka2_ratio)
    }
}

/// A length in Å from a metadata value such as `"1.5406"`, `"1.5406 Å"` or `"0.15406 nm"`;
/// `unit` is unit text from the key (e.g. `"Angstrom"`), used if the value has none.
fn parse_length(value: &str, unit: &str) -> Option<f64> {
    let value = value.trim();
    let end = value
        .find(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | '-' | '+' | 'e' | 'E')))
        .unwrap_or(value.len());
    let x: f64 = value[..end].trim().parse().ok()?;
    let rest = value[end..].trim();
    let unit = if rest.is_empty() { unit } else { rest }.to_lowercase();
    let scale = if unit.starts_with("nm") || unit.starts_with("nanomet") {
        10.0
    } else if unit.starts_with("pm") {
        0.01
    } else {
        1.0
    };
    let x = x * scale;
    (x > 0.0 && x.is_finite()).then_some(x)
}

/// Reads the wavelengths from file metadata, as written by the importers:
///
/// - XRDML: `wavelength kAlpha1 (Angstrom)`, `wavelength kAlpha2 (Angstrom)`,
///   `wavelength kBeta (Angstrom)` and `wavelength ratioKAlpha2KAlpha1` (the unit in
///   parentheses is the file's `unit` attribute and may be missing);
/// - RAS (Rigaku): `wavelength alpha1`, `wavelength alpha2`, `wavelength beta`, and
///   optionally `wavelength ratio`.
///
/// Keys are compared case-insensitively. Values are in Å unless the key or the value names
/// `nm` or `pm`. Kα1 is required; missing lines are taken from the anode whose Kα1 matches
/// (see [`Anode::from_ka1`]). Without a matching anode a missing Kα2 is set to Kα1 with
/// ratio 0 (nothing to strip), a missing Kβ to NaN and a missing ratio to 0.5.
pub fn wavelength_from_metadata(meta: &[(String, String)]) -> Option<Wavelengths> {
    let (mut ka1, mut ka2, mut kb, mut ratio) = (None, None, None, None);
    for (key, value) in meta {
        let key = key.trim().to_lowercase();
        let (name, unit) = match key.find('(') {
            Some(p) => (key[..p].trim(), key[p + 1..].trim_end_matches(')').trim()),
            None => (key.as_str(), ""),
        };
        let Some(line) = name.strip_prefix("wavelength ") else {
            continue;
        };
        match line.trim() {
            "kalpha1" | "alpha1" | "ka1" => ka1 = parse_length(value, unit),
            "kalpha2" | "alpha2" | "ka2" => ka2 = parse_length(value, unit),
            "kbeta" | "beta" | "kb" => kb = parse_length(value, unit),
            "ratiokalpha2kalpha1" | "ratio" | "alpha2/alpha1" => {
                ratio = value
                    .trim()
                    .parse::<f64>()
                    .ok()
                    .filter(|r| (0.0..=1.0).contains(r));
            }
            _ => {}
        }
    }
    let ka1 = ka1?;
    let table = Anode::from_ka1(ka1).map(Anode::lines);
    let (ka2, default_ratio) = match (ka2, table) {
        (Some(k), _) => (k, 0.5),
        (None, Some(t)) => (t.ka2, t.ka2_ratio),
        (None, None) => (ka1, 0.0),
    };
    Some(Wavelengths {
        ka1,
        ka2,
        kb: kb.or(table.map(|t| t.kb)).unwrap_or(f64::NAN),
        ka2_ratio: ratio.unwrap_or(default_ratio),
    })
}
