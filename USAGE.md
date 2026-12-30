# Atlas Image

Inspect, resize, crop and convert images from the command line, one file or a whole folder at a time. Built for getting photos ready for a website: sensible sizes, small files, upright phone photos, and no accidental overwrites.

```console
$ atlas-image inspect photos
photos/banner.png  2400 × 800  PNG  1.1 MB  1.92 MP  3:1
photos/harbour.jpg  4032 × 3024  JPG  627.3 KB  12.19 MP  4:3
photos/portrait.jpg  3024 × 4032  JPG  628.1 KB  12.19 MP  3:4

$ atlas-image resize photos --max 1600 --format jpg -q 82 --out web
✓ photos/banner.png → web/banner-1600x533.jpg  1600 × 533  1.1 MB → 85.1 KB
✓ photos/harbour.jpg → web/harbour-1600x1200.jpg  1600 × 1200  627.3 KB → 150.7 KB
✓ photos/portrait.jpg → web/portrait-1200x1600.jpg  1200 × 1600  628.1 KB → 154.9 KB
3 of 3 images done.

$ atlas-image resize photos -W 400 -H 400 --fit cover --format jpg -q 80 --out thumbs --name '{name}-thumb.{ext}'
✓ photos/banner.png → thumbs/banner-thumb.jpg  400 × 400  1.1 MB → 18.2 KB
✓ photos/harbour.jpg → thumbs/harbour-thumb.jpg  400 × 400  627.3 KB → 23.9 KB
✓ photos/portrait.jpg → thumbs/portrait-thumb.jpg  400 × 400  628.1 KB → 24.4 KB
3 of 3 images done.
```

## Install

```bash
cargo install --git https://github.com/Arax7X/atlas-image
```

## Commands

**`inspect <files or folders>`**: shows format, size, megapixels, aspect ratio, file size and transparency. Add `--json` for scripts.

**`resize <files or folders>`**: pick one way to size the images:

| Option | Result |
| --- | --- |
| `--max 1600` | Longest side at most 1600 px |
| `-W 800` | 800 px wide, height follows |
| `-H 600` | 600 px tall, width follows |
| `-W 400 -H 400 --fit cover` | Fills a 400 × 400 square and crops the centre (thumbnails) |
| `-W 400 -H 400 --fit contain` | Fits inside 400 × 400 (the default) |
| `-W 400 -H 300 --fit exact` | Stretches to exactly 400 × 300 (a smaller 4:3 result if the image is too small) |
| `--scale 0.5` | Half size |

Images are **never enlarged** unless you add `--upscale`. Filters: `lanczos` (default), `bicubic`, `bilinear`, `nearest`.

**`convert <files or folders> --format jpg`**: changes the format without resizing.

### Output options (resize and convert)

- `--out <folder>` writes into a folder, created if needed. File names follow `--name` (default `{name}-{w}x{h}.{ext}`).
- `-o <file>` sets an exact output file, for one input.
- `-f png|jpg|webp|gif|bmp|tiff` picks the format. Without it, an extension written in `-o` or `--name` (such as `{name}.jpg`) picks it, and otherwise the input's format is kept.
- `-q 1-100` sets the JPEG quality (default 85).
- `--force` replaces existing files. Without it, nothing is overwritten. The original is never replaced, even with `--force`.

## Good to know

- **Phone photos come out upright.** The EXIF orientation is applied before resizing, and `inspect` reports the upright size.
- **Transparency in JPEG:** JPEG has none, so transparent areas become white instead of black.
- **WebP is lossless here.** That's great for graphics, but photos can come out *larger*. Each line says `(larger than the original)` when that happens. For small photo files, use `-f jpg -q 80`.
- **Folders are processed in parallel**, and a bad file is reported without stopping the rest. The exit code is 1 if any file failed and 2 for usage errors.

## Development

```bash
cargo test
cargo fmt --check
cargo clippy --all-targets -- -D warnings
```

## License

MIT

## Safe repeat runs

```sh
atlas-image resize photos --max 1600 --out web --dry-run
atlas-image resize photos --max 1600 --out web --skip-existing
```

## Whole folder trees

```sh
atlas-image resize assets --recursive --max 1600 --out web
atlas-image inspect assets -r
```

With `-r`, subfolders are included and `--out` gets the same folder layout. Hidden folders, linked folders and the output folder itself are left out.
