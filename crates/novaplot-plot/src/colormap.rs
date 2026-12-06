//! Colour maps for colour-mapped plots and colour bars.
//!
//! The perceptually uniform maps viridis, magma, inferno and plasma use the 256-entry lookup
//! tables of matplotlib (`matplotlib/_cm_listed.py`, as published in d3-scale-chromatic),
//! linearly interpolated between entries. Cividis and turbo use the polynomial fits of
//! d3-scale-chromatic (cividis within a few 8-bit units of the published table; turbo is a
//! smoother approximation of Google's map, darker at the ends), coolwarm the 33-point
//! table of Kenneth Moreland ("Diverging Color Maps for Scientific Visualization", 2009).

use novaplot_core::{Color, choice_enum};
use serde::{Deserialize, Serialize};

/// A colour map: a function from [0, 1] to a colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ColorMap {
    /// Viridis (blue–green–yellow, perceptually uniform, matplotlib's default).
    #[default]
    Viridis,
    /// Plasma (blue–magenta–yellow).
    Plasma,
    /// Inferno (black–red–yellow).
    Inferno,
    /// Magma (black–purple–cream).
    Magma,
    /// Cividis (blue–yellow, readable with colour-vision deficiency).
    Cividis,
    /// Black to white.
    Grey,
    /// Diverging blue–grey–red (Moreland).
    Coolwarm,
    /// Turbo (rainbow-like, improved jet).
    Turbo,
}

choice_enum!(ColorMap {
    Viridis => ("viridis", "Viridis"),
    Plasma => ("plasma", "Plasma"),
    Inferno => ("inferno", "Inferno"),
    Magma => ("magma", "Magma"),
    Cividis => ("cividis", "Cividis"),
    Grey => ("grey", "Grey"),
    Coolwarm => ("coolwarm", "Cool–warm (diverging)"),
    Turbo => ("turbo", "Turbo"),
});

impl ColorMap {
    /// The colour at `t` in [0, 1] (clamped; NaN gives the start colour).
    pub fn sample(self, t: f64) -> Color {
        let t = if t.is_nan() { 0.0 } else { t.clamp(0.0, 1.0) };
        match self {
            ColorMap::Viridis => lut(VIRIDIS, t),
            ColorMap::Plasma => lut(PLASMA, t),
            ColorMap::Inferno => lut(INFERNO, t),
            ColorMap::Magma => lut(MAGMA, t),
            ColorMap::Cividis => poly(&CIVIDIS, t),
            ColorMap::Turbo => poly(&TURBO, t),
            ColorMap::Grey => {
                let v = channel(255.0 * t);
                Color::rgb(v, v, v)
            }
            ColorMap::Coolwarm => table(&COOLWARM, t),
        }
    }

    /// The colour at `t` of the map divided into `levels` flat steps (the colours at
    /// 0, 1/(n−1), …, 1, as matplotlib's `resampled(n)`); `levels` < 2 is continuous.
    pub fn sample_discrete(self, t: f64, levels: usize) -> Color {
        if levels < 2 || t.is_nan() {
            return self.sample(t);
        }
        let n = levels as f64;
        let k = (t.clamp(0.0, 1.0) * n).floor().min(n - 1.0);
        self.sample(k / (n - 1.0))
    }
}

fn channel(v: f64) -> u8 {
    v.round().clamp(0.0, 255.0) as u8
}

/// Linear interpolation in a table of `(r, g, b)` stops spread evenly over [0, 1].
fn table(stops: &[[u8; 3]], t: f64) -> Color {
    let u = t * (stops.len() - 1) as f64;
    let i = (u.floor() as usize).min(stops.len() - 2);
    let f = u - i as f64;
    let (a, b) = (stops[i], stops[i + 1]);
    let mix = |k: usize| channel(f64::from(a[k]) + (f64::from(b[k]) - f64::from(a[k])) * f);
    Color::rgb(mix(0), mix(1), mix(2))
}

/// Linear interpolation in a lookup table written as concatenated `rrggbb` hex triples.
fn lut(hex: &str, t: f64) -> Color {
    let n = hex.len() / 6;
    let entry = |i: usize| -> [f64; 3] {
        let byte = |k: usize| {
            let s = &hex[6 * i + 2 * k..6 * i + 2 * k + 2];
            f64::from(u8::from_str_radix(s, 16).unwrap_or(0))
        };
        [byte(0), byte(1), byte(2)]
    };
    let u = t * (n - 1) as f64;
    let i = (u.floor() as usize).min(n - 2);
    let f = u - i as f64;
    let (a, b) = (entry(i), entry(i + 1));
    let mix = |k: usize| channel(a[k] + (b[k] - a[k]) * f);
    Color::rgb(mix(0), mix(1), mix(2))
}

/// Polynomial coefficients (lowest order first) of red, green and blue in 0…255.
type Poly = [[f64; 6]; 3];

fn poly(c: &Poly, t: f64) -> Color {
    let eval = |k: usize| channel(c[k].iter().rev().fold(0.0, |acc, a| acc * t + a));
    Color::rgb(eval(0), eval(1), eval(2))
}

/// d3-scale-chromatic `interpolateCividis`.
const CIVIDIS: Poly = [
    [-4.54, -35.34, 2381.73, -6402.7, 7024.72, -2710.57],
    [32.49, 170.73, 52.82, -131.46, 176.58, -67.37],
    [81.24, 442.36, -2482.43, 6167.24, -6614.94, 2475.67],
];

/// d3-scale-chromatic `interpolateTurbo` (polynomial fit by Mikhail Polyakov).
const TURBO: Poly = [
    [34.61, 1172.33, -10793.56, 33300.12, -38394.49, 14825.05],
    [23.31, 557.33, 1225.33, -3574.96, 1073.77, 707.56],
    [27.2, 3211.1, -15327.97, 27814.0, -22569.18, 6838.66],
];

/// Moreland's cool–warm diverging map, 33 stops.
const COOLWARM: [[u8; 3]; 33] = [
    [59, 76, 192],
    [68, 90, 204],
    [77, 104, 215],
    [87, 117, 225],
    [98, 130, 234],
    [108, 142, 241],
    [119, 154, 247],
    [130, 165, 251],
    [141, 176, 254],
    [152, 185, 255],
    [163, 194, 255],
    [174, 201, 253],
    [184, 208, 249],
    [194, 213, 244],
    [204, 217, 238],
    [213, 219, 230],
    [221, 221, 221],
    [229, 216, 209],
    [236, 211, 197],
    [241, 204, 185],
    [245, 196, 173],
    [247, 187, 160],
    [247, 177, 148],
    [247, 166, 135],
    [244, 154, 123],
    [241, 141, 111],
    [236, 127, 99],
    [229, 112, 88],
    [222, 96, 77],
    [213, 80, 66],
    [203, 62, 56],
    [192, 40, 47],
    [180, 4, 38],
];

const VIRIDIS: &str = concat!(
    "44015444025645045745055946075a46085c460a5d460b5e470d60470e6147106347116447136548146748",
    "166848176948186a481a6c481b6d481c6e481d6f481f70482071482173482374482475482576482677482878",
    "482979472a7a472c7a472d7b472e7c472f7d46307e46327e46337f463480453581453781453882443983443a",
    "83443b84433d84433e85423f854240864241864142874144874045884046883f47883f48893e49893e4a893e",
    "4c8a3d4d8a3d4e8a3c4f8a3c508b3b518b3b528b3a538b3a548c39558c39568c38588c38598c375a8c375b8d",
    "365c8d365d8d355e8d355f8d34608d34618d33628d33638d32648e32658e31668e31678e31688e30698e306a",
    "8e2f6b8e2f6c8e2e6d8e2e6e8e2e6f8e2d708e2d718e2c718e2c728e2c738e2b748e2b758e2a768e2a778e2a",
    "788e29798e297a8e297b8e287c8e287d8e277e8e277f8e27808e26818e26828e26828e25838e25848e25858e",
    "24868e24878e23888e23898e238a8d228b8d228c8d228d8d218e8d218f8d21908d21918c20928c20928c2093",
    "8c1f948c1f958b1f968b1f978b1f988b1f998a1f9a8a1e9b8a1e9c891e9d891f9e891f9f881fa0881fa1881f",
    "a1871fa28720a38620a48621a58521a68522a78522a88423a98324aa8325ab8225ac8226ad8127ad8128ae80",
    "29af7f2ab07f2cb17e2db27d2eb37c2fb47c31b57b32b67a34b67935b77937b87838b9773aba763bbb753dbc",
    "743fbc7340bd7242be7144bf7046c06f48c16e4ac16d4cc26c4ec36b50c46a52c56954c56856c66758c7655a",
    "c8645cc8635ec96260ca6063cb5f65cb5e67cc5c69cd5b6ccd5a6ece5870cf5773d05675d05477d1537ad151",
    "7cd2507fd34e81d34d84d44b86d54989d5488bd6468ed64590d74393d74195d84098d83e9bd93c9dd93ba0da",
    "39a2da37a5db36a8db34aadc32addc30b0dd2fb2dd2db5de2bb8de29bade28bddf26c0df25c2df23c5e021c8",
    "e020cae11fcde11dd0e11cd2e21bd5e21ad8e219dae319dde318dfe318e2e418e5e419e7e419eae51aece51b",
    "efe51cf1e51df4e61ef6e620f8e621fbe723fde725",
);

const MAGMA: &str = concat!(
    "00000401000501010601010802010902020b02020d03030f03031204041405041606051806051a07061c0807",
    "1e0907200a08220b09240c09260d0a290e0b2b100b2d110c2f120d31130d34140e36150e38160f3b180f3d19",
    "103f1a10421c10441d11471e114920114b21114e22115024125325125527125829115a2a115c2c115f2d1161",
    "2f116331116533106734106936106b38106c390f6e3b0f703d0f713f0f72400f74420f75440f764510774710",
    "784910784a10794c117a4e117b4f127b51127c52137c54137d56147d57157e59157e5a167e5c167f5d177f5f",
    "187f601880621980641a80651a80671b80681c816a1c816b1d816d1d816e1e81701f81721f81732081752181",
    "7621817822817922827b23827c23827e24828025828125818326818426818627818827818928818b29818c29",
    "818e2a81902a81912b81932b80942c80962c80982d80992d809b2e7f9c2e7f9e2f7fa02f7fa1307ea3307ea5",
    "317ea6317da8327daa337dab337cad347cae347bb0357bb2357bb3367ab5367ab73779b83779ba3878bc3978",
    "bd3977bf3a77c03a76c23b75c43c75c53c74c73d73c83e73ca3e72cc3f71cd4071cf4070d0416fd2426fd343",
    "6ed5446dd6456cd8456cd9466bdb476adc4869de4968df4a68e04c67e24d66e34e65e44f64e55064e75263e8",
    "5362e95462ea5661eb5760ec5860ed5a5fee5b5eef5d5ef05f5ef1605df2625df2645cf3655cf4675cf4695c",
    "f56b5cf66c5cf66e5cf7705cf7725cf8745cf8765cf9785df9795df97b5dfa7d5efa7f5efa815ffb835ffb85",
    "60fb8761fc8961fc8a62fc8c63fc8e64fc9065fd9266fd9467fd9668fd9869fd9a6afd9b6bfe9d6cfe9f6dfe",
    "a16efea36ffea571fea772fea973feaa74feac76feae77feb078feb27afeb47bfeb67cfeb77efeb97ffebb81",
    "febd82febf84fec185fec287fec488fec68afec88cfeca8dfecc8ffecd90fecf92fed194fed395fed597fed7",
    "99fed89afdda9cfddc9efddea0fde0a1fde2a3fde3a5fde5a7fde7a9fde9aafdebacfcecaefceeb0fcf0b2fc",
    "f2b4fcf4b6fcf6b8fcf7b9fcf9bbfcfbbdfcfdbf",
);

const INFERNO: &str = concat!(
    "00000401000501010601010802010a02020c02020e03021004031204031405041706041907051b08051d0906",
    "1f0a07220b07240c08260d08290e092b10092d110a30120a32140b34150b37160b39180c3c190c3e1b0c411c",
    "0c431e0c451f0c48210c4a230c4c240c4f260c51280b53290b552b0b572d0b592f0a5b310a5c320a5e340a5f",
    "3609613809623909633b09643d09653e0966400a67420a68440a68450a69470b6a490b6a4a0c6b4c0c6b4d0d",
    "6c4f0d6c510e6c520e6d540f6d550f6d57106e59106e5a116e5c126e5d126e5f136e61136e62146e64156e65",
    "156e67166e69166e6a176e6c186e6d186e6f196e71196e721a6e741a6e751b6e771c6d781c6d7a1d6d7c1d6d",
    "7d1e6d7f1e6c801f6c82206c84206b85216b87216b88226a8a226a8c23698d23698f24699025689225689326",
    "679526679727669827669a28659b29649d29649f2a63a02a63a22b62a32c61a52c60a62d60a82e5fa92e5eab",
    "2f5ead305dae305cb0315bb1325ab3325ab43359b63458b73557b93556ba3655bc3754bd3853bf3952c03a51",
    "c13a50c33b4fc43c4ec63d4dc73e4cc83f4bca404acb4149cc4248ce4347cf4446d04545d24644d34743d448",
    "42d54a41d74b3fd84c3ed94d3dda4e3cdb503bdd513ade5238df5337e05536e15635e25734e35933e45a31e5",
    "5c30e65d2fe75e2ee8602de9612bea632aeb6429eb6628ec6726ed6925ee6a24ef6c23ef6e21f06f20f1711f",
    "f1731df2741cf3761bf37819f47918f57b17f57d15f67e14f68013f78212f78410f8850ff8870ef8890cf98b",
    "0bf98c0af98e09fa9008fa9207fa9407fb9606fb9706fb9906fb9b06fb9d07fc9f07fca108fca309fca50afc",
    "a60cfca80dfcaa0ffcac11fcae12fcb014fcb216fcb418fbb61afbb81dfbba1ffbbc21fbbe23fac026fac228",
    "fac42afac62df9c72ff9c932f9cb35f8cd37f8cf3af7d13df7d340f6d543f6d746f5d949f5db4cf4dd4ff4df",
    "53f4e156f3e35af3e55df2e661f2e865f2ea69f1ec6df1ed71f1ef75f1f179f2f27df2f482f3f586f3f68af4",
    "f88ef5f992f6fa96f8fb9af9fc9dfafda1fcffa4",
);

const PLASMA: &str = concat!(
    "0d088710078813078916078a19068c1b068d1d068e20068f2206902406912605912805922a05932c05942e05",
    "952f059631059733059735049837049938049a3a049a3c049b3e049c3f049c41049d43039e44039e46039f48",
    "039f4903a04b03a14c02a14e02a25002a25102a35302a35502a45601a45801a45901a55b01a55c01a65e01a6",
    "6001a66100a76300a76400a76600a76700a86900a86a00a86c00a86e00a86f00a87100a87201a87401a87501",
    "a87701a87801a87a02a87b02a87d03a87e03a88004a88104a78305a78405a78606a68707a68808a68a09a58b",
    "0aa58d0ba58e0ca48f0da4910ea3920fa39410a29511a19613a19814a099159f9a169f9c179e9d189d9e199d",
    "a01a9ca11b9ba21d9aa31e9aa51f99a62098a72197a82296aa2395ab2494ac2694ad2793ae2892b02991b12a",
    "90b22b8fb32c8eb42e8db52f8cb6308bb7318ab83289ba3388bb3488bc3587bd3786be3885bf3984c03a83c1",
    "3b82c23c81c33d80c43e7fc5407ec6417dc7427cc8437bc9447aca457acb4679cc4778cc4977cd4a76ce4b75",
    "cf4c74d04d73d14e72d24f71d35171d45270d5536fd5546ed6556dd7566cd8576bd9586ada5a6ada5b69db5c",
    "68dc5d67dd5e66de5f65de6164df6263e06363e16462e26561e26660e3685fe4695ee56a5de56b5de66c5ce7",
    "6e5be76f5ae87059e97158e97257ea7457eb7556eb7655ec7754ed7953ed7a52ee7b51ef7c51ef7e50f07f4f",
    "f0804ef1814df1834cf2844bf3854bf3874af48849f48948f58b47f58c46f68d45f68f44f79044f79143f793",
    "42f89441f89540f9973ff9983ef99a3efa9b3dfa9c3cfa9e3bfb9f3afba139fba238fca338fca537fca636fc",
    "a835fca934fdab33fdac33fdae32fdaf31fdb130fdb22ffdb42ffdb52efeb72dfeb82cfeba2cfebb2bfebd2a",
    "febe2afec029fdc229fdc328fdc527fdc627fdc827fdca26fdcb26fccd25fcce25fcd025fcd225fbd324fbd5",
    "24fbd724fad824fada24f9dc24f9dd25f8df25f8e125f7e225f7e425f6e626f6e826f5e926f5eb27f4ed27f3",
    "ee27f3f027f2f227f1f426f1f525f0f724f0f921",
);

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(c: Color) -> String {
        format!("#{:02x}{:02x}{:02x}", c.r, c.g, c.b)
    }

    fn close(c: Color, expected: &str) -> bool {
        let e = u32::from_str_radix(&expected[1..], 16).unwrap();
        let (r, g, b) = ((e >> 16) as u8, (e >> 8) as u8, e as u8);
        [(c.r, r), (c.g, g), (c.b, b)]
            .iter()
            .all(|(a, b)| a.abs_diff(*b) <= 1)
    }

    /// Reference values: matplotlib 3.8, `matplotlib.colors.to_hex(cm.<name>(t))`.
    #[test]
    fn matches_matplotlib() {
        let cases = [
            (ColorMap::Viridis, 0.0, "#440154"),
            (ColorMap::Viridis, 0.5, "#21918c"),
            (ColorMap::Viridis, 1.0, "#fde725"),
            (ColorMap::Viridis, 0.25, "#3b528b"),
            (ColorMap::Viridis, 0.75, "#5ec962"),
            (ColorMap::Magma, 0.0, "#000004"),
            (ColorMap::Magma, 1.0, "#fcfdbf"),
            (ColorMap::Inferno, 0.0, "#000004"),
            (ColorMap::Inferno, 1.0, "#fcffa4"),
            (ColorMap::Plasma, 0.0, "#0d0887"),
            (ColorMap::Plasma, 1.0, "#f0f921"),
            (ColorMap::Coolwarm, 0.0, "#3b4cc0"),
            (ColorMap::Coolwarm, 0.5, "#dddddd"),
            (ColorMap::Coolwarm, 1.0, "#b40426"),
            (ColorMap::Grey, 0.0, "#000000"),
            (ColorMap::Grey, 1.0, "#ffffff"),
        ];
        for (map, t, expected) in cases {
            let c = map.sample(t);
            assert!(close(c, expected), "{map:?}({t}) = {} ≠ {expected}", hex(c));
        }
    }

    /// Cividis is a polynomial fit within a few units of the published table (R viridisLite
    /// 0.4: `cividis(2)` = #00204D, #FFEA46). Turbo is d3's smoother fit of Google's map:
    /// dark ends, bright green middle (d3-scale-chromatic: `interpolateTurbo(0)` = rgb(35, 23, 27)).
    #[test]
    fn polynomial_maps_are_close() {
        let near = |c: Color, r: u8, g: u8, b: u8| {
            c.r.abs_diff(r) <= 6 && c.g.abs_diff(g) <= 6 && c.b.abs_diff(b) <= 6
        };
        assert!(near(ColorMap::Cividis.sample(0.0), 0x00, 0x20, 0x4d));
        assert!(near(ColorMap::Cividis.sample(1.0), 0xff, 0xea, 0x46));
        assert!(near(ColorMap::Turbo.sample(0.0), 35, 23, 27));
        let t = ColorMap::Turbo.sample(0.5);
        assert!(t.g > 240 && t.r > 120 && t.b < 100, "{}", hex(t));
    }

    /// The tables are complete (256 entries) and smooth: neighbouring entries differ by only a
    /// few units, which catches transcription errors.
    #[test]
    fn tables_are_complete_and_smooth() {
        for (name, t) in [
            ("viridis", VIRIDIS),
            ("magma", MAGMA),
            ("inferno", INFERNO),
            ("plasma", PLASMA),
        ] {
            assert_eq!(t.len(), 256 * 6, "{name}");
            assert!(t.bytes().all(|b| b.is_ascii_hexdigit()), "{name}");
            let entry = |i: usize| lut(t, i as f64 / 255.0);
            for i in 1..256 {
                let (a, b) = (entry(i - 1), entry(i));
                let d =
                    a.r.abs_diff(b.r)
                        .max(a.g.abs_diff(b.g))
                        .max(a.b.abs_diff(b.b));
                assert!(d <= 6, "{name}[{i}]: {} → {}", hex(a), hex(b));
            }
        }
    }

    #[test]
    fn discrete_levels() {
        let m = ColorMap::Viridis;
        assert_eq!(m.sample_discrete(0.1, 3), m.sample(0.0));
        assert_eq!(m.sample_discrete(0.5, 3), m.sample(0.5));
        assert_eq!(m.sample_discrete(0.99, 3), m.sample(1.0));
        assert_eq!(m.sample_discrete(1.0, 3), m.sample(1.0));
        assert_eq!(m.sample_discrete(0.3, 0), m.sample(0.3));
        // Out of range is clamped, NaN is the start.
        assert_eq!(m.sample(-1.0), m.sample(0.0));
        assert_eq!(m.sample(f64::NAN), m.sample(0.0));
    }
}
