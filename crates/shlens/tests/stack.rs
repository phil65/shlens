//! The stack that parsing and every view need for input nested far beyond the limits.
//!
//! The only test of this file, on purpose: glibc hands a new thread the stack of a
//! finished one if that is at most four times the size asked for, and the threads of
//! other tests leave 2 MiB stacks behind. Next to them this test passed with a stack it
//! never had.

mod common;

/// Three quarters of the 1 MiB that wasm and the main thread on Windows have; other hosts
/// give their threads more. An unoptimised build (as here) needs about half of it, a
/// release build about a third of that.
const STACK: usize = 768 * 1024;

#[test]
fn deep_input_fits_a_small_stack() {
    std::thread::Builder::new()
        .stack_size(STACK)
        .spawn(|| {
            for command in common::deep_shapes() {
                common::exercise(&shlens::parse(&command));
                shlens::analyze_json(&command, None, shlens::Offsets::Utf16);
                shlens::dump_tree(&command);
            }
        })
        .unwrap()
        .join()
        .expect("no panic");
}
