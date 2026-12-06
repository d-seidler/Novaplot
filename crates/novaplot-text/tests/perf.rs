//! Timing benchmark for text layout.
//!
//! Run with `cargo test --release -p novaplot-text --test perf -- --ignored --nocapture`.

use std::time::Instant;

use novaplot_text::{TextStyle, layout, measure};

#[test]
#[ignore = "timing, run in release mode"]
fn perf_tick_labels() {
    let style = TextStyle::default();
    let labels: Vec<String> = (0..200).map(|i| format!("{}", i * 25)).collect();
    // Warm-up: font loading.
    layout("0", &style);
    for round in 0..3 {
        let start = Instant::now();
        for l in &labels {
            std::hint::black_box(measure(l, &style));
            std::hint::black_box(layout(l, &style));
        }
        let t = start.elapsed();
        println!(
            "round {round}: measure + layout of {} tick labels {:>8.3} ms ({:.1} µs per label)",
            labels.len(),
            t.as_secs_f64() * 1e3,
            t.as_secs_f64() * 1e6 / labels.len() as f64
        );
    }
}
