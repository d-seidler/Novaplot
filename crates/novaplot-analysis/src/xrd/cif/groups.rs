//! Short Hermann–Mauguin names and Hall generators in International Tables for
//! Crystallography, vol. A, standard settings. Explicit CIF operations take precedence.

pub(super) fn hall_symbol(hm: &str, setting: Option<&str>) -> Option<&'static str> {
    let hm = hm
        .to_ascii_lowercase()
        .replace([' ', '_'], "")
        .replace('−', "-");
    let (name, choice) = hm.split_once(':').unwrap_or((&hm, setting.unwrap_or("")));
    let name = match name {
        "p121" => "p2",
        "p1211" => "p21",
        "c121" => "c2",
        "p1m1" => "pm",
        "p1c1" => "pc",
        "c1m1" => "cm",
        "c1c1" => "cc",
        "p12/m1" => "p2/m",
        "p121/m1" => "p21/m",
        "c12/m1" => "c2/m",
        "p12/c1" => "p2/c",
        "p121/c1" => "p21/c",
        "c12/c1" => "c2/c",
        "abm2" => "aem2",
        "aba2" => "aea2",
        "cmca" => "cmce",
        "cmma" => "cmme",
        "ccca" => "ccce",
        "fm3m" => "fm-3m",
        "fd3m" => "fd-3m",
        "pm3m" => "pm-3m",
        "im3m" => "im-3m",
        s => s,
    };
    if choice.eq_ignore_ascii_case("r") {
        return Some(match name {
            "r3" => "P 3*",
            "r-3" => "-P 3*",
            "r32" => "P 3* 2",
            "r3m" => "P 3* -2",
            "r3c" => "P 3* -2n",
            "r-3m" => "-P 3* 2",
            "r-3c" => "-P 3* 2n",
            _ => return None,
        });
    }
    if matches!(choice, "2" | "2abc") {
        return Some(match name {
            "fd-3m" => "-F 4vw 2vw 3",
            "fd-3c" => "-F 4ud 2vw 3",
            "fd-3" => "-F 2uv 2vw 3",
            "pn-3" => "-P 2ab 2bc 3",
            "pn-3n" => "-P 4a 2bc 3",
            "pn-3m" => "-P 4bc 2bc 3",
            "pnnn" => "-P 2ab 2bc",
            "pban" => "-P 2ab 2b",
            "pmmn" => "-P 2ab 2a",
            "fddd" => "-F 2uv 2vw",
            "p4/n" => "-P 4a",
            "p42/n" => "-P 4bc",
            "i41/a" => "-I 4ad",
            "p4/nbm" => "-P 4a 2b",
            "p4/nnc" => "-P 4a 2bc",
            "p4/nmm" => "-P 4a 2a",
            "p4/ncc" => "-P 4a 2ac",
            "p42/nbc" => "-P 4ac 2b",
            "p42/nnm" => "-P 4bc 2bc",
            "p42/nmc" => "-P 4ac 2a",
            "p42/ncm" => "-P 4ac 2ac",
            "i41/amd" => "-I 4bd 2",
            "i41/acd" => "-I 4bd 2c",
            _ => return None,
        });
    }
    if !matches!(choice, "" | "1" | "abc" | "1abc" | "h" | "H" | "b" | "b1") {
        return None;
    }
    GROUPS
        .lines()
        .filter_map(|line| line.split_once(' '))
        .find(|(n, _)| *n == name)
        .map(|(_, hall)| hall)
}

const GROUPS: &str = r#"p1 P 1
p-1 -P 1
p2 P 2y
p21 P 2yb
c2 C 2y
pm P -2y
pc P -2yc
cm C -2y
cc C -2yc
p2/m -P 2y
p21/m -P 2yb
c2/m -C 2y
p2/c -P 2yc
p21/c -P 2ybc
c2/c -C 2yc
p21/n -P 2yn
p121/n1 -P 2yn
p222 P 2 2
p2221 P 2c 2
p21212 P 2 2ab
p212121 P 2ac 2ab
c2221 C 2c 2
c222 C 2 2
f222 F 2 2
i222 I 2 2
i212121 I 2b 2c
pmm2 P 2 -2
pmc21 P 2c -2
pcc2 P 2 -2c
pma2 P 2 -2a
pca21 P 2c -2ac
pnc2 P 2 -2bc
pmn21 P 2ac -2
pba2 P 2 -2ab
pna21 P 2c -2n
pnn2 P 2 -2n
cmm2 C 2 -2
cmc21 C 2c -2
ccc2 C 2 -2c
amm2 A 2 -2
aem2 A 2 -2b
ama2 A 2 -2a
aea2 A 2 -2ab
fmm2 F 2 -2
fdd2 F 2 -2d
imm2 I 2 -2
iba2 I 2 -2c
ima2 I 2 -2a
pmmm -P 2 2
pnnn P 2 2 -1n
pccm -P 2 2c
pban P 2 2 -1ab
pmma -P 2a 2a
pnna -P 2a 2bc
pmna -P 2ac 2
pcca -P 2a 2ac
pbam -P 2 2ab
pccn -P 2ab 2ac
pbcm -P 2c 2b
pnnm -P 2 2n
pmmn P 2 2ab -1ab
pbcn -P 2n 2ab
pbca -P 2ac 2ab
pnma -P 2ac 2n
cmcm -C 2c 2
cmce -C 2ac 2
cmmm -C 2 2
cccm -C 2 2c
cmme -C 2a 2
ccce C 2 2 -1ac
fmmm -F 2 2
fddd F 2 2 -1d
immm -I 2 2
ibam -I 2 2c
ibca -I 2b 2c
imma -I 2b 2
p4 P 4
p41 P 4w
p42 P 4c
p43 P 4cw
i4 I 4
i41 I 4bw
p-4 P -4
i-4 I -4
p4/m -P 4
p42/m -P 4c
p4/n P 4ab -1ab
p42/n P 4n -1n
i4/m -I 4
i41/a I 4bw -1bw
p422 P 4 2
p4212 P 4ab 2ab
p4122 P 4w 2c
p41212 P 4abw 2nw
p4222 P 4c 2
p42212 P 4n 2n
p4322 P 4cw 2c
p43212 P 4nw 2abw
i422 I 4 2
i4122 I 4bw 2bw
p4mm P 4 -2
p4bm P 4 -2ab
p42cm P 4c -2c
p42nm P 4n -2n
p4cc P 4 -2c
p4nc P 4 -2n
p42mc P 4c -2
p42bc P 4c -2ab
i4mm I 4 -2
i4cm I 4 -2c
i41md I 4bw -2
i41cd I 4bw -2c
p-42m P -4 2
p-42c P -4 2c
p-421m P -4 2ab
p-421c P -4 2n
p-4m2 P -4 -2
p-4c2 P -4 -2c
p-4b2 P -4 -2ab
p-4n2 P -4 -2n
i-4m2 I -4 -2
i-4c2 I -4 -2c
i-42m I -4 2
i-42d I -4 2bw
p4/mmm -P 4 2
p4/mcc -P 4 2c
p4/nbm P 4 2 -1ab
p4/nnc P 4 2 -1n
p4/mbm -P 4 2ab
p4/mnc -P 4 2n
p4/nmm P 4ab 2ab -1ab
p4/ncc P 4ab 2n -1ab
p42/mmc -P 4c 2
p42/mcm -P 4c 2c
p42/nbc P 4n 2c -1n
p42/nnm P 4n 2 -1n
p42/mbc -P 4c 2ab
p42/mnm -P 4n 2n
p42/nmc P 4n 2n -1n
p42/ncm P 4n 2ab -1n
i4/mmm -I 4 2
i4/mcm -I 4 2c
i41/amd I 4bw 2bw -1bw
i41/acd I 4bw 2aw -1bw
p3 P 3
p31 P 31
p32 P 32
r3 R 3
p-3 -P 3
r-3 -R 3
p312 P 3 2
p321 P 3 2"
p3112 P 31 2 (0 0 4)
p3121 P 31 2"
p3212 P 32 2 (0 0 2)
p3221 P 32 2"
r32 R 3 2"
p3m1 P 3 -2"
p31m P 3 -2
p3c1 P 3 -2"c
p31c P 3 -2c
r3m R 3 -2"
r3c R 3 -2"c
p-31m -P 3 2
p-31c -P 3 2c
p-3m1 -P 3 2"
p-3c1 -P 3 2"c
r-3m -R 3 2"
r-3c -R 3 2"c
p6 P 6
p61 P 61
p65 P 65
p62 P 62
p64 P 64
p63 P 6c
p-6 P -6
p6/m -P 6
p63/m -P 6c
p622 P 6 2
p6122 P 61 2 (0 0 5)
p6522 P 65 2 (0 0 1)
p6222 P 62 2 (0 0 4)
p6422 P 64 2 (0 0 2)
p6322 P 6c 2c
p6mm P 6 -2
p6cc P 6 -2c
p63cm P 6c -2
p63mc P 6c -2c
p-6m2 P -6 2
p-6c2 P -6c 2
p-62m P -6 -2
p-62c P -6c -2c
p6/mmm -P 6 2
p6/mcc -P 6 2c
p63/mcm -P 6c 2
p63/mmc -P 6c 2c
p23 P 2 2 3
f23 F 2 2 3
i23 I 2 2 3
p213 P 2ac 2ab 3
i213 I 2b 2c 3
pm-3 -P 2 2 3
pn-3 P 2 2 3 -1n
fm-3 -F 2 2 3
fd-3 F 2 2 3 -1d
im-3 -I 2 2 3
pa-3 -P 2ac 2ab 3
ia-3 -I 2b 2c 3
p432 P 4 2 3
p4232 P 4n 2 3
f432 F 4 2 3
f4132 F 4d 2 3
i432 I 4 2 3
p4332 P 4acd 2ab 3
p4132 P 4bd 2ab 3
i4132 I 4bd 2c 3
p-43m P -4 2 3
f-43m F -4 2 3
i-43m I -4 2 3
p-43n P -4n 2 3
f-43c F -4a 2 3
i-43d I -4bd 2c 3
pm-3m -P 4 2 3
pn-3n P 4 2 3 -1n
pm-3n -P 4n 2 3
pn-3m P 4n 2 3 -1n
fm-3m -F 4 2 3
fm-3c -F 4a 2 3
fd-3m F 4d 2 3 -1d
fd-3c F 4d 2 3 -1ad
im-3m -I 4 2 3
ia-3d -I 4bd 2c 3"#;

#[test]
fn standard_group_general_position_multiplicities() {
    // International Tables A: site symmetry 1 gives the point group order
    // times the number of centring translations of the conventional cell.
    let standard: Vec<_> = GROUPS
        .lines()
        .filter(|l| !l.starts_with("p21/n ") && !l.starts_with("p121/n1 "))
        .collect();
    assert_eq!(standard.len(), 230);
    for (i, line) in standard.iter().enumerate() {
        let (hm, _) = line.split_once(' ').unwrap();
        let point_order = match i + 1 {
            1 => 1,
            2..=9 => 2,
            10..=46 => 4,
            47..=74 => 8,
            75..=82 => 4,
            83..=122 => 8,
            123..=142 => 16,
            143..=146 => 3,
            147..=161 => 6,
            162..=167 => 12,
            168..=174 => 6,
            175..=190 => 12,
            191..=194 => 24,
            195..=199 => 12,
            200..=220 => 24,
            221..=230 => 48,
            _ => unreachable!(),
        };
        let centring = match hm.as_bytes()[0] {
            b'p' => 1,
            b'f' => 4,
            b'r' => 3,
            _ => 2,
        };
        let hall = hall_symbol(hm, None).unwrap();
        let sym = super::symmetry::hall(hall).unwrap();
        let orbit = sym.orbit([0.1234, 0.2973, 0.3721]).unwrap();
        assert_eq!(orbit.len(), point_order * centring, "{hm} ({hall})");
    }
}
