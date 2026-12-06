use super::*;
use crate::xrd::{Anode, ReferenceLine, two_theta};

const ALN: &str = include_str!("../../../tests/data/xrd/aln.cif");

fn cubic(symbol: &str, a: f64, sites: &str) -> String {
    format!(
        "data_cubic\n_cell_length_a {a}\n_cell_length_b {a}\n_cell_length_c {a}\n_cell_angle_alpha 90\n_cell_angle_beta 90\n_cell_angle_gamma 90\n{symbol}\nloop_\n_atom_site_label\n_atom_site_fract_x\n_atom_site_fract_y\n_atom_site_fract_z\n_atom_site_B_iso_or_equiv\n{sites}"
    )
}

type ReferencePeak = ((i32, i32, i32), f64, f64, f64);

fn compare(lines: &[ReferenceLine], reference: &[ReferencePeak]) {
    assert_eq!(lines.len(), reference.len(), "{lines:?}");
    for (p, &(hkl, angle, intensity, tolerance)) in lines.iter().zip(reference) {
        assert_eq!(p.hkl, Some(hkl));
        assert!(
            (two_theta(p.d, Anode::Cu.lines().ka1).unwrap() - angle).abs() < 0.035,
            "{p:?}"
        );
        assert!((p.intensity - intensity).abs() <= tolerance, "{p:?}");
    }
}

#[test]
fn silicon_diamond_powder_pattern() {
    // ICDD PDF 27-1402 (Si), Cu Kα1. The card gives peak heights (100, 55, 30);
    // integrated kinematic intensities include the whole peak and differ at higher angles.
    let si = cubic(
        "_symmetry_space_group_name_H-M 'F d -3 m'",
        5.431,
        "Si1 0 0 0 0.46",
    );
    let s = read_cif(&si).unwrap();
    assert_eq!(s.sites[0].positions.len(), 8);
    let lines = powder_pattern(&s, Anode::Cu.lines().ka1, (10., 60.));
    compare(
        &lines,
        &[
            ((1, 1, 1), 28.443, 100., 0.),
            ((2, 2, 0), 47.303, 55., 10.),
            ((3, 1, 1), 56.123, 30., 8.),
        ],
    );
    // Independent cubic calculation: multiplicities 8, 12, 24 and basis |F/f|²
    // 32, 64, 32 respectively; B = 0.46 Å².
    assert!((lines[1].intensity - 64.54).abs() < 0.02);
    assert!((lines[2].intensity - 37.53).abs() < 0.02);
    let shifted = cubic(
        "_space_group_name_Hall '-F 4vw 2vw 3'",
        5.431,
        "Si1 1/8 1/8 1/8 0.46",
    );
    let other = powder_pattern(
        &read_cif(&shifted).unwrap(),
        Anode::Cu.lines().ka1,
        (10., 60.),
    );
    for (p, q) in lines.iter().zip(&other) {
        assert!((p.intensity - q.intensity).abs() < 1e-8);
    }
    assert_eq!(lines.len(), other.len());
    // Origin choice need not be written explicitly when site multiplicity fixes it.
    let inferred = si
        .replace(
            "_atom_site_B_iso_or_equiv",
            "_atom_site_B_iso_or_equiv\n_atom_site_symmetry_multiplicity",
        )
        .replace("Si1 0 0 0 0.46", "Si1 1/8 1/8 1/8 0.46 8");
    let inferred = powder_pattern(
        &read_cif(&inferred).unwrap(),
        Anode::Cu.lines().ka1,
        (10., 60.),
    );
    assert_eq!(other, inferred);
}

#[test]
fn sodium_chloride_powder_pattern() {
    // Halite, ICDD PDF 05-0628. Face centring removes mixed-parity hkl, while
    // the Na/Cl contrast produces the weak (111) below the strong (200).
    let nacl = cubic(
        "_symmetry_space_group_name_Hall '-F 4 2 3'",
        5.6402,
        "Na1 0 0 0 1.5\nCl1 0.5 0.5 0.5 1.5",
    );
    let s = read_cif(&nacl).unwrap();
    let lines = powder_pattern(&s, Anode::Cu.lines().ka1, (15., 50.));
    compare(
        &lines,
        &[
            ((1, 1, 1), 27.37, 13., 5.),
            ((2, 0, 0), 31.70, 100., 0.),
            ((2, 2, 0), 45.45, 55., 5.),
        ],
    );
}

#[test]
fn wurtzite_aln_powder_pattern() {
    // Hexagonal AlN, ICDD PDF 25-1133, Cu Kα: (100), (002), (101)
    // near 33.2°, 36.0°, 37.9°. Random powder, without preferred orientation.
    let s = read_cif(ALN).unwrap();
    assert_eq!(s.phase, "Wurtzite AlN");
    assert_eq!(s.sites[0].positions.len(), 2);
    compare(
        &powder_pattern(&s, Anode::Cu.lines().ka1, (10., 40.)),
        &[
            ((1, 0, 0), 33.21, 100., 0.),
            ((0, 0, 2), 36.05, 60., 3.),
            ((1, 0, 1), 37.93, 95., 3.),
        ],
    );
}

#[test]
fn explicit_operations_and_displacement_conventions() {
    // The edits below match "\n" line ends; a Windows checkout has "\r\n".
    let aln = ALN.replace("\r\n", "\n");
    let explicit = aln.replace("_space_group_name_H-M_alt 'P 63 m c'",
        "_publ_section_title\n;\nunused loop_ and # comments\n;\nloop_\n_space_group_symop_id\n_space_group_symop_operation_xyz\n1 'x, y, z'\n2 '-x, -y, 1/2+z'");
    let model = |source: &str| powder_pattern(&read_cif(source).unwrap(), 1.54, (10., 80.));
    let with_b = explicit
        .replace(
            "_atom_site_fract_z",
            "_atom_site_fract_z\n_atom_site_B_iso_or_equiv\n_atom_site_occupancy",
        )
        .replace("2/3 0\n", "2/3 0 0.8 1\n")
        .replace("0.382", "0.382 0.8 0.75");
    let with_u = with_b
        .replace("B_iso", "U_iso")
        .replace(" 0.8 ", &format!(" {} ", 0.8 / (8. * PI * PI)));
    let (b, u) = (model(&with_b), model(&with_u));
    let named = model(ALN);
    assert!(named.iter().any(|line| line.hkl == Some((1, 1, 0))));
    let listed = model(&explicit);
    assert_eq!(named.len(), listed.len());
    assert_eq!(b.len(), u.len());
    assert!((named[1].intensity - b[1].intensity).abs() > 1.);
    for (p, q) in named.iter().zip(&listed).chain(b.iter().zip(&u)) {
        assert_eq!(p.hkl, q.hkl);
        assert!((p.intensity - q.intensity).abs() < 1e-8);
    }
    assert!(read_cif(&ALN.replace("3.112(1)", "?")).is_err());
    assert!(read_cif(&explicit.replace("-y, 1/2+z", "-x, 1/2+z")).is_err());
}

#[test]
fn triclinic_metric_and_friedel_pair() {
    // International Tables A, reciprocal metric: d100 = V/(bc sin α).
    let input = "data_oblique\n_cell_length_a 3\n_cell_length_b 4\n_cell_length_c 5\n_cell_angle_alpha 70\n_cell_angle_beta 80\n_cell_angle_gamma 75\n_atom_site_type_symbol U\n_atom_site_fract_x .12\n_atom_site_fract_y .3\n_atom_site_fract_z 0";
    let s = read_cif(input).unwrap();
    let lines = powder_pattern(&s, 1.54, (5., 90.));
    let p = lines.iter().find(|p| p.hkl == Some((1, 0, 0))).unwrap();
    let [a, b, g] = [70_f64, 80., 75.].map(|v| v.to_radians().cos());
    let d = 3. * ((1. + 2. * a * b * g - a * a - b * b - g * g) / (1. - a * a)).sqrt();
    assert!((p.d - d).abs() < 1e-12);
    assert!(try_powder_pattern(&s, 1e-12, (0., 90.)).is_err());
}

#[test]
fn line_endings_of_any_system_read_alike() {
    let lf = ALN.replace("\r\n", "\n");
    let reference = read_cif(&lf).unwrap();
    let crlf = lf.replace('\n', "\r\n");
    let cr = lf.replace('\n', "\r");
    // Mixed: Windows line ends with lines added on another system.
    let mixed = crlf.replacen("\r\n", "\n", 5);
    for (name, text) in [("CRLF", crlf), ("CR", cr), ("mixed", mixed)] {
        let s = read_cif(&text).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(s.phase, reference.phase, "{name}");
        assert_eq!(s.sites.len(), reference.sites.len(), "{name}");
    }
}
