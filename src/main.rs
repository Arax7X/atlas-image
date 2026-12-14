use clap::{Parser, Subcommand};
use image::{imageops::FilterType, ImageReader};
use std::path::PathBuf;

#[derive(Parser)]
#[command(name = "atlas-image")]
#[command(about = "Prepare and enhance image files with a reproducible Rust pipeline")]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Enlarge an image with a selected filter
    Upscale {
        input: PathBuf,
        #[arg(short, long)]
        output: PathBuf,
        #[arg(short, long, default_value_t = 2)]
        scale: u32,
        #[arg(long, default_value = "lanczos")]
        filter: String,
    },
    /// Print image dimensions and format metadata
    Inspect { input: PathBuf },
}

fn parse_filter(name: &str) -> Result<FilterType, String> {
    match name.to_ascii_lowercase().as_str() {
        "nearest" => Ok(FilterType::Nearest),
        "bilinear" => Ok(FilterType::Triangle),
        "bicubic" => Ok(FilterType::CatmullRom),
        "lanczos" => Ok(FilterType::Lanczos3),
        _ => Err(format!("Unknown filter: {name}")),
    }
}

fn upscale_dimensions(width: u32, height: u32, scale: u32) -> Option<(u32, u32)> {
    if scale == 0 {
        return None;
    }
    width.checked_mul(scale).zip(height.checked_mul(scale))
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let cli = Cli::parse();

    match cli.command {
        Commands::Inspect { input } => {
            let reader = ImageReader::open(&input)?;
            let format = reader.format();
            let image = reader.with_guessed_format()?.decode()?;
            println!("Path: {}", input.display());
            println!(
                "Format: {}",
                format
                    .map(|value| value.extensions_str()[0].to_string())
                    .unwrap_or_else(|| "unknown".to_string())
            );
            println!("Width: {}", image.width());
            println!("Height: {}", image.height());
        }
        Commands::Upscale {
            input,
            output,
            scale,
            filter,
        } => {
            let filter = parse_filter(&filter).map_err(std::io::Error::other)?;
            let image = ImageReader::open(&input)?.with_guessed_format()?.decode()?;
            let (width, height) = upscale_dimensions(image.width(), image.height(), scale)
                .ok_or_else(|| std::io::Error::other("Invalid upscale scale"))?;
            let enlarged = image.resize_exact(width, height, filter);
            enlarged.save(&output)?;
            println!("Saved {} x {} image to {}", width, height, output.display());
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn supports_named_filters() {
        assert!(parse_filter("lanczos").is_ok());
        assert!(parse_filter("unknown").is_err());
    }

    #[test]
    fn calculates_checked_dimensions() {
        assert_eq!(upscale_dimensions(1920, 1080, 2), Some((3840, 2160)));
        assert_eq!(upscale_dimensions(1920, 1080, 0), None);
    }
}
