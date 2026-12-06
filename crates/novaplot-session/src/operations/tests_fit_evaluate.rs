use super::*;

fn close(actual: f64, expected: f64, tolerance: f64) {
    assert!(
        (actual - expected).abs() < tolerance,
        "{actual} vs {expected}"
    );
}

#[test]
fn gaussian_value_derivatives_integral_and_inverse() {
    let data = ModelData {
        domain: [-4.0, 4.0],
        params: vec![1.0, 0.0, 2.0, 2.0 * (2.0 * std::f64::consts::PI).sqrt()],
        ..Default::default()
    };
    let f = Evaluator::new(&Project::default(), "Gauss", &data).unwrap();
    let e = (-0.5_f64).exp();
    close(f.value(1.0), 1.0 + 2.0 * e, 1e-12);
    close(f.derivative(1.0, 1), -2.0 * e, 1e-9);
    close(f.derivative(0.0, 2), -2.0, 1e-8);
    close(f.integral(-1.0, 1.0), 2.0 + 4.0 * 0.8556243918921488, 1e-10);
    let roots = f.inverse(1.0 + 2.0 * e, &f.inverse_breaks());
    assert_eq!(roots.len(), 2);
    close(roots[0][0], -1.0, 1e-10);
    close(roots[1][0], 1.0, 1e-10);
}

#[test]
fn inverse_finds_repeated_and_endpoint_polynomial_roots() {
    // (x+2)(x−1)^2(x−3)
    let data = ModelData {
        domain: [-2.0, 3.0],
        params: vec![-6.0, 11.0, -3.0, -3.0, 1.0],
        ..Default::default()
    };
    let f = Evaluator::new(&Project::default(), "Poly4", &data).unwrap();
    let roots = f.inverse(0.0, &f.inverse_breaks());
    assert_eq!(roots.len(), 3, "{roots:?}");
    for (root, expected) in roots.iter().zip([-2.0, 1.0, 3.0]) {
        close(root[0], expected, 1e-10);
    }
}

#[test]
fn cubic_spline_uses_continuous_piecewise_derivatives() {
    let x = vec![-2.0, -1.0, 0.0, 1.0, 2.0];
    let y = x.iter().map(|&x| x * x * x - x).collect();
    let data = ModelData {
        domain: [-2.0, 2.0],
        knots: Some([x, y]),
        ..Default::default()
    };
    let f = Evaluator::new(&Project::default(), "InterpCubic", &data).unwrap();
    for x in [-1.0, 0.0, 1.0] {
        for side in [-1e-8, 1e-8] {
            close(f.derivative(x + side, 1), 3.0 * x * x - 1.0, 1e-7);
            close(f.derivative(x + side, 2), 6.0 * x, 1e-7);
        }
    }
    close(f.integral(0.0, 2.0), 2.0, 1e-12);
    let roots = f.inverse(0.0, &f.inverse_breaks());
    assert_eq!(roots, [[-1.0, -1.0], [0.0, 0.0], [1.0, 1.0]]);
}
