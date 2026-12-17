//! node's own modes (`--test`, `--run`, `--check`, `--watch`) and how node and bun read
//! the options before the script: running a script or code is described in `misc`, once
//! these readers agree on where the script is.

use super::jsargs::{self, Negate, Style};
use super::*;
use crate::parse::interpreter_args;

/// node's reader: options only before the script, `--no-NAME` for its switches, `-pe`.
const NODE_STYLE: Style = Style {
    camel: false,
    negate: Negate::Switches,
    short_attached: false,
    permute: false,
    bool_word: false,
    long_short: true,
};

pub(super) fn node(cx: &Cx) -> Option<Operation> {
    if cx.args.first().is_some_and(|w| w.text == "inspect") {
        return None;
    }
    let a = jsargs::read(cx.args, NODE, NODE_STYLE)?;
    if let Some(o) = a.special(cx.name) {
        return Some(o);
    }
    if a.has(&["--v8-options"]) {
        return Some(
            op(
                Category::Print,
                "print the V8 options of node",
                "v8 options",
            )
            .outputs(vec![Target::Stdout]),
        );
    }
    // Modules node loads before the program, in every mode (`--check` and `--test` too),
    // and files with variables for it.
    let preload: Vec<&Word> = a.values(&["--require", "--import", "--loader"]);
    let env_files: Vec<Target> = a
        .values(&["--env-file", "--env-file-if-exists"])
        .iter()
        .map(|w| cx.target(w))
        .collect();
    // `node --run build`: a package script (node loads no module for it).
    if let Some(script) = a.value(&["--run"]) {
        if !preload.is_empty() {
            return None;
        }
        let args: Vec<Word> = a.operands.iter().map(|w| (*w).clone()).collect();
        let mut o = script_op(&script.text, &args);
        o.inputs.extend(env_files);
        return Some(o);
    }
    if a.has(&["--test"]) {
        let mut extra = Vec::new();
        if a.has(&["--test-update-snapshots"]) {
            extra.push("updating the snapshots".to_string());
        }
        if a.has(&["--experimental-test-coverage"]) {
            extra.push("with coverage".into());
        }
        let mut o = Tests {
            what: "the tests",
            prep: "in",
            filters: a.operands.iter().map(|w| cx.show(w)).collect(),
            matching: a.value(&["--test-name-pattern"]).map(|w| w.text.clone()),
            watch: a.has(&["--watch"]),
            extra: (!extra.is_empty()).then(|| extra.join(", ")),
        }
        .op();
        o.outputs = a
            .values(&["--test-reporter-destination"])
            .iter()
            .filter(|w| !matches!(w.text.as_str(), "stdout" | "stderr"))
            .map(|w| cx.target(w))
            .collect();
        loading(&mut o, &preload);
        o.inputs.extend(env_files);
        return Some(o);
    }
    if a.has(&["--check"]) {
        let (file, _) = a.operands.split_first()?;
        let mut o = op(
            Category::Other,
            &format!("check the syntax of {}", cx.show(file)),
            "check syntax",
        )
        .inputs(vec![cx.target(file)]);
        loading(&mut o, &preload);
        o.inputs.extend(env_files);
        return Some(o);
    }
    // Where `misc` would take another word for the script: the script node runs.
    if !runtime_args_ok("node", cx.args) {
        let i = a
            .operands
            .first()
            .and_then(|s| cx.args.iter().position(|w| std::ptr::eq(w, *s)))?;
        let (script, rest) = cx.args.get(i..)?.split_first()?;
        if a.has(&["--eval", "--print", "-pe", "--interactive"]) || script.text == "-" {
            return None;
        }
        let mut o = run_script(cx, script, rest);
        if a.has(&["--watch", "--watch-path"]) {
            o.phrase.push_str(" in watch mode");
        }
        loading(&mut o, &preload);
        o.inputs.extend(env_files);
        return Some(o);
    }
    // A script or code (`misc`), with what node does besides.
    let watch = a.has(&["--watch", "--watch-path"]);
    if preload.is_empty() && !watch && env_files.is_empty() {
        return None;
    }
    let mut o = misc::run_code(cx);
    if watch {
        o.phrase.push_str(" in watch mode");
    }
    loading(&mut o, &preload);
    o.inputs.extend(env_files);
    Some(o)
}

/// ", loading `./setup.js` first": modules node, bun or deno load before what they run,
/// which makes any of their modes run code.
pub(super) fn loading(o: &mut Operation, preload: &[&Word]) {
    if !preload.is_empty() {
        o.phrase
            .push_str(&format!(", loading {} first", list(quoted(preload))));
        o.category = Category::RunCode;
    }
}

/// "run the JavaScript script x.js with `a b`", as `misc` says it.
pub(super) fn run_script(cx: &Cx, script: &Word, rest: &[Word]) -> Operation {
    op(
        Category::RunCode,
        &format!(
            "run the JavaScript script {}{}",
            cx.show(script),
            with_args(rest)
        ),
        &format!("run {}", script.text),
    )
    .inputs(vec![cx.target(script)])
    .details(crate::ir::Details::Code {
        language: "javascript".into(),
        source: None,
    })
}

/// Whether node's or bun's options before the script read cleanly and put the script
/// where `misc` (`parse::interpreter_args`) takes it.
pub(super) fn runtime_args_ok(name: &str, args: &[Word]) -> bool {
    let (table, style) = match name {
        "node" => (NODE, NODE_STYLE),
        "bun" => (
            BUN_RUNTIME,
            Style {
                permute: false,
                ..jsargs::COMMANDER
            },
        ),
        _ => return true,
    };
    let Some(a) = jsargs::read(args, table, style) else {
        return false;
    };
    let program = interpreter_args(name, args);
    if program.code.is_some() {
        return true;
    }
    // `bun --cwd web main.ts` runs web/main.ts.
    if name == "bun" && a.has(&["--cwd"]) {
        return false;
    }
    match (a.operands.first(), program.script) {
        (Some(first), Some(script)) => std::ptr::eq(*first, script),
        // `node -`: the program comes from stdin.
        (Some(first), None) => first.text == "-",
        (None, script) => script.is_none(),
    }
}

/// `node --help` (Node.js 24.0): `=...` takes a value (attached or the next word),
/// `[=...]` only attached; `-pe` is `--print --eval`.
macro_rules! node_own {
    () => {
        "\
     --abort-on-uncaught-exception --allow-addons --allow-child-process --allow-fs-read= \
     --allow-fs-write= --allow-wasi --allow-worker --build-snapshot --build-snapshot-config= \
     --check|-c --completion-bash --conditions|-C= --cpu-prof --cpu-prof-dir= \
     --cpu-prof-interval= --cpu-prof-name= --diagnostic-dir= --disable-proto= \
     --disable-sigusr1 --disable-warning= --disable-wasm-trap-handler \
     --disallow-code-generation-from-strings --dns-result-order= --enable-etw-stack-walking \
     --enable-fips --enable-source-maps --entry-url --env-file= --env-file-if-exists= \
     --eval|-e= --experimental-addon-modules --experimental-config-file= \
     --experimental-default-config-file --experimental-eventsource \
     --experimental-import-meta-resolve --experimental-network-inspection \
     --experimental-print-required-tla --experimental-sea-config= \
     --experimental-test-coverage --experimental-test-module-mocks \
     --experimental-transform-types --experimental-vm-modules --experimental-wasm-modules \
     --experimental-webstorage --expose-gc --force-context-aware --force-fips \
     --force-node-api-uncaught-exceptions-policy --frozen-intrinsics --heap-prof \
     --heap-prof-dir= --heap-prof-interval= --heap-prof-name= --heapsnapshot-near-heap-limit= \
     --heapsnapshot-signal= --help|-h --icu-data-dir= --import= --input-type= \
     --insecure-http-parser --inspect-publish-uid= --interactive|-i \
     --interpreted-frames-native-stack --jitless --localstorage-file= --max-http-header-size= \
     --network-family-autoselection-attempt-timeout= --no-addons --no-async-context-frame \
     --no-deprecation --no-experimental-detect-module --no-experimental-global-navigator \
     --no-experimental-repl-await --no-experimental-require-module --no-experimental-sqlite \
     --no-experimental-strip-types --no-experimental-websocket \
     --no-extra-info-on-fatal-exception --no-force-async-hooks-checks \
     --no-global-search-paths --no-warnings --node-memory-debug --openssl-config= \
     --openssl-legacy-provider --openssl-shared-config --pending-deprecation --permission \
     --preserve-symlinks --preserve-symlinks-main --print|-p=* --prof --prof-process \
     --redirect-warnings= --report-compact --report-exclude-env --report-exclude-network \
     --report-filename= --report-on-fatalerror --report-on-signal --report-signal= \
     --report-uncaught-exception --require|-r= --run= --secure-heap= --secure-heap-min= \
     --snapshot-blob= --test --test-concurrency= --test-coverage-branches= \
     --test-coverage-exclude= --test-coverage-functions= --test-coverage-include= \
     --test-coverage-lines= --test-force-exit --test-global-setup= --test-name-pattern= \
     --test-only --test-reporter= --test-reporter-destination= --test-shard= \
     --test-skip-pattern= --test-timeout= --test-update-snapshots --throw-deprecation \
     --title= --tls-cipher-list= --tls-keylog= --trace-deprecation --trace-env \
     --trace-env-js-stack --trace-env-native-stack --trace-event-categories= \
     --trace-event-file-pattern= --trace-exit --trace-promises --trace-require-module= \
     --trace-sigint --trace-sync-io --trace-tls --trace-uncaught --trace-warnings \
     --track-heap-objects --unhandled-rejections= --use-bundled-ca --use-largepages= \
     --use-openssl-ca --use-system-ca --v8-options --v8-pool-size= --version|-v --watch \
     --watch-path= --watch-preserve-output --zero-fill-buffers \
     --loader|--experimental-loader= --inspect=? --inspect-brk=? --inspect-port|--debug-port= \
     --inspect-wait=? --enable-network-family-autoselection --no-network-family-autoselection \
     --report-directory|--report-dir= --experimental-test-isolation|--test-isolation= \
     --tls-max-v1.2 --tls-max-v1.3 --tls-min-v1.0 --tls-min-v1.1 --tls-min-v1.2 \
     --tls-min-v1.3 -pe= \
     --addons --async-context-frame --deprecation --experimental-detect-module --experimental-global-navigator --experimental-repl-await --experimental-require-module --experimental-sqlite --experimental-strip-types --experimental-websocket --extra-info-on-fatal-exception --force-async-hooks-checks --global-search-paths --warnings --network-family-autoselection"
    };
}

/// `node --v8-options` (V8 13.6 in Node.js 24.0): the V8 flags node passes on; `bool`
/// ones are switches (`--no-NAME` turns them off), the others take a value.
macro_rules! node_v8 {
    () => {
        "\
     --experimental --abort-on-contradictory-flags --exit-on-contradictory-flags \
     --allow-overwriting-for-next-flag --use-strict --trace-temporal --harmony \
     --harmony-shipping --js-staging --js-shipping --harmony-temporal --harmony-shadow-realm \
     --harmony-struct --harmony-intl-best-fit-matcher --js-decorators \
     --js-source-phase-imports --js-base-64 --harmony-remove-intl-locale-info-getters \
     --js-explicit-resource-management --js-float16array --harmony-import-attributes \
     --js-regexp-duplicate-named-groups --js-regexp-modifiers --js-promise-try \
     --js-atomics-pause --js-error-iserror --js-regexp-escape --builtin-subclassing \
     --enable-sharedarraybuffer-per-context --icu-timezone-data --stress-snapshot --lite-mode \
     --enable-allocation-folding --disable-write-barriers \
     --enable-unconditional-write-barriers --single-generation --conservative-stack-scanning \
     --direct-handle --scavenger-conservative-object-pinning \
     --stress-scavenger-conservative-object-pinning \
     --stress-scavenger-conservative-object-pinning-random --scavenger-precise-object-pinning \
     --precise-object-pinning --scavenger-promote-quarantined-pages --local-off-stack-check \
     --future --force-emit-interrupt-budget-checks --maglev --maglev-future \
     --optimize-on-next-call-optimizes-to-maglev --stress-maglev --maglev-inlining \
     --maglev-loop-peeling --maglev-optimistic-peeled-loops --maglev-loop-peeling-max-size= \
     --maglev-loop-peeling-max-size-cumulative= --maglev-deopt-data-on-background \
     --maglev-build-code-on-background --maglev-destroy-on-background \
     --maglev-inline-api-calls --maglev-cons-string-elision --maglev-pretenure-store-values \
     --maglev-licm --concurrent-maglev-max-threads= --concurrent-maglev-high-priority-threads \
     --max-maglev-inline-depth= --max-maglev-hard-inline-depth= \
     --max-maglev-inlined-bytecode-size= --max-maglev-inlined-bytecode-size-cumulative= \
     --max-maglev-inlined-bytecode-size-small= --min-maglev-inlining-frequency= \
     --maglev-reuse-stack-slots --maglev-untagged-phis --maglev-hoist-osr-value-phi-untagging \
     --maglev-speculative-hoist-phi-untagging --maglev-cse --maglev-non-eager-inlining \
     --turbolev-non-eager-inlining --maglev-inlining-following-eager-order --maglev-filter= \
     --maglev-print-filter= --maglev-assert --maglev-assert-stack-size \
     --maglev-break-on-entry --maglev-print-feedback --maglev-print-inlined \
     --print-maglev-code --trace-maglev-graph-building --trace-maglev-loop-speeling \
     --trace-maglev-inlining --trace-maglev-inlining-verbose --print-maglev-deopt-verbose \
     --print-maglev-graph --print-maglev-graphs --trace-maglev-phi-untagging \
     --trace-maglev-regalloc --maglev-stats --maglev-stats-nvp \
     --maglev-function-context-specialization \
     --maglev-skip-migration-check-for-polymorphic-access --additive-safe-int-feedback \
     --enable-enumerated-keyed-access-bytecode --dict-property-const-tracking \
     --const-tracking-let --script-context-mutable-heap-number \
     --script-context-mutable-heap-int32 --empty-context-extension-dep \
     --json-stringify-fast-path --extensible-ro-snapshot --max-opt= --efficiency-mode \
     --battery-saver-mode --memory-saver-mode --efficiency-mode-for-tiering-heuristics \
     --efficiency-mode-disable-turbofan --efficiency-mode-delay-turbofan= \
     --wasm-trace-native= --disable-optimizing-compilers --memory-protection-keys \
     --assert-types --turboshaft-assert-types --verify-simplified-lowering \
     --trace-compilation-dependencies --allocation-site-tracking \
     --allocation-site-pretenuring --page-promotion --page-promotion-threshold= \
     --minor-ms-page-promotion-threshold= --minor-ms-page-promotion-max-lab-threshold= \
     --minor-ms-max-page-age= --minor-ms-max-new-space-capacity-mb= \
     --scavenger-max-new-space-capacity-mb= --trace-page-promotions --trace-pretenuring \
     --trace-pretenuring-statistics --track-field-types --trace-block-coverage \
     --trace-protector-invalidation --decommit-pooled-pages --zero-unused-memory \
     --minor-ms-shortcut-strings --feedback-normalization --internalize-on-the-fly \
     --unbox-double-arrays --string-slices --invocation-count-for-feedback-allocation= \
     --invocation-count-for-maglev= --invocation-count-for-maglev-osr= --osr-from-maglev \
     --osr-from-maglev-interrupt-scale-factor= --always-osr-from-maglev \
     --invocation-count-for-turbofan= --invocation-count-for-osr= --osr-to-tierup= \
     --minimum-invocations-after-ic-update= --minimum-invocations-before-optimization= \
     --jit-fuzzing --use-std-math-pow --use-ic --lazy-feedback-allocation --stress-ic \
     --ignition-elide-noneffectful-bytecodes --ignition-reo \
     --ignition-filter-expression-positions --ignition-share-named-property-feedback \
     --ignition-elide-redundant-tdz-checks --print-bytecode --enable-lazy-source-positions \
     --stress-lazy-source-positions --print-bytecode-filter= --omit-default-ctors \
     --trace-ignition-codegen --trace-ignition-dispatches-output-file= \
     --trace-track-allocation-sites --trace-migration --trace-generalization \
     --reuse-scope-infos --sparkplug --always-sparkplug --baseline-batch-compilation \
     --concurrent-sparkplug --concurrent-sparkplug-max-threads= \
     --concurrent-sparkplug-high-priority-threads --sparkplug-filter= \
     --sparkplug-needs-short-builtins --baseline-batch-compilation-threshold= \
     --trace-baseline --trace-baseline-batch-compilation --shared-string-table \
     --always-use-string-forwarding-table --transition-strings-during-gc-with-stack \
     --initial-shared-heap-size= --max-shared-heap-size= --concurrent-builtin-generation \
     --concurrent-recompilation --trace-concurrent-recompilation \
     --concurrent-recompilation-queue-length= --concurrent-recompilation-delay= \
     --concurrent-recompilation-front-running --concurrent-turbofan-max-threads= \
     --stress-concurrent-inlining --maglev-overwrite-budget --maglev-overwrite-osr-budget \
     --stress-concurrent-inlining-attach-code --max-serializer-nesting= \
     --trace-heap-broker-verbose --trace-heap-broker --stress-runs= --deopt-every-n-times= \
     --print-deopt-stress --turbofan --opt --stress-turbo-late-spilling \
     --turbo-wasm-address-reassociation --concurrent-turbo-tracing \
     --optimize-maglev-optimizes-to-turbofan --turbo-filter= --trace-turbo \
     --trace-turbo-path= --trace-turbo-filter= --trace-turbo-graph --trace-turbo-scheduled \
     --trace-turbo-file-prefix= --trace-turbo-cfg-file= --trace-turbo-types \
     --trace-turbo-scheduler --trace-turbo-reduction --trace-turbo-trimming --trace-turbo-jt \
     --trace-turbo-ceq --trace-turbo-loop --trace-turbo-alloc --trace-all-uses \
     --trace-representation --trace-turbo-stack-accesses \
     --fuzzing-and-concurrent-recompilation --turbo-verify --turbo-verify-machine-graph= \
     --verify-csa --trace-verify-csa --csa-trap-on-node= --fixed-array-bounds-checks \
     --turbo-stats --turbo-stats-nvp --turbo-stats-wasm --turbo-splitting --turbo-inlining \
     --turbo-elide-frames --max-inlined-bytecode-size= \
     --max-inlined-bytecode-size-cumulative= --max-inlined-bytecode-size-absolute= \
     --reserve-inline-budget-scale-factor= --max-inlined-bytecode-size-small= \
     --max-optimized-bytecode-size= --min-inlining-frequency= --polymorphic-inlining \
     --stress-inline --trace-turbo-inlining --turbo-inline-array-builtins --use-osr \
     --maglev-osr --concurrent-osr --maglev-allocation-folding= --maglev-escape-analysis \
     --trace-maglev-escape-analysis --maglev-object-tracking --trace-maglev-object-tracking \
     --turbo-string-builder --trace-osr --log-or-trace-osr --analyze-environment-liveness \
     --trace-environment-liveness --turbo-load-elimination --trace-turbo-load-elimination \
     --turbo-profiling --turbo-profiling-verbose --turbo-profiling-output= --reorder-builtins \
     --abort-on-bad-builtin-profile-data --warn-about-builtin-profile-data \
     --dump-builtins-hashes-to-file= --turbo-verify-allocation --turbo-move-optimization \
     --turbo-jt --turbo-loop-peeling --turbo-loop-variable --turbo-loop-rotation \
     --turbo-cf-optimization --turbo-escape --turbo-allocation-folding \
     --turbo-instruction-scheduling --turbo-stress-instruction-scheduling \
     --turbo-store-elimination --trace-store-elimination --turbo-typer-hardening \
     --turbo-rewrite-far-jumps --stress-gc-during-compilation --turbo-fast-api-calls \
     --fast-api-allow-float-in-sim --turbo-compress-frame-translations \
     --turbo-inline-js-wasm-calls --turbo-optimize-inlined-js-wasm-wrappers \
     --turbo-optimize-apply --turbo-optimize-math-minmax \
     --turbo-collect-feedback-in-generic-lowering --turboshaft \
     --turboshaft-enable-debug-features --turboshaft-wasm-load-elimination \
     --turboshaft-wasm-in-js-inlining --turboshaft-load-elimination \
     --turboshaft-loop-unrolling --turboshaft-string-concat-escape-analysis \
     --turboshaft-typed-optimizations --turbolev --turbolev-future --turboshaft-csa \
     --typed-array-length-loading --turboshaft-trace-reduction --turboshaft-trace-emitted \
     --turboshaft-trace-intermediate-reductions --profile-guided-optimization \
     --profile-guided-optimization-for-empty-feedback-vector \
     --invocation-count-for-early-optimization= --invocation-count-for-maglev-with-delay= \
     --optimize-for-size --reopt-after-lazy-deopts --wasm-generic-wrapper \
     --wasm-num-compilation-tasks= --trace-wasm-native-heap --trace-wasm-offheap-memory \
     --print-wasm-offheap-memory-size --trace-wasm-serialization --wasm-async-compilation \
     --wasm-test-streaming --wasm-native-module-cache --wasm-max-mem-pages= \
     --wasm-max-table-size= --wasm-max-committed-code-mb= --wasm-max-code-space-size-mb= \
     --wasm-tier-up --wasm-dynamic-tiering --wasm-sync-tier-up --wasm-tiering-budget= \
     --wasm-wrapper-tiering-budget= --max-wasm-functions= --wasm-caching-threshold= \
     --wasm-caching-hard-threshold= --wasm-caching-timeout-ms= --trace-wasm-compilation-times \
     --wasm-tier-up-filter= --wasm-eager-tier-up-function= --trace-wasm-decoder \
     --trace-wasm-compiler --trace-wasm-streaming --trace-wasm-stack-switching \
     --stress-wasm-stack-switching --wasm-stack-switching-stack-size= --liftoff \
     --liftoff-only --enable-testing-opcode-in-wasm --trace-liftoff --trace-wasm-memory \
     --wasm-tier-mask-for-testing= --wasm-debug-mask-for-testing= \
     --experimental-wasm-pgo-to-file --experimental-wasm-pgo-from-file --validate-asm \
     --suppress-asm-messages --trace-asm-time --trace-asm-scanner --trace-asm-parser \
     --stress-validate-asm --dump-wasm-module --dump-wasm-module-path= --wasm-fast-api \
     --wasm-deopt --wasm-deopts-per-function-limit= --experimental-wasm-type-reflection \
     --experimental-wasm-compilation-hints --experimental-wasm-instruction-tracing \
     --experimental-wasm-stack-switching --experimental-wasm-custom-descriptors \
     --experimental-wasm-shared --experimental-wasm-fp16 --experimental-wasm-growable-stacks \
     --experimental-wasm-memory-control --experimental-wasm-wasmfx \
     --experimental-wasm-rab-integration --experimental-wasm-branch-hinting \
     --experimental-wasm-stringref --experimental-wasm-imported-strings-utf8 \
     --experimental-wasm-exnref --experimental-wasm-jspi --experimental-wasm-legacy-eh \
     --experimental-wasm-imported-strings --experimental-wasm-assume-ref-cast-succeeds \
     --experimental-wasm-ref-cast-nop --experimental-wasm-skip-null-checks \
     --experimental-wasm-skip-bounds-checks --wasm-staging --wasm-opt --wasm-bounds-checks \
     --wasm-stack-checks --wasm-enforce-bounds-checks --wasm-math-intrinsics \
     --wasm-inlining-call-indirect --wasm-inlining --wasm-inlining-budget= \
     --wasm-inlining-max-size= --wasm-inlining-factor= --wasm-inlining-min-budget= \
     --wasm-inlining-ignore-call-counts --trace-wasm-inlining --trace-wasm-typer \
     --wasm-loop-unrolling --wasm-loop-peeling --wasm-loop-peeling-max-size= \
     --trace-wasm-loop-peeling --wasm-fuzzer-gen-test --print-wasm-code \
     --print-wasm-code-function-index= --print-wasm-stub-code --asm-wasm-lazy-compilation \
     --wasm-lazy-compilation --trace-wasm-lazy-compilation --wasm-lazy-validation \
     --wasm-simd-ssse3-codegen --wasm-code-gc --trace-wasm-code-gc --stress-wasm-code-gc \
     --wasm-max-initial-code-space-reservation= --stress-wasm-memory-moving \
     --flush-liftoff-code --stress-branch-hinting --wasm-max-module-size= \
     --wasm-disassembly-max-mb= --wasm-capi-thread-pool-size= --trace-wasm \
     --trace-wasm-instances --experimental-wasm-revectorize --trace-wasm-revectorize \
     --wasm-memory64-trap-handling --wasm-jitless --wasm-jitless-if-available-for-testing \
     --stress-sampling-allocation-profiler= --lazy-new-space-shrinking --min-semi-space-size= \
     --max-semi-space-size= --semi-space-growth-factor= --max-old-space-size= \
     --max-heap-size= --initial-heap-size= --initial-old-space-size= --separate-gc-phases \
     --gc-global --random-gc-interval= --gc-interval= --cppgc-random-gc-interval= \
     --retain-maps-for-n-gc= --trace-gc --trace-gc-nvp --trace-gc-ignore-scavenger \
     --trace-memory-reducer --trace-gc-verbose --trace-gc-freelists \
     --trace-gc-freelists-verbose --trace-gc-heap-layout \
     --trace-gc-heap-layout-ignore-minor-gc --trace-evacuation-candidates \
     --trace-pending-allocations --trace-allocation-stack-interval= \
     --trace-duplicate-threshold-kb= --trace-fragmentation --trace-fragmentation-verbose \
     --minor-ms-trace-fragmentation --trace-evacuation --trace-mutator-utilization \
     --incremental-marking --incremental-marking-task \
     --incremental-marking-start-user-visible --incremental-marking-soft-trigger= \
     --incremental-marking-hard-trigger= --incremental-marking-unified-schedule \
     --trace-unmapper --parallel-scavenge --minor-gc-task --minor-gc-task-trigger= \
     --minor-gc-task-with-lower-priority --trace-parallel-scavenge --cppgc-young-generation \
     --optimize-gc-for-battery --concurrent-marking --concurrent-marking-max-worker-num= \
     --concurrent-array-buffer-sweeping --stress-concurrent-allocation --parallel-marking \
     --ephemeron-fixpoint-iterations= --trace-concurrent-marking --concurrent-sweeping \
     --parallel-compaction --parallel-pointer-update --parallel-weak-ref-clearing \
     --detect-ineffective-gcs-near-heap-limit --trace-incremental-marking \
     --trace-stress-marking --trace-stress-scavenge --track-gc-object-stats \
     --trace-gc-object-stats --trace-zone-stats --zone-stats-tolerance= \
     --trace-zone-type-stats --trace-backing-store --gc-stats= --track-detached-contexts \
     --trace-detached-contexts --verify-heap --memory-reducer-respects-frozen-state \
     --move-object-start --memory-reducer --memory-reducer-favors-memory \
     --memory-reducer-for-small-heaps --memory-reducer-gc-count= \
     --external-memory-accounted-in-global-limit --gc-speed-uses-counters \
     --heap-growing-percent= --v8-os-page-size= --allocation-buffer-parking --compact \
     --compact-code-space --compact-on-every-full-gc --compact-with-stack \
     --compact-code-space-with-stack --shortcut-strings-with-stack --stress-compaction \
     --stress-compaction-random --flush-baseline-code --flush-bytecode --bytecode-old-age= \
     --flush-code-based-on-time --flush-code-based-on-tab-visibility --bytecode-old-time= \
     --stress-flush-code --trace-flush-code --use-marking-progress-bar \
     --stress-per-context-marking-worklist --force-marking-deque-overflows \
     --stress-incremental-marking --fuzzer-gc-analysis --stress-marking= --stress-scavenge= \
     --reclaim-unmodified-wrappers --parallel-reclaim-unmodified-wrappers \
     --gc-experiment-less-compaction --gc-memory-reducer-start-delay-ms= \
     --concurrent-marking-high-priority-threads --disable-abortjs --randomize-all-allocations \
     --manual-evacuation-candidates-selection --clear-free-memory \
     --idle-gc-on-context-disposal --trace-context-disposal --cppheap-incremental-marking \
     --cppheap-concurrent-marking --memory-balancer --memory-balancer-c-value= \
     --trace-memory-balancer --debug-code --trap-on-abort --slow-debug-code --code-comments \
     --enable-sse3 --enable-ssse3 --enable-sse4-1 --enable-sse4-2 --enable-sahf --enable-avx \
     --enable-avx2 --enable-avx-vnni --enable-avx-vnni-int8 --enable-fma3 --enable-f16c \
     --enable-bmi1 --enable-bmi2 --enable-lzcnt --enable-popcnt --arm-arch= \
     --force-long-branches --mcpu= --partial-constant-pool --sim-arm64-optional-features= \
     --intel-jcc-erratum-mitigation --enable-source-at-csa-bind --enable-armv7 --enable-vfp3 \
     --enable-32dregs --enable-neon --enable-sudiv --enable-armv8 \
     --enable-regexp-unaligned-accesses --script-streaming --stress-background-compile \
     --concurrent-cache-deserialization \
     --merge-background-deserialized-script-with-compilation-cache --verify-code-merge \
     --experimental-embedder-instance-types --expose-gc-as= --expose-externalize-string \
     --expose-statistics --expose-trigger-failure --expose-ignition-statistics \
     --stack-trace-limit= --builtins-in-stack-traces --experimental-stack-trace-frames \
     --expose-async-hooks --expose-cputracemark-as= \
     --experimental-report-exceptions-from-callbacks --allow-unsafe-function-constructor \
     --force-slow-path --test-small-max-function-context-stub-size --inline-new \
     --switch-table-spread-threshold= --switch-table-min-cases= --stress-lazy-compilation= \
     --trace --lazy --lazy-eval --lazy-streaming --max-lazy --trace-opt --trace-opt-status \
     --trace-opt-verbose --trace-opt-stats --trace-deopt --log-deopt --trace-deopt-verbose \
     --trace-file-names --always-turbofan --always-osr --prepare-always-turbofan \
     --trace-serializer --compilation-cache --cache-prototype-transitions \
     --lazy-compile-dispatcher --lazy-compile-dispatcher-max-threads= \
     --trace-compiler-dispatcher --parallel-compile-tasks-for-eager-toplevel \
     --parallel-compile-tasks-for-lazy --cpu-profiler-sampling-interval= \
     --trace-side-effect-free-debug-evaluate --hard-abort --log-colour \
     --expose-inspector-scripts --stack-size= --max-stack-trace-source-length= \
     --clear-exceptions-on-js-entry --use-original-message-for-stack-trace \
     --histogram-interval= --heap-profiler-trace-objects --heap-profiler-use-embedder-graph \
     --heap-snapshot-on-oom --heap-snapshot-on-gc= --heap-snapshot-string-limit= \
     --heap-profiler-show-hidden-objects --profile-heap-snapshot \
     --sampling-heap-profiler-suppress-randomness --log-ic --fast-map-update \
     --max-valid-polymorphic-map-count= --clone-object-sidestep-transitions \
     --fast-properties-soft-limit= --max-fast-properties= --native-code-counters --super-ic \
     --mega-dom-ic --trace-prototype-users --trace-for-in-enumerate --log-maps \
     --log-maps-details --move-prototype-transitions-first --allow-natives-syntax \
     --allow-natives-for-differential-fuzzing --parse-only --async-stack-traces \
     --stack-trace-on-illegal --correctness-fuzzer-suppressions --rehash-snapshot \
     --hash-seed= --random-seed= --fuzzer-random-seed= --trace-rail --print-all-exceptions \
     --detailed-error-stack-trace --adjust-os-scheduling-parameters \
     --experimental-flush-embedded-blob-icache --allow-allocation-in-fast-api-call \
     --short-builtin-calls --trace-code-range-allocation --better-code-range-allocation \
     --abort-on-far-code-range --runtime-call-stats --rcs --rcs-cpu-time \
     --verify-snapshot-checksum --profile-deserialization --trace-deserialization \
     --serialization-statistics --regexp-optimization --regexp-interpret-all --regexp-tier-up \
     --regexp-tier-up-ticks= --regexp-peephole-optimization --regexp-results-cache \
     --trace-regexp-peephole-optimization --trace-regexp-bytecodes --trace-regexp-assembler \
     --trace-regexp-parser --trace-regexp-tier-up --trace-regexp-graph \
     --enable-experimental-regexp-engine --default-to-experimental-regexp-engine \
     --experimental-regexp-engine-capture-group-opt \
     --experimental-regexp-engine-capture-group-opt-max-memory-usage= \
     --trace-experimental-regexp-engine \
     --enable-experimental-regexp-engine-on-excessive-backtracks \
     --regexp-backtracks-before-fallback= --regexp-simd --trace-read-only-promotion \
     --trace-read-only-promotion-verbose --testing-bool-flag --testing-maybe-bool-flag \
     --testing-int-flag= --testing-float-flag= --testing-string-flag= --testing-prng-seed= \
     --testing-d8-test-runner --strict-termination-checks --fuzzing --hole-fuzzing \
     --sandbox-testing --sandbox-fuzzing --expose-memory-corruption-api \
     --freeze-flags-after-init --cet-compatible --embedded-src= --embedded-variant= \
     --startup-src= --startup-blob= --target-arch= --target-os= --target-is-simulator \
     --turbo-profiling-input= --turbo-log-builtins-count-input= --text-is-readable \
     --trace-minor-ms-parallel-marking --minor-ms --concurrent-minor-ms-marking \
     --black-allocated-pages --sticky-mark-bits \
     --minor-ms-min-new-space-capacity-for-concurrent-marking-mb= \
     --minor-ms-concurrent-marking-trigger= --minor-ms-min-lab-size-kb= --print-flag-values \
     --print-feature-flags-json --slow-histograms --use-external-strings --map-counters= \
     --mock-arraybuffer-allocator --mock-arraybuffer-allocator-limit= \
     --multi-mapped-mock-allocator --gdbjit --gdbjit-full --gdbjit-dump --gdbjit-dump-filter= \
     --enable-slow-asserts --print-ast --print-scopes --trace-contexts --gc-verbose \
     --code-stats --print-handles --check-handle-count --print-global-handles \
     --trace-turbo-escape --trace-module-status --trace-normalization --trace-lazy \
     --trace-isolates --regexp-possessive-quantifier --print-break-location --logfile= \
     --logfile-per-isolate --log --log-all --log-internal-timer-events --log-timer-events \
     --log-source-code --log-source-position --log-code --log-feedback-vector \
     --log-code-disassemble --log-function-events --detailed-line-info --perfetto-code-logger \
     --prof-sampling-interval= --prof-cpp --prof-browser-mode --ll-prof --perf-basic-prof \
     --perf-basic-prof-path= --perf-basic-prof-only-functions --perf-prof --perf-prof-path= \
     --perf-prof-annotate-wasm --perf-prof-delete-file --perf-prof-unwinding-info \
     --gc-fake-mmap= --redirect-code-traces --redirect-code-traces-to= --print-opt-source \
     --vtune-prof-annotate-wasm --win64-unwinding-info --etw-trace-debug \
     --enable-etw-by-custom-filter-only --print-builtin-size --trace-elements-transitions \
     --trace-creation-allocation-sites --print-code --print-opt-code --print-opt-code-filter= \
     --print-code-verbose --print-builtin-code --print-builtin-code-filter= \
     --print-regexp-code --print-regexp-bytecode --print-all-code --predictable \
     --predictable-and-random-seed-is-0 --predictable-gc-schedule --single-threaded \
     --single-threaded-gc --single-threaded-gc-in-background \
     --parallel-pause-for-gc-in-background --incremental-marking-for-gc-in-background \
     --update-allocation-limits-after-loading --shared-heap --verify-predictable \
     --dump-allocations-digest-at-alloc="
    };
}

/// Every option node reads before the script.
const NODE: &str = concat!(node_own!(), " ", node_v8!());
