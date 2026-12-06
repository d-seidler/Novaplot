//! Fractional-coordinate symmetry. Hall generators follow S. R. Hall,
//! Acta Cryst. A37 (1981), 517–525, doi:10.1107/S0567739481001228.

use super::number;

#[derive(Clone, Copy)]
pub(super) struct Operation {
    rotation: [[i8; 3]; 3],
    offset: [f64; 3],
}

const IDENTITY: [[i8; 3]; 3] = [[1, 0, 0], [0, 1, 0], [0, 0, 1]];

impl Operation {
    fn apply(&self, point: [f64; 3]) -> [f64; 3] {
        std::array::from_fn(|i| (self.offset[i] + dot(self.rotation[i], point)).rem_euclid(1.0))
    }

    pub(super) fn xyz(value: &str) -> Result<Self, String> {
        let invalid = || format!("invalid CIF symmetry operation '{value}'");
        let compact = value.to_ascii_lowercase().replace(char::is_whitespace, "");
        let fields: Vec<_> = compact.split(',').collect();
        if fields.len() != 3 {
            return Err(invalid());
        }
        let mut op = Self {
            rotation: [[0; 3]; 3],
            offset: [0.; 3],
        };
        for (i, field) in fields.into_iter().enumerate() {
            let mut rest = field;
            while !rest.is_empty() {
                let sign = if rest.starts_with('-') { -1 } else { 1 };
                rest = rest.strip_prefix(['-', '+']).unwrap_or(rest);
                let end = rest.find(['-', '+']).unwrap_or(rest.len());
                let term = &rest[..end];
                match term {
                    "x" | "y" | "z" => {
                        let j = usize::from(term.as_bytes()[0] - b'x');
                        if op.rotation[i][j] != 0 {
                            return Err(invalid());
                        }
                        op.rotation[i][j] = sign;
                    }
                    _ => op.offset[i] += f64::from(sign) * number(term).ok_or_else(invalid)?,
                }
                rest = &rest[end..];
            }
        }
        let [a, b, c] = op.rotation;
        let det = a[0] * (b[1] * c[2] - b[2] * c[1])
            + a[1] * (b[2] * c[0] - b[0] * c[2])
            + a[2] * (b[0] * c[1] - b[1] * c[0]);
        if det.abs() != 1 {
            return Err(invalid());
        }
        Ok(op)
    }
}

fn dot(row: [i8; 3], point: [f64; 3]) -> f64 {
    row.into_iter()
        .zip(point)
        .map(|(r, p)| f64::from(r) * p)
        .sum()
}

pub(super) struct Symmetry {
    pub(super) operations: Vec<Operation>,
    pub(super) generators: bool,
}

impl Symmetry {
    pub(super) fn orbit(&self, point: [f64; 3]) -> Result<Vec<[f64; 3]>, String> {
        let mut orbit = vec![point.map(|x| x.rem_euclid(1.0))];
        let mut i = 0;
        while i < orbit.len() {
            for op in &self.operations {
                let p = op.apply(orbit[i]);
                if !orbit.iter().any(|q| {
                    (0..3).all(|j| {
                        let d = p[j] - q[j];
                        (d - d.round()).abs() < 0.00002
                    })
                }) {
                    orbit.push(p);
                    if orbit.len() > 192 {
                        return Err("CIF symmetry gives more than 192 equivalent positions".into());
                    }
                }
            }
            if !self.generators {
                break;
            }
            i += 1;
        }
        Ok(orbit)
    }
}

/// Expand Hall notation into affine generators, including the origin shift in twelfths.
pub(super) fn hall(symbol: &str) -> Result<Symmetry, String> {
    let invalid = || format!("unsupported Hall symbol '{symbol}'; supply CIF symmetry operations");
    let symbol_lower = symbol.trim().to_ascii_lowercase();
    let (main, origin) = if let Some((main, shift)) = symbol_lower.split_once('(') {
        let coords: Vec<f64> = shift
            .strip_suffix(')')
            .ok_or_else(invalid)?
            .split_whitespace()
            .map(|n| n.parse::<i32>().map(|n| f64::from(n) / 12.))
            .collect::<Result<_, _>>()
            .map_err(|_| invalid())?;
        (main, <[f64; 3]>::try_from(coords).map_err(|_| invalid())?)
    } else {
        (symbol_lower.as_str(), [0.; 3])
    };
    let mut fields = main.split_whitespace();
    let lattice = fields.next().ok_or_else(invalid)?;
    let mut operations = Vec::new();
    let translations: &[[f64; 3]] = match lattice.trim_start_matches('-') {
        "p" => &[],
        "a" => &[[0., 0.5, 0.5]],
        "b" => &[[0.5, 0., 0.5]],
        "c" => &[[0.5, 0.5, 0.]],
        "i" => &[[0.5, 0.5, 0.5]],
        "f" => &[[0., 0.5, 0.5], [0.5, 0., 0.5]],
        "r" => &[[2. / 3., 1. / 3., 1. / 3.]],
        _ => return Err(invalid()),
    };
    for &offset in translations {
        operations.push(Operation {
            rotation: IDENTITY,
            offset,
        });
    }
    if lattice.starts_with('-') {
        operations.push(Operation {
            rotation: IDENTITY.map(|r| r.map(|n| -n)),
            offset: origin.map(|x| 2. * x),
        });
    }
    let mut first_order = 0;
    for (i, field) in fields.enumerate() {
        let mut chars = field.trim_start_matches('-').chars();
        let order = chars
            .next()
            .and_then(|c| c.to_digit(10))
            .ok_or_else(invalid)?;
        let mut axis = match (i, order, first_order) {
            (0, _, _) => 'z',
            (1, 2, 3 | 6) => '\'',
            (1, 2, _) => 'x',
            (2, 3, _) => '*',
            _ => 'z',
        };
        let mut offset = [0.; 3];
        let mut screw = 0;
        for c in chars {
            match c {
                'x' | 'y' | 'z' | '*' | '\'' | '"' => axis = c,
                '1'..='5' => screw = c.to_digit(10).unwrap(),
                'a' => offset[0] += 0.5,
                'b' => offset[1] += 0.5,
                'c' => offset[2] += 0.5,
                'u' => offset[0] += 0.25,
                'v' => offset[1] += 0.25,
                'w' => offset[2] += 0.25,
                'n' | 'd' => offset = offset.map(|x| x + if c == 'n' { 0.5 } else { 0.25 }),
                _ => return Err(invalid()),
            }
        }
        let mut rotation = match (order, axis) {
            (1, _) => IDENTITY,
            (2, 'x') => [[1, 0, 0], [0, -1, 0], [0, 0, -1]],
            (2, 'y') => [[-1, 0, 0], [0, 1, 0], [0, 0, -1]],
            (2, 'z') => [[-1, 0, 0], [0, -1, 0], [0, 0, 1]],
            (2, '\'') => [[0, -1, 0], [-1, 0, 0], [0, 0, -1]],
            (2, '"') => [[0, 1, 0], [1, 0, 0], [0, 0, -1]],
            (3, '*') => [[0, 0, 1], [1, 0, 0], [0, 1, 0]],
            (3, 'z') => [[0, -1, 0], [1, -1, 0], [0, 0, 1]],
            (4, 'z') => [[0, -1, 0], [1, 0, 0], [0, 0, 1]],
            (6, 'z') => [[1, -1, 0], [1, 0, 0], [0, 0, 1]],
            _ => return Err(invalid()),
        };
        if screw != 0 {
            let j = "xyz".find(axis).ok_or_else(invalid)?;
            if screw >= order {
                return Err(invalid());
            }
            offset[j] += f64::from(screw) / f64::from(order);
        }
        if field.starts_with('-') {
            rotation = rotation.map(|r| r.map(|n| -n));
        }
        for j in 0..3 {
            offset[j] += origin[j] - dot(rotation[j], origin);
        }
        operations.push(Operation { rotation, offset });
        if i == 0 {
            first_order = order;
        }
    }
    Ok(Symmetry {
        operations,
        generators: true,
    })
}
