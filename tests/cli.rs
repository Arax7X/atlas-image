use image::{DynamicImage, GenericImageView, ImageFormat, Rgb, RgbImage, Rgba, RgbaImage};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("atlas-image-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn run(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_atlas-image"))
        .args(args)
        .output()
        .unwrap()
}

fn s(p: &Path) -> &str {
    p.to_str().unwrap()
}

fn stdout(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}

fn stderr(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

/// A landscape test photo: left half red, right half blue.
fn photo(path: &Path, w: u32, h: u32) {
    let img = RgbImage::from_fn(w, h, |x, _| {
        if x < w / 2 {
            Rgb([220, 30, 30])
        } else {
            Rgb([30, 30, 220])
        }
    });
    img.save(path).unwrap();
}

/// Adds an EXIF block saying "rotate 90° clockwise" (orientation 6) to a JPEG, like a phone camera does.
fn add_exif_orientation_6(jpeg: &[u8]) -> Vec<u8> {
    let mut tiff = b"II*\x00\x08\x00\x00\x00".to_vec();
    tiff.extend([1, 0]); // one entry
    tiff.extend([0x12, 0x01, 3, 0, 1, 0, 0, 0, 6, 0, 0, 0]); // Orientation, SHORT, 1, value 6
    tiff.extend([0, 0, 0, 0]); // no next IFD
    let mut app1 = b"Exif\x00\x00".to_vec();
    app1.extend(tiff);
    let len = (app1.len() + 2) as u16;
    let mut out = jpeg[..2].to_vec(); // SOI
    out.extend([0xFF, 0xE1]);
    out.extend(len.to_be_bytes());
    out.extend(app1);
    out.extend(&jpeg[2..]);
    out
}

#[test]
fn resize_a_folder_with_max_size() {
    let d = tmp("folder");
    photo(&d.join("wide.png"), 400, 200);
    photo(&d.join("tall.png"), 100, 300);
    std::fs::write(d.join("notes.txt"), "not an image").unwrap();
    let out = d.join("out");
    let o = run(&["resize", s(&d), "--max", "150", "--out", s(&out)]);
    assert!(o.status.success(), "{}", stderr(&o));
    assert!(stdout(&o).contains("2 of 2 images done."));
    assert_eq!(
        image::open(out.join("wide-150x75.png"))
            .unwrap()
            .dimensions(),
        (150, 75)
    );
    assert_eq!(
        image::open(out.join("tall-50x150.png"))
            .unwrap()
            .dimensions(),
        (50, 150)
    );
}

#[test]
fn cover_makes_square_thumbnails_from_the_centre() {
    let d = tmp("cover");
    photo(&d.join("p.png"), 400, 200);
    let o = run(&[
        "resize",
        s(&d.join("p.png")),
        "-W",
        "100",
        "-H",
        "100",
        "--fit",
        "cover",
        "-o",
        s(&d.join("thumb.png")),
    ]);
    assert!(o.status.success(), "{}", stderr(&o));
    let t = image::open(d.join("thumb.png")).unwrap().to_rgb8();
    assert_eq!(t.dimensions(), (100, 100));
    // the centre crop keeps both colours: red on the left, blue on the right
    assert!(t.get_pixel(5, 50)[0] > 150);
    assert!(t.get_pixel(95, 50)[2] > 150);
}

#[test]
fn does_not_enlarge_without_upscale() {
    let d = tmp("noup");
    photo(&d.join("small.png"), 80, 40);
    run(&[
        "resize",
        s(&d.join("small.png")),
        "-W",
        "800",
        "-o",
        s(&d.join("a.png")),
    ]);
    assert_eq!(image::open(d.join("a.png")).unwrap().dimensions(), (80, 40));
    run(&[
        "resize",
        s(&d.join("small.png")),
        "--scale",
        "2",
        "--upscale",
        "-o",
        s(&d.join("b.png")),
    ]);
    assert_eq!(
        image::open(d.join("b.png")).unwrap().dimensions(),
        (160, 80)
    );
}

#[test]
fn phone_photos_come_out_upright() {
    let d = tmp("exif");
    let src = d.join("src.jpg");
    photo(&src, 120, 60);
    let rotated = add_exif_orientation_6(&std::fs::read(&src).unwrap());
    std::fs::write(d.join("phone.jpg"), rotated).unwrap();

    let info = run(&["inspect", "--json", s(&d.join("phone.jpg"))]);
    let v: serde_json::Value = serde_json::from_slice(&info.stdout).unwrap();
    assert_eq!(
        (v[0]["width"].as_u64(), v[0]["height"].as_u64()),
        (Some(60), Some(120)),
        "inspect reports the upright size"
    );

    let o = run(&[
        "convert",
        s(&d.join("phone.jpg")),
        "--format",
        "png",
        "--out",
        s(&d.join("out")),
        "--name",
        "{name}.{ext}",
    ]);
    assert!(o.status.success(), "{}", stderr(&o));
    let img = image::open(d.join("out/phone.png")).unwrap().to_rgb8();
    assert_eq!(img.dimensions(), (60, 120));
    // rotated clockwise: what was the left (red) half is now on top
    assert!(img.get_pixel(30, 10)[0] > 150);
    assert!(img.get_pixel(30, 110)[2] > 150);
}

#[test]
fn converts_to_jpeg_with_quality_and_flattens_transparency_on_white() {
    let d = tmp("jpeg");
    let img = RgbaImage::from_fn(64, 64, |x, _| {
        if x < 32 {
            Rgba([0, 0, 0, 0])
        } else {
            Rgba([0, 120, 0, 255])
        }
    });
    DynamicImage::ImageRgba8(img)
        .save(d.join("logo.png"))
        .unwrap();
    let hi = run(&[
        "convert",
        s(&d.join("logo.png")),
        "-f",
        "jpg",
        "-q",
        "95",
        "-o",
        s(&d.join("hi.jpg")),
    ]);
    assert!(hi.status.success(), "{}", stderr(&hi));
    run(&[
        "convert",
        s(&d.join("logo.png")),
        "-f",
        "jpg",
        "-q",
        "20",
        "-o",
        s(&d.join("lo.jpg")),
    ]);
    let jpg = image::open(d.join("hi.jpg")).unwrap().to_rgb8();
    let clear = jpg.get_pixel(8, 32);
    assert!(
        clear.0.iter().all(|&c| c > 235),
        "transparent pixels become white, got {clear:?}"
    );
    assert!(
        std::fs::metadata(d.join("lo.jpg")).unwrap().len()
            < std::fs::metadata(d.join("hi.jpg")).unwrap().len()
    );
    assert_eq!(
        image::ImageReader::open(d.join("hi.jpg"))
            .unwrap()
            .with_guessed_format()
            .unwrap()
            .format(),
        Some(ImageFormat::Jpeg)
    );
}

#[test]
fn converts_to_webp() {
    let d = tmp("webp");
    photo(&d.join("a.png"), 50, 30);
    let o = run(&[
        "convert",
        s(&d.join("a.png")),
        "--format",
        "webp",
        "--out",
        s(&d),
    ]);
    assert!(o.status.success(), "{}", stderr(&o));
    assert!(stdout(&o).contains("a-50x30.webp"));
    // a noisy photo-like PNG shrinks when resized to JPEG; the note only appears when the output grows
    let mut seed = 7u32;
    let noisy = RgbImage::from_fn(300, 300, |_, _| {
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        Rgb([(seed >> 16) as u8, (seed >> 8) as u8, seed as u8])
    });
    noisy.save(d.join("noisy.png")).unwrap();
    let small = run(&[
        "resize",
        s(&d.join("noisy.png")),
        "--scale",
        "0.2",
        "-f",
        "jpg",
        "-o",
        s(&d.join("small.jpg")),
    ]);
    assert!(
        !stdout(&small).contains("larger than the original"),
        "{}",
        stdout(&small)
    );
    let big = run(&[
        "resize",
        s(&d.join("a.png")),
        "-W",
        "50",
        "-f",
        "bmp",
        "-o",
        s(&d.join("big.bmp")),
    ]);
    assert!(
        stdout(&big).contains("(larger than the original)"),
        "{}",
        stdout(&big)
    );
    let out = d.join("a-50x30.webp");
    assert_eq!(
        image::ImageReader::open(&out)
            .unwrap()
            .with_guessed_format()
            .unwrap()
            .format(),
        Some(ImageFormat::WebP)
    );
}

#[test]
fn never_overwrites_without_force() {
    let d = tmp("force");
    photo(&d.join("a.png"), 40, 40);
    let (src, dst) = (d.join("a.png"), d.join("b.png"));
    let args = ["resize", s(&src), "--scale", "0.5", "-o", s(&dst)];
    assert!(run(&args).status.success());
    let again = run(&args);
    assert_eq!(again.status.code(), Some(1));
    assert!(stderr(&again).contains("already exists (use --force to replace it)"));
    let mut forced = args.to_vec();
    forced.push("--force");
    assert!(run(&forced).status.success());
}

#[test]
fn refuses_to_replace_the_original_even_with_force() {
    let d = tmp("orig");
    photo(&d.join("a.png"), 40, 40);
    let o = run(&[
        "convert",
        s(&d.join("a.png")),
        "-f",
        "png",
        "--name",
        "{name}.{ext}",
        "--force",
    ]);
    assert_eq!(o.status.code(), Some(1));
    assert!(stderr(&o).contains("would replace the original"));
}

#[test]
fn reports_bad_files_and_keeps_going() {
    let d = tmp("bad");
    photo(&d.join("good.png"), 20, 20);
    std::fs::write(d.join("broken.png"), b"not really a png").unwrap();
    let o = run(&["resize", s(&d), "--max", "10", "--out", s(&d.join("out"))]);
    assert_eq!(o.status.code(), Some(1));
    assert!(stderr(&o).contains("broken.png"));
    assert!(stdout(&o).contains("1 of 2 images done."));
    assert!(d.join("out/good-10x10.png").exists());
}

#[test]
fn inspect_text_and_errors() {
    let d = tmp("inspect");
    photo(&d.join("hd.png"), 192, 108);
    let o = run(&["inspect", s(&d.join("hd.png"))]);
    let text = stdout(&o);
    assert!(text.contains("192 × 108  PNG"), "{text}");
    assert!(text.contains("16:9"));
    let missing = run(&["inspect", s(&d.join("nope.png"))]);
    assert_eq!(missing.status.code(), Some(1));
}

#[test]
fn helpful_usage_errors() {
    let d = tmp("usage");
    photo(&d.join("a.png"), 10, 10);
    let o = run(&["resize", s(&d.join("a.png"))]);
    assert_eq!(o.status.code(), Some(2));
    assert!(stderr(&o).contains("Give --width, --height, --max or --scale."));
    let o = run(&["convert", s(&d.join("a.png"))]);
    assert!(stderr(&o).contains("Give --format"));
    let o = run(&[
        "resize",
        s(&d),
        s(&d.join("a.png")),
        "--max",
        "5",
        "-o",
        s(&d.join("x.png")),
    ]);
    assert!(stderr(&o).contains("--output takes one input"));
}

#[test]
fn a_dotted_path_cannot_replace_the_original() {
    let d = tmp("samefile");
    photo(&d.join("a.png"), 40, 20);
    let before = std::fs::read(d.join("a.png")).unwrap();
    let other = d
        .join(".")
        .join("..")
        .join(d.file_name().unwrap())
        .join("a.png");
    let o = run(&[
        "resize",
        s(&d.join("a.png")),
        "--max",
        "10",
        "-o",
        s(&other),
        "--force",
    ]);
    assert!(!o.status.success());
    assert_eq!(std::fs::read(d.join("a.png")).unwrap(), before);
}

#[test]
fn two_inputs_with_one_output_name_do_not_overwrite() {
    let d = tmp("clash");
    photo(&d.join("a.png"), 40, 20);
    photo(&d.join("a.bmp"), 40, 20);
    let out = d.join("out");
    let o = run(&[
        "convert",
        s(&d.join("a.png")),
        s(&d.join("a.bmp")),
        "-f",
        "jpg",
        "--out",
        s(&out),
        "--force",
    ]);
    assert!(!o.status.success());
    assert!(stderr(&o).contains("another input"), "{}", stderr(&o));
}

#[test]
fn dry_run_writes_nothing() {
    let d = tmp("dry");
    photo(&d.join("a.png"), 40, 20);
    let out = d.join("web");
    let o = run(&[
        "resize",
        s(&d.join("a.png")),
        "-W",
        "10",
        "--out",
        s(&out),
        "--dry-run",
    ]);
    assert!(o.status.success(), "{}", stderr(&o));
    assert!(stdout(&o).contains("would write"));
    assert!(!out.exists());
}

#[test]
fn skip_existing_makes_a_batch_repeatable() {
    let d = tmp("skip");
    photo(&d.join("a.png"), 40, 20);
    let out = d.join("web");
    let input = d.join("a.png");
    let args = ["resize", s(&input), "-W", "10", "--out", s(&out)];
    assert!(run(&args).status.success());
    assert!(!run(&args).status.success());
    let again = run(&[&args[..], &["--skip-existing"]].concat());
    assert!(again.status.success(), "{}", stderr(&again));
    assert!(stdout(&again).contains("skipped"));
}

#[test]
fn grey_and_16_bit_images_become_gifs() {
    let d = tmp("greygif");
    let grey = d.join("grey.png");
    image::ImageBuffer::from_pixel(8, 8, image::Luma([30000u16]))
        .save(&grey)
        .unwrap();
    let out = d.join("grey.gif");
    let o = run(&["convert", s(&grey), "-o", s(&out)]);
    assert!(o.status.success(), "{}", stderr(&o));
    assert_eq!(image::open(&out).unwrap().dimensions(), (8, 8));
}

#[test]
fn a_colour_profile_survives_resizing_and_converting() {
    use image::{ImageDecoder, ImageEncoder};
    let d = tmp("icc");
    let input = d.join("p3.png");
    // Only the header matters here: bytes 16..20 say the profile is RGB.
    let mut profile = vec![0u8; 132];
    profile[3] = 132;
    profile[16..20].copy_from_slice(b"RGB ");
    let mut encoder = image::codecs::png::PngEncoder::new(std::fs::File::create(&input).unwrap());
    encoder.set_icc_profile(profile.clone()).unwrap();
    RgbImage::from_pixel(20, 10, Rgb([200, 30, 30]))
        .write_with_encoder(encoder)
        .unwrap();
    for ext in ["jpg", "png", "webp"] {
        let out = d.join(format!("out.{ext}"));
        let o = run(&["resize", s(&input), "-W", "10", "-o", s(&out)]);
        assert!(o.status.success(), "{}", stderr(&o));
        let mut decoder = image::ImageReader::open(&out)
            .unwrap()
            .into_decoder()
            .unwrap();
        assert_eq!(
            decoder.icc_profile().unwrap(),
            Some(profile.clone()),
            "{ext}"
        );
    }
}

#[test]
fn flattening_an_animation_is_reported() {
    let d = tmp("anim");
    let input = d.join("loop.gif");
    {
        let mut encoder =
            image::codecs::gif::GifEncoder::new(std::fs::File::create(&input).unwrap());
        for colour in [[255, 0, 0, 255], [0, 0, 255, 255]] {
            let frame = image::Frame::new(RgbaImage::from_pixel(8, 8, Rgba(colour)));
            encoder.encode_frame(frame).unwrap();
        }
    }
    let o = run(&["convert", s(&input), "-o", s(&d.join("still.png"))]);
    assert!(o.status.success(), "{}", stderr(&o));
    assert!(stdout(&o).contains("first frame"), "{}", stdout(&o));
    let still = d.join("still.png");
    let o = run(&["convert", s(&still), "-o", s(&d.join("again.png"))]);
    assert!(!stdout(&o).contains("first frame"), "{}", stdout(&o));
}

#[test]
fn a_failed_write_keeps_the_old_file_and_leaves_no_empty_one() {
    let d = tmp("failed-write");
    // WebP cannot be wider than 16383 pixels.
    photo(&d.join("wide.png"), 17_000, 2);
    let keep = d.join("keep.webp");
    std::fs::write(&keep, "previous").unwrap();
    let o = run(&["convert", s(&d.join("wide.png")), "-o", s(&keep), "--force"]);
    assert!(!o.status.success());
    assert_eq!(std::fs::read(&keep).unwrap(), b"previous");
    let o = run(&["convert", s(&d.join("wide.png")), "-f", "webp"]);
    assert!(!o.status.success());
    let mut names: Vec<_> = std::fs::read_dir(&d)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    assert_eq!(names, ["keep.webp", "wide.png"]);
}

#[test]
fn the_extension_and_the_contents_of_an_output_agree() {
    let d = tmp("extensions");
    let input = d.join("a.png");
    photo(&input, 40, 20);
    let out = d.join("web");
    let o = run(&[
        "resize",
        s(&input),
        "--max",
        "10",
        "--out",
        s(&out),
        "--name",
        "{name}.jpg",
    ]);
    assert!(o.status.success(), "{}", stderr(&o));
    let written = std::fs::read(out.join("a.jpg")).unwrap();
    assert_eq!(image::guess_format(&written).unwrap(), ImageFormat::Jpeg);

    let avif = d.join("b.avif");
    let o = run(&["resize", s(&input), "--max", "10", "-o", s(&avif)]);
    assert!(!o.status.success() && !avif.exists(), "{}", stderr(&o));
    let jpg = d.join("c.jpg");
    let o = run(&["convert", s(&input), "-f", "png", "-o", s(&jpg)]);
    assert!(!o.status.success() && !jpg.exists());
    assert!(stderr(&o).contains("does not match"), "{}", stderr(&o));
}

#[test]
fn output_creates_the_folder_it_points_into() {
    let d = tmp("newfolder");
    photo(&d.join("p.png"), 40, 20);
    let dest = d.join("web").join("small.png");
    let o = run(&["convert", s(&d.join("p.png")), "-o", s(&dest)]);
    assert!(o.status.success(), "{}", stderr(&o));
    assert_eq!(image::open(dest).unwrap().dimensions(), (40, 20));
}

#[test]
fn grey_images_with_transparency_convert_to_tiff() {
    let d = tmp("greytiff");
    let grey = image::GrayAlphaImage::from_pixel(4, 3, image::LumaA([120, 60]));
    DynamicImage::ImageLumaA8(grey)
        .save(d.join("g.png"))
        .unwrap();
    let o = run(&["convert", s(&d.join("g.png")), "-o", s(&d.join("g.tiff"))]);
    assert!(o.status.success(), "{}", stderr(&o));
    let back = image::open(d.join("g.tiff")).unwrap().to_rgba8();
    assert_eq!(back.get_pixel(0, 0).0, [120, 120, 120, 60]);
}

#[test]
fn recursive_keeps_the_folder_layout() {
    let d = tmp("tree");
    std::fs::create_dir_all(d.join("in/shop/shoes")).unwrap();
    photo(&d.join("in/top.png"), 40, 20);
    photo(&d.join("in/shop/shoes/top.png"), 40, 20);
    // The output folder sits inside the input, and must not be read back.
    let out = d.join("in/web");
    for _ in 0..2 {
        let o = run(&[
            "resize",
            s(&d.join("in")),
            "--recursive",
            "--max",
            "10",
            "--out",
            s(&out),
            "--force",
        ]);
        assert!(o.status.success(), "{}", stderr(&o));
    }
    assert!(out.join("top-10x5.png").exists());
    assert!(out.join("shop/shoes/top-10x5.png").exists());
    assert!(!out.join("web").exists());
    let o = run(&[
        "resize",
        s(&d.join("in")),
        "--max",
        "10",
        "--out",
        s(&d.join("flat")),
    ]);
    assert!(o.status.success(), "{}", stderr(&o));
    assert!(!d.join("flat/shop").exists());
}

#[test]
fn force_never_replaces_another_input() {
    let d = tmp("other-input");
    photo(&d.join("photo.png"), 40, 20);
    photo(&d.join("photo.jpg"), 80, 60);
    let before = std::fs::read(d.join("photo.jpg")).unwrap();
    let o = run(&[
        "convert",
        s(&d),
        "-f",
        "jpg",
        "--name",
        "{name}.{ext}",
        "--force",
    ]);
    assert!(!o.status.success());
    assert!(stderr(&o).contains("also an input"), "{}", stderr(&o));
    assert_eq!(std::fs::read(d.join("photo.jpg")).unwrap(), before);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn jfif_and_ppm_files_in_a_folder_are_not_skipped() {
    let d = tmp("more-kinds");
    photo(&d.join("a.jpg"), 40, 20);
    std::fs::rename(d.join("a.jpg"), d.join("a.jfif")).unwrap();
    let mut pgm = b"P5\n4 4\n255\n".to_vec();
    pgm.extend([7u8; 16]);
    std::fs::write(d.join("b.pgm"), pgm).unwrap();
    let o = run(&["inspect", s(&d)]);
    assert!(o.status.success(), "{}", stderr(&o));
    let text = stdout(&o);
    assert!(text.contains("a.jfif") && text.contains("b.pgm"), "{text}");
    assert!(text.contains("PNM"), "{text}");
    let o = run(&["convert", s(&d.join("a.jfif")), "-o", s(&d.join("c.jfif"))]);
    assert!(o.status.success(), "{}", stderr(&o));
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_format_cannot_be_written_under_another_image_extension() {
    let d = tmp("wrong-name");
    photo(&d.join("a.png"), 8, 8);
    for name in ["icon.ico", "shot.HEIC"] {
        let out = d.join(name);
        let o = run(&["convert", s(&d.join("a.png")), "-f", "png", "-o", s(&out)]);
        assert!(!o.status.success(), "{name}");
        assert!(!out.exists(), "{name}");
    }
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_tiff_with_several_pages_says_only_one_was_kept() {
    let d = tmp("pages");
    let scan = d.join("scan.tif");
    let mut file = std::fs::File::create(&scan).unwrap();
    let mut encoder = tiff::encoder::TiffEncoder::new(&mut file).unwrap();
    for shade in [10u8, 200] {
        encoder
            .write_image::<tiff::encoder::colortype::Gray8>(4, 4, &[shade; 16])
            .unwrap();
    }
    drop(file);
    let o = run(&["convert", s(&scan), "-f", "png", "--out", s(&d.join("out"))]);
    assert!(o.status.success(), "{}", stderr(&o));
    assert!(stdout(&o).contains("several pages"), "{}", stdout(&o));
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn heic_photos_in_a_folder_are_reported() {
    let d = tmp("heic");
    photo(&d.join("a.jpg"), 8, 8);
    std::fs::write(d.join("IMG_1.HEIC"), b"\0\0\0\x18ftypheic").unwrap();
    let o = run(&["inspect", s(&d)]);
    assert!(!o.status.success());
    assert!(
        stderr(&o).contains("IMG_1.HEIC: HEIC photos"),
        "{}",
        stderr(&o)
    );
    assert!(stdout(&o).contains("a.jpg"));
}

#[test]
fn a_name_without_an_extension_gets_one() {
    let d = tmp("noext");
    photo(&d.join("a.jpg"), 8, 8);
    let out = d.join("web");
    let o = run(&[
        "resize",
        s(&d.join("a.jpg")),
        "--max",
        "4",
        "--out",
        s(&out),
        "--name",
        "{name}-small",
    ]);
    assert!(o.status.success(), "{}", stderr(&o));
    assert!(out.join("a-small.jpg").exists());
}
