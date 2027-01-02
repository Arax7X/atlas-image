# Changelog

## Unreleased

- A `--name` template without an extension, such as `{name}-small`, gets the right one added.
- HEIC photos in a folder are reported instead of silently passed over.
- A TIFF with several pages, such as a scan, is flagged when only its first page is kept.
- `--format png -o icon.ico` is refused instead of writing a PNG named `.ico`.
- Folders no longer skip `.jfif`, `.ppm`, `.pgm`, `.pbm` and `.pam` files, and `inspect` calls the PPM family PNM.
- Cutting the output short, as with `| head`, no longer ends in a panic.
- `-r` / `--recursive` works through subfolders, and `--out` keeps the same folder layout.\n- `--fit exact` on an image too small for the box keeps the shape you asked for, at a smaller size.\n- Grey images with transparency can be converted to TIFF.
- `-o` creates the folder it points into, instead of failing with a message about the input.
- Animated files are flagged when only their first frame is kept.
- The colour profile is kept in JPEG, PNG and WebP output, so phone photos keep their colours.
- Grey and 16-bit images can be converted to GIF.
- Two inputs that would get the same output name are reported instead of overwriting each other.
- A differently written path can no longer replace the original.
- `--force` no longer replaces another image that was given to the same run, such as `photo.jpg` while converting `photo.png` to JPEG.

## 0.2.0 - 2026-12-26

### Added
- `resize` with `--max`, `--width`, `--height`, `--scale` and three fit modes (`contain`, `cover` with a centred crop, `exact`).
- `convert` to PNG, JPEG (with `--quality`), WebP, GIF, BMP or TIFF.
- Whole folders as input, processed in parallel, with a per-file summary and size change.
- `inspect` for several files, with megapixels, aspect ratio, file size, transparency and `--json`.
- EXIF orientation is applied, so phone photos come out upright.
- Output naming with `--name`, and `--force`. Nothing is overwritten by default, and the original never is.

### Changed
- `upscale` is replaced by `resize --scale N --upscale`. Images are no longer enlarged unless you ask.

## 0.1.0

- `inspect` and `upscale` for single files.
