//! Media tools: ffmpeg and ffprobe, and ImageMagick (`magick`, `convert`, `identify`,
//! `montage`, `mogrify`). What they read and write is the point: inputs and outputs are
//! told apart by position (ffmpeg: `-i IN … OUT`; ImageMagick: the last image is the
//! output). Pseudo-images (`xc:white`, `info:`), devices and generated sources are no
//! files. Filter graphs of ffmpeg name files too: [`graph_files`].

use super::search::next_value;
use super::system::{help_op, shown, version_op};
use super::{Cx, OpExt, list, may_split, op, q, shell_changes, sub_word};
use crate::ir::{Category, Operation, Target, Word};

pub(super) fn describe(cx: &Cx) -> Option<Operation> {
    match cx.name {
        "ffmpeg" => ffmpeg(cx),
        "ffprobe" => ffprobe(cx),
        "magick" => magick(cx, cx.args),
        "convert" => convert(cx, "convert", cx.args),
        "identify" => identify(cx, cx.args),
        "montage" => montage(cx, cx.args),
        "mogrify" => mogrify(cx, cx.args),
        _ => None,
    }
}

// ------------------------------------------------------------------ ffmpeg

/// ffmpeg's switches: the main options of `ffmpeg -h full` that `ffmpeg -OPT` alone
/// doesn't answer with "Missing argument". Every other option takes a value (the rest of
/// the main options, and every codec and format option). `-noX` turns a switch off.
const FFMPEG_SWITCHES: &[&str] = &[
    "L",
    "accurate_seek",
    "an",
    "auto_conversion_filters",
    "autorotate",
    "autoscale",
    "benchmark",
    "benchmark_all",
    "bitexact",
    "bsfs",
    "buildconf",
    "codecs",
    "colors",
    "copy_unknown",
    "copyinkf",
    "copyts",
    "debug_ts",
    "deinterlace",
    "decoders",
    "demuxers",
    "devices",
    "display_hflip",
    "display_vflip",
    "dispositions",
    "dn",
    "dump",
    "encoders",
    "filters",
    "find_stream_info",
    "fix_sub_duration",
    "fix_sub_duration_heartbeat",
    "force_fps",
    "formats",
    "hex",
    "hide_banner",
    "hwaccels",
    "ignore_unknown",
    "intra",
    "layouts",
    "muxers",
    "n",
    "pix_fmts",
    "print_graphs",
    "protocols",
    "psnr",
    "qphist",
    "re",
    "recast_media",
    "report",
    "sample_fmts",
    "shortest",
    "sinks",
    "sn",
    "sources",
    "start_at_zero",
    "stats",
    "stdin",
    "version",
    "vn",
    "vstats",
    "xerror",
    "y",
];

/// What the information options list.
const FFMPEG_LISTS: &[(&str, &str)] = &[
    ("formats", "formats"),
    ("muxers", "muxers"),
    ("demuxers", "demuxers"),
    ("devices", "devices"),
    ("codecs", "codecs"),
    ("decoders", "decoders"),
    ("encoders", "encoders"),
    ("bsfs", "bitstream filters"),
    ("protocols", "protocols"),
    ("filters", "filters"),
    ("pix_fmts", "pixel formats"),
    ("layouts", "channel layouts"),
    ("sample_fmts", "sample formats"),
    ("dispositions", "stream dispositions"),
    ("colors", "color names"),
    ("hwaccels", "hardware accelerations"),
];

/// Input formats whose "file" is a device or a generated source.
const FFMPEG_DEVICES: &[&str] = &[
    "lavfi",
    "x11grab",
    "v4l2",
    "video4linux2",
    "alsa",
    "pulse",
    "jack",
    "oss",
    "avfoundation",
    "dshow",
    "gdigrab",
    "kmsgrab",
    "fbdev",
    "openal",
    "sndio",
    "decklink",
];

/// One option of ffmpeg / ffprobe: its name (without the stream specifier) and value.
struct FfOption<'a> {
    name: &'a str,
    /// The stream specifier: `v` of `-frames:v`.
    spec: Option<&'a str>,
    value: Option<&'a Word>,
}

/// An option or an operand, in the order given (an option applies to the next input or
/// output).
enum FfItem<'a> {
    Opt(FfOption<'a>),
    Operand(&'a Word),
}

/// Splits ffmpeg-style words: an option not in `switches` takes the next word, whatever
/// it looks like (`-disposition:s:0 -default`, `-itsoffset -0.5`). Returns `None` on a
/// dynamic/splittable option name, a missing option value, or a splittable option value.
fn ff_parse<'a>(words: &'a [Word], switches: &[&str]) -> Option<Vec<FfItem<'a>>> {
    let is_switch = |name: &str| {
        switches.contains(&name)
            || name
                .strip_prefix("no")
                .is_some_and(|n| switches.contains(&n))
    };
    let mut items = Vec::new();
    let mut i = 0;
    while let Some(w) = words.get(i) {
        i += 1;
        let t = w.text.as_str();
        let Some(raw) = t.strip_prefix('-').filter(|r| !r.is_empty()) else {
            items.push(FfItem::Operand(w));
            continue;
        };
        if shell_changes(w, raw) || may_split(w) {
            return None;
        }
        let full = raw.trim_start_matches('-');
        if full.is_empty() {
            return None;
        }
        let (name, spec) = match full.split_once(':') {
            Some((n, sp)) => (n, Some(sp)),
            None => (full, None),
        };
        let value = if is_switch(name) {
            None
        } else if matches!(name, "h" | "help" | "?") {
            // `-h` / `-help` / `-?` may stand alone or take a topic (`-h encoder=libx264`).
            if words.get(i).is_some() {
                Some(next_value(words, &mut i)?)
            } else {
                None
            }
        } else {
            Some(next_value(words, &mut i)?)
        };
        items.push(FfItem::Opt(FfOption { name, spec, value }));
    }
    Some(items)
}

fn ff_options<'a, 'b>(items: &'b [FfItem<'a>]) -> Vec<&'b FfOption<'a>> {
    items
        .iter()
        .filter_map(|it| match it {
            FfItem::Opt(o) => Some(o),
            FfItem::Operand(_) => None,
        })
        .collect()
}

fn ff_mode(tool: &str, opts: &[&FfOption]) -> Option<Operation> {
    for o in opts {
        match o.name {
            "version" => return Some(version_op(tool)),
            "h" | "help" | "?" => return Some(help_op(tool)),
            n => {
                if let Some((_, what)) = FFMPEG_LISTS.iter().find(|(k, _)| *k == n) {
                    return Some(shown(
                        Category::Print,
                        format!("list the {tool} {what}"),
                        tool,
                    ));
                }
            }
        }
    }
    None
}

/// Where an ffmpeg output goes: a file, stdout, nowhere, or a server.
enum FfOut {
    File(Target, String),
    Stdout,
    Discard,
    Remote(String),
}

fn ffmpeg(cx: &Cx) -> Option<Operation> {
    if cx.io.args_from_stdin {
        return None;
    }
    let items = ff_parse(cx.args, FFMPEG_SWITCHES)?;
    let opts = ff_options(&items);
    if let Some(mode) = ff_mode("ffmpeg", &opts) {
        return Some(mode);
    }
    // Options that write files whose names shlens can't predict (`-report` writes
    // `ffmpeg-YYYYMMDD-HHMMSS.log`, `-vstats` writes `vstats_HHMMSS.log`, `-pass` /
    // `-passlogfile` write 2-pass logs).
    if opts
        .iter()
        .any(|o| matches!(o.name, "report" | "vstats" | "pass" | "passlogfile"))
    {
        return None;
    }
    let graph = graph_files(cx, &opts)?;
    let report = report_file(cx)?;
    // A `-f` names the format of the next input (`-i`) or output.
    let mut inputs: Vec<(Target, String)> = Vec::new();
    let mut extra_reads: Vec<Target> = Vec::new();
    let mut outputs: Vec<FfOut> = Vec::new();
    let mut extra_writes: Vec<FfOut> = Vec::new();
    let mut format: Option<&str> = None;
    for item in &items {
        match item {
            FfItem::Opt(FfOption {
                name: "f",
                value: Some(v),
                ..
            }) => {
                // The `tee` muxer embeds multiple output files in one operand string.
                if v.text == "tee" && !v.dynamic {
                    return None;
                }
                format = Some(&v.text);
            }
            FfItem::Opt(FfOption {
                name: "i",
                value: Some(v),
                ..
            }) => {
                let t = v.text.as_str();
                if format == Some("lavfi") {
                    // A source is a filter graph: `movie=a.mp4`.
                    let files = graph_of(cx, v)?;
                    extra_reads.extend(files.read);
                    extra_writes.extend(files.written);
                }
                if let Some(f) = format.filter(|f| FFMPEG_DEVICES.contains(f)) {
                    inputs.push((Target::Stdin, format!("the {f} source {}", q(t))));
                } else if t == "-" || t.starts_with("pipe:") {
                    inputs.push((Target::Stdin, "the input".into()));
                } else if t.contains("://") && !t.starts_with("file:") {
                    inputs.push((Target::Url { url: t.to_string() }, t.to_string()));
                } else if let Some(parts) = t.strip_prefix("concat:") {
                    for part in parts.split('|') {
                        let f = sub_word(v, part);
                        inputs.push((cx.target(&f), cx.show(&f)));
                    }
                } else {
                    let f = plain_file(v);
                    inputs.push((cx.target(&f), cx.show(&f)));
                }
                format = None;
            }
            FfItem::Opt(FfOption {
                name:
                    "vstats_file"
                    | "print_graphs_file"
                    | "sdp_file"
                    | "dump_attachment"
                    | "stats_enc_pre"
                    | "stats_enc_post"
                    | "stats_mux_pre"
                    | "hls_segment_filename"
                    | "hls_fmp4_init_filename"
                    | "master_pl_name"
                    | "segment_list",
                value: Some(v),
                ..
            }) => {
                if v.text != "-" && v.text != "/dev/null" {
                    let f = plain_file(v);
                    extra_writes.push(FfOut::File(cx.target(&f), cx.show(&f)));
                }
            }
            // `stats=FILE:csv=FILE`: options of the encoder's own.
            FfItem::Opt(FfOption {
                name,
                value: Some(v),
                ..
            }) if (name.ends_with("-params") || name.ends_with("opts"))
                && names_encoder_file(&v.text) =>
            {
                return None;
            }
            FfItem::Opt(FfOption {
                name: "progress",
                value: Some(v),
                ..
            }) => {
                let t = v.text.as_str();
                if t == "-" || t.starts_with("pipe:") || t == "/dev/null" {
                    // stdout/stderr/discard
                } else if t.contains("://") && !t.starts_with("file:") {
                    extra_writes.push(FfOut::Remote(t.to_string()));
                } else {
                    let f = plain_file(v);
                    extra_writes.push(FfOut::File(cx.target(&f), cx.show(&f)));
                }
            }
            FfItem::Opt(FfOption {
                name,
                value: Some(v),
                ..
            }) if name.starts_with('/')
                || matches!(
                    *name,
                    "filter_script"
                        | "filter_complex_script"
                        | "fpre"
                        | "vpre"
                        | "apre"
                        | "spre"
                        | "attach"
                        | "hls_key_info_file"
                ) =>
            {
                extra_reads.push(cx.target(v));
            }
            FfItem::Opt(_) => {}
            FfItem::Operand(w) => {
                let t = w.text.as_str();
                outputs.push(if format == Some("null") || t == "/dev/null" {
                    FfOut::Discard
                } else if t == "-" || t.starts_with("pipe:") {
                    FfOut::Stdout
                } else if t.contains("://") && !t.starts_with("file:") {
                    FfOut::Remote(t.to_string())
                } else {
                    let f = plain_file(w);
                    // `tee:a|b`, `crypto:x`: a protocol, no file of that name.
                    if protocol(&f.text).is_some() {
                        return None;
                    }
                    FfOut::File(cx.target(&f), cx.show(&f))
                });
                format = None;
            }
        }
    }
    // `-f null` at the end (its `-` missing): an output that is discarded.
    if format == Some("null") {
        outputs.push(FfOut::Discard);
    }
    if inputs.is_empty() {
        return None;
    }
    extra_reads.extend(graph.read);
    extra_writes.extend(graph.written);
    extra_writes.extend(report);
    // The filters of a script may write files; that nothing is written is not known then.
    let script = opts.iter().any(|o| {
        o.name.starts_with('/') || matches!(o.name, "filter_script" | "filter_complex_script")
    });
    if script && outputs.iter().all(|o| matches!(o, FfOut::Discard)) {
        return None;
    }
    let mut read: Vec<Target> = inputs
        .iter()
        .map(|(t, _)| t.clone())
        .filter(|t| *t != Target::Stdin)
        .collect();
    read.extend(extra_reads);
    let names = list(inputs.iter().map(|(_, n)| n.clone()).collect());
    if outputs.is_empty() && extra_writes.is_empty() {
        return Some(
            shown(
                Category::Read,
                format!("show the media information of {names}"),
                "ffmpeg",
            )
            .inputs(read),
        );
    }
    if extra_writes.is_empty() && outputs.iter().all(|o| matches!(o, FfOut::Discard)) {
        return Some(
            op(
                Category::Other,
                &format!("decode {names} and discard the output"),
                "ffmpeg",
            )
            .inputs(read),
        );
    }
    let mut targets = Vec::new();
    let mut shown_outputs = Vec::new();
    let mut remote = false;
    for o in outputs.iter().chain(extra_writes.iter()) {
        match o {
            FfOut::File(t, name) => {
                targets.push(t.clone());
                shown_outputs.push(name.clone());
            }
            FfOut::Stdout => {
                targets.push(Target::Stdout);
                shown_outputs.push("stdout".into());
            }
            FfOut::Remote(url) => {
                remote = true;
                targets.push(Target::Url { url: url.clone() });
                shown_outputs.push(url.clone());
            }
            FfOut::Discard => {}
        }
    }
    // `-frames:v 1` / `-vframes 1`: one video frame (not `-frames:a`).
    let one_frame = opts.iter().any(|o| {
        let video = o.name == "vframes"
            || (o.name == "frames" && o.spec.is_none_or(|sp| sp.starts_with('v')));
        video && o.value.is_some_and(|v| v.text == "1")
    }) && shown_outputs.len() == 1
        && inputs.len() == 1;
    let seek = opts
        .iter()
        .find(|o| o.name == "ss")
        .and_then(|o| o.value)
        .map(|v| v.text.clone());
    let phrase = if one_frame {
        let at = seek.map(|s| format!(" at {}", q(&s))).unwrap_or_default();
        format!("extract a frame of {names}{at} to {}", shown_outputs[0])
    } else if outputs.iter().all(|o| matches!(o, FfOut::Discard)) && !shown_outputs.is_empty() {
        format!("decode {names} and write to {}", list(shown_outputs))
    } else {
        format!("convert {names} to {}", list(shown_outputs))
    };
    let category = if remote {
        Category::Send
    } else {
        Category::Write
    };
    Some(
        op(category, &phrase, "ffmpeg")
            .inputs(read)
            .outputs(targets),
    )
}

/// `file:a.mp4` names a.mp4.
fn plain_file(w: &Word) -> Word {
    match w.text.strip_prefix("file:") {
        Some(f) => sub_word(w, f),
        None => w.clone(),
    }
}

/// The protocol ffmpeg reads in front of a name (`tee:`, `crypto:`; not `C:\x`, `./a:b`).
fn protocol(name: &str) -> Option<&str> {
    let (p, _) = name.split_once(':')?;
    (p.len() > 1 && p.chars().all(|c| c.is_ascii_alphanumeric() || c == '+')).then_some(p)
}

/// `stats=FILE`, `csv=FILE`, … of `-x264-params`, `-x265-params`, `-x264opts`.
fn names_encoder_file(params: &str) -> bool {
    params.split(':').any(|p| {
        let name = p.split('=').next().unwrap_or("").trim();
        p.contains('=')
            && (matches!(name, "stats" | "csv" | "recon" | "lambda-file" | "qpfile")
                || name.contains("file")
                || name.contains("path"))
    })
}

/// `FFREPORT=file=NAME:level=32`: the log ffmpeg writes besides. `None` when it is on
/// without a name (one made from the time).
fn report_file(cx: &Cx) -> Option<Vec<FfOut>> {
    let Some(value) = cx
        .cmd
        .env
        .iter()
        .rev()
        .find(|a| a.name == "FFREPORT")
        .and_then(|a| a.value.as_ref())
    else {
        return Some(Vec::new());
    };
    let options = split_unquoted(&value.text, &[':']);
    let file = options.iter().find_map(|o| o.strip_prefix("file="))?;
    let f = sub_word(value, &unquoted(file));
    Some(vec![FfOut::File(cx.target(&f), cx.show(&f))])
}

// ------------------------------------------------------------------ filter graphs

/// The files the filters of a command name.
#[derive(Default)]
struct GraphFiles {
    read: Vec<Target>,
    written: Vec<FfOut>,
}

/// Filters that write a file: the option, and its place among the options given without a
/// name (from 1; 0: only by name).
const WRITES: &[(&str, &str, usize)] = &[
    ("metadata", "file", 0),
    ("ametadata", "file", 0),
    ("psnr", "stats_file", 1),
    ("psnr", "f", 1),
    ("ssim", "stats_file", 1),
    ("ssim", "f", 1),
    ("xpsnr", "stats_file", 1),
    ("xpsnr", "f", 1),
    ("identity", "stats_file", 0),
    ("msad", "stats_file", 0),
    ("ssim360", "stats_file", 1),
    ("ssim360", "f", 1),
    ("libvmaf", "log_path", 0),
    ("vidstabdetect", "result", 1),
    ("deshake", "filename", 0),
    ("signature", "filename", 0),
];

/// Filters that read one.
const READS: &[(&str, &str, usize)] = &[
    ("movie", "filename", 1),
    ("amovie", "filename", 1),
    ("ass", "filename", 1),
    ("ass", "f", 1),
    ("ass", "fontsdir", 0),
    ("subtitles", "filename", 1),
    ("subtitles", "f", 1),
    ("subtitles", "fontsdir", 0),
    ("drawtext", "textfile", 0),
    ("drawtext", "fontfile", 0),
    ("lut3d", "file", 1),
    ("lut1d", "file", 1),
    ("removelogo", "filename", 1),
    ("removelogo", "f", 1),
    ("curves", "psfile", 0),
    ("vidstabtransform", "input", 1),
    ("arnndn", "model", 1),
    ("arnndn", "m", 1),
    ("sofalizer", "sofa", 1),
    ("flite", "textfile", 0),
    ("showcqt", "fontfile", 0),
    ("lensfun", "db_path", 0),
];

/// Filters that load code or take commands from elsewhere.
const LOADS: &[&str] = &[
    "ladspa",
    "lv2",
    "frei0r",
    "frei0r_src",
    "openclsrc",
    "program_opencl",
    "zmq",
    "azmq",
    "sendcmd",
    "asendcmd",
];

/// What the filter graphs of the options name; `None` for a filter that loads code, a
/// filter only known at runtime or an option that looks like a file and isn't in the
/// tables.
fn graph_files(cx: &Cx, opts: &[&FfOption]) -> Option<GraphFiles> {
    let mut all = GraphFiles::default();
    for o in opts {
        if !matches!(o.name, "vf" | "af" | "filter" | "filter_complex" | "lavfi") {
            continue;
        }
        let Some(graph) = o.value else { continue };
        let files = graph_of(cx, graph)?;
        all.read.extend(files.read);
        all.written.extend(files.written);
    }
    Some(all)
}

fn graph_of(cx: &Cx, graph: &Word) -> Option<GraphFiles> {
    let mut all = GraphFiles::default();
    for filter in split_unquoted(&graph.text, &[',', ';', '\n']) {
        // `[0:v][1:v]overlay=…[out]`
        let mut f = filter.trim();
        while let Some(rest) = f.strip_prefix('[') {
            f = rest.split_once(']')?.1.trim_start();
        }
        let f = f.split("[").next().unwrap_or(f).trim_end();
        let (name, args) = f.split_once('=').unwrap_or((f, ""));
        let name = name.split('@').next().unwrap_or(name).trim();
        if name.is_empty() && args.is_empty() {
            continue;
        }
        if name.contains(['$', '`', '{']) || LOADS.contains(&name) {
            return None;
        }
        let mut positional = 0;
        for arg in split_unquoted(args, &[':']) {
            let named = arg.split_once('=').filter(|(k, _)| {
                !k.is_empty()
                    && k.chars()
                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '/' | '-'))
            });
            let (key, value) = match named {
                Some((k, v)) => (k, v),
                None => {
                    positional += 1;
                    ("", arg.as_str())
                }
            };
            let value = unquoted(value);
            let is = |t: &&(&str, &str, usize)| {
                t.0 == name
                    && if key.is_empty() {
                        t.2 == positional
                    } else {
                        t.1 == key
                    }
            };
            if value.is_empty() {
                continue;
            }
            let word = sub_word(graph, &value);
            if WRITES.iter().any(|t| is(&t)) {
                match value.as_str() {
                    // To the output of ffmpeg.
                    "-" | "/dev/stdout" | "/dev/stderr" | "/dev/null" => {}
                    v if v.starts_with("pipe:") => {}
                    v if v.contains("://") && !v.starts_with("file:") => {
                        all.written.push(FfOut::Remote(value));
                    }
                    _ => {
                        let file = plain_file(&word);
                        all.written
                            .push(FfOut::File(cx.target(&file), cx.show(&file)));
                    }
                }
            } else if READS.iter().any(|t| is(&t)) {
                all.read
                    .push(if value.contains("://") && !value.starts_with("file:") {
                        Target::Url { url: value }
                    } else {
                        cx.target(&plain_file(&word))
                    });
            } else if key.contains("file")
                || key.contains("path")
                || key.contains("destination")
                || key.starts_with('/')
            {
                return None;
            }
        }
    }
    Some(all)
}

/// `text` split at the characters `at` that are neither quoted nor escaped (ffmpeg's own
/// quoting: `'…'` and `\x`), the parts as written.
fn split_unquoted(text: &str, at: &[char]) -> Vec<String> {
    let mut out = vec![String::new()];
    let mut quoted = false;
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c == '\\' && !quoted {
            let part = out.last_mut().expect("never empty");
            part.push(c);
            part.extend(chars.next());
            continue;
        }
        if c == '\'' {
            quoted = !quoted;
        }
        if !quoted && at.contains(&c) {
            out.push(String::new());
            continue;
        }
        out.last_mut().expect("never empty").push(c);
    }
    out
}

/// A value without ffmpeg's quoting.
fn unquoted(value: &str) -> String {
    let mut out = String::new();
    let mut quoted = false;
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        match c {
            '\'' => quoted = !quoted,
            '\\' if !quoted => out.extend(chars.next()),
            c => out.push(c),
        }
    }
    out.trim().to_string()
}

/// ffprobe's switches, found the same way as ffmpeg's.
const FFPROBE_SWITCHES: &[&str] = &[
    "L",
    "analyze_frames",
    "bitexact",
    "bsfs",
    "buildconf",
    "byte_binary_prefix",
    "codecs",
    "colors",
    "count_frames",
    "count_packets",
    "decoders",
    "demuxers",
    "devices",
    "dispositions",
    "encoders",
    "filters",
    "find_stream_info",
    "formats",
    "hide_banner",
    "layouts",
    "muxers",
    "pix_fmts",
    "prefix",
    "pretty",
    "private",
    "protocols",
    "report",
    "sample_fmts",
    "sections",
    "sexagesimal",
    "show_chapters",
    "show_data",
    "show_error",
    "show_format",
    "show_frames",
    "show_library_versions",
    "show_packets",
    "show_pixel_formats",
    "show_private_data",
    "show_program_version",
    "show_programs",
    "show_stream_groups",
    "show_streams",
    "show_versions",
    "unit",
    "version",
];

fn ffprobe(cx: &Cx) -> Option<Operation> {
    if cx.io.args_from_stdin {
        return None;
    }
    let items = ff_parse(cx.args, FFPROBE_SWITCHES)?;
    let opts = ff_options(&items);
    if let Some(mode) = ff_mode("ffprobe", &opts) {
        return Some(mode);
    }
    // `-report` writes a timestamped log file.
    if opts.iter().any(|o| o.name == "report") {
        return None;
    }
    let out_file = opts
        .iter()
        .rev()
        .find(|o| matches!(o.name, "o" | "output_filename"))
        .and_then(|o| o.value);
    let given: Vec<&Word> = items
        .iter()
        .filter_map(|it| match it {
            FfItem::Opt(FfOption {
                name: "i",
                value: Some(v),
                ..
            })
            | FfItem::Operand(v) => Some(*v),
            FfItem::Opt(_) => None,
        })
        .collect();
    let [input] = given.as_slice() else {
        return None;
    };
    if may_split(input) {
        return None;
    }
    let report = report_file(cx)?;
    // `ffprobe -f lavfi movie=a.mp4`: a filter graph.
    let graph = match opts.iter().any(|o| o.name == "f" && is_lavfi(o)) {
        true => graph_of(cx, input)?,
        false => GraphFiles::default(),
    };
    if !graph.written.is_empty() || !report.is_empty() {
        return None;
    }
    let input = &plain_file(input);
    let (target, name) = if input.text == "-" || input.text.starts_with("pipe:") {
        (Target::Stdin, "the input".to_string())
    } else if input.text.contains("://") {
        (
            Target::Url {
                url: input.text.clone(),
            },
            input.text.clone(),
        )
    } else {
        (cx.target(input), cx.show(input))
    };
    if let Some(out) = out_file
        && !(out.text == "-" && !out.dynamic)
    {
        return Some(
            op(
                Category::Write,
                &format!("write the media information of {name} to {}", cx.show(out)),
                "ffprobe",
            )
            .inputs(vec![target])
            .outputs(vec![cx.target(out)]),
        );
    }
    Some(
        shown(
            Category::Read,
            format!("show the media information of {name}"),
            "ffprobe",
        )
        .inputs(std::iter::once(target).chain(graph.read).collect()),
    )
}

fn is_lavfi(o: &FfOption) -> bool {
    o.value.is_some_and(|v| v.text == "lavfi")
}

// ------------------------------------------------------------------ ImageMagick

/// `CONVERT` options with 0 values.
const CONVERT_0: &[&str] = &[
    "adjoin",
    "antialias",
    "append",
    "auto-gamma",
    "auto-level",
    "auto-orient",
    "black-point-compensation",
    "clamp",
    "clip",
    "clut",
    "coalesce",
    "combine",
    "compare",
    "composite",
    "contrast",
    "deconstruct",
    "despeckle",
    "enhance",
    "epsilon",
    "equalize",
    "fft",
    "flatten",
    "flip",
    "flop",
    "hald-clut",
    "help",
    "identify",
    "ift",
    "integral",
    "magnify",
    "matte",
    "moments",
    "monitor",
    "monochrome",
    "mosaic",
    "negate",
    "normalize",
    "ping",
    "quiet",
    "regard-warnings",
    "render",
    "respect-parentheses",
    "reverse",
    "separate",
    "sort-pixels",
    "strip",
    "synchronize",
    "taint",
    "transform",
    "transpose",
    "transverse",
    "trim",
    "unique-colors",
    "usage",
    "verbose",
    "version",
    "view",
    "white-balance",
];
/// `CONVERT` options with 1 values.
const CONVERT_1: &[&str] = &[
    "adaptive-blur",
    "adaptive-resize",
    "adaptive-sharpen",
    "affine",
    "affinity",
    "alpha",
    "attenuate",
    "authenticate",
    "auto-threshold",
    "background",
    "bench",
    "bias",
    "bilateral-blur",
    "black-threshold",
    "blue-primary",
    "blur",
    "border",
    "bordercolor",
    "brightness-contrast",
    "canny",
    "caption",
    "cdl",
    "channel",
    "channel-fx",
    "charcoal",
    "chop",
    "clahe",
    "clip-mask",
    "clip-path",
    "clone",
    "color-matrix",
    "color-threshold",
    "colorize",
    "colors",
    "colorspace",
    "comment",
    "complex",
    "compose",
    "compress",
    "connected-components",
    "contrast-stretch",
    "convolve",
    "crop",
    "cycle",
    "debug",
    "decipher",
    "define",
    "delay",
    "delete",
    "density",
    "depth",
    "deskew",
    "direction",
    "display",
    "dispose",
    "distribute-cache",
    "dither",
    "draw",
    "duplicate",
    "edge",
    "emboss",
    "encipher",
    "encoding",
    "endian",
    "evaluate-sequence",
    "extent",
    "extract",
    "family",
    "features",
    "fill",
    "filter",
    "font",
    "format",
    "frame",
    "fuzz",
    "fx",
    "gamma",
    "gaussian-blur",
    "geometry",
    "gravity",
    "grayscale",
    "green-primary",
    "hough-lines",
    "illuminant",
    "implode",
    "insert",
    "intensity",
    "intent",
    "interlace",
    "interline-spacing",
    "interpolate",
    "interpolative-resize",
    "interword-spacing",
    "kerning",
    "kmeans",
    "kuwahara",
    "label",
    "lat",
    "layers",
    "level",
    "level-colors",
    "linear-stretch",
    "liquid-rescale",
    "list",
    "local-contrast",
    "log",
    "loop",
    "mattecolor",
    "mean-shift",
    "median",
    "mode",
    "modulate",
    "morph",
    "motion-blur",
    "noise",
    "opaque",
    "ordered-dither",
    "orient",
    "page",
    "paint",
    "path",
    "perceptible",
    "pointsize",
    "polaroid",
    "poly",
    "posterize",
    "precision",
    "preview",
    "print",
    "process",
    "profile",
    "quality",
    "quantize",
    "raise",
    "random-threshold",
    "range-threshold",
    "read-mask",
    "red-primary",
    "region",
    "remap",
    "repage",
    "resample",
    "reshape",
    "resize",
    "roll",
    "rotate",
    "rotational-blur",
    "sample",
    "sampling-factor",
    "scale",
    "scene",
    "seed",
    "segment",
    "selective-blur",
    "sepia-tone",
    "shade",
    "shadow",
    "sharpen",
    "shave",
    "shear",
    "shuffle",
    "sigmoidal-contrast",
    "size",
    "sketch",
    "smush",
    "solarize",
    "splice",
    "spread",
    "stretch",
    "stroke",
    "strokewidth",
    "style",
    "swap",
    "swirl",
    "texture",
    "threshold",
    "thumbnail",
    "tile",
    "tile-offset",
    "tint",
    "transparent",
    "transparent-color",
    "treedepth",
    "type",
    "undercolor",
    "units",
    "unsharp",
    "vignette",
    "virtual-pixel",
    "wave",
    "wavelet-denoise",
    "weight",
    "white-point",
    "white-threshold",
    "word-break",
    "write",
    "write-mask",
];
/// `CONVERT` options with 2 values.
const CONVERT_2: &[&str] = &[
    "annotate",
    "copy",
    "distort",
    "evaluate",
    "floodfill",
    "function",
    "limit",
    "morphology",
    "set",
    "sparse-color",
    "statistic",
];
/// `MONTAGE` options with 0 values.
const MONTAGE_0: &[&str] = &[
    "adjoin",
    "auto-orient",
    "coalesce",
    "composite",
    "flatten",
    "flip",
    "flop",
    "help",
    "identify",
    "matte",
    "monitor",
    "monochrome",
    "quiet",
    "regard-warnings",
    "respect-parentheses",
    "reverse",
    "shadow",
    "strip",
    "synchronize",
    "taint",
    "transform",
    "transpose",
    "trim",
    "verbose",
    "version",
];
/// `MONTAGE` options with 1 values (with the X resources its help names in a note:
/// `-background`, `-bordercolor`, `-mattecolor`, `-borderwidth`, `-font`, `-title`).
const MONTAGE_1: &[&str] = &[
    "adaptive-sharpen",
    "affine",
    "alpha",
    "authenticate",
    "background",
    "blue-primary",
    "blur",
    "border",
    "bordercolor",
    "borderwidth",
    "caption",
    "channel",
    "clone",
    "colors",
    "colorspace",
    "comment",
    "compose",
    "compress",
    "crop",
    "debug",
    "define",
    "delay",
    "delete",
    "density",
    "depth",
    "display",
    "dispose",
    "dither",
    "draw",
    "duplicate",
    "encoding",
    "endian",
    "extent",
    "extract",
    "family",
    "fill",
    "filter",
    "font",
    "format",
    "frame",
    "gamma",
    "geometry",
    "gravity",
    "green-primary",
    "insert",
    "interlace",
    "interpolate",
    "kerning",
    "label",
    "layers",
    "list",
    "log",
    "mattecolor",
    "mode",
    "page",
    "pointsize",
    "polaroid",
    "precision",
    "profile",
    "quality",
    "quantize",
    "red-primary",
    "repage",
    "resize",
    "rotate",
    "sampling-factor",
    "scale",
    "scenes",
    "seed",
    "shuffle",
    "size",
    "stroke",
    "support",
    "swap",
    "texture",
    "thumbnail",
    "tile",
    "title",
    "transparent",
    "transparent-color",
    "treedepth",
    "type",
    "units",
    "unsharp",
    "virtual-pixel",
    "white-point",
];
/// `MONTAGE` options with 2 values.
const MONTAGE_2: &[&str] = &["annotate", "distort", "limit", "set"];
/// `IDENTIFY` options with 0 values.
const IDENTIFY_0: &[&str] = &[
    "antialias",
    "auto-orient",
    "clip",
    "help",
    "matte",
    "moments",
    "monitor",
    "negate",
    "ping",
    "quiet",
    "regard-warnings",
    "respect-parentheses",
    "strip",
    "unique",
    "verbose",
    "version",
];
/// `IDENTIFY` options with 1 values.
const IDENTIFY_1: &[&str] = &[
    "alpha",
    "authenticate",
    "channel",
    "clip-mask",
    "clip-path",
    "colorspace",
    "crop",
    "debug",
    "define",
    "density",
    "depth",
    "endian",
    "extract",
    "features",
    "format",
    "fuzz",
    "gamma",
    "grayscale",
    "interlace",
    "interpolate",
    "list",
    "log",
    "precision",
    "sampling-factor",
    "seed",
    "size",
    "units",
    "virtual-pixel",
];
/// `IDENTIFY` options with 2 values.
const IDENTIFY_2: &[&str] = &["limit", "set"];

/// `+name` options that take a value (most `+` forms reset a setting and take none).
const PLUS_ONE: &[&str] = &[
    "level",
    "level-colors",
    "profile",
    "set",
    "gamma",
    "write",
    "noise",
    "opaque",
    "transparent",
    "sigmoidal-contrast",
    "define",
];

/// The operations named in a phrase, with their value.
const NOTED: &[&str] = &[
    "resize",
    "thumbnail",
    "scale",
    "sample",
    "crop",
    "rotate",
    "extent",
    "trim",
    "flatten",
    "strip",
    "quality",
    "colorspace",
];

/// Pseudo-images (`xc:white`, `label:Hi`) and outputs that are no files (`info:`).
const PSEUDO: &[&str] = &[
    "xc",
    "canvas",
    "gradient",
    "radial-gradient",
    "label",
    "caption",
    "rose",
    "logo",
    "wizard",
    "granite",
    "netscape",
    "pattern",
    "plasma",
    "fractal",
    "hald",
    "magick",
    "null",
    "info",
    "x",
    "show",
    "win",
    "clipboard",
    "screenshot",
    "print",
];

/// An image word: a file, stdin/stdout (`-`, `png:-`) or a pseudo-image. `png:out.png`
/// and `in.gif[0]` name the files out.png and in.gif.
enum Image {
    File(Word),
    Stream,
    Url(String),
    Pseudo(String),
    /// `info:` (stdout) or `info:FILE` (written).
    Info(Option<Word>),
}

fn image(w: &Word) -> Image {
    let t = w.text.as_str();
    if t == "-" {
        return Image::Stream;
    }
    if t.contains("://") && !t.starts_with("file:") {
        return Image::Url(t.to_string());
    }
    let (prefix, rest) = match t.split_once(':') {
        Some((p, r))
            if !p.is_empty()
                && p.len() > 1
                && p.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') =>
        {
            (Some(p.to_ascii_lowercase()), r)
        }
        _ => (None, t),
    };
    if let Some(p) = &prefix {
        if p == "info" {
            return Image::Info((!rest.is_empty() && rest != "-").then(|| Word {
                text: rest.to_string(),
                dynamic: w.dynamic,
                glob: false,
                braces: false,
                quoted: w.quoted,
                span: w.span,
            }));
        }
        if PSEUDO.contains(&p.as_str()) {
            return Image::Pseudo(p.clone());
        }
        if rest == "-" || rest.starts_with("fd:") {
            return Image::Stream;
        }
    }
    // A frame selector or size hint: `in.gif[0]`, `in.png[100x100]`.
    let name = match rest.rfind('[') {
        Some(i) if rest.ends_with(']') && i > 0 => &rest[..i],
        _ => rest,
    };
    Image::File(Word {
        text: name.to_string(),
        dynamic: w.dynamic,
        glob: w.glob && name.contains(['*', '?']),
        braces: w.braces,
        quoted: w.quoted,
        span: w.span,
    })
}

/// The parsed words of an ImageMagick command.
struct Im<'a> {
    images: Vec<&'a Word>,
    /// Option names in order, with their first value.
    ops: Vec<(String, Option<&'a Word>)>,
    writes: Vec<&'a Word>,
}

/// Parses with the option tables of one tool; `None` for an option not in them, a missing
/// or splittable option value, a dynamic/splittable option word, or `@file` arg lists.
fn im_parse<'a>(words: &'a [Word], tables: [&[&str]; 3]) -> Option<Im<'a>> {
    let mut im = Im {
        images: Vec::new(),
        ops: Vec::new(),
        writes: Vec::new(),
    };
    let mut i = 0;
    while let Some(w) = words.get(i) {
        i += 1;
        let t = w.text.as_str();
        if matches!(t, "(" | ")" | "\\(" | "\\)") && !w.dynamic && !w.may_split() {
            continue;
        }
        let (plus, name) = match (t.strip_prefix('-'), t.strip_prefix('+')) {
            (Some(n), _) if !n.is_empty() => (false, n),
            (_, Some(n))
                if !n.is_empty() && n.chars().next().is_some_and(|c| c.is_ascii_alphabetic()) =>
            {
                (true, n)
            }
            _ => {
                // `@file` reads filenames / options from a file in ImageMagick.
                if t.starts_with('@') {
                    return None;
                }
                im.images.push(w);
                continue;
            }
        };
        if shell_changes(w, name) || may_split(w) || name == "script" {
            return None;
        }
        let arity = if tables[1].contains(&name) {
            1
        } else if tables[2].contains(&name) {
            2
        } else if tables[0].contains(&name) {
            0
        } else {
            return None;
        };
        let arity = match (plus, name) {
            (true, "distort") => 2,
            (true, n) if PLUS_ONE.contains(&n) => 1,
            (true, _) => 0,
            (false, _) => arity,
        };
        let mut first_value: Option<&'a Word> = None;
        for k in 0..arity {
            let v = next_value(words, &mut i)?;
            if k == 0 {
                first_value = Some(v);
            }
        }
        if name == "write" && arity == 1 {
            im.writes.push(first_value?);
        }
        im.ops.push((name.to_string(), first_value));
    }
    // `|cmd` runs a command, `msl:` a script of ImageMagick's, `ephemeral:` deletes what
    // it read.
    let runs = |w: &&Word| {
        let name = w.text.rsplit_once(':').map_or(w.text.as_str(), |(_, n)| n);
        let prefix = w.text.to_ascii_lowercase();
        name.trim_start().starts_with('|')
            || w.text.trim_start().starts_with('|')
            || prefix.starts_with("msl:")
            || prefix.starts_with("ephemeral:")
    };
    if im.images.iter().chain(&im.writes).any(runs) {
        return None;
    }
    Some(im)
}

fn im_mode(tool: &str, im: &Im) -> Option<Operation> {
    if im.ops.iter().any(|(n, _)| n == "version") {
        return Some(version_op(tool));
    }
    if im.ops.iter().any(|(n, _)| n == "help") {
        return Some(help_op(tool));
    }
    if let Some((_, Some(what))) = im.ops.iter().find(|(n, _)| n == "list") {
        return Some(shown(
            Category::Print,
            format!("list the ImageMagick {} values", q(&what.text)),
            tool,
        ));
    }
    None
}

/// " (resize `50%`, trim)": the notable operations, in order.
fn im_notes(im: &Im) -> String {
    let notes: Vec<String> = im
        .ops
        .iter()
        .filter(|(n, _)| NOTED.contains(&n.as_str()))
        .map(|(n, v)| match v {
            Some(v) => format!("{n} {}", q(&v.text)),
            None => n.clone(),
        })
        .take(3)
        .collect();
    if notes.is_empty() {
        String::new()
    } else {
        format!(" ({})", notes.join(", "))
    }
}

/// The input images as targets and as shown in a phrase.
fn im_inputs(cx: &Cx, images: &[&Word]) -> (Vec<Target>, Vec<String>) {
    let mut targets = Vec::new();
    let mut names = Vec::new();
    for w in images {
        match image(w) {
            Image::File(f) => {
                targets.push(cx.target(&f));
                names.push(cx.show(w));
            }
            Image::Stream => {
                targets.push(Target::Stdin);
                names.push("the input".into());
            }
            Image::Url(url) => {
                names.push(url.clone());
                targets.push(Target::Url { url });
            }
            Image::Pseudo(p) => names.push(format!("a `{p}:` image")),
            Image::Info(_) => names.push("an `info:` image".into()),
        }
    }
    (targets, names)
}

/// `magick TOOL …` (`magick identify`, `magick montage`, `magick mogrify`) or a plain
/// conversion.
fn magick(cx: &Cx, args: &[Word]) -> Option<Operation> {
    match args.first().map(|w| w.text.as_str()) {
        Some("identify") => identify(cx, &args[1..]),
        Some("montage") => montage(cx, &args[1..]),
        Some("mogrify") => mogrify(cx, &args[1..]),
        Some("convert") => convert(cx, "magick", &args[1..]),
        Some("compare" | "composite" | "conjure" | "stream" | "import" | "display" | "animate") => {
            None
        }
        _ => convert(cx, "magick", args),
    }
}

fn im_write_targets(cx: &Cx, writes: &[&Word]) -> (Vec<Target>, Vec<String>) {
    let mut targets = Vec::new();
    let mut names = Vec::new();
    for w in writes {
        match image(w) {
            Image::File(f) => {
                targets.push(cx.target(&f));
                names.push(cx.show(w));
            }
            Image::Stream | Image::Info(None) => {
                targets.push(Target::Stdout);
                names.push("stdout".into());
            }
            Image::Info(Some(f)) => {
                targets.push(cx.target(&f));
                names.push(cx.show(&f));
            }
            Image::Url(url) => {
                names.push(url.clone());
                targets.push(Target::Url { url });
            }
            Image::Pseudo(_) => {}
        }
    }
    (targets, names)
}

fn convert(cx: &Cx, tool: &str, args: &[Word]) -> Option<Operation> {
    if cx.io.args_from_stdin {
        return None;
    }
    let im = im_parse(args, [CONVERT_0, CONVERT_1, CONVERT_2])?;
    if let Some(mode) = im_mode(tool, &im) {
        return Some(mode);
    }
    let (last, rest) = im.images.split_last()?;
    // The last image is the output: one the shell may split would shift earlier parts
    // into inputs and overwrite the last match.
    if rest.is_empty() || may_split(last) {
        return None;
    }
    let (read, names) = im_inputs(cx, rest);
    let names = list(names);
    // `-write FILE` writes besides the last image, also when that is `info:` or `null:`.
    let (mut written, mut shown_out) = im_write_targets(cx, &im.writes);
    let notes = im_notes(&im);
    let converted =
        |shown_out: Vec<String>| format!("convert {names} to {}{notes}", list(shown_out));
    let phrase = match image(last) {
        Image::Info(None) if written.is_empty() => {
            return Some(
                shown(
                    Category::Read,
                    format!("show the image details of {names}"),
                    tool,
                )
                .inputs(read),
            );
        }
        Image::Info(None) => {
            written.push(Target::Stdout);
            format!("{} and show the image details", converted(shown_out))
        }
        Image::Info(Some(f)) if written.is_empty() => {
            written.push(cx.target(&f));
            format!("write the image details of {names} to {}", cx.show(&f))
        }
        Image::Info(Some(f)) => {
            written.push(cx.target(&f));
            format!(
                "{} and write the image details to {}",
                converted(shown_out),
                cx.show(&f)
            )
        }
        Image::Pseudo(p) if p == "null" && written.is_empty() => {
            return Some(
                op(
                    Category::Other,
                    &format!("process {names} and discard the result"),
                    tool,
                )
                .inputs(read),
            );
        }
        Image::Pseudo(p) if p == "null" => converted(shown_out),
        Image::Pseudo(_) | Image::Url(_) => return None,
        Image::Stream => {
            written.push(Target::Stdout);
            shown_out.push("stdout".into());
            converted(shown_out)
        }
        Image::File(f) => {
            written.push(cx.target(&f));
            shown_out.push(cx.show(last));
            converted(shown_out)
        }
    };
    Some(
        op(Category::Write, &phrase, tool)
            .inputs(read)
            .outputs(written),
    )
}

fn identify(cx: &Cx, args: &[Word]) -> Option<Operation> {
    let im = im_parse(args, [IDENTIFY_0, IDENTIFY_1, IDENTIFY_2])?;
    if let Some(mode) = im_mode("identify", &im) {
        return Some(mode);
    }
    if im.images.is_empty() {
        return None;
    }
    let (read, names) = im_inputs(cx, &im.images);
    Some(
        shown(
            Category::Read,
            format!("show the image details of {}", list(names)),
            "identify",
        )
        .inputs(read),
    )
}

fn montage(cx: &Cx, args: &[Word]) -> Option<Operation> {
    if cx.io.args_from_stdin {
        return None;
    }
    let im = im_parse(args, [MONTAGE_0, MONTAGE_1, MONTAGE_2])?;
    if let Some(mode) = im_mode("montage", &im) {
        return Some(mode);
    }
    let (last, rest) = im.images.split_last()?;
    if rest.is_empty() || may_split(last) {
        return None;
    }
    let (read, names) = im_inputs(cx, rest);
    let Image::File(out) = image(last) else {
        return None;
    };
    Some(
        op(
            Category::Write,
            &format!("combine {} into the montage {}", list(names), cx.show(last)),
            "montage",
        )
        .inputs(read)
        .outputs(vec![cx.target(&out)]),
    )
}

fn mogrify(cx: &Cx, args: &[Word]) -> Option<Operation> {
    let im = im_parse(args, [CONVERT_0, CONVERT_1, CONVERT_2])?;
    if let Some(mode) = im_mode("mogrify", &im) {
        return Some(mode);
    }
    if im.images.is_empty() {
        return None;
    }
    let (read, names) = im_inputs(cx, &im.images);
    let names = list(names);
    // `-write FILE` writes besides the files changed.
    let (writes, _) = im_write_targets(cx, &im.writes);
    let value = |name: &str| im.ops.iter().find(|(n, _)| n == name).and_then(|(_, v)| *v);
    // New files next to the old ones (`-format webp`) or in another folder (`-path`).
    if let Some(dir) = value("path") {
        return Some(
            op(
                Category::Write,
                &format!("convert {names} into {}{}", cx.show(dir), im_notes(&im)),
                "mogrify",
            )
            .inputs(read)
            .outputs([vec![cx.target(dir)], writes].concat()),
        );
    }
    if let Some(ext) = value("format") {
        let mut outputs = Vec::new();
        if !ext.dynamic {
            let ext_str = ext.text.trim_start_matches('.');
            for w in &im.images {
                if let Image::File(f) = image(w) {
                    let (dir, name) = match f.text.rsplit_once('/') {
                        Some((d, n)) => (Some(d), n),
                        None => (None, f.text.as_str()),
                    };
                    let stem = match name.rsplit_once('.') {
                        Some((s, _)) if !s.is_empty() => s,
                        // The extension it replaces is not known (`"$F"`).
                        _ if name.contains(['$', '`']) => continue,
                        _ => name,
                    };
                    let new_name = match dir {
                        Some(d) => format!("{d}/{stem}.{ext_str}"),
                        None => format!("{stem}.{ext_str}"),
                    };
                    let mut out = super::sub_word(&f, &new_name);
                    out.glob = f.glob;
                    outputs.push(cx.target(&out));
                }
            }
        }
        outputs.extend(writes);
        return Some(
            op(
                Category::Write,
                &format!("convert {names} to {} files{}", q(&ext.text), im_notes(&im)),
                "mogrify",
            )
            .inputs(read)
            .outputs(outputs),
        );
    }
    Some(
        op(
            Category::Edit,
            &format!("change {names} in place{}", im_notes(&im)),
            "mogrify",
        )
        .inputs(read.clone())
        .outputs([read, writes].concat()),
    )
}
