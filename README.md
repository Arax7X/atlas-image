# Atlas Image

Atlas Image is an original Rust image workflow for inspecting and enlarging local images.

## Features

- Image format and dimension inspection
- Four resize filter modes
- Checked output dimensions
- PNG, JPEG, WebP, GIF, BMP, TIFF, and other formats supported by the Rust `image` crate
- CLI-first design for scripts and CI

## Usage

```bash
cargo run -- inspect photo.jpg
cargo run -- upscale photo.jpg --output photo-2x.png --scale 2 --filter lanczos
```

## Filters

- `nearest`
- `bilinear`
- `bicubic`
- `lanczos`

## Development

```bash
cargo test
cargo fmt --check
cargo clippy -- -D warnings
```
