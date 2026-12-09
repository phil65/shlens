//! Runs shlens over a JSON list of commands: panics, timing, unknown commands.
//! `cargo run --release --example corpus -- cmds.json [--prefixes]`
use std::collections::HashMap;

fn main() {
    let path = std::env::args()
        .nth(1)
        .expect("path to a JSON list of commands");
    let prefixes = std::env::args().any(|a| a == "--prefixes");
    let cmds: Vec<String> = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let mut unknown: HashMap<String, usize> = HashMap::new();
    let (mut steps, mut known, mut opaque, mut incomplete, mut panics) = (0, 0, 0, 0, 0);
    let start = std::time::Instant::now();
    for c in &cmds {
        let r = std::panic::catch_unwind(|| {
            let f = shlens::parse(c);
            let s = f.steps();
            let _ = (f.render(), f.summary(), f.files(), f.graph());
            (f.complete, s)
        });
        match r {
            Ok((complete, s)) => {
                incomplete += usize::from(!complete);
                for st in s {
                    steps += 1;
                    if st.opaque {
                        opaque += 1;
                    } else if st.op.is_some() {
                        known += 1;
                    } else if let Some(a) = st.argv.first() {
                        *unknown.entry(a.clone()).or_default() += 1;
                    }
                }
            }
            Err(_) => {
                panics += 1;
                eprintln!("PANIC: {c:?}");
            }
        }
        if prefixes {
            let mut ends: Vec<usize> = c.char_indices().map(|(i, _)| i).collect();
            ends.push(c.len());
            for e in ends.into_iter().step_by(7) {
                let p = &c[..e];
                if std::panic::catch_unwind(|| {
                    let f = shlens::parse(p);
                    f.render();
                    f.graph();
                })
                .is_err()
                {
                    panics += 1;
                    eprintln!("PANIC (prefix): {p:?}");
                    break;
                }
            }
        }
    }
    let el = start.elapsed();
    println!(
        "{} commands in {:.2?} ({:.1} µs each)",
        cmds.len(),
        el,
        el.as_micros() as f64 / cmds.len() as f64
    );
    println!(
        "steps {steps}, known {known} ({:.1}%), opaque {opaque}, incomplete commands {incomplete}, panics {panics}",
        100.0 * known as f64 / steps.max(1) as f64
    );
    let mut u: Vec<_> = unknown.into_iter().collect();
    u.sort_by_key(|e| std::cmp::Reverse(e.1));
    println!(
        "top unknown: {}",
        u.iter()
            .take(40)
            .map(|(k, v)| format!("{k}:{v}"))
            .collect::<Vec<_>>()
            .join(" ")
    );
}
