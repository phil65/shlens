//! `xan`, the CSV toolkit (<https://github.com/medialab/xan>; the tables follow `xan
//! <command> --help` of 0.61.0, checked against the binary).
//!
//! Every subcommand parses its arguments with docopt: options may stand anywhere, `--`
//! ends them, no long option is abbreviated, and the first usage line that fits the
//! operands decides what each one is. The tables here list each subcommand's options
//! (those that take a value and the switches) and its usage lines; an option or a
//! subcommand not in them leaves the command unknown. Tables come from the operands by
//! position, the standard input when there is none (or `-`); files named by options
//! (`--paths`, `--patterns`, `--stoplist`, …) are read as well. What xan writes is
//! listed: `-o`, the chunks of `split` and `partition` (their folder), `parallel map`'s
//! files, `fmt -i`.
//!
//! The expression language can run commands (`cmd`, `shell`), write, copy and move files
//! (`write`, `copy`, `move`) and read them (`read`, `read_csv`, `read_json`): an
//! expression calling one says so, and one only known at runtime leaves the command
//! unknown. Expressions read from a file, `xan run` pipelines and the preprocessing of
//! `cat` and `parallel` (xan commands or shell commands) run code.

use super::system::{help_op, version_op};
use super::{Cx, OpExt, Stdin, list, may_split, op, q, suffix};
use crate::ir::{Category, Details, Operation, Span, Target, Word};
use crate::path;

pub(super) fn describe(cx: &Cx) -> Option<Operation> {
    if cx.name != "xan" {
        return None;
    }
    // `xargs xan …` appends operands: which slot they fill is not known.
    if cx.io.args_from_stdin {
        return None;
    }
    let Some(first) = cx.args.first() else {
        return Some(help_op("xan"));
    };
    if first.dynamic {
        return None;
    }
    match first.text.as_str() {
        "-h" | "--help" => return Some(help_op("xan")),
        "--version" => return Some(version_op("xan")),
        _ => {}
    }
    let name = canonical(&first.text)?;
    let spec = spec(name)?;
    let rest = &cx.args[1..];
    // `xan help` alone prints the main usage.
    if name == "help" && rest.is_empty() {
        return Some(help_op("xan"));
    }
    let (flags, operands, split_values) = parse(rest, &spec)?;
    if flags.iter().any(|(f, _)| f == "-h" || f == "--help") {
        return Some(help_op(&format!("xan {}", first.text)));
    }
    let pos = assign(spec.usage, &operands, &flags, &split_values, cx.cmd.span)?;
    let x = X {
        cx,
        name,
        sub: &first.text,
        flags,
        pos,
        args: rest,
    };
    let d = commands(&x, name)?;
    // An expression only known at runtime may call anything.
    if d.exprs.iter().any(|w| w.dynamic) {
        return None;
    }
    Some(finish(&x, d))
}

// ------------------------------------------------------------------ tables

/// The name a subcommand is known by in the tables (aliases resolved).
fn canonical(sub: &str) -> Option<&'static str> {
    Some(match sub {
        "agg" => "agg",
        "behead" | "guillotine" => "behead",
        "bins" => "bins",
        "bisect" => "bisect",
        "blank" => "blank",
        "cat" => "cat",
        "cluster" => "cluster",
        "complete" => "complete",
        "completions" => "completions",
        "count" => "count",
        "dedup" => "dedup",
        "drop" => "drop",
        "enum" => "enum",
        "eval" => "eval",
        "explode" => "explode",
        "fill" => "fill",
        "filter" => "filter",
        "fixlengths" => "fixlengths",
        "flatten" | "f" => "flatten",
        "fmt" => "fmt",
        "frequency" | "freq" => "frequency",
        "from" => "from",
        "groupby" => "groupby",
        "head" => "head",
        "headers" | "h" => "headers",
        "heatmap" => "heatmap",
        "help" => "help",
        "hist" => "hist",
        "implode" => "implode",
        "input" => "input",
        "join" => "join",
        "map" => "map",
        "matrix" => "matrix",
        "merge" => "merge",
        "network" => "network",
        "parallel" | "p" => "parallel",
        "partition" => "partition",
        "pivot" | "pivot-wider" => "pivot",
        "plot" => "plot",
        "progress" => "progress",
        "range" => "range",
        "rename" => "rename",
        "reverse" => "reverse",
        "run" => "run",
        "sample" => "sample",
        "scrape" => "scrape",
        "search" => "search",
        "select" => "select",
        "separate" => "separate",
        "shuffle" => "shuffle",
        "slice" => "slice",
        "sort" => "sort",
        "spark" => "spark",
        "split" => "split",
        "stats" => "stats",
        "tail" => "tail",
        "to" => "to",
        "tokenize" => "tokenize",
        "top" => "top",
        "transform" => "transform",
        "transpose" | "t" => "transpose",
        "unpivot" | "pivot-longer" => "unpivot",
        "view" | "v" => "view",
        "vocab" => "vocab",
        "window" => "window",
        // `compgen` (the shell completion's helper) is left out.
        _ => return None,
    })
}

/// The common options a subcommand has besides its own.
#[derive(Clone, Copy)]
enum Common {
    /// `-o`, `-d`, `-n`, `-h`.
    All,
    /// `-o`, `-d`, `-h`.
    NoHeaders,
    /// `-d`, `-n`, `-h`: writes no table.
    NoOutput,
    /// `-o`, `-h`.
    OutputOnly,
    /// `-h`.
    HelpOnly,
}

struct Spec {
    /// Options with a value, separated by blanks.
    values: &'static str,
    switches: &'static str,
    common: Common,
    /// The usage lines without `xan <command>`, `[options]` and the `--help` line:
    /// `<x>` an operand, `[<x>]` an optional one, `[<x>...]` any number of them, `word`
    /// or `(a|b)` a literal, `-x|--long` an option the line requires, a leading `!` a line
    /// that takes no other options.
    usage: &'static [&'static str],
}

impl Spec {
    fn takes_value(&self, name: &str) -> Option<bool> {
        let (cv, cs): (&[&str], &[&str]) = match self.common {
            Common::All => (
                &["-o", "--output", "-d", "--delimiter"],
                &["-n", "--no-headers"],
            ),
            Common::NoHeaders => (&["-o", "--output", "-d", "--delimiter"], &[]),
            Common::NoOutput => (&["-d", "--delimiter"], &["-n", "--no-headers"]),
            Common::OutputOnly => (&["-o", "--output"], &[]),
            Common::HelpOnly => (&[], &[]),
        };
        if cv.contains(&name) || self.values.split_whitespace().any(|v| v == name) {
            Some(true)
        } else if matches!(name, "-h" | "--help")
            || cs.contains(&name)
            || self.switches.split_whitespace().any(|s| s == name)
        {
            Some(false)
        } else {
            None
        }
    }
}

const INPUT: &[&str] = &["[<input>]"];

fn spec(name: &str) -> Option<Spec> {
    let s = |values, switches, common, usage| Spec {
        values,
        switches,
        common,
        usage,
    };
    use Common::{All, HelpOnly, NoHeaders, NoOutput, OutputOnly};
    Some(match name {
        "agg" => s(
            "-R --along-rows -C --along-cols -M --along-matrix -t --threads",
            "-p --parallel",
            All,
            &["<expression> [<input>]"],
        ),
        "behead" => s("", "-A --append", NoHeaders, INPUT),
        "bins" => s(
            "-s --select -b --bins -H --heuristic --max-bins -l --label -m --min -M --max",
            "-e --exact -N --no-extra",
            All,
            INPUT,
        ),
        "bisect" => s(
            "",
            "-S --search -R --reverse -N --numeric -E --exclude -v --verbose",
            All,
            &["<column> <value> <input>"],
        ),
        "blank" => s("-s --select -r --redact", "", All, INPUT),
        "cat" => s(
            "--paths --path-column --glob -S --source-column -P --preprocess --run \
             -H --shell-preprocess",
            "-p --pad -I --intersection -U --union --raw",
            All,
            &["rows [<inputs>...]", "(cols|columns) [<inputs>...]"],
        ),
        "cluster" => s("-k --key", "", All, &["<column> [<input>]"]),
        "complete" => s(
            "-m --min -M --max -g --groupby",
            "--check -D --dates -S --sorted -R --reverse",
            All,
            &["<column> [<input>]"],
        ),
        "completions" => s("", "", HelpOnly, &["!(bash|zsh)"]),
        "count" => s(
            "-t --threads",
            "-H --human-readable -a --approx -c --check-alignment -p --parallel",
            All,
            INPUT,
        ),
        "dedup" => s(
            "-s --select -C --choose -f --flag",
            "--check -S --sorted -l --keep-last -e --external -k --keep-duplicates --u32",
            All,
            INPUT,
        ),
        "drop" => s("", "", All, &["<selection> [<input>]"]),
        "enum" => s(
            "-c --column-name -S --start",
            "-B --byte-offset -A --accumulate",
            All,
            INPUT,
        ),
        "eval" => s(
            "-H --headers -R --row",
            "-E --explain",
            HelpOnly,
            &["<expr>"],
        ),
        "explode" => s(
            "--sep -e --evaluate -f --evaluate-file -r --rename",
            "-S --singularize -k --keep -D --drop-empty --pad",
            All,
            &["<columns> [<input>]"],
        ),
        "fill" => s("-s --select -v --value", "", All, INPUT),
        "filter" => s(
            "-l --limit -B --before-context -A --after-context -t --threads",
            "-f --evaluate-file -v --invert-match -p --parallel",
            All,
            &["<expression> [<input>]"],
        ),
        "fixlengths" => s("-l --length", "-H --trust-header", NoHeaders, INPUT),
        "flatten" => s(
            "-s --select -l --limit --row-separator --cols --color -S --split --sep \
             -H --highlight",
            "-c --condense -w --wrap -F --flatter --csv -R --rainbow -i --ignore-case \
             -N --non-empty",
            All,
            INPUT,
        ),
        "fmt" => s(
            "-t --out-delimiter --quote --escape",
            "-i --in-place --crlf --ascii --tabs --quote-always --quote-never",
            NoHeaders,
            INPUT,
        ),
        "frequency" => s(
            "-s --select --sep -g --groupby -l --limit -X --approx-algo -t --threads",
            "-A --all -a --approx -N --no-extra -p --parallel --no-limit-we-reach-for-the-sky",
            All,
            INPUT,
        ),
        // `-n` is `--nth-table` here.
        "from" => s(
            "-f --format --sheet-index --sheet-name --sample-size --key-column \
             --value-column --root --model -c --column -n --nth-table",
            "--list-sheets --sort-keys --single-object",
            OutputOnly,
            INPUT,
        ),
        "groupby" => s(
            "--keep -C --along-cols -M --along-matrix -T --total -t --threads",
            "-S --sorted -p --parallel",
            All,
            &["<columns> <expression> [<input>]"],
        ),
        "head" | "tail" => s("-l --limit", "", All, INPUT),
        "headers" => s(
            "-s --start --color",
            "-j --just-names --csv",
            NoHeaders,
            &["[<inputs>...]"],
        ),
        "heatmap" => s(
            "-l --label -v --values -G --gradient -m --min -M --max --normalize -S --size \
             -W --width -C --cram -a --align --repeat-headers --color",
            "-A --ascii -U --unit -D --diverging -N --show-numbers -Z --show-normalized \
             -F --fill --green-hills",
            NoOutput,
            INPUT,
        ),
        "help" => s(
            "-S --section --color",
            "-O --open -p --pager --json --md",
            HelpOnly,
            &["(cheatsheet|functions|aggs|scraping|window|gradients)"],
        ),
        "hist" => s(
            "--name -f --field -l --label -v --value -B --bar-size --cols -m --domain-max \
             -c --category --color -u --unit -G --compress-gaps --scale",
            "-R --rainbow -P --hide-percent -D --dates --log",
            NoOutput,
            INPUT,
        ),
        "implode" => s(
            "--sep -r --rename --cmp",
            "-P --pluralize",
            All,
            &["<columns> [<input>]"],
        ),
        "input" => s(
            "--quote --escape --comment -L --skip-lines -U --skip-until -W --skip-while",
            "--tabs --no-quoting --trim -T --tolerant --vcf --gtf --gff --sam --bed --cdx \
             --mtx --gzip --zstd",
            NoHeaders,
            INPUT,
        ),
        // `-r` is `--prefix-right` (with a value), not `--regex`.
        "join" => s(
            "-D --drop-key -l --prefix-left -r --prefix-right -t --threads",
            "--inner --left --right --full --semi --anti --cross -c --contains --regex \
             -u --url-prefix -i --ignore-case --nulls -S --sorted -R --reverse -N --numeric \
             --simplified-urls -p --parallel",
            All,
            &[
                "<columns1> <input1> <columns2> <input2>",
                "<columns> <input1> <input2>",
                "--cross <input1> <input2>",
            ],
        ),
        "map" => s(
            "-C --along-columns -t --threads",
            "-f --evaluate-file -O --overwrite -F --filter -p --parallel",
            All,
            &["<expression> [<input>]"],
        ),
        "matrix" => s(
            "-w --weight -s --select",
            "-U --undirected -D --fill-diagonal",
            All,
            &[
                "adj <source> <target> [<input>]",
                "count <x> <y> [<input>]",
                "corr [<input>]",
            ],
        ),
        "merge" => s(
            "-s --select -S --source-column --paths --path-column --glob",
            "-N --numeric -R --reverse -u --uniq",
            All,
            &["[<inputs>...]"],
        ),
        "network" => s(
            "-f --format --gexf-version --sample-size --nodes --node-column --range",
            "--minify -L --largest-component -S --simple -U --undirected --disjoint-keys \
             -D --degrees --union-find",
            All,
            &[
                "nodelist <node> [<input>]",
                "edgelist <source> <target> [<input>]",
                "bipartite <part1> <part2> [<input>]",
            ],
        ),
        "parallel" => s(
            "-P --preprocess -H --shell-preprocess --run -t --threads --path-column --glob \
             -S --source-column -B --buffer-size -s --select --sep -l --limit \
             -X --approx-algo -r --rank -z --compress",
            "--progress --dont-chunk -A --all -a --approx -N --no-extra -c --cardinality \
             -q --quartiles --nulls -R --reverse -L --lexicographic -T --ties",
            All,
            &[
                "count [<inputs>...]",
                "cat [<inputs>...]",
                "freq [<inputs>...]",
                "stats [<inputs>...]",
                "agg <expr> [<inputs>...]",
                "groupby <group> <expr> [<inputs>...]",
                "top <column> [<inputs>...]",
                "map <template> [<inputs>...]",
            ],
        ),
        "partition" => s(
            "-O --out-dir -f --filename -p --prefix-length",
            "-S --sorted --drop -C --case-sensitive",
            NoOutput,
            &["<column> [<input>]"],
        ),
        "pivot" => s(
            "-g --groupby --column-sep",
            "-P",
            All,
            &["<columns> <expr> [<input>]", "[<input>]"],
        ),
        "plot" => s(
            "-A --aggregate -c --category -g --granularity --cols --rows -S --small-multiples \
             --share-x-scale --share-y-scale -M --marker --x-ticks --y-ticks --x-min --x-max \
             --y-min --y-max --x-scale --y-scale -D --density-gradient --density-scale \
             --color --timezone",
            "-L --line -T --time --count -R --regression-line -G --grid -i --ignore \
             -Q --square --hide-legend --hide-x-axis --hide-y-axis --hide-all",
            NoOutput,
            &["--count <x> [<input>]", "<x> <y> [<input>]"],
        ),
        "progress" => s(
            "--prebuffer --title --total",
            "-S --smooth -B --bytes",
            All,
            INPUT,
        ),
        // Its `[<input>]` is never read.
        "range" => s(
            "-s --start --step -c --column-name",
            "-i --inclusive",
            OutputOnly,
            &["<end> [<input>]"],
        ),
        "rename" => s(
            "-s --select -p --prefix -x --suffix",
            "-S --slugify -R --replace -f --force",
            All,
            &[
                "-R|--replace <pattern> <replacement> [<input>]",
                "-p|--prefix [<input>]",
                "-x|--suffix [<input>]",
                "-S|--slugify [<input>]",
                "<columns> [<input>]",
            ],
        ),
        "reverse" => s("", "", All, INPUT),
        "run" => s(
            "",
            "-f --file -T --tee",
            HelpOnly,
            &["<pipeline> [<input>]"],
        ),
        "sample" => s(
            "--seed -w --weight -g --groupby",
            "-S --sorted -§ --cursed",
            All,
            &["<sample-size> [<input>]"],
        ),
        "scrape" => s(
            "-e --evaluate -f --evaluate-file --paths --path-column --docs --doc-column --glob \
             -E --encoding -k --keep -I --input-dir -t --threads -u --url-column -F --foreach",
            "-D --stdin-doc -p --parallel",
            All,
            &[
                "(head|urls|article|images) [<inputs>...]",
                "-e|--evaluate [<inputs>...]",
                "-f|--evaluate-file [<inputs>...]",
            ],
        ),
        "search" => s(
            "-L --levenshtein -D --damerau-levenshtein -s --select -f --flag -c --count \
             -R --replace -l --limit -B --before-context -A --after-context -x --pattern-file \
             -t --threads -P --add-pattern -U --unique-matches --sep --patterns \
             --pattern-column --replacement-column --name-column",
            "-e --exact -r --regex -E --empty -N --non-empty -u --url-prefix -i --ignore-case \
             -v --invert-match --every-column --overlapping --left -Z --fast-parser \
             -p --parallel -b --breakdown",
            All,
            &[
                "-N|--non-empty [<input>]",
                "-E|--empty [<input>]",
                "-x|--pattern-file [<input>]",
                "--patterns [<input>]",
                "<pattern> [<input>]",
            ],
        ),
        "select" => s(
            "",
            "-e --evaluate -f --evaluate-file",
            All,
            &["<selection> [<input>]"],
        ),
        "separate" => s(
            "-M --max --into --prefix --too-many",
            "-r --regex -m --match -c --captures -C --all-captures --fixed-width --widths \
             --cuts --offsets -L --lines -k --keep --trim -F --filter",
            All,
            &[
                "-L|--lines <separator> [<input>]",
                "<column> <separator> [<input>]",
            ],
        ),
        "shuffle" => s("--seed", "-e --external", All, INPUT),
        "slice" => s(
            "-s --start --skip -e --end -l --len -i --index -I --indices -L --last \
             -S --start-condition -E --end-condition -B --byte-offset --end-byte",
            "--raw",
            All,
            INPUT,
        ),
        "sort" => s(
            "-s --select -c --count --tmp-dir -m --memory-limit",
            "--check -N --numeric -R --reverse -u --uniq -p --parallel -e --external \
             -z --compress --columns --cells",
            All,
            INPUT,
        ),
        "spark" => s(
            "-T --time -g --groupby -c --category -W --width -H --height --scale -m --min \
             -M --max -S --small-multiples --repeat-x-axis --cols --color -G --gradient \
             -B --background-gradient -V --vertical-gradient -A --aggregate -b --bins \
             -C --cram",
            "--along-rows -D --dist --log --share-scale --hide-names --hide-legend --hide-all \
             -F --flatter -w --wrap -N --show-numbers -P --show-percentages -R --rainbow \
             -z --striped --count --sort",
            NoOutput,
            &["!debate", "--count [<input>]", "<y> [<input>]"],
        ),
        "split" => s(
            "-O --out-dir -S --size -c --chunks -f --filename",
            "--segments",
            NoOutput,
            INPUT,
        ),
        "stats" => s(
            "-s --select --sep -g --groupby -t --threads --cols --color",
            "-R --report -A --all -c --cardinality -q --quartiles -a --approx --nulls \
             -p --parallel",
            All,
            INPUT,
        ),
        "to" => s(
            "--sample-size --strings --dtype -s --select -l --limit --caption",
            "--nulls --omit",
            All,
            &["<format> [<input>]"],
        ),
        "tokenize" => s(
            "-c --column -t --threads -N --ngrams -T --token-type -D --drop -k --keep \
             -m --min-token -M --max-token --stoplist --stemmer -V --vocab --vocab-token \
             --vocab-token-id --sep --ngrams-sep -F --flatmap",
            "-p --parallel --keep-text -S --simple -J --filter-junk -L --lower -U --unidecode \
             --split-hyphens -u --uniq -A --aerated --squeeze",
            All,
            &[
                "words <column> [<input>]",
                "sentences <column> [<input>]",
                "paragraphs <column> [<input>]",
            ],
        ),
        "top" => s(
            "-l --limit -g --groupby -r --rank -t --threads",
            "-R --reverse -L --lexicographic -S --sorted -T --ties -p --parallel",
            All,
            &["<column> [<input>]"],
        ),
        "transform" => s(
            "-r --rename -t --threads",
            "-f --evaluate-file -p --parallel",
            All,
            &["<column> <expression> [<input>]"],
        ),
        "transpose" => s("", "", NoHeaders, INPUT),
        "unpivot" => s(
            "-N --name-column -V --value-column",
            "",
            All,
            &["<columns> [<input>]"],
        ),
        "view" => s(
            "-s --select -t --theme --name -l --limit --cols --color -S --significance \
             -g --groupby -r --right --repeat-headers --reveal-whitespace",
            "-p --pager -A --all -R --rainbow -e --expand -E --sanitize-emojis -I --hide-index \
             -H --hide-headers -M --hide-info -T --tee",
            NoOutput,
            INPUT,
        ),
        "vocab" => s(
            "-T --token -D --doc --sep --tf-weight --k1-value --b-value --chi2-significance \
             -w --window --min-count --G2-significance",
            "--implode -F --forward --distrib --specificity",
            All,
            &[
                "corpus [<input>]",
                "token [<input>]",
                "doc [<input>]",
                "doc-token [<input>]",
                "cooc [<input>]",
            ],
        ),
        "window" => s(
            "-g --groupby -C --along-columns",
            "-S --sorted -O --overwrite",
            All,
            &["<expression> [<input>]"],
        ),
        _ => return None,
    })
}

// ------------------------------------------------------------------ parsing

/// Options as given, with their values (an attached value is a word of its own).
type Flags = Vec<(String, Option<Word>)>;

/// docopt's option parsing: `-abc` clusters, `-l5` / `-l 5`, `--long=v` / `--long v`,
/// options anywhere, `--` ends them, `-` is an operand. `None` for an option the
/// subcommand doesn't have (also one only known at runtime), a switch given a value, a
/// value missing.
fn parse<'a>(words: &'a [Word], spec: &Spec) -> Option<(Flags, Vec<&'a Word>, Vec<usize>)> {
    let mut flags: Flags = Vec::new();
    // Where the extra words of an option value that may split would stand.
    let mut split_values = Vec::new();
    let mut operands = Vec::new();
    let mut i = 0;
    let mut only_operands = false;
    while let Some(w) = words.get(i) {
        i += 1;
        let t = w.text.as_str();
        if only_operands || t == "-" || !t.starts_with('-') {
            operands.push(w);
            continue;
        }
        if t == "--" {
            only_operands = true;
            continue;
        }
        if let Some(long) = t.strip_prefix("--") {
            let (name, attached) = match long.split_once('=') {
                Some((n, v)) => (format!("--{n}"), Some(part(w, v))),
                None => (t.to_string(), None),
            };
            match (spec.takes_value(&name)?, attached) {
                (true, Some(v)) => {
                    if may_split(&v) {
                        split_values.push(operands.len());
                    }
                    flags.push((name, Some(v)));
                }
                (true, None) => {
                    let v = words.get(i)?;
                    if may_split(v) {
                        split_values.push(operands.len());
                    }
                    flags.push((name, Some(v.clone())));
                    i += 1;
                }
                (false, Some(_)) => return None,
                (false, None) => flags.push((name, None)),
            }
            continue;
        }
        let rest = &t[1..];
        for (at, c) in rest.char_indices() {
            let name = format!("-{c}");
            if spec.takes_value(&name)? {
                let attached = &rest[at + c.len_utf8()..];
                let v = if attached.is_empty() {
                    i += 1;
                    words.get(i - 1)?.clone()
                } else {
                    part(w, attached)
                };
                if may_split(&v) {
                    split_values.push(operands.len());
                }
                flags.push((name, Some(v)));
                break;
            }
            flags.push((name, None));
        }
    }
    Some((flags, operands, split_values))
}

/// A value attached to its option's word.
fn part(w: &Word, text: &str) -> Word {
    Word {
        text: text.to_string(),
        dynamic: w.dynamic,
        glob: w.glob,
        braces: w.braces,
        quoted: w.quoted,
        span: w.span,
    }
}

/// Stands for an extra word in [`assign`]: it fits any slot, also a literal.
const EXTRA: &str = "\0";

/// The operands by name, from the first usage line they fit (docopt's rule): its
/// literals match, the options it requires are given (and, for a `!` line, no others),
/// and the count fits. Also: the line's index, and where its `[<x>...]` starts.
type Fit<'a> = (usize, Vec<(&'static str, &'a Word)>, Option<usize>);

fn fit<'a>(usage: &[&'static str], operands: &[&'a Word], flags: &Flags) -> Option<Fit<'a>> {
    'lines: for (index, line) in usage.iter().enumerate() {
        let (strict, line) = match line.strip_prefix('!') {
            Some(l) => (true, l),
            None => (false, *line),
        };
        let mut out = Vec::new();
        let mut rest = operands.iter().copied();
        let mut required: Vec<&str> = Vec::new();
        let mut many_from = None;
        for el in line.split_whitespace() {
            if el.starts_with('-') {
                let names: Vec<&str> = el.split('|').collect();
                if !flags.iter().any(|(f, _)| names.contains(&f.as_str())) {
                    continue 'lines;
                }
                required.extend(names);
            } else if let Some(name) = el.strip_prefix("[<").and_then(|e| e.strip_suffix(">...]")) {
                many_from = Some(out.len());
                out.extend(rest.by_ref().map(|w| (name, w)));
            } else if let Some(name) = el.strip_prefix("[<").and_then(|e| e.strip_suffix(">]")) {
                if let Some(w) = rest.next() {
                    out.push((name, w));
                }
            } else if let Some(name) = el.strip_prefix('<').and_then(|e| e.strip_suffix('>')) {
                let Some(w) = rest.next() else {
                    continue 'lines;
                };
                out.push((name, w));
            } else {
                let alts = el.trim_start_matches('(').trim_end_matches(')');
                match rest.next() {
                    Some(w)
                        if w.text == EXTRA
                            || (!w.dynamic && alts.split('|').any(|a| a == w.text)) =>
                    {
                        out.push(("", w));
                    }
                    _ => continue 'lines,
                }
            }
        }
        if rest.next().is_some()
            || (strict && flags.iter().any(|(f, _)| !required.contains(&f.as_str())))
        {
            continue;
        }
        return Some((index, out, many_from));
    }
    None
}

/// The operands by name ([`fit`]). A word the shell may turn into several — an operand,
/// or an option's value, whose extra words become operands where it stands — must not
/// change what xan does: with one to five more words there, no usage line may fit, or
/// they stay among the files of the same line's `[<x>...]`. Otherwise `None`.
fn assign<'a>(
    usage: &[&'static str],
    operands: &[&'a Word],
    flags: &Flags,
    split_values: &[usize],
    span: Span,
) -> Option<Vec<(&'static str, &'a Word)>> {
    let (line, out, many_from) = fit(usage, operands, flags)?;
    let extra = Word {
        text: EXTRA.into(),
        dynamic: false,
        glob: false,
        braces: false,
        quoted: false,
        span,
    };
    // (where the extra words go, whether they stay files of the `[<x>...]`)
    let mut splits: Vec<(usize, bool)> = operands
        .iter()
        .enumerate()
        .filter(|(_, w)| may_split(w))
        .map(|(i, _)| (i + 1, many_from.is_some_and(|m| i >= m)))
        .collect();
    splits.extend(split_values.iter().map(|&at| (at, false)));
    for (at, in_many) in splits {
        for n in 1..=5 {
            let mut more: Vec<&Word> = operands.to_vec();
            more.splice(at..at, std::iter::repeat_n(&extra, n));
            if let Some((other, _, _)) = fit(usage, &more, flags)
                && !(in_many && other == line)
            {
                return None;
            }
        }
    }
    Some(out)
}

// ------------------------------------------------------------------ describing

struct X<'a> {
    cx: &'a Cx<'a>,
    /// The subcommand's name in the tables, and as written.
    name: &'static str,
    sub: &'a str,
    flags: Flags,
    pos: Vec<(&'static str, &'a Word)>,
    args: &'a [Word],
}

impl X<'_> {
    fn has(&self, names: &[&str]) -> bool {
        self.flags.iter().any(|(f, _)| names.contains(&f.as_str()))
    }

    /// The last value given for one of `names`.
    fn value(&self, names: &[&str]) -> Option<Word> {
        self.flags
            .iter()
            .rev()
            .find(|(f, _)| names.contains(&f.as_str()))
            .and_then(|(_, w)| w.clone())
    }

    fn values(&self, names: &[&str]) -> Vec<Word> {
        self.flags
            .iter()
            .filter(|(f, _)| names.contains(&f.as_str()))
            .filter_map(|(_, w)| w.clone())
            .collect()
    }

    fn one(&self, name: &str) -> Option<&Word> {
        self.pos.iter().find(|(n, _)| *n == name).map(|(_, w)| *w)
    }

    fn all(&self, name: &str) -> Vec<&Word> {
        self.pos
            .iter()
            .filter(|(n, _)| *n == name)
            .map(|(_, w)| *w)
            .collect()
    }

    /// The operand in backticks (a column, a value), or nothing. Blanks stay visible.
    fn q(&self, name: &str) -> String {
        self.one(name)
            .map(|w| {
                if w.text.trim().is_empty() {
                    format!("`{}`", w.text)
                } else {
                    q(&w.text)
                }
            })
            .unwrap_or_default()
    }

    /// The literal of the usage line (`rows`, `adj`, `words`).
    fn literal(&self) -> Option<&str> {
        self.one("").map(|w| w.text.as_str())
    }

    /// A file operand or option value as shown: `-` is the standard input.
    fn shown(&self, w: &Word) -> String {
        if is_dash(w) {
            return match &self.cx.io.stdin {
                Stdin::File(f) => f.text.clone(),
                Stdin::Text(_) => "the given text".into(),
                Stdin::Pipe | Stdin::Terminal => "the input".into(),
            };
        }
        self.cx.show(w)
    }

    fn read(&self, w: &Word) -> Target {
        if is_dash(w) {
            self.cx.stdin_target()
        } else {
            self.cx.target(w)
        }
    }

    /// The tables: the `<input>` / `<inputs>` operands (none: the standard input).
    fn tables(&self) -> Vec<&Word> {
        let mut t = self.all("input");
        t.extend(self.all("inputs"));
        t
    }

    /// The tables as a phrase; `None` when they come from the previous stage.
    fn source(&self, tables: &[&Word]) -> Option<String> {
        if tables.is_empty() {
            return match &self.cx.io.stdin {
                Stdin::Pipe | Stdin::Terminal => None,
                Stdin::File(f) => Some(f.text.clone()),
                Stdin::Text(_) => Some("the given text".into()),
            };
        }
        Some(list(tables.iter().map(|w| self.shown(w)).collect()))
    }

    fn table_inputs(&self, tables: &[&Word]) -> Vec<Target> {
        if tables.is_empty() {
            return vec![self.cx.stdin_target()];
        }
        tables.iter().map(|w| self.read(w)).collect()
    }
}

fn is_dash(w: &Word) -> bool {
    w.text == "-" && !w.dynamic
}

/// What a subcommand does, before `-o` and its expressions are looked at.
struct D {
    category: Category,
    phrase: String,
    inputs: Vec<Target>,
    /// Files it writes itself (besides `-o`).
    outputs: Vec<Target>,
    /// Expressions it evaluates (checked for commands and file access).
    exprs: Vec<Word>,
    /// Code it runs whose effects are not known: (language, source).
    code: Option<(&'static str, Option<String>)>,
    /// Its result goes to stdout (else into files only).
    stdout: bool,
}

impl D {
    fn new(category: Category, phrase: String, inputs: Vec<Target>) -> Self {
        Self {
            category,
            phrase,
            inputs,
            outputs: Vec::new(),
            exprs: Vec::new(),
            code: None,
            stdout: true,
        }
    }

    fn expr(mut self, w: Option<Word>) -> Self {
        self.exprs.extend(w);
        self
    }

    /// Files named by options (`--stoplist`, `--nodes`, …), read first.
    fn reads(mut self, x: &X, names: &[&str]) -> Self {
        let mut read: Vec<Target> = x.values(names).iter().map(|w| x.read(w)).collect();
        read.append(&mut self.inputs);
        self.inputs = read;
        self
    }

    /// An expression to check, or the file it is read from: code shlens can't see.
    fn with(mut self, x: &X, e: &Expr) -> Self {
        match e {
            Expr::Text(w) => self.exprs.push(w.clone()),
            Expr::File(f) => {
                self.inputs.insert(0, x.read(f));
                self.code = Some(("xan", None));
            }
        }
        self
    }
}

/// A table operation: "count rows in X", the tables or the standard input as inputs.
fn tab(x: &X, phrase: impl FnOnce(Option<String>) -> String) -> D {
    let tables = x.tables();
    D::new(
        Category::Query,
        phrase(x.source(&tables)),
        x.table_inputs(&tables),
    )
}

/// `prep X`, or nothing.
fn of(prep: &str, source: Option<String>) -> String {
    suffix(prep, source)
}

/// The tables as the object of a phrase: "the input" when they are piped in.
fn obj(source: Option<String>) -> String {
    source.unwrap_or_else(|| "the input".into())
}

/// An expression operand, or the file it is read from (`-f`).
enum Expr {
    Text(Word),
    File(Word),
}

impl Expr {
    fn of(x: &X, operand: &str, from_file: bool) -> Option<Self> {
        let w = x.one(operand)?.clone();
        Some(if from_file {
            Self::File(w)
        } else {
            Self::Text(w)
        })
    }

    /// "`expr`" or "the expression in f".
    fn phrase(&self, x: &X) -> String {
        match self {
            Self::Text(w) => q(&w.text),
            Self::File(f) => format!("the expression in {}", x.shown(f)),
        }
    }
}

fn commands(x: &X, name: &str) -> Option<D> {
    let file_switch = x.has(&["-f", "--evaluate-file"]);
    let limit = || x.value(&["-l", "--limit"]).map_or("10".into(), |w| w.text);
    Some(match name {
        "count" => tab(x, |s| format!("count rows{}", of("in", s))),
        "headers" => tab(x, |s| format!("show the column names{}", of("in", s))),
        "view" => tab(x, |s| match s {
            Some(f) => format!("show {f} as a table"),
            None => "show the table".into(),
        }),
        "flatten" => tab(x, |s| {
            format!("show each row{} field by field", of("of", s))
        }),
        "hist" => tab(x, |s| format!("draw a histogram{}", of("of", s))),
        // `--green-hills` draws a landscape instead.
        "heatmap" if x.has(&["--green-hills"]) => return None,
        "heatmap" => tab(x, |s| format!("draw a heatmap{}", of("of", s))),
        "plot" => {
            let what = match x.one("y") {
                Some(y) => format!("{} against {}", q(&y.text), x.q("x")),
                None => format!("row counts by {}", x.q("x")),
            };
            tab(x, |s| format!("plot {what}{}", of("from", s)))
        }
        // `spark debate` prints a love letter to CSV.
        "spark" if x.literal() == Some("debate") => return None,
        "spark" => {
            let what = match x.one("y") {
                Some(y) => q(&y.text),
                None => "row counts".into(),
            };
            tab(x, |s| format!("draw sparklines of {what}{}", of("from", s)))
        }
        "progress" => tab(x, |s| {
            format!("show a progress bar while reading {}", obj(s))
        }),
        "search" => search(x)?,
        "filter" => {
            let e = Expr::of(x, "expression", file_switch)?;
            let verb = if x.has(&["-v", "--invert-match"]) {
                "drop"
            } else {
                "filter"
            };
            tab(x, |s| {
                format!("{verb} rows{}: {}", of("of", s), e.phrase(x))
            })
            .with(x, &e)
        }
        "head" => tab(x, |s| {
            format!("show the first {} rows{}", limit(), of("of", s))
        }),
        "tail" => tab(x, |s| {
            format!("show the last {} rows{}", limit(), of("of", s))
        }),
        "slice" => tab(x, |s| format!("take a slice of rows{}", of("of", s)))
            .expr(x.value(&["-S", "--start-condition"]))
            .expr(x.value(&["-E", "--end-condition"])),
        "top" => tab(x, |s| {
            format!(
                "find the top {} rows{} by {}",
                limit(),
                of("of", s),
                x.q("column")
            )
        }),
        "sample" => tab(x, |s| {
            format!(
                "sample {} rows{}",
                x.one("sample-size").map_or("", |w| w.text.as_str()),
                of("of", s)
            )
        }),
        "bisect" => {
            let input = x.one("input")?;
            D::new(
                Category::Query,
                format!(
                    "binary-search {} for {} in {}",
                    x.shown(input),
                    x.q("value"),
                    x.q("column")
                ),
                vec![x.read(input)],
            )
        }
        "sort" => {
            if x.has(&["--check"]) {
                tab(x, |s| format!("check whether {} is sorted", obj(s)))
            } else if x.has(&["--columns"]) {
                tab(x, |s| format!("sort the columns{} by name", of("of", s)))
            } else if x.has(&["--cells"]) {
                tab(x, |s| format!("sort the cells of each row{}", of("of", s)))
            } else {
                let by = x
                    .value(&["-s", "--select"])
                    .map(|s| format!(" by {}", q(&s.text)))
                    .unwrap_or_default();
                tab(x, |s| format!("sort rows{}{by}", of("of", s)))
            }
        }
        "dedup" => if x.has(&["--check"]) {
            tab(x, |s| format!("check {} for duplicate rows", obj(s)))
        } else if x.has(&["-k", "--keep-duplicates"]) {
            tab(x, |s| {
                format!("keep only the duplicate rows{}", of("of", s))
            })
        } else {
            tab(x, |s| format!("remove duplicate rows{}", of("from", s)))
        }
        .expr(x.value(&["-C", "--choose"])),
        "shuffle" => tab(x, |s| format!("shuffle the rows{}", of("of", s))),
        "frequency" => tab(x, |s| format!("count values{}{}", selected(x), of("in", s))),
        "groupby" => {
            let e = x.one("expression")?.clone();
            tab(x, |s| {
                format!(
                    "aggregate rows{} by {}: {}",
                    of("of", s),
                    x.q("columns"),
                    q(&e.text)
                )
            })
            .expr(Some(e))
            .expr(x.value(&["-T", "--total"]))
        }
        "stats" => tab(x, |s| format!("compute column statistics{}", of("of", s))),
        "agg" => {
            let e = x.one("expression")?.clone();
            tab(x, |s| {
                format!("aggregate rows{}: {}", of("of", s), q(&e.text))
            })
            .expr(Some(e))
        }
        "bins" => tab(x, |s| {
            format!("bin the values{}{}", selected(x), of("in", s))
        }),
        "window" => {
            let e = x.one("expression")?.clone();
            tab(x, |s| {
                format!(
                    "compute window aggregations{}: {}",
                    of("over", s),
                    q(&e.text)
                )
            })
            .expr(Some(e))
        }
        "cat" => {
            let what = if x.literal()? == "rows" {
                "the rows of"
            } else {
                "the columns of"
            };
            let (files, inputs) = listed(x, what)?;
            preprocessed(
                x,
                D::new(Category::Query, format!("concatenate {files}"), inputs),
            )
        }
        "join" => join(x)?,
        "merge" => {
            let (files, inputs) = listed(x, "the sorted rows of")?;
            D::new(Category::Query, format!("merge {files}"), inputs)
        }
        "select" if x.has(&["-e", "--evaluate"]) || file_switch => {
            let e = Expr::of(x, "selection", file_switch)?;
            tab(x, |s| {
                format!("compute columns{}: {}", of("from", s), e.phrase(x))
            })
            .with(x, &e)
        }
        "select" => tab(x, |s| {
            format!("select columns {}{}", x.q("selection"), of("of", s))
        }),
        "drop" => tab(x, |s| {
            format!("drop columns {}{}", x.q("selection"), of("of", s))
        }),
        "map" => {
            let e = Expr::of(x, "expression", file_switch)?;
            tab(x, |s| {
                format!("add computed columns{}: {}", of("to", s), e.phrase(x))
            })
            .with(x, &e)
        }
        "transform" => {
            let e = Expr::of(x, "expression", file_switch)?;
            tab(x, |s| {
                format!(
                    "transform column {}{}: {}",
                    x.q("column"),
                    of("of", s),
                    e.phrase(x)
                )
            })
            .with(x, &e)
        }
        "enum" => tab(x, |s| format!("number the rows{}", of("of", s))),
        "fill" => tab(x, |s| format!("fill empty cells{}", of("of", s))),
        "complete" if x.has(&["--check"]) => tab(x, |s| {
            format!("check {} for missing {} values", obj(s), x.q("column"))
        }),
        "complete" => tab(x, |s| {
            format!("add missing {} values{}", x.q("column"), of("to", s))
        }),
        "blank" => tab(x, |s| format!("blank down repeated values{}", of("in", s))),
        "separate" => match x.one("column") {
            Some(c) => tab(x, |s| {
                format!(
                    "split column {}{} at {}",
                    q(&c.text),
                    of("of", s),
                    x.q("separator")
                )
            }),
            None => tab(x, |s| {
                format!("split the lines{} at {}", of("of", s), x.q("separator"))
            }),
        },
        "behead" => tab(x, |s| format!("drop the header row{}", of("of", s))),
        "rename" => tab(x, |s| format!("rename the columns{}", of("of", s))),
        "input" => tab(x, |s| format!("read {} as CSV", obj(s))),
        "fixlengths" => tab(x, |s| {
            format!("make all rows{} the same length", of("of", s))
        }),
        "fmt" if x.has(&["-i", "--in-place"]) => {
            // From stdin xan refuses.
            let input = x.one("input").filter(|w| !is_dash(w))?;
            let mut d = D::new(
                Category::Edit,
                format!("change the CSV format of {} in place", x.shown(input)),
                vec![x.read(input)],
            );
            d.outputs = vec![x.read(input)];
            d.stdout = false;
            d
        }
        "fmt" => tab(x, |s| format!("change the CSV format{}", of("of", s))),
        "explode" => {
            let d = tab(x, |s| {
                format!(
                    "split the cells of {}{} into rows",
                    x.q("columns"),
                    of("in", s)
                )
            })
            .expr(x.value(&["-e", "--evaluate"]));
            match x.value(&["-f", "--evaluate-file"]) {
                Some(f) => d.with(x, &Expr::File(f)),
                None => d,
            }
        }
        "implode" => tab(x, |s| {
            format!(
                "join consecutive rows{} that differ in {}",
                of("of", s),
                x.q("columns")
            )
        }),
        "from" if x.has(&["--list-sheets"]) => {
            tab(x, |s| format!("list the sheets{}", of("of", s)))
        }
        "from" => {
            let from = x
                .value(&["-f", "--format"])
                .map(|f| format!(" from {}", q(&f.text)))
                .unwrap_or_default();
            tab(x, |s| format!("convert {}{from} to CSV", obj(s)))
        }
        "to" => tab(x, |s| format!("convert {} to {}", obj(s), x.q("format"))),
        "scrape" => scrape(x)?,
        "reverse" => tab(x, |s| format!("reverse the rows{}", of("of", s))),
        "transpose" => tab(x, |s| format!("transpose {}", obj(s))),
        "pivot" => match x.one("expr") {
            Some(e) => tab(x, |s| {
                format!(
                    "pivot the values of {}{} into columns: {}",
                    x.q("columns"),
                    of("in", s),
                    q(&e.text)
                )
            })
            .expr(Some(e.clone())),
            None => tab(x, |s| format!("pivot {}", obj(s))),
        },
        "unpivot" => tab(x, |s| {
            format!(
                "turn the columns {}{} into rows",
                x.q("columns"),
                of("of", s)
            )
        }),
        "split" => split(x)?,
        "partition" => {
            let (dir, target) = folder(x)?;
            let mut d = tab(x, |s| {
                format!(
                    "split {} into one file per {} value in {dir}",
                    obj(s),
                    x.q("column")
                )
            });
            d.category = Category::Write;
            d.outputs = vec![target];
            d.stdout = false;
            d
        }
        "parallel" => parallel(x)?,
        "range" => {
            let start = x.value(&["-s", "--start"]).map_or("0".into(), |w| w.text);
            D::new(
                Category::Print,
                format!(
                    "print the numbers {start} to {} as a table",
                    x.one("end")?.text
                ),
                Vec::new(),
            )
        }
        "tokenize" => {
            let unit = x.literal()?.to_string();
            tab(x, |s| {
                format!("split {}{} into {unit}", x.q("column"), of("of", s))
            })
            .expr(x.value(&["-F", "--flatmap"]))
            .reads(x, &["--stoplist", "-V", "--vocab"])
        }
        "vocab" => {
            let what = match x.literal()? {
                "corpus" => "compute corpus statistics",
                "token" => "compute token statistics",
                "doc" => "compute document statistics",
                "doc-token" => "compute token statistics per document",
                _ => "compute token co-occurrences",
            };
            tab(x, |s| format!("{what}{}", of("of", s)))
        }
        "matrix" => match x.literal()? {
            "adj" => tab(x, |s| {
                format!(
                    "build the adjacency matrix of {} to {}{}",
                    x.q("source"),
                    x.q("target"),
                    of("in", s)
                )
            }),
            "count" => tab(x, |s| {
                format!(
                    "count the pairs of {} and {}{} as a matrix",
                    x.q("x"),
                    x.q("y"),
                    of("in", s)
                )
            }),
            _ => tab(x, |s| {
                format!("compute the correlation matrix{}", of("of", s))
            }),
        },
        "network" => {
            let what = match x.literal()? {
                "nodelist" => format!("the nodes {}", x.q("node")),
                "edgelist" => format!("the edges from {} to {}", x.q("source"), x.q("target")),
                _ => format!("the parts {} and {}", x.q("part1"), x.q("part2")),
            };
            tab(x, |s| format!("build a network of {what}{}", of("in", s))).reads(x, &["--nodes"])
        }
        "cluster" => tab(x, |s| {
            format!("cluster similar values of {}{}", x.q("column"), of("in", s))
        })
        .expr(x.value(&["-k", "--key"])),
        "run" => run(x)?,
        "eval" => {
            let e = x.one("expr")?.clone();
            D::new(
                Category::Query,
                format!("evaluate the xan expression {}", q(&e.text)),
                Vec::new(),
            )
            .expr(Some(e))
        }
        "help" if x.has(&["-O", "--open"]) => {
            let mut d = D::new(
                Category::Other,
                format!("open the xan docs on {} in a browser", q(x.literal()?)),
                Vec::new(),
            );
            d.stdout = false;
            d
        }
        "help" => D::new(
            Category::Print,
            format!("show the xan help on {}", q(x.literal()?)),
            Vec::new(),
        ),
        "completions" => D::new(
            Category::Print,
            format!("print the {} completion script of xan", x.literal()?),
            Vec::new(),
        ),
        _ => return None,
    })
}

/// " of `cols`" for `-s`.
fn selected(x: &X) -> String {
    x.value(&["-s", "--select"])
        .map(|s| format!(" of {}", q(&s.text)))
        .unwrap_or_default()
}

/// `search`: patterns (an operand and `-P`, a file of one or of many), empty or
/// non-empty cells; it keeps, drops or replaces.
fn search(x: &X) -> Option<D> {
    let tables = x.tables();
    let src = x.source(&tables);
    let mut inputs = Vec::new();
    // Pattern files: whichever usage line, xan reads what is given.
    for f in x.values(&["-x", "--pattern-file", "--patterns"]) {
        inputs.push(x.read(&f));
    }
    let pats = if let Some(p) = x.one("pattern") {
        let mut pats = vec![q(&p.text)];
        pats.extend(
            x.values(&["-P", "--add-pattern"])
                .iter()
                .map(|w| q(&w.text)),
        );
        list(pats)
    } else if x.has(&["-N", "--non-empty"]) {
        "non-empty cells".into()
    } else if x.has(&["-E", "--empty"]) {
        "empty cells".into()
    } else if let Some(f) = x.value(&["-x", "--pattern-file"]) {
        format!("the pattern in {}", x.shown(&f))
    } else {
        format!("the patterns in {}", x.shown(&x.value(&["--patterns"])?))
    };
    let phrase = match x.value(&["-R", "--replace"]) {
        Some(r) => format!("replace {pats} with {}{}", q(&r.text), of("in", src)),
        None if x.has(&["-v", "--invert-match"]) => {
            format!("drop rows{} matching {pats}", of("of", src))
        }
        None => format!("search rows{} for {pats}", of("of", src)),
    };
    inputs.extend(x.table_inputs(&tables));
    Some(D::new(Category::Query, phrase, inputs))
}

/// The files of `cat` and `merge` (operands, `--paths`, `--glob`): "`what` a.csv and
/// b.csv", and the inputs.
fn listed(x: &X, what: &str) -> Option<(String, Vec<Target>)> {
    let tables = x.tables();
    Some(
        match (
            tables.is_empty(),
            x.value(&["--paths"]),
            x.value(&["--glob"]),
        ) {
            (_, None, None) => (
                format!("{what} {}", obj(x.source(&tables))),
                x.table_inputs(&tables),
            ),
            (true, Some(p), None) => (
                format!("{what} the files listed in {}", x.shown(&p)),
                vec![x.read(&p)],
            ),
            (true, None, Some(g)) => (
                format!("{what} the files matching {}", q(&g.text)),
                vec![glob_target(x, &g)],
            ),
            // xan refuses files given in more than one way.
            _ => return None,
        },
    )
}

/// A `--glob` pattern as a path that stands for the files it matches.
fn glob_target(x: &X, g: &Word) -> Target {
    Target::Path {
        path: g.text.clone(),
        resolved: path::join(x.cx.cmd.cwd.as_deref(), &g.text),
        glob: true,
        dynamic: g.dynamic,
    }
}

/// The preprocessing of `cat` and `parallel`, run on each file first: xan commands
/// (`-P`), shell commands (`-H`), a xan script (`--run`).
fn preprocessed(x: &X, mut d: D) -> D {
    let (note, code) = if let Some(p) = x.value(&["-H", "--shell-preprocess"]) {
        (
            format!("each file run through {} first", q(&p.text)),
            ("sh", p),
        )
    } else if let Some(p) = x.value(&["-P", "--preprocess"]) {
        (
            format!("each file run through xan {} first", q(&p.text)),
            ("xan", p),
        )
    } else if let Some(r) = x.value(&["--run"]) {
        d.inputs.insert(0, x.read(&r));
        d.phrase.push_str(&format!(
            ", each file run through the xan script {} first",
            x.shown(&r)
        ));
        d.code = Some(("xan", None));
        return d;
    } else {
        return d;
    };
    d.phrase.push_str(&format!(", {note}"));
    let (language, source) = code;
    d.code = Some((language, (!source.dynamic).then_some(source.text)));
    d
}

fn join(x: &X) -> Option<D> {
    let (a, b) = (x.one("input1")?, x.one("input2")?);
    let (sa, sb) = (x.shown(a), x.shown(b));
    let phrase = if x.one("columns1").is_some() {
        format!(
            "join {sa} on {} with {sb} on {}",
            x.q("columns1"),
            x.q("columns2")
        )
    } else if x.one("columns").is_some() {
        format!("join {sa} and {sb} on {}", x.q("columns"))
    } else {
        format!("join every row of {sa} with every row of {sb}")
    };
    Some(D::new(Category::Query, phrase, vec![x.read(a), x.read(b)]))
}

/// `scrape`: HTML files (operands, relative to `-I`), the files listed in `--paths`, the
/// documents in a column of `--docs`, `--glob`, or stdin (`-D`); a builtin scraper or an
/// expression (`-e`, `-f`).
fn scrape(x: &X) -> Option<D> {
    let inputs = x.all("inputs");
    let dir = x.value(&["-I", "--input-dir"]);
    let (docs, targets) = match (
        inputs.is_empty(),
        x.value(&["--paths"]),
        x.value(&["--docs"]),
        x.value(&["--glob"]),
        x.has(&["-D", "--stdin-doc"]),
    ) {
        (false, None, None, None, false) => {
            let paths: Vec<Word> = inputs
                .iter()
                .map(|w| match &dir {
                    Some(d) if !w.text.starts_with('/') => Word {
                        text: format!("{}/{}", d.text.trim_end_matches('/'), w.text),
                        dynamic: w.dynamic || d.dynamic,
                        glob: w.glob,
                        braces: w.braces,
                        quoted: w.quoted,
                        span: w.span,
                    },
                    _ => (*w).clone(),
                })
                .collect();
            (
                list(paths.iter().map(|w| x.cx.show(w)).collect()),
                paths.iter().map(|w| x.cx.target(w)).collect(),
            )
        }
        (true, Some(p), None, None, false) => (
            format!("the files listed in {}", x.shown(&p)),
            vec![x.read(&p)],
        ),
        (true, None, Some(d), None, false) => (
            format!("the documents in {}", x.shown(&d)),
            vec![x.read(&d)],
        ),
        (true, None, None, Some(g), false) => (
            format!("the files matching {}", q(&g.text)),
            vec![glob_target(x, &g)],
        ),
        (true, None, None, None, true) => (obj(x.source(&[])), vec![x.cx.stdin_target()]),
        // None at all, or several ways: xan refuses.
        _ => return None,
    };
    let phrase = match (x.literal(), x.value(&["-e", "--evaluate"])) {
        (Some(l), _) => format!("scrape {} from {docs}", q(l)),
        (None, Some(e)) => format!("scrape {docs} with {}", q(&e.text)),
        (None, None) => format!(
            "scrape {docs} with the scraper in {}",
            x.shown(&x.value(&["-f", "--evaluate-file"])?)
        ),
    };
    let d = D::new(Category::Query, phrase, targets).expr(x.value(&["-e", "--evaluate"]));
    Some(match x.value(&["-f", "--evaluate-file"]) {
        Some(f) => d.with(x, &Expr::File(f)),
        None => d,
    })
}

/// The folder `split` and `partition` write into (`-O`, else the current one), as shown
/// and as a target. `None` when the file name template has a folder of its own, or not
/// exactly one `{}` (xan refuses it).
fn folder(x: &X) -> Option<(String, Target)> {
    if x.value(&["-f", "--filename"])
        .is_some_and(|t| t.dynamic || t.text.contains('/') || t.text.matches("{}").count() != 1)
    {
        return None;
    }
    let dir = x.value(&["-O", "--out-dir"]).unwrap_or_else(|| Word {
        text: ".".into(),
        dynamic: false,
        glob: false,
        braces: false,
        quoted: false,
        span: x.cx.cmd.span,
    });
    Some((x.cx.show(&dir), x.cx.target(&dir)))
}

fn split(x: &X) -> Option<D> {
    let chunks = x.value(&["-c", "--chunks"]);
    if let Some(c) = &chunks
        && x.has(&["--segments"])
    {
        return Some(tab(x, |s| {
            format!("find the byte offsets of {} chunks of {}", c.text, obj(s))
        }));
    }
    let how = match (&chunks, x.value(&["-S", "--size"])) {
        (Some(c), _) => format!("{} files", c.text),
        (None, Some(s)) => format!("files of {} rows", s.text),
        (None, None) => "files of 4096 rows".into(),
    };
    let (dir, target) = folder(x)?;
    let mut d = tab(x, |s| format!("split {} into {how} in {dir}", obj(s)));
    d.category = Category::Write;
    d.outputs = vec![target];
    d.stdout = false;
    Some(d)
}

fn parallel(x: &X) -> Option<D> {
    let inputs = x.all("inputs");
    let (files, targets) = match (inputs.is_empty(), x.value(&["--glob"])) {
        (false, None) => (
            list(inputs.iter().map(|w| x.shown(w)).collect()),
            inputs.iter().map(|w| x.read(w)).collect(),
        ),
        (true, Some(g)) => (
            format!("the files matching {}", q(&g.text)),
            vec![glob_target(x, &g)],
        ),
        // The paths come on stdin, one per line (or in a CSV column).
        (true, None) => {
            let from = match &x.cx.io.stdin {
                Stdin::File(f) => format!(" in {}", f.text),
                _ => String::new(),
            };
            (format!("each file listed{from}"), vec![x.cx.stdin_target()])
        }
        (false, Some(_)) => return None,
    };
    let mut exprs = Vec::new();
    let phrase = match x.literal()? {
        "count" => format!("count rows of {files} in parallel"),
        "cat" => format!("concatenate the rows of {files} in parallel"),
        "freq" => format!("count values of {files} in parallel"),
        "stats" => format!("compute column statistics of {files} in parallel"),
        "agg" => {
            let e = x.one("expr")?;
            exprs.push(e.clone());
            format!("aggregate rows of {files} in parallel: {}", q(&e.text))
        }
        "groupby" => {
            let e = x.one("expr")?;
            exprs.push(e.clone());
            format!(
                "aggregate rows of {files} by {} in parallel: {}",
                x.q("group"),
                q(&e.text)
            )
        }
        "top" => format!(
            "find the top rows of {files} by {} in parallel",
            x.q("column")
        ),
        _ => {
            // `map`: a file next to each input, named by the template. xan refuses a
            // template without exactly one `{}`, and `map` without preprocessing.
            let t = x.one("template")?;
            if t.dynamic
                || t.text.matches("{}").count() != 1
                || t.text.starts_with('~')
                || !x.has(&["-P", "--preprocess", "-H", "--shell-preprocess", "--run"])
            {
                return None;
            }
            let mut d = D::new(
                Category::Write,
                format!("write {} next to each of {files}", q(&t.text)),
                targets,
            );
            d.outputs = mapped(x, t, &inputs);
            d.stdout = false;
            return Some(preprocessed(x, d));
        }
    };
    let mut d = D::new(Category::Query, phrase, targets);
    d.exprs = exprs;
    Some(preprocessed(x, d))
}

/// The files `parallel map` writes, for the inputs whose names are known: the template
/// (exactly one `{}`, which stands for the input's name up to its first dot, also an
/// empty one) joined to the input's folder, so an absolute template stays as it is.
/// xan resolves the input's links first: a linked file writes next to its target, which
/// shlens can't see.
fn mapped(x: &X, template: &Word, inputs: &[&Word]) -> Vec<Target> {
    inputs
        .iter()
        .filter(|w| !w.dynamic && !w.may_split() && !is_dash(w))
        .map(|w| {
            let (dir, file) = match w.text.rsplit_once('/') {
                Some(("", f)) => (Some("/"), f),
                Some((d, f)) => (Some(d), f),
                None => (None, w.text.as_str()),
            };
            let stem = file.split('.').next().unwrap_or_default();
            let name = template.text.replacen("{}", stem, 1);
            let text = match dir {
                _ if name.starts_with('/') => name,
                Some(d) => format!("{}/{name}", d.trim_end_matches('/')),
                None => name,
            };
            x.cx.target(&Word {
                text,
                dynamic: false,
                glob: false,
                braces: false,
                quoted: false,
                span: template.span,
            })
        })
        .collect()
}

/// `xan run`: a pipeline of xan commands, or a script file (`-f`; `-` is stdin), on the
/// input (else stdin).
fn run(x: &X) -> Option<D> {
    let p = x.one("pipeline")?;
    let input = x.one("input");
    let on = of("on", input.map(|i| x.shown(i)));
    let mut inputs = Vec::new();
    let (phrase, source) = if x.has(&["-f", "--file"]) {
        inputs.push(x.read(p));
        (format!("run the xan script {}{on}", x.shown(p)), None)
    } else {
        (
            format!("run the xan pipeline {}{on}", q(&p.text)),
            (!p.dynamic).then(|| p.text.clone()),
        )
    };
    inputs.push(input.map_or_else(|| x.cx.stdin_target(), |i| x.read(i)));
    let mut d = D::new(Category::RunCode, phrase, inputs);
    d.code = Some(("xan", source));
    Some(d)
}

// ------------------------------------------------------------------ expressions

/// What an expression of xan's language does besides computing: whether it calls
/// functions that run commands, write, copy, move or read files.
#[derive(Default)]
struct Effects {
    runs: bool,
    writes: Vec<&'static str>,
    reads: bool,
    /// The files the calls name, read and written.
    read: Vec<File>,
    written: Vec<File>,
}

/// A file of a call: its name when it is a plain string, else the expression.
enum File {
    Named(String),
    Computed(String),
}

/// The file an argument names.
fn file(arg: &str) -> File {
    let t = arg.trim();
    let quote = t.chars().next().filter(|c| matches!(c, '"' | '\'' | '`'));
    let inner = quote.and_then(|q| t.strip_prefix(q)?.strip_suffix(q));
    match (inner, quote) {
        (Some(s), Some(q)) if !s.contains(['\\', q]) => File::Named(s.to_string()),
        _ => File::Computed(t.to_string()),
    }
}

/// The arguments of the call whose `(` is at `open`.
fn arguments(text: &str, open: usize) -> Vec<&str> {
    let mut out = Vec::new();
    let (mut depth, mut start) = (0usize, open + 1);
    let mut quote = None;
    let mut escaped = false;
    for (i, c) in text[open..].char_indices() {
        let i = open + i;
        if let Some(q) = quote {
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == q {
                quote = None;
            }
            continue;
        }
        match c {
            '"' | '\'' | '`' => quote = Some(c),
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    out.push(&text[start..i]);
                    return out;
                }
            }
            ',' if depth == 1 => {
                out.push(&text[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    out.push(&text[start..]);
    out
}

/// Function calls in an expression: a name (any case: xan lowercases it) followed by
/// `(`, also across blanks and `#` comments. Strings are not skipped: a name in one only
/// makes the description say more.
fn effects(text: &str) -> Effects {
    let mut e = Effects::default();
    let b = text.as_bytes();
    let ident = |c: u8| c.is_ascii_alphanumeric() || c == b'_';
    let mut i = 0;
    while i < b.len() {
        if !(b[i].is_ascii_alphabetic() || b[i] == b'_') || (i > 0 && ident(b[i - 1])) {
            i += 1;
            continue;
        }
        let start = i;
        while i < b.len() && ident(b[i]) {
            i += 1;
        }
        let mut j = i;
        if b.get(j) == Some(&b'?') {
            j += 1;
        }
        loop {
            match b.get(j) {
                Some(b' ' | b'\t' | b'\n' | b'\r') => j += 1,
                Some(b'#') => {
                    while b.get(j).is_some_and(|c| *c != b'\n') {
                        j += 1;
                    }
                }
                _ => break,
            }
        }
        if b.get(j) != Some(&b'(') {
            continue;
        }
        match text[start..i].to_ascii_lowercase().as_str() {
            "cmd" | "shell" => e.runs = true,
            // `write(TEXT, PATH)`
            "write" => {
                push(&mut e.writes, "writes files");
                e.written.extend(call_args(text, j).last().map(|a| file(a)));
            }
            // `copy(FROM, TO)`, `move(FROM, TO)`: a moved file is gone.
            name @ ("copy" | "move") => {
                let moves = name == "move";
                push(
                    &mut e.writes,
                    if moves { "moves files" } else { "copies files" },
                );
                let args = call_args(text, j);
                e.written.extend(args.last().map(|a| file(a)));
                if let [from, _, ..] = args.as_slice() {
                    e.read.push(file(from));
                    if moves {
                        e.written.push(file(from));
                    }
                }
            }
            "read" | "read_csv" | "read_json" => e.reads = true,
            _ => {}
        }
    }
    e
}

/// [`arguments`], at most [`MAX_CALL`] bytes of them: a call inside a call inside … would
/// read the rest again at each level.
fn call_args(text: &str, open: usize) -> Vec<&str> {
    let mut end = text.len().min(open + MAX_CALL);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    arguments(&text[..end], open)
}

const MAX_CALL: usize = 2048;

fn push(v: &mut Vec<&'static str>, s: &'static str) {
    if !v.contains(&s) {
        v.push(s);
    }
}

// ------------------------------------------------------------------ the operation

/// `-o` (instead of stdout), what the expressions do, the category and the details.
fn finish(x: &X, d: D) -> Operation {
    let mut notes: Vec<&'static str> = Vec::new();
    let (mut runs, mut writes) = (false, false);
    let (mut named_inputs, mut named_outputs) = (Vec::new(), Vec::new());
    for w in &d.exprs {
        let e = effects(&w.text);
        if e.runs {
            runs = true;
            push(&mut notes, "runs commands");
        }
        for n in e.writes {
            writes = true;
            push(&mut notes, n);
        }
        if e.reads {
            push(&mut notes, "reads files");
        }
        let target = |f: &File| {
            let word = |text: String, dynamic| Word {
                text,
                dynamic,
                glob: false,
                braces: false,
                quoted: true,
                span: w.span,
            };
            x.cx.target(&match f {
                File::Named(name) => word(name.clone(), w.dynamic),
                // Not empty: something is written.
                File::Computed(expr) => word(format!("$({})", super::trunc(expr, 60)), true),
            })
        };
        named_inputs.extend(e.read.iter().map(target));
        for t in e.written.iter().map(target) {
            if !named_outputs.contains(&t) {
                named_outputs.push(t);
            }
        }
    }
    let mut phrase = d.phrase;
    let mut category = d.category;
    let mut outputs = d.outputs;
    // Nothing but a move: what is moved is gone.
    let only_moves = notes == ["moves files"]
        && d.inputs.iter().all(|t| *t == Target::Stdin)
        && !x.has(&["-o", "--output"]);
    if only_moves {
        named_outputs.retain(|t| !named_inputs.contains(t));
        category = Category::Move;
    }
    outputs.extend(named_outputs);
    match x.value(&["-o", "--output"]).filter(|o| !is_dash(o)) {
        Some(o) => {
            // `behead -A` appends to the file.
            let verb = if x.name == "behead" && x.has(&["-A", "--append"]) {
                "append to"
            } else {
                "save to"
            };
            let target = x.cx.target(&o);
            if !outputs.contains(&target) {
                phrase.push_str(&format!(", {verb} {}", x.cx.show(&o)));
                outputs.push(target);
            }
            if matches!(category, Category::Query | Category::Print) {
                category = Category::Write;
            }
        }
        None if d.stdout => outputs.push(Target::Stdout),
        None => {}
    }
    if !notes.is_empty() {
        phrase.push_str(&format!(" ({})", notes.join(", ")));
    }
    if runs || d.code.is_some() {
        category = Category::RunCode;
    } else if writes && matches!(category, Category::Query | Category::Print) {
        category = Category::Write;
    }
    let short = match &d.code {
        Some(_) if x.name == "run" => "run a xan pipeline".to_string(),
        _ => format!("CSV {}", x.sub),
    };
    let details = match d.code {
        Some((language, source)) => Details::Code {
            language: language.into(),
            source,
        },
        None => Details::Query {
            language: "xan".into(),
            expression: x
                .args
                .iter()
                .map(|w| w.text.as_str())
                .collect::<Vec<_>>()
                .join(" "),
        },
    };
    op(category, &phrase, &short)
        .inputs(if only_moves {
            named_inputs
        } else {
            [d.inputs, named_inputs].concat()
        })
        .outputs(outputs)
        .details(details)
}
