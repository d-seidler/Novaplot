"""Regenerate parameters.csv with statsmodels weighted least squares and TukeyBiweight.

The bisquare norm and tuning match statsmodels RLM. The outer loop applies the extra
fixed leverage correction to the residuals. For Gauss each WLS solve linearizes the
curve and uses backtracking Gauss–Newton steps.
"""

from pathlib import Path

import numpy as np
import statsmodels.api as sm


def line(x, p):
    a, b = p
    return a + b * x, np.column_stack((np.ones_like(x), x))


def gauss(x, p):
    b, c, w, a = p
    t = (x - c) / w
    peak = np.exp(-2 * t**2) / (w * np.sqrt(np.pi / 2))
    v = a * peak
    return b + v, np.column_stack((np.ones_like(x), 4*t*v/w, (4*t**2-1)*v/w, peak))


def weighted_fit(model, x, y, p, weights):
    for _ in range(500):
        prediction, jacobian = model(x, p)
        residuals = y - prediction
        step = sm.WLS(residuals, jacobian, weights=weights).fit().params
        cost = np.dot(weights, residuals**2)
        for i in range(27):
            candidate = p + step / 2**i
            trial = y - model(x, candidate)[0]
            if np.dot(weights, trial**2) <= cost:
                p = candidate
                break
        else:
            break
        if np.max(np.abs(step)) < 1e-12:
            break
    return p


def reference(model, x, y, start, mode):
    p = weighted_fit(model, x, y, np.array(start), np.ones_like(y))
    jacobian = model(x, p)[1]
    q, _ = np.linalg.qr(jacobian)
    adjustment = np.sqrt(1 - np.clip(np.sum(q**2, axis=1), 0, 0.9999))
    tukey = sm.robust.norms.TukeyBiweight(c=4.685)
    for _ in range(50):
        r = (y - model(x, p)[0]) / adjustment
        scaled = r / (np.median(np.abs(r)) / 0.6745)
        weights = tukey.weights(scaled) if mode == "bisquare" else 1 / np.maximum(abs(scaled), 1e-8)
        next_p = weighted_fit(model, x, y, p, weights)
        done = np.all(abs(next_p - p) <= 1e-8 * np.maximum(1, abs(p)))
        p = next_p
        if done:
            break
    return p


if __name__ == "__main__":
    cases = [
        ("Line", line, np.arange(-10, 11) * 0.5, (1.5, 2.1), (1, 1), [3, 16]),
        ("Gauss", gauss, np.arange(-16, 17) * 0.25, (0.6, 0.38, 1.4, 5.5), (0.5, 0.4, 1.5, 5), [5, 12, 22, 28]),
    ]
    with Path(__file__).with_name("parameters.csv").open("w") as output:
        output.write("model,mode,parameters\n")
        for name, model, x, truth, start, outliers in cases:
            y = model(x, truth)[0] + ((np.arange(x.size) * 19 + 3) % 13 - 6) * 0.025
            y[outliers] += [4, -3.3, 3.8, -3.7][:len(outliers)]
            for mode in ("lar", "bisquare"):
                p = reference(model, x, y, start, mode)
                output.write(",".join((name, mode, *(format(v, ".16g") for v in p))) + "\n")
