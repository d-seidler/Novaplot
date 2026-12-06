//! Timings of the evaluator over 1,000,000 rows. Run with
//! `cargo test --release -p novaplot-expr --test perf -- --ignored --nocapture`.

use std::sync::Arc;
use std::time::Instant;

use novaplot_expr::{ColumnName, ColumnRef, Context, Value};

const ROWS: usize = 1_000_000;

struct Cols {
    a: Arc<[f64]>,
    b: Arc<[f64]>,
}

impl Context for Cols {
    fn row_count(&self) -> usize {
        ROWS
    }

    fn column(&self, r: &ColumnRef) -> Result<Value, String> {
        match &r.column {
            ColumnName::Short(s) if s == "A" => Ok(Value::Numbers(self.a.clone())),
            ColumnName::Short(s) if s == "B" => Ok(Value::Numbers(self.b.clone())),
            _ => Err("no such column".into()),
        }
    }
}

#[test]
#[ignore = "benchmark"]
fn eval_timings() {
    let ctx = Cols {
        a: (0..ROWS).map(|i| i as f64).collect(),
        b: (0..ROWS).map(|i| i as f64 * 1e-3).collect(),
    };
    for src in ["A*2+sin(B)", "A*2", "sin(B)", "A + B * i"] {
        let expr = novaplot_expr::parse(src).unwrap();
        let mut times: Vec<_> = (0..9)
            .map(|_| {
                let t = Instant::now();
                std::hint::black_box(novaplot_expr::eval(&expr, &ctx).unwrap());
                t.elapsed()
            })
            .collect();
        times.sort();
        println!("eval {src:<14} {:>12.3?}", times[4]);
    }
}
