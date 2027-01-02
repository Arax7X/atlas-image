/// `println!`, except that a reader that stops early, as `head` does, ends the
/// program quietly instead of with a panic.
macro_rules! println {
    ($($arg:tt)*) => {{
        use std::io::Write as _;
        if let Err(error) = writeln!(std::io::stdout(), $($arg)*) {
            if error.kind() == std::io::ErrorKind::BrokenPipe {
                std::process::exit(141);
            }
            panic!("failed printing to stdout: {error}");
        }
    }};
}

use atlas_image::{
    apply, collect_inputs, collect_tree, color_profile, has_more_pages, human_bytes, inspect,
    is_animated, open_upright, plan, render_name, save_with_profile, Fit, OutFormat, Target,
};
use clap::{Args, Parser, Subcommand, ValueEnum};
use image::imageops::FilterType;
use rayon::prelude::*;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Mutex;

#[derive(Parser)]
#[command(name = "atlas-image", version)]
#[command(about = "Inspect, resize, crop and convert images, one file or a whole folder at a time")]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Show format, size, colour type and file size
    Inspect {
        /// Image files or folders
        #[arg(required = true)]
        inputs: Vec<PathBuf>,
        /// Print JSON
        #[arg(long)]
        json: bool,
        /// Look in subfolders too
        #[arg(short, long)]
        recursive: bool,
    },
    /// Resize (and optionally crop or convert) images
    Resize(Resize),
    /// Convert images to another format without resizing
    Convert {
        #[arg(required = true)]
        inputs: Vec<PathBuf>,
        #[command(flatten)]
        output: Output,
    },
}

#[derive(Args)]
struct Resize {
    /// Image files or folders
    #[arg(required = true)]
    inputs: Vec<PathBuf>,
    /// Target width in pixels
    #[arg(short = 'W', long)]
    width: Option<u32>,
    /// Target height in pixels
    #[arg(short = 'H', long)]
    height: Option<u32>,
    /// Longest side in pixels (shortcut for --width N --height N --fit contain)
    #[arg(long, conflicts_with_all = ["width", "height", "scale"])]
    max: Option<u32>,
    /// Multiply both sides, e.g. 0.5 or 2
    #[arg(long, conflicts_with_all = ["width", "height"])]
    scale: Option<f64>,
    /// How to fit a width × height box
    #[arg(long, value_enum, default_value_t = Fit::Contain)]
    fit: Fit,
    /// Allow making images larger than they are
    #[arg(long)]
    upscale: bool,
    /// Resampling filter
    #[arg(long, value_enum, default_value_t = Filter::Lanczos)]
    filter: Filter,
    #[command(flatten)]
    output: Output,
}

#[derive(Args)]
struct Output {
    /// Folder to write into (created if needed)
    #[arg(long, conflicts_with = "output")]
    out: Option<PathBuf>,
    /// Exact output file (one input only)
    #[arg(short = 'o', long)]
    output: Option<PathBuf>,
    /// Output format (default: same as the input, or from --output's extension)
    #[arg(short, long, value_enum)]
    format: Option<OutFormat>,
    /// JPEG quality, 1–100
    #[arg(short, long, default_value_t = 85, value_parser = clap::value_parser!(u8).range(1..=100))]
    quality: u8,
    /// File name template for --out: {name}, {w}, {h}, {ext}
    #[arg(long, default_value = "{name}-{w}x{h}.{ext}")]
    name: String,
    /// Replace files that already exist
    #[arg(long)]
    force: bool,
    /// Look in subfolders too; --out keeps the same folder layout
    #[arg(short, long)]
    recursive: bool,
    /// List what would be written and change nothing
    #[arg(long)]
    dry_run: bool,
    /// Leave existing outputs alone and do not count them as failures
    #[arg(long, conflicts_with = "force")]
    skip_existing: bool,
}

#[derive(Clone, Copy, ValueEnum)]
enum Filter {
    Nearest,
    Bilinear,
    Bicubic,
    Lanczos,
}

impl From<Filter> for FilterType {
    fn from(f: Filter) -> Self {
        match f {
            Filter::Nearest => FilterType::Nearest,
            Filter::Bilinear => FilterType::Triangle,
            Filter::Bicubic => FilterType::CatmullRom,
            Filter::Lanczos => FilterType::Lanczos3,
        }
    }
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match cli.command {
        Commands::Inspect {
            inputs,
            json,
            recursive,
        } => run_inspect(&inputs, json, recursive),
        Commands::Resize(r) => {
            let target = if let Some(m) = r.max {
                Target::Box {
                    width: Some(m),
                    height: Some(m),
                    fit: Fit::Contain,
                }
            } else if let Some(s) = r.scale {
                Target::Scale(s)
            } else if r.width.is_none() && r.height.is_none() {
                eprintln!("Give --width, --height, --max or --scale.");
                return ExitCode::from(2);
            } else {
                Target::Box {
                    width: r.width,
                    height: r.height,
                    fit: r.fit,
                }
            };
            run_batch(&r.inputs, target, r.upscale, r.filter.into(), &r.output)
        }
        Commands::Convert { inputs, output } => {
            if output.format.is_none() && output.output.is_none() {
                eprintln!("Give --format, for example --format webp.");
                return ExitCode::from(2);
            }
            run_batch(
                &inputs,
                Target::Original,
                false,
                FilterType::Lanczos3,
                &output,
            )
        }
    }
}

/// The files to work on, each with the subfolder it was found in.
fn gather(
    inputs: &[PathBuf],
    recursive: bool,
    skip: Option<&Path>,
) -> std::io::Result<Vec<(PathBuf, PathBuf)>> {
    if recursive {
        return collect_tree(inputs, skip);
    }
    Ok(collect_inputs(inputs)?
        .into_iter()
        .map(|f| (f, PathBuf::new()))
        .collect())
}

fn run_inspect(inputs: &[PathBuf], json: bool, recursive: bool) -> ExitCode {
    let files: Vec<PathBuf> = match gather(inputs, recursive, None) {
        Ok(f) => f.into_iter().map(|(file, _)| file).collect(),
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::from(2);
        }
    };
    let results: Vec<_> = files.par_iter().map(|f| (f, inspect(f))).collect();
    let mut failed = false;
    if json {
        let ok: Vec<_> = results
            .iter()
            .filter_map(|(_, r)| r.as_ref().ok())
            .collect();
        println!(
            "{}",
            serde_json::to_string_pretty(&ok).expect("serializable")
        );
    }
    for (file, result) in &results {
        match result {
            Ok(i) if !json => println!(
                "{}  {} × {}  {}  {}  {} MP  {}{}",
                i.path,
                i.width,
                i.height,
                i.format.to_uppercase(),
                human_bytes(i.bytes),
                i.megapixels,
                i.aspect,
                if i.has_alpha { "  transparency" } else { "" }
            ),
            Ok(_) => {}
            Err(e) => {
                failed = true;
                eprintln!("✗ {}: {e}", file.display());
            }
        }
    }
    if failed {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

fn output_for(
    input: &Path,
    below: &Path,
    size: (u32, u32),
    format: OutFormat,
    out: &Output,
) -> PathBuf {
    if let Some(o) = &out.output {
        return o.clone();
    }
    let name = input
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "image".into());
    let mut file = render_name(&out.name, &name, size, format.extension());
    // A template such as `{name}` would write a file nothing recognises as an image.
    if OutFormat::from_path(Path::new(&file)).is_none() {
        file = format!("{file}.{}", format.extension());
    }
    match &out.out {
        Some(dir) => dir.join(below).join(file),
        None => input.with_file_name(file),
    }
}

/// The format named by `--format`, by the `--output` file, or by an extension
/// written into the `--name` template.
fn asked_format(out: &Output) -> Result<Option<OutFormat>, String> {
    let (path, from) = match &out.output {
        Some(o) => (o.as_path(), "--output"),
        None => (Path::new(&out.name), "--name"),
    };
    let named = OutFormat::from_path(path);
    match (out.format, named) {
        (Some(format), Some(named)) if format != named => Err(format!(
            "--format {} does not match the extension in {from} ({})",
            format.extension(),
            path.display()
        )),
        (Some(format), None) if out.output.is_some() && other_image(path) => Err(format!(
            "can't write {}: it would hold a {} image under another format's name",
            path.display(),
            format.extension()
        )),
        (Some(format), _) => Ok(Some(format)),
        (None, None) if out.output.is_some() && path.extension().is_some() => Err(format!(
            "can't write {}: use png, jpg, webp, gif, bmp or tiff",
            path.display()
        )),
        (None, named) => Ok(named),
    }
}

/// Whether the extension names a kind of image that cannot be written.
fn other_image(path: &Path) -> bool {
    let extension = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    [
        "ico", "cur", "tga", "qoi", "pnm", "ppm", "pgm", "pbm", "pam", "avif", "heic", "heif",
        "svg", "jxl",
    ]
    .contains(&extension.to_ascii_lowercase().as_str())
}

fn same_file(a: &Path, b: &Path) -> bool {
    a == b || matches!((a.canonicalize(), b.canonicalize()), (Ok(a), Ok(b)) if a == b)
}

fn run_batch(
    inputs: &[PathBuf],
    target: Target,
    upscale: bool,
    filter: FilterType,
    out: &Output,
) -> ExitCode {
    let files = match gather(inputs, out.recursive, out.out.as_deref()) {
        Ok(f) if f.is_empty() => {
            eprintln!("No images found.");
            return ExitCode::from(2);
        }
        Ok(f) => f,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::from(2);
        }
    };
    if out.output.is_some() && files.len() > 1 {
        eprintln!("--output takes one input; use --out <folder> for several.");
        return ExitCode::from(2);
    }
    if let Some(dir) = out.out.as_ref().filter(|_| !out.dry_run) {
        if let Err(e) = std::fs::create_dir_all(dir) {
            eprintln!("Couldn't create {}: {e}", dir.display());
            return ExitCode::from(2);
        }
    }

    // Every file given to this run is an original, whichever input is being written.
    let originals: HashSet<PathBuf> = files
        .iter()
        .filter_map(|(input, _)| input.canonicalize().ok())
        .collect();

    // Names already taken in this run, so that a.png and a.jpg cannot both become a.webp.
    let claimed = Mutex::new(HashSet::new());
    let results: Vec<Result<String, String>> = files
        .par_iter()
        .map(|(input, below)| -> Result<String, String> {
            let fail = |e: String| format!("✗ {}: {e}", input.display());
            let (img, in_format) = open_upright(input).map_err(|e| fail(e.to_string()))?;
            let p = plan(img.width(), img.height(), target, upscale).map_err(|e| fail(e.0))?;
            // The file's extension and its contents have to agree.
            let asked = asked_format(out).map_err(fail)?;
            let format = asked
                .or_else(|| OutFormat::from_path(input))
                .or_else(|| {
                    in_format.and_then(|f| {
                        OutFormat::from_path(Path::new(&format!("x.{}", f.extensions_str()[0])))
                    })
                })
                .unwrap_or(OutFormat::Png);
            let dest = output_for(input, below, p.output_size(), format, out);
            if dest.exists() && out.skip_existing && !same_file(&dest, input) {
                return Ok(format!(
                    "skipped {}, {} exists",
                    input.display(),
                    dest.display()
                ));
            }
            if dest.exists() && !out.force {
                return Err(fail(format!(
                    "{} already exists (use --force to replace it)",
                    dest.display()
                )));
            }
            if same_file(&dest, input) {
                return Err(fail(
                    "the output would replace the original; use --out or --name".into(),
                ));
            }
            if dest.canonicalize().is_ok_and(|d| originals.contains(&d)) {
                return Err(fail(format!(
                    "the output would replace {}, which is also an input; use --out or --name",
                    dest.display()
                )));
            }
            if !claimed
                .lock()
                .expect("no panic while held")
                .insert(dest.clone())
            {
                return Err(fail(format!(
                    "another input already writes {}; rename one or add {{ext}} to --name",
                    dest.display()
                )));
            }
            if out.dry_run {
                let (w, h) = p.output_size();
                return Ok(format!(
                    "would write {} → {}  {w} × {h}",
                    input.display(),
                    dest.display()
                ));
            }
            // Like --out, --output may name a folder that does not exist yet.
            if let Some(dir) = dest.parent().filter(|d| !d.as_os_str().is_empty()) {
                std::fs::create_dir_all(dir)
                    .map_err(|e| fail(format!("couldn't create {}: {e}", dir.display())))?;
            }
            let result = apply(&img, p, filter);
            save_with_profile(&result, &dest, format, out.quality, color_profile(input))
                .map_err(|e| fail(e.to_string()))?;
            let before = std::fs::metadata(input).map(|m| m.len()).unwrap_or(0);
            let after = std::fs::metadata(&dest).map(|m| m.len()).unwrap_or(0);
            let (w, h) = p.output_size();
            let mut note = String::new();
            if after > before && before > 0 {
                note.push_str("  (larger than the original)");
            }
            if is_animated(input) {
                note.push_str("  (animated: only the first frame was kept)");
            }
            if has_more_pages(input) {
                note.push_str("  (several pages: only the first was kept)");
            }
            Ok(format!(
                "✓ {} → {}  {w} × {h}  {} → {}{note}",
                input.display(),
                dest.display(),
                human_bytes(before),
                human_bytes(after)
            ))
        })
        .collect();

    let mut failed = 0;
    for r in &results {
        match r {
            Ok(line) => println!("{line}"),
            Err(line) => {
                failed += 1;
                eprintln!("{line}");
            }
        }
    }
    if results.len() > 1 {
        println!(
            "{} of {} images done.",
            results.len() - failed,
            results.len()
        );
    }
    if failed > 0 {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}
