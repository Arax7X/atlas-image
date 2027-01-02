//! Image preparation for the web: sizing, cropping, converting and naming.
//!
//! The sizing maths lives in plain functions so it can be tested without any
//! image files. `process` ties it together for one file.

use image::{
    codecs::{
        gif::GifDecoder,
        jpeg::JpegEncoder,
        png::{PngDecoder, PngEncoder},
        webp::{WebPDecoder, WebPEncoder},
    },
    imageops::FilterType,
    AnimationDecoder, ColorType, DynamicImage, ImageDecoder, ImageEncoder, ImageFormat,
    ImageReader,
};
use serde::Serialize;
use std::fs::File;
use std::io::BufWriter;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

/// How the image should fit the requested box.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum Fit {
    /// Shrink to fit inside the box, keeping the aspect ratio.
    Contain,
    /// Fill the box and crop the overflow from the centre.
    Cover,
    /// Stretch to exactly the box.
    Exact,
}

/// What size the user asked for.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Target {
    /// Keep the current size (convert only).
    Original,
    /// A box; either side may be open.
    Box {
        width: Option<u32>,
        height: Option<u32>,
        fit: Fit,
    },
    /// Multiply both sides.
    Scale(f64),
}

/// The result of sizing: the size to resize to, and an optional centred crop after that.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Plan {
    pub resize: (u32, u32),
    pub crop: Option<(u32, u32)>,
}

impl Plan {
    pub fn output_size(&self) -> (u32, u32) {
        self.crop.unwrap_or(self.resize)
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct SizeError(pub String);

impl std::fmt::Display for SizeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

const MAX_SIDE: u64 = 32_768;

fn round(v: f64) -> u32 {
    (v.round() as u32).max(1)
}

/// Works out the resize (and crop) for an image of `w` × `h`.
///
/// Images are never enlarged unless `upscale` is true, so asking for a
/// 2000-pixel width on an 800-pixel photo leaves it at 800.
pub fn plan(w: u32, h: u32, target: Target, upscale: bool) -> Result<Plan, SizeError> {
    if w == 0 || h == 0 {
        return Err(SizeError("The image has no pixels.".into()));
    }
    let (wf, hf) = (w as f64, h as f64);
    let plan = match target {
        Target::Original => Plan {
            resize: (w, h),
            crop: None,
        },
        Target::Scale(s) => {
            if !(s.is_finite() && s > 0.0) {
                return Err(SizeError("Scale must be a positive number.".into()));
            }
            let s = if s > 1.0 && !upscale { 1.0 } else { s };
            Plan {
                resize: (round(wf * s), round(hf * s)),
                crop: None,
            }
        }
        Target::Box {
            width: None,
            height: None,
            ..
        } => {
            return Err(SizeError("Give a width, a height, or both.".into()));
        }
        Target::Box { width: Some(0), .. }
        | Target::Box {
            height: Some(0), ..
        } => {
            return Err(SizeError("Width and height must be at least 1.".into()));
        }
        Target::Box { width, height, fit } => {
            let (bw, bh) = match (width, height) {
                (Some(bw), Some(bh)) => (bw, bh),
                (Some(bw), None) => (bw, round(hf * bw as f64 / wf)),
                (None, Some(bh)) => (round(wf * bh as f64 / hf), bh),
                (None, None) => unreachable!(),
            };
            let one_side = width.is_none() || height.is_none();
            match (fit, one_side) {
                (Fit::Exact, false) => {
                    // A box too big for the image shrinks as a whole, so the
                    // shape that was asked for is kept.
                    let k = (wf / bw as f64).min(hf / bh as f64);
                    let resize = if !upscale && k < 1.0 {
                        (round(bw as f64 * k), round(bh as f64 * k))
                    } else {
                        (bw, bh)
                    };
                    Plan { resize, crop: None }
                }
                (Fit::Cover, false) => {
                    let s = (bw as f64 / wf).max(bh as f64 / hf);
                    let s = if s > 1.0 && !upscale { 1.0 } else { s };
                    let resize = (round(wf * s).max(1), round(hf * s).max(1));
                    let crop = (bw.min(resize.0), bh.min(resize.1));
                    Plan {
                        resize,
                        crop: if crop == resize { None } else { Some(crop) },
                    }
                }
                _ => {
                    let s = (bw as f64 / wf).min(bh as f64 / hf);
                    let s = if s > 1.0 && !upscale { 1.0 } else { s };
                    Plan {
                        resize: (round(wf * s), round(hf * s)),
                        crop: None,
                    }
                }
            }
        }
    };
    let (ow, oh) = plan.resize;
    if ow as u64 > MAX_SIDE || oh as u64 > MAX_SIDE {
        return Err(SizeError(format!(
            "{ow} × {oh} is larger than the {MAX_SIDE}-pixel limit."
        )));
    }
    Ok(plan)
}

/// Output formats we can write.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum OutFormat {
    Png,
    Jpg,
    Webp,
    Gif,
    Bmp,
    Tiff,
}

impl OutFormat {
    pub fn extension(self) -> &'static str {
        match self {
            OutFormat::Png => "png",
            OutFormat::Jpg => "jpg",
            OutFormat::Webp => "webp",
            OutFormat::Gif => "gif",
            OutFormat::Bmp => "bmp",
            OutFormat::Tiff => "tiff",
        }
    }

    pub fn image_format(self) -> ImageFormat {
        match self {
            OutFormat::Png => ImageFormat::Png,
            OutFormat::Jpg => ImageFormat::Jpeg,
            OutFormat::Webp => ImageFormat::WebP,
            OutFormat::Gif => ImageFormat::Gif,
            OutFormat::Bmp => ImageFormat::Bmp,
            OutFormat::Tiff => ImageFormat::Tiff,
        }
    }

    pub fn from_path(path: &Path) -> Option<Self> {
        match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
            "png" => Some(OutFormat::Png),
            "jpg" | "jpeg" | "jfif" => Some(OutFormat::Jpg),
            "webp" => Some(OutFormat::Webp),
            "gif" => Some(OutFormat::Gif),
            "bmp" => Some(OutFormat::Bmp),
            "tif" | "tiff" => Some(OutFormat::Tiff),
            _ => None,
        }
    }
}

/// Fills a name template. `{name}` is the input file name without extension,
/// `{w}` and `{h}` the output size, `{ext}` the output extension.
pub fn render_name(template: &str, name: &str, size: (u32, u32), ext: &str) -> String {
    let file = template
        .replace("{name}", name)
        .replace("{w}", &size.0.to_string())
        .replace("{h}", &size.1.to_string())
        .replace("{ext}", ext);
    // keep it a plain file name inside the output folder
    file.replace(['/', '\\'], "_")
}

pub const IMAGE_EXTENSIONS: &[&str] = &[
    "png", "jpg", "jpeg", "jfif", "webp", "gif", "bmp", "tif", "tiff", "ico", "tga", "qoi", "pnm",
    "ppm", "pgm", "pbm", "pam", "avif", "heic", "heif",
];

/// Like [`collect_inputs`], but goes into subfolders too. Each file comes with
/// the subfolder it sits in, counted from the folder that was asked for.
/// Hidden folders, linked folders and `skip` (the output folder) are left out.
pub fn collect_tree(
    paths: &[PathBuf],
    skip: Option<&Path>,
) -> std::io::Result<Vec<(PathBuf, PathBuf)>> {
    let skip = skip.and_then(|p| p.canonicalize().ok());
    let mut out = Vec::new();
    for p in paths {
        if !p.is_dir() {
            out.push((p.clone(), PathBuf::new()));
            continue;
        }
        let mut waiting = vec![PathBuf::new()];
        let mut found = Vec::new();
        while let Some(below) = waiting.pop() {
            // Joining an empty path would add a trailing separator.
            let dir = if below.as_os_str().is_empty() {
                p.clone()
            } else {
                p.join(&below)
            };
            for file in collect_inputs(std::slice::from_ref(&dir))? {
                found.push((file, below.clone()));
            }
            for entry in std::fs::read_dir(&dir)?.filter_map(Result::ok) {
                let hidden = entry.file_name().to_string_lossy().starts_with('.');
                let skipped = skip.is_some() && entry.path().canonicalize().ok() == skip;
                if !hidden && !skipped && entry.file_type().is_ok_and(|t| t.is_dir()) {
                    waiting.push(below.join(entry.file_name()));
                }
            }
        }
        found.sort();
        out.extend(found);
    }
    Ok(out)
}

/// Expands folders into the image files inside them (not recursive), sorted.
pub fn collect_inputs(paths: &[PathBuf]) -> std::io::Result<Vec<PathBuf>> {
    let mut out = Vec::new();
    for p in paths {
        if p.is_dir() {
            let mut files: Vec<PathBuf> = std::fs::read_dir(p)?
                .filter_map(Result::ok)
                .map(|e| e.path())
                .filter(|f| {
                    f.is_file()
                        && f.extension().and_then(|e| e.to_str()).is_some_and(|e| {
                            IMAGE_EXTENSIONS.contains(&e.to_ascii_lowercase().as_str())
                        })
                })
                .collect();
            files.sort();
            out.extend(files);
        } else {
            out.push(p.clone());
        }
    }
    Ok(out)
}

/// Opens an image and turns it upright using its EXIF orientation.
pub fn open_upright(path: &Path) -> image::ImageResult<(DynamicImage, Option<ImageFormat>)> {
    let reader = ImageReader::open(path)?.with_guessed_format()?;
    let format = reader.format();
    // Listed with the images so that a folder of iPhone photos is not passed over in silence.
    let extension = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    if format.is_none() && ["heic", "heif"].contains(&extension.to_ascii_lowercase().as_str()) {
        return Err(image::ImageError::IoError(std::io::Error::new(
            std::io::ErrorKind::Unsupported,
            "HEIC photos can't be read yet; export them as JPEG first",
        )));
    }
    let mut decoder = reader.into_decoder()?;
    let orientation = decoder.orientation()?;
    let mut img = DynamicImage::from_decoder(decoder)?;
    img.apply_orientation(orientation);
    Ok((img, format))
}

pub fn apply(img: &DynamicImage, plan: Plan, filter: FilterType) -> DynamicImage {
    let (w, h) = plan.resize;
    let mut out = if (w, h) == (img.width(), img.height()) {
        img.clone()
    } else if img.color().has_alpha() && filter != FilterType::Nearest {
        resize_with_alpha(img, w, h, filter)
    } else {
        img.resize_exact(w, h, filter)
    };
    if let Some((cw, ch)) = plan.crop {
        let x = (w - cw) / 2;
        let y = (h - ch) / 2;
        out = out.crop_imm(x, y, cw, ch);
    }
    out
}

/// Resizes with each colour weighted by its opacity. Averaged as they are, the
/// hidden colour of transparent pixels (usually black) leaves a dark edge around
/// logos and icons.
fn resize_with_alpha(img: &DynamicImage, w: u32, h: u32, filter: FilterType) -> DynamicImage {
    let mut weighted = img.to_rgba32f();
    for p in weighted.pixels_mut() {
        let a = p[3];
        for c in &mut p.0[..3] {
            *c *= a;
        }
    }
    let mut out = DynamicImage::ImageRgba32F(weighted)
        .resize_exact(w, h, filter)
        .into_rgba32f();
    for p in out.pixels_mut() {
        let a = p[3];
        for c in &mut p.0[..3] {
            *c = if a > 0.0 { (*c / a).min(1.0) } else { 0.0 };
        }
    }
    let out = DynamicImage::ImageRgba32F(out);
    match img.color() {
        ColorType::La8 => DynamicImage::ImageLumaA8(out.to_luma_alpha8()),
        ColorType::La16 => DynamicImage::ImageLumaA16(out.to_luma_alpha16()),
        ColorType::Rgba16 => DynamicImage::ImageRgba16(out.to_rgba16()),
        ColorType::Rgba32F => out,
        _ => DynamicImage::ImageRgba8(out.to_rgba8()),
    }
}

/// Whether the file holds an animation (GIF, PNG or WebP with several frames).
pub fn is_animated(path: &Path) -> bool {
    let open = || File::open(path).ok().map(std::io::BufReader::new);
    let format = ImageReader::open(path)
        .ok()
        .and_then(|r| r.with_guessed_format().ok())
        .and_then(|r| r.format());
    match format {
        Some(ImageFormat::Gif) => open()
            .and_then(|f| GifDecoder::new(f).ok())
            .is_some_and(|d| d.into_frames().take(2).count() > 1),
        Some(ImageFormat::Png) => open()
            .and_then(|f| PngDecoder::new(f).ok())
            .is_some_and(|d| d.is_apng().unwrap_or(false)),
        Some(ImageFormat::WebP) => open()
            .and_then(|f| WebPDecoder::new(f).ok())
            .is_some_and(|d| d.has_animation()),
        _ => false,
    }
}

/// Whether a TIFF holds more than one page, as scanners write them.
pub fn has_more_pages(path: &Path) -> bool {
    let is_tiff = ImageReader::open(path)
        .ok()
        .and_then(|r| r.with_guessed_format().ok())
        .is_some_and(|r| r.format() == Some(ImageFormat::Tiff));
    is_tiff
        && File::open(path)
            .ok()
            .and_then(|f| tiff::decoder::Decoder::new(std::io::BufReader::new(f)).ok())
            .is_some_and(|d| d.more_images())
}

/// The embedded RGB colour profile, such as the Display P3 one in phone photos.
pub fn color_profile(path: &Path) -> Option<Vec<u8>> {
    let reader = ImageReader::open(path).ok()?.with_guessed_format().ok()?;
    let profile = reader.into_decoder().ok()?.icc_profile().ok()??;
    // Bytes 16..20 name the colour space. Pixels are written as RGB, so a CMYK
    // or grey profile would no longer describe them.
    (profile.get(16..20) == Some(b"RGB ")).then_some(profile)
}

/// Like [`save`], but keeps a colour profile in JPEG, PNG and WebP output so
/// colours don't shift.
pub fn save_with_profile(
    img: &DynamicImage,
    path: &Path,
    format: OutFormat,
    quality: u8,
    profile: Option<Vec<u8>>,
) -> image::ImageResult<()> {
    write_whole(path, |temp| {
        encode_with_profile(img, temp, format, quality, profile)
    })
}

fn encode_with_profile(
    img: &DynamicImage,
    path: &Path,
    format: OutFormat,
    quality: u8,
    profile: Option<Vec<u8>>,
) -> image::ImageResult<()> {
    let Some(profile) = profile.filter(|_| img.color().has_color()) else {
        return encode(img, path, format, quality);
    };
    // A format that can't hold a profile is still written, just without it.
    match format {
        OutFormat::Jpg => {
            let mut w = BufWriter::new(File::create(path)?);
            let mut encoder = JpegEncoder::new_with_quality(&mut w, quality.clamp(1, 100));
            let _ = encoder.set_icc_profile(profile);
            encoder.encode_image(&flatten_on_white(img))
        }
        OutFormat::Png => {
            let mut encoder = PngEncoder::new(BufWriter::new(File::create(path)?));
            let _ = encoder.set_icc_profile(profile);
            img.write_with_encoder(encoder)
        }
        OutFormat::Webp => {
            let mut encoder = WebPEncoder::new_lossless(BufWriter::new(File::create(path)?));
            let _ = encoder.set_icc_profile(profile);
            DynamicImage::ImageRgba8(img.to_rgba8()).write_with_encoder(encoder)
        }
        _ => encode(img, path, format, quality),
    }
}

/// Writes through a temporary file beside `path`, so that a failed write leaves
/// no empty file behind and does not destroy the file already there.
fn write_whole(
    path: &Path,
    write: impl FnOnce(&Path) -> image::ImageResult<()>,
) -> image::ImageResult<()> {
    static COUNT: AtomicUsize = AtomicUsize::new(0);
    let temp = path.with_file_name(format!(
        ".atlas-image-{}-{}.part",
        std::process::id(),
        COUNT.fetch_add(1, Ordering::Relaxed)
    ));
    let done = write(&temp).and_then(|()| Ok(std::fs::rename(&temp, path)?));
    if done.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    done
}

/// Writes `img` in `format`. JPEG uses `quality` (1–100) and drops transparency
/// onto white; the others are lossless.
pub fn save(
    img: &DynamicImage,
    path: &Path,
    format: OutFormat,
    quality: u8,
) -> image::ImageResult<()> {
    write_whole(path, |temp| encode(img, temp, format, quality))
}

fn encode(
    img: &DynamicImage,
    path: &Path,
    format: OutFormat,
    quality: u8,
) -> image::ImageResult<()> {
    match format {
        OutFormat::Jpg => {
            let rgb = flatten_on_white(img);
            let mut w = BufWriter::new(File::create(path)?);
            JpegEncoder::new_with_quality(&mut w, quality.clamp(1, 100)).encode_image(&rgb)
        }
        // GIF only takes 8-bit colour, so grey and 16-bit images are widened first.
        OutFormat::Gif => {
            DynamicImage::ImageRgba8(img.to_rgba8()).save_with_format(path, ImageFormat::Gif)
        }
        // TIFF has no grey-with-transparency layout here, so widen it to RGBA.
        OutFormat::Tiff if img.color() == ColorType::La8 => {
            DynamicImage::ImageRgba8(img.to_rgba8()).save_with_format(path, ImageFormat::Tiff)
        }
        OutFormat::Tiff if img.color() == ColorType::La16 => {
            DynamicImage::ImageRgba16(img.to_rgba16()).save_with_format(path, ImageFormat::Tiff)
        }
        other => img.save_with_format(path, other.image_format()),
    }
}

fn flatten_on_white(img: &DynamicImage) -> DynamicImage {
    if !img.color().has_alpha() {
        return DynamicImage::ImageRgb8(img.to_rgb8());
    }
    let rgba = img.to_rgba8();
    let mut rgb = image::RgbImage::new(rgba.width(), rgba.height());
    for (src, dst) in rgba.pixels().zip(rgb.pixels_mut()) {
        let a = src[3] as u32;
        for c in 0..3 {
            dst[c] = ((src[c] as u32 * a + 255 * (255 - a) + 127) / 255) as u8;
        }
    }
    DynamicImage::ImageRgb8(rgb)
}

#[derive(Debug, Serialize)]
pub struct Info {
    pub path: String,
    pub format: String,
    pub width: u32,
    pub height: u32,
    pub color: String,
    pub has_alpha: bool,
    pub bytes: u64,
    pub megapixels: f64,
    pub aspect: String,
}

fn gcd(a: u32, b: u32) -> u32 {
    if b == 0 {
        a
    } else {
        gcd(b, a % b)
    }
}

pub fn aspect_ratio(w: u32, h: u32) -> String {
    let g = gcd(w, h).max(1);
    let (a, b) = (w / g, h / g);
    if a <= 50 && b <= 50 {
        format!("{a}:{b}")
    } else {
        format!("{:.2}:1", w as f64 / h as f64)
    }
}

pub fn inspect(path: &Path) -> Result<Info, String> {
    let bytes = std::fs::metadata(path).map_err(|e| e.to_string())?.len();
    let (img, format) = open_upright(path).map_err(|e| e.to_string())?;
    let (w, h) = (img.width(), img.height());
    Ok(Info {
        path: path.display().to_string(),
        format: format
            // The first extension listed for the PPM family is "pbm", one kind of it.
            .map(|f| match f {
                ImageFormat::Pnm => "pnm".to_string(),
                f => f.extensions_str()[0].to_string(),
            })
            .unwrap_or_else(|| "unknown".into()),
        width: w,
        height: h,
        color: format!("{:?}", img.color()),
        has_alpha: img.color().has_alpha(),
        bytes,
        megapixels: ((w as f64 * h as f64) / 1e6 * 100.0).round() / 100.0,
        aspect: aspect_ratio(w, h),
    })
}

pub fn human_bytes(n: u64) -> String {
    const UNITS: [&str; 4] = ["B", "KB", "MB", "GB"];
    let mut v = n as f64;
    let mut i = 0;
    while v >= 1024.0 && i < UNITS.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    if i == 0 {
        format!("{n} B")
    } else {
        format!("{v:.1} {}", UNITS[i])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bx(width: Option<u32>, height: Option<u32>, fit: Fit) -> Target {
        Target::Box { width, height, fit }
    }

    #[test]
    fn contain_keeps_aspect_ratio() {
        assert_eq!(
            plan(4000, 3000, bx(Some(1600), Some(1600), Fit::Contain), false)
                .unwrap()
                .output_size(),
            (1600, 1200)
        );
        assert_eq!(
            plan(3000, 4000, bx(Some(1600), Some(1600), Fit::Contain), false)
                .unwrap()
                .output_size(),
            (1200, 1600)
        );
        assert_eq!(
            plan(4000, 3000, bx(Some(800), None, Fit::Contain), false)
                .unwrap()
                .output_size(),
            (800, 600)
        );
        assert_eq!(
            plan(4000, 3000, bx(None, Some(300), Fit::Contain), false)
                .unwrap()
                .output_size(),
            (400, 300)
        );
    }

    #[test]
    fn never_enlarges_unless_asked() {
        assert_eq!(
            plan(800, 600, bx(Some(2000), None, Fit::Contain), false)
                .unwrap()
                .output_size(),
            (800, 600)
        );
        assert_eq!(
            plan(800, 600, bx(Some(2000), None, Fit::Contain), true)
                .unwrap()
                .output_size(),
            (2000, 1500)
        );
        assert_eq!(
            plan(800, 600, Target::Scale(2.0), false)
                .unwrap()
                .output_size(),
            (800, 600)
        );
        assert_eq!(
            plan(800, 600, Target::Scale(2.0), true)
                .unwrap()
                .output_size(),
            (1600, 1200)
        );
        assert_eq!(
            plan(800, 600, Target::Scale(0.5), false)
                .unwrap()
                .output_size(),
            (400, 300)
        );
    }

    #[test]
    fn cover_fills_then_crops_centre() {
        let p = plan(4000, 3000, bx(Some(1000), Some(1000), Fit::Cover), false).unwrap();
        assert_eq!(p.resize, (1333, 1000));
        assert_eq!(p.crop, Some((1000, 1000)));
        // too small to fill: crop what we can without enlarging
        let small = plan(600, 400, bx(Some(500), Some(500), Fit::Cover), false).unwrap();
        assert_eq!(small.output_size(), (500, 400));
    }

    #[test]
    fn exact_stretches() {
        assert_eq!(
            plan(4000, 3000, bx(Some(100), Some(100), Fit::Exact), false)
                .unwrap()
                .output_size(),
            (100, 100)
        );
    }

    #[test]
    fn exact_keeps_the_asked_shape_on_a_small_image() {
        let p = plan(300, 1000, bx(Some(800), Some(200), Fit::Exact), false).unwrap();
        assert_eq!(p.output_size(), (300, 75));
        let up = plan(300, 1000, bx(Some(800), Some(200), Fit::Exact), true).unwrap();
        assert_eq!(up.output_size(), (800, 200));
    }

    #[test]
    fn rejects_bad_sizes() {
        assert!(plan(100, 100, bx(None, None, Fit::Contain), false).is_err());
        assert!(plan(100, 100, bx(Some(0), None, Fit::Contain), false).is_err());
        assert!(plan(100, 100, Target::Scale(-1.0), false).is_err());
        assert!(plan(100, 100, Target::Scale(1000.0), true)
            .unwrap_err()
            .0
            .contains("limit"));
        assert!(plan(0, 100, Target::Original, false).is_err());
    }

    #[test]
    fn tiny_results_stay_at_least_one_pixel() {
        assert_eq!(
            plan(5000, 10, bx(Some(100), None, Fit::Contain), false)
                .unwrap()
                .output_size(),
            (100, 1)
        );
    }

    #[test]
    fn shrinking_a_transparent_image_adds_no_dark_edge() {
        let square = |x: u32, y: u32| (17..47).contains(&x) && (17..47).contains(&y);
        let rgba = DynamicImage::ImageRgba8(image::RgbaImage::from_fn(64, 64, |x, y| {
            image::Rgba(if square(x, y) { [255; 4] } else { [0; 4] })
        }));
        let grey = DynamicImage::ImageLumaA16(rgba.to_luma_alpha16());
        let half = Plan {
            resize: (16, 16),
            crop: None,
        };
        for img in [rgba, grey] {
            let out = apply(&img, half, FilterType::Lanczos3);
            assert_eq!(out.color(), img.color());
            for p in out.to_rgba8().pixels().filter(|p| p[3] > 8) {
                assert!(p[0] >= 250, "{p:?}");
            }
        }
    }

    #[test]
    fn names() {
        assert_eq!(
            render_name("{name}-{w}x{h}.{ext}", "beach", (800, 600), "webp"),
            "beach-800x600.webp"
        );
        assert_eq!(
            render_name("../{name}.{ext}", "x", (1, 1), "png"),
            ".._x.png"
        );
    }

    #[test]
    fn formats_from_paths() {
        assert_eq!(
            OutFormat::from_path(Path::new("a/B.JPEG")),
            Some(OutFormat::Jpg)
        );
        assert_eq!(OutFormat::from_path(Path::new("a.heic")), None);
    }

    #[test]
    fn ratios_and_bytes() {
        assert_eq!(aspect_ratio(1920, 1080), "16:9");
        assert_eq!(aspect_ratio(4000, 3000), "4:3");
        assert_eq!(aspect_ratio(1001, 1000), "1.00:1");
        assert_eq!(human_bytes(512), "512 B");
        assert_eq!(human_bytes(1536), "1.5 KB");
        assert_eq!(human_bytes(5 * 1024 * 1024), "5.0 MB");
    }
}
