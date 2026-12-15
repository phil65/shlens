//! Media tools: ffmpeg, ffprobe and ImageMagick (`magick`, `convert`, `identify`,
//! `montage`, `mogrify`). What matters is which files are read and written.

use shlens::Category;

fn step(cmd: &str) -> shlens::Step {
    shlens::parse(cmd).steps().remove(0)
}

fn phrase(cmd: &str) -> String {
    step(cmd).phrase
}

fn category(cmd: &str) -> Option<Category> {
    step(cmd).op.map(|o| o.category)
}

fn files(cmd: &str) -> shlens::Files {
    shlens::parse_with(cmd, Some("/srv/app")).files()
}

fn unknown(cmd: &str) {
    assert_eq!(category(cmd), None, "{cmd}: {}", phrase(cmd));
}

// ------------------------------------------------------------------ ffmpeg

#[test]
fn ffmpeg_converts_inputs_to_outputs() {
    assert_eq!(
        phrase("ffmpeg -i in.mp4 out.webm"),
        "convert in.mp4 to out.webm"
    );
    let f = files("ffmpeg -y -i in.mp4 -c:v libx264 -crf 23 -an out.mp4");
    assert_eq!(f.read, ["/srv/app/in.mp4"]);
    assert_eq!(f.written, ["/srv/app/out.mp4"]);
    assert_eq!(
        phrase("ffmpeg -loglevel error -y -i a.mp4 -i b.wav -map 0:v -map 1:a -shortest out.mp4"),
        "convert a.mp4 and b.wav to out.mp4"
    );
    assert_eq!(
        phrase("ffmpeg -v error -y -ss 00:00:05 -i in.mp4 -frames:v 1 frame.png"),
        "extract a frame of in.mp4 at `00:00:05` to frame.png"
    );
    assert_eq!(
        phrase("ffmpeg -i in.mp4 -vf scale=640:-1 -t 10 small.mp4"),
        "convert in.mp4 to small.mp4"
    );
    assert_eq!(
        phrase("ffmpeg -framerate 2 -pattern_type glob -i 'frames/*.png' out.gif"),
        "convert frames/*.png to out.gif"
    );
    assert_eq!(category("ffmpeg -i in.mp4 out.webm"), Some(Category::Write));
}

#[test]
fn ffmpeg_special_inputs_and_outputs() {
    // Decoding only (`-f null -`): nothing is written.
    assert_eq!(
        phrase("ffmpeg -i in.wav -af volumedetect -f null -"),
        "decode in.wav and discard the output"
    );
    assert!(
        files("ffmpeg -i in.wav -af volumedetect -f null /dev/null")
            .written
            .is_empty()
    );
    assert_eq!(
        category("ffmpeg -i in.wav -f null -"),
        Some(Category::Other)
    );
    // `-f null` without the `-`: still nothing written.
    assert_eq!(
        phrase("ffmpeg -i in.wav -af volumedetect -f null"),
        "decode in.wav and discard the output"
    );
    // Without an output ffmpeg shows what the input holds.
    assert_eq!(
        phrase("ffmpeg -hide_banner -i in.mp4"),
        "show the media information of in.mp4"
    );
    // Devices and generated sources are no files.
    let f = files("ffmpeg -f lavfi -i testsrc=duration=2 out.mp4");
    assert!(f.read.is_empty(), "{:?}", f.read);
    assert_eq!(f.written, ["/srv/app/out.mp4"]);
    // Streaming to a server changes something elsewhere.
    assert_eq!(
        category("ffmpeg -re -i in.mp4 -f flv rtmp://live.example.com/app"),
        Some(Category::Send)
    );
    assert_eq!(
        phrase("ffmpeg -i in.mp4 -f mp3 -"),
        "convert in.mp4 to stdout"
    );
    assert_eq!(phrase("ffmpeg -version"), "print the ffmpeg version");
    assert_eq!(phrase("ffmpeg -h"), "show the help of `ffmpeg`");
    assert_eq!(phrase("ffmpeg -codecs"), "list the ffmpeg codecs");
    unknown("ffmpeg");
}

#[test]
fn ffprobe() {
    assert_eq!(
        phrase("ffprobe -v error -show_entries format=duration -of csv=p=0 in.mp4"),
        "show the media information of in.mp4"
    );
    assert_eq!(
        files("ffprobe -show_streams -show_format in.mp4").read,
        ["/srv/app/in.mp4"]
    );
    assert_eq!(category("ffprobe in.mp4"), Some(Category::Read));
    assert_eq!(phrase("ffprobe -version"), "print the ffprobe version");
}

// ------------------------------------------------------------------ ImageMagick

#[test]
fn magick_converts_images() {
    assert_eq!(
        phrase("magick in.png -resize 50% out.png"),
        "convert in.png to out.png (resize `50%`)"
    );
    let f = files("magick in.png -resize 50% out.png");
    assert_eq!(f.read, ["/srv/app/in.png"]);
    assert_eq!(f.written, ["/srv/app/out.png"]);
    assert_eq!(
        phrase("convert in.jpg -trim +repage -resize 800x out.jpg"),
        "convert in.jpg to out.jpg (trim, resize `800x`)"
    );
    assert_eq!(
        phrase("magick a.png b.png -append out.png"),
        "convert a.png and b.png to out.png"
    );
    assert_eq!(
        phrase("magick in.png -background white -flatten out.jpg"),
        "convert in.png to out.jpg (flatten)"
    );
    assert_eq!(
        phrase("magick in.png -crop 100x100+10+10 out.png"),
        "convert in.png to out.png (crop `100x100+10+10`)"
    );
    // Two values: `-set KEY VALUE`, `-distort METHOD ARGS`.
    assert_eq!(
        files("magick in.png -set colorspace sRGB -distort SRT 45 out.png").read,
        ["/srv/app/in.png"]
    );
    // Generated images are no files; a frame selector is not part of the name.
    let f = files("magick -size 100x100 xc:white canvas.png");
    assert!(f.read.is_empty(), "{:?}", f.read);
    assert_eq!(f.written, ["/srv/app/canvas.png"]);
    assert_eq!(
        files("magick 'anim.gif[0]' first.png").read,
        ["/srv/app/anim.gif"]
    );
    // `-write` writes another file; `info:` prints.
    assert_eq!(
        files("magick in.png -write mid.png -resize 50% out.png").written,
        ["/srv/app/mid.png", "/srv/app/out.png"]
    );
    assert_eq!(
        phrase("magick in.png -format '%wx%h' info:"),
        "show the image details of in.png"
    );
    assert_eq!(category("magick in.png out.png"), Some(Category::Write));
    assert_eq!(phrase("magick -version"), "print the magick version");
    // Options not in the table: not understood.
    unknown("magick in.png -frobnicate 3 out.png");
    unknown("magick in.png");
}

#[test]
fn identify_montage_mogrify() {
    assert_eq!(
        phrase("magick identify in.png"),
        "show the image details of in.png"
    );
    assert_eq!(
        phrase("identify -format '%w %h' a.png b.png"),
        "show the image details of a.png and b.png"
    );
    assert_eq!(files("identify a.png").read, ["/srv/app/a.png"]);
    assert_eq!(category("identify a.png"), Some(Category::Read));
    assert_eq!(
        phrase("magick montage a.png b.png -tile 2x -geometry +4+4 sheet.png"),
        "combine a.png and b.png into the montage sheet.png"
    );
    assert_eq!(
        files("montage a.png b.png sheet.png").written,
        ["/srv/app/sheet.png"]
    );
    // X resources the help names only in a note.
    assert_eq!(
        files("montage a.png -background '#444' -font Sans sheet.png").read,
        ["/srv/app/a.png"]
    );
    assert_eq!(
        phrase("mogrify -resize 50% a.png b.png"),
        "change a.png and b.png in place (resize `50%`)"
    );
    let f = files("mogrify -resize 50% a.png");
    assert_eq!(f.read, ["/srv/app/a.png"]);
    assert_eq!(f.written, ["/srv/app/a.png"]);
    assert_eq!(category("mogrify -strip a.png"), Some(Category::Edit));
    // New files elsewhere: their names aren't known.
    assert_eq!(
        category("mogrify -format webp a.png"),
        Some(Category::Write)
    );
    assert!(files("mogrify -format webp a.png").written.is_empty());
}

#[test]
fn incomplete_commands_never_fail() {
    for cmd in [
        "ffmpeg -i",
        "ffmpeg -ss",
        "ffmpeg -i in.mp4 -c:v",
        "ffprobe",
        "ffprobe -v",
        "magick",
        "magick -resize",
        "magick in.png -set colorspace",
        "convert -",
        "identify",
        "montage",
        "mogrify",
        "mogrify -resize",
    ] {
        let _ = step(cmd);
    }
}

// ------------------------------------------------------------------ review findings

#[test]
fn ffmpeg_values_that_look_like_options() {
    // `-default` is the value of `-disposition` (a flag removed), not an option.
    let cmd = "ffmpeg -y -i in.mp4 -disposition:s:0 -default out.mp4";
    assert_eq!(phrase(cmd), "convert in.mp4 to out.mp4");
    assert_eq!(files(cmd).written, ["/srv/app/out.mp4"]);
    assert_eq!(
        files("ffmpeg -i in.mp4 -c copy -movflags -faststart out.mp4").written,
        ["/srv/app/out.mp4"]
    );
    // `-xerror` is a switch.
    assert_eq!(
        files("ffmpeg -y -i in.mp4 -xerror out.mp4").written,
        ["/srv/app/out.mp4"]
    );
    assert_eq!(
        files("ffmpeg -i in.mp4 -itsoffset -0.5 -i in.wav out.mp4").read,
        ["/srv/app/in.mp4", "/srv/app/in.wav"]
    );
}

#[test]
fn ffmpeg_format_belongs_to_the_next_output() {
    let cmd = "ffmpeg -y -i in.mp4 out.mp4 -f null -";
    assert_eq!(phrase(cmd), "convert in.mp4 to out.mp4");
    assert_eq!(files(cmd).written, ["/srv/app/out.mp4"]);
    assert_eq!(category(cmd), Some(Category::Write));
    // A format before the output names that output's format, not the input's.
    let cmd = "ffmpeg -f lavfi -i testsrc -f mp4 out.mp4";
    assert_eq!(files(cmd).written, ["/srv/app/out.mp4"]);
}

#[test]
fn imagemagick_writes_beside_info_and_null() {
    let cmd = "magick in.png -resize 50% -write out.png info:";
    assert_eq!(files(cmd).written, ["/srv/app/out.png"]);
    assert_eq!(category(cmd), Some(Category::Write));
    let cmd = "magick in.png info:details.txt";
    assert_eq!(files(cmd).written, ["/srv/app/details.txt"]);
    assert_eq!(
        phrase(cmd),
        "write the image details of in.png to details.txt"
    );
    let cmd = "magick in.png -resize 50% -write out.png null:";
    assert_eq!(files(cmd).written, ["/srv/app/out.png"]);
    assert_eq!(phrase(cmd), "convert in.png to out.png (resize `50%`)");
    assert_eq!(category(cmd), Some(Category::Write));
}

#[test]
fn mogrify_write_is_an_output() {
    assert_eq!(
        files("mogrify -resize 50% -write copy.png a.png").written,
        ["/srv/app/a.png", "/srv/app/copy.png"]
    );
}
