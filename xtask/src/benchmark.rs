//! Sample-image generator & benchmark CLI (`cargo xtask benchmark create-sample-image ...`).

use std::fs;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::Instant;

use image::codecs::bmp::BmpEncoder;
use image::codecs::ico::{IcoEncoder, IcoFrame};
use image::codecs::jpeg::JpegEncoder;
use image::codecs::png::{CompressionType, FilterType as PngFilter, PngEncoder};
use image::codecs::tiff::TiffEncoder;
use image::codecs::webp::WebPEncoder;
use image::imageops::FilterType;
use image::{ExtendedColorType, ImageEncoder, RgbaImage};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Orientation {
    Landscape,
    Portrait,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pattern {
    Grid,
    Gradient,
    Checker,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SampleFormat {
    Png,
    Jpg,
    Webp,
    Bmp,
    Tiff,
    Avif,
    Heic,
    Icns,
    Ico,
}

impl SampleFormat {
    fn ext(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Jpg => "jpg",
            Self::Webp => "webp",
            Self::Bmp => "bmp",
            Self::Tiff => "tiff",
            Self::Avif => "avif",
            Self::Heic => "heic",
            Self::Icns => "icns",
            Self::Ico => "ico",
        }
    }

    fn parse(raw: &str) -> Result<Self, String> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "png" => Ok(Self::Png),
            "jpg" | "jpeg" => Ok(Self::Jpg),
            "webp" => Ok(Self::Webp),
            "bmp" => Ok(Self::Bmp),
            "tif" | "tiff" => Ok(Self::Tiff),
            "avif" => Ok(Self::Avif),
            "heic" | "heif" => Ok(Self::Heic),
            "icns" => Ok(Self::Icns),
            "ico" => Ok(Self::Ico),
            other => Err(format!("unsupported format `{other}`")),
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct SizePreset {
    name: &'static str,
    long_edge: u32,
    short_edge: u32,
}

const PRESETS: &[SizePreset] = &[
    SizePreset { name: "512", long_edge: 512, short_edge: 384 },
    SizePreset { name: "1k", long_edge: 1280, short_edge: 720 },
    SizePreset { name: "2k", long_edge: 2560, short_edge: 1440 },
    SizePreset { name: "4k", long_edge: 3840, short_edge: 2160 },
    SizePreset { name: "8k", long_edge: 7680, short_edge: 4320 },
    SizePreset { name: "12k", long_edge: 11520, short_edge: 6480 },
    SizePreset { name: "16k", long_edge: 15360, short_edge: 8640 },
];

struct CreateOpts {
    out_dir: PathBuf,
    presets: Vec<SizePreset>,
    custom_size: Option<(u32, u32)>,
    orientations: Vec<Orientation>,
    formats: Vec<SampleFormat>,
    pattern: Pattern,
    quality: u8,
    overwrite: bool,
}

impl Default for CreateOpts {
    fn default() -> Self {
        Self {
            out_dir: PathBuf::from("benchmark/samples"),
            presets: vec![PRESETS[0], PRESETS[1], PRESETS[2], PRESETS[3], PRESETS[4], PRESETS[6]],
            custom_size: None,
            orientations: vec![Orientation::Landscape, Orientation::Portrait],
            formats: vec![SampleFormat::Png, SampleFormat::Jpg, SampleFormat::Webp],
            pattern: Pattern::Grid,
            quality: 90,
            overwrite: false,
        }
    }
}

pub fn run(args: &[String]) -> Result<(), String> {
    let sub = args.first().map(String::as_str).unwrap_or("help");
    match sub {
        "create-sample-image" => run_create_sample_image(&args[1..]),
        "--help" | "-h" | "help" => {
            print_help();
            Ok(())
        }
        other => Err(format!("unknown benchmark subcommand `{other}` (expected `create-sample-image`)")),
    }
}

fn print_help() {
    println!(
        "usage: cargo xtask benchmark create-sample-image [options]\n\
         options:\n\
           --out-dir <DIR>         Output directory (default: benchmark/samples)\n\
           --presets <LIST>        Comma list: 512,1k,2k,4k,8k,12k,16k,all (default: 512,1k,2k,4k,8k,16k)\n\
           --orientations <LIST>   landscape,portrait,both (default: both)\n\
           --formats <LIST>        png,jpg,webp,tiff,bmp,avif,heic,icns,ico,all (default: png,jpg,webp)\n\
           --pattern <NAME>        grid | gradient | checker (default: grid)\n\
           --width <W>             Custom width (use with --height)\n\
           --height <H>            Custom height (use with --width)\n\
           --quality <1-100>       Lossy quality for jpg/avif/heic (default: 90)\n\
           --overwrite             Regenerate existing files"
    );
}

fn parse_create_opts(args: &[String]) -> Result<CreateOpts, String> {
    let mut opts = CreateOpts::default();
    let mut custom_w: Option<u32> = None;
    let mut custom_h: Option<u32> = None;
    let mut i = 0usize;
    while i < args.len() {
        let flag = args[i].as_str();
        match flag {
            "--help" | "-h" => {
                print_help();
                return Err("help".to_string());
            }
            "--overwrite" => {
                opts.overwrite = true;
                i += 1;
            }
            "--out-dir" => {
                opts.out_dir = PathBuf::from(next_val(args, &mut i, flag)?);
            }
            "--presets" => {
                opts.presets = parse_presets(next_val(args, &mut i, flag)?)?;
            }
            "--orientations" => {
                opts.orientations = parse_orientations(next_val(args, &mut i, flag)?)?;
            }
            "--formats" => {
                opts.formats = parse_formats(next_val(args, &mut i, flag)?)?;
            }
            "--pattern" => {
                opts.pattern = parse_pattern(next_val(args, &mut i, flag)?)?;
            }
            "--width" => {
                custom_w = Some(next_u32(args, &mut i, flag)?);
            }
            "--height" => {
                custom_h = Some(next_u32(args, &mut i, flag)?);
            }
            "--quality" => {
                opts.quality = next_u32(args, &mut i, flag)?.clamp(1, 100) as u8;
            }
            other => return Err(format!("unknown option `{other}`")),
        }
    }
    if let (Some(w), Some(h)) = (custom_w, custom_h) {
        opts.custom_size = Some((w.max(16), h.max(16)));
    } else if custom_w.is_some() || custom_h.is_some() {
        return Err("--width and --height must be provided together".to_string());
    }
    Ok(opts)
}

fn next_val<'a>(args: &'a [String], i: &mut usize, flag: &str) -> Result<&'a str, String> {
    let idx = *i + 1;
    let val = args.get(idx).ok_or_else(|| format!("missing value for {flag}"))?;
    *i += 2;
    Ok(val.as_str())
}

fn next_u32(args: &[String], i: &mut usize, flag: &str) -> Result<u32, String> {
    let raw = next_val(args, i, flag)?;
    raw.parse::<u32>().map_err(|e| format!("invalid number `{raw}` for {flag}: {e}"))
}

fn parse_presets(raw: &str) -> Result<Vec<SizePreset>, String> {
    let lower = raw.trim().to_ascii_lowercase();
    if lower == "all" {
        return Ok(PRESETS.to_vec());
    }
    let mut out = Vec::new();
    for tok in lower.split(',').filter(|s| !s.trim().is_empty()) {
        let p = PRESETS
            .iter()
            .copied()
            .find(|p| p.name == tok.trim())
            .ok_or_else(|| format!("unknown preset `{}` (expected 512,1k,2k,4k,8k,12k,16k)", tok.trim()))?;
        if !out.iter().any(|x: &SizePreset| x.name == p.name) {
            out.push(p);
        }
    }
    if out.is_empty() {
        return Err("at least one preset is required".to_string());
    }
    Ok(out)
}

fn parse_orientations(raw: &str) -> Result<Vec<Orientation>, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "landscape" => Ok(vec![Orientation::Landscape]),
        "portrait" => Ok(vec![Orientation::Portrait]),
        "both" => Ok(vec![Orientation::Landscape, Orientation::Portrait]),
        other => Err(format!("invalid orientation `{other}` (expected landscape|portrait|both)")),
    }
}

fn parse_formats(raw: &str) -> Result<Vec<SampleFormat>, String> {
    let lower = raw.trim().to_ascii_lowercase();
    if lower == "all" {
        return Ok(vec![
            SampleFormat::Png,
            SampleFormat::Jpg,
            SampleFormat::Webp,
            SampleFormat::Bmp,
            SampleFormat::Tiff,
            SampleFormat::Avif,
            SampleFormat::Heic,
            SampleFormat::Icns,
            SampleFormat::Ico,
        ]);
    }
    let mut out = Vec::new();
    for tok in lower.split(',').filter(|s| !s.trim().is_empty()) {
        let fmt = SampleFormat::parse(tok)?;
        if !out.contains(&fmt) {
            out.push(fmt);
        }
    }
    if out.is_empty() {
        return Err("at least one format is required".to_string());
    }
    Ok(out)
}

fn parse_pattern(raw: &str) -> Result<Pattern, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "grid" => Ok(Pattern::Grid),
        "gradient" => Ok(Pattern::Gradient),
        "checker" => Ok(Pattern::Checker),
        other => Err(format!("unknown pattern `{other}` (expected grid|gradient|checker)")),
    }
}

fn run_create_sample_image(args: &[String]) -> Result<(), String> {
    let opts = match parse_create_opts(args) {
        Ok(o) => o,
        Err(e) if e == "help" => return Ok(()),
        Err(e) => return Err(e),
    };
    fs::create_dir_all(&opts.out_dir).map_err(|e| format!("create `{}` failed: {e}", opts.out_dir.display()))?;

    let mut targets: Vec<(String, u32, u32)> = Vec::new();
    if let Some((w, h)) = opts.custom_size {
        targets.push((format!("custom_{w}x{h}"), w, h));
    } else {
        for p in &opts.presets {
            for &ori in &opts.orientations {
                let (w, h, tag) = match ori {
                    Orientation::Landscape => (p.long_edge, p.short_edge, "landscape"),
                    Orientation::Portrait => (p.short_edge, p.long_edge, "portrait"),
                };
                targets.push((format!("sample_{}_{}_{w}x{h}", p.name, tag), w, h));
            }
        }
    }

    let started = Instant::now();
    let mut created = 0usize;
    let mut skipped = 0usize;

    for (stem, w, h) in &targets {
        let pending: Vec<SampleFormat> = opts
            .formats
            .iter()
            .copied()
            .filter(|fmt| {
                let p = opts.out_dir.join(format!("{stem}.{}", fmt.ext()));
                opts.overwrite || !p.exists()
            })
            .collect();
        if pending.is_empty() {
            skipped += opts.formats.len();
            continue;
        }
        let rgba = Arc::new(generate_rgba_pattern(*w, *h, opts.pattern));
        let mut temp_png: Option<PathBuf> = None;

        for fmt in pending {
            let out_path = opts.out_dir.join(format!("{stem}.{}", fmt.ext()));
            if matches!(fmt, SampleFormat::Avif | SampleFormat::Heic) && temp_png.is_none() {
                let png_existing = opts.out_dir.join(format!("{stem}.png"));
                let seed = if png_existing.is_file() {
                    png_existing
                } else {
                    let tmp = std::env::temp_dir().join(format!("xtask_bench_seed_{}_{stem}.png", std::process::id()));
                    encode_builtin(&rgba, *w, *h, SampleFormat::Png, opts.quality, &tmp)?;
                    tmp
                };
                temp_png = Some(seed);
            }
            let t0 = Instant::now();
            match fmt {
                SampleFormat::Avif => {
                    if let Some(ref src) = temp_png {
                        encode_avif_from_png(src, &out_path, opts.quality)?;
                    }
                }
                SampleFormat::Heic => {
                    if let Some(ref src) = temp_png {
                        encode_heic_from_png(src, &out_path, opts.quality)?;
                    }
                }
                _ => encode_builtin(&rgba, *w, *h, fmt, opts.quality, &out_path)?,
            }
            let size_kb = fs::metadata(&out_path).map_or(0, |m| m.len() / 1024);
            println!("created {} ({size_kb} KiB in {:.2} s)", out_path.display(), t0.elapsed().as_secs_f64());
            created += 1;
        }
        if let Some(ref tmp) = temp_png
            && tmp.starts_with(std::env::temp_dir())
        {
            let _ = fs::remove_file(tmp);
        }
    }

    println!(
        "benchmark sample generation done: {created} created, {skipped} skipped in {:.2} s",
        started.elapsed().as_secs_f64()
    );
    Ok(())
}

fn generate_rgba_pattern(w: u32, h: u32, pattern: Pattern) -> Vec<u8> {
    let row_bytes = (w as usize) * 4;
    let mut buf = vec![0u8; row_bytes * (h as usize)];
    let threads = std::thread::available_parallelism().map_or(4, usize::from).clamp(1, 16);
    let rows_per_chunk = (h as usize).div_ceil(threads).max(1);

    std::thread::scope(|scope| {
        for (chunk_idx, chunk) in buf.chunks_mut(rows_per_chunk * row_bytes).enumerate() {
            let y_start = chunk_idx * rows_per_chunk;
            scope.spawn(move || {
                fill_pattern_rows(chunk, w, h, y_start as u32, pattern);
            });
        }
    });
    buf
}

fn fill_pattern_rows(chunk: &mut [u8], w: u32, h: u32, y_start: u32, pattern: Pattern) {
    let row_bytes = (w as usize) * 4;
    let w_f = (w.max(2) - 1) as f32;
    let h_f = (h.max(2) - 1) as f32;
    let border = (w.min(h) / 64).clamp(4, 24);
    for (local_y, row) in chunk.chunks_exact_mut(row_bytes).enumerate() {
        let y = y_start + local_y as u32;
        let fy = y as f32 / h_f;
        let on_y_grid = matches!(pattern, Pattern::Grid) && y.is_multiple_of(512);
        let on_y_edge = y < border || y + border >= h;
        for x in 0..w {
            let fx = x as f32 / w_f;
            let on_corner_border = on_y_edge && (x < border || x + border >= w);
            let [r, g, b] = sample_rgb(pattern, x, y, fx, fy, on_y_grid, on_corner_border);
            let idx = (x as usize) * 4;
            row[idx] = r;
            row[idx + 1] = g;
            row[idx + 2] = b;
            row[idx + 3] = 255;
        }
    }
}

fn sample_rgb(pattern: Pattern, x: u32, y: u32, fx: f32, fy: f32, on_y_grid: bool, on_corner_border: bool) -> [u8; 3] {
    if matches!(pattern, Pattern::Checker) {
        let cell = ((x / 64) + (y / 64)).is_multiple_of(2);
        let base = if cell { [218, 224, 232] } else { [38, 44, 54] };
        return if on_corner_border { [245, 90, 75] } else { base };
    }
    let mut r = (fx * 220.0 + 20.0) as u8;
    let mut g = (fy * 200.0 + 30.0) as u8;
    let mut b = (((1.0 - fx * 0.6) * (0.3 + fy * 0.7)) * 220.0) as u8;
    if matches!(pattern, Pattern::Grid) {
        if on_y_grid || x.is_multiple_of(512) {
            return [240, 245, 250];
        }
        if on_corner_border {
            return [245, 195, 50];
        }
        if (x / 128 + y / 128).is_multiple_of(2) {
            r = r.saturating_add(10);
            g = g.saturating_add(10);
            b = b.saturating_add(10);
        }
    }
    [r, g, b]
}

fn encode_builtin(rgba: &[u8], w: u32, h: u32, fmt: SampleFormat, quality: u8, out_path: &Path) -> Result<(), String> {
    if matches!(fmt, SampleFormat::Icns) {
        return write_icns_sample(rgba, w, h, out_path);
    }
    if matches!(fmt, SampleFormat::Ico) {
        return write_ico_sample(rgba, w, h, out_path);
    }
    let file = fs::File::create(out_path).map_err(|e| format!("create `{}` failed: {e}", out_path.display()))?;
    let mut writer = BufWriter::new(file);
    match fmt {
        SampleFormat::Png => PngEncoder::new_with_quality(writer, CompressionType::Fast, PngFilter::NoFilter)
            .write_image(rgba, w, h, ExtendedColorType::Rgba8)
            .map_err(|e| format!("PNG encode failed: {e}")),
        SampleFormat::Jpg => {
            let rgb = rgba_to_rgb(rgba);
            JpegEncoder::new_with_quality(writer, quality)
                .write_image(&rgb, w, h, ExtendedColorType::Rgb8)
                .map_err(|e| format!("JPEG encode failed: {e}"))
        }
        SampleFormat::Webp => WebPEncoder::new_lossless(writer)
            .write_image(rgba, w, h, ExtendedColorType::Rgba8)
            .map_err(|e| format!("WebP encode failed: {e}")),
        SampleFormat::Bmp => BmpEncoder::new(&mut writer)
            .write_image(rgba, w, h, ExtendedColorType::Rgba8)
            .map_err(|e| format!("BMP encode failed: {e}")),
        SampleFormat::Tiff => TiffEncoder::new(writer)
            .write_image(rgba, w, h, ExtendedColorType::Rgba8)
            .map_err(|e| format!("TIFF encode failed: {e}")),
        _ => Ok(()),
    }
}

fn write_icns_sample(rgba: &[u8], w: u32, h: u32, out_path: &Path) -> Result<(), String> {
    let icon_dim = 512u32;
    let img = RgbaImage::from_raw(w, h, rgba.to_vec()).ok_or_else(|| "invalid rgba".to_string())?;
    let resized = image::imageops::resize(&img, icon_dim, icon_dim, FilterType::Triangle);
    let mut png_bytes = Vec::new();
    PngEncoder::new_with_quality(&mut png_bytes, CompressionType::Fast, PngFilter::NoFilter)
        .write_image(resized.as_raw(), icon_dim, icon_dim, ExtendedColorType::Rgba8)
        .map_err(|e| format!("ICNS PNG chunk encode failed: {e}"))?;
    let chunk_len = (8 + png_bytes.len()) as u32;
    let total_len = 8 + chunk_len;
    let mut f = BufWriter::new(fs::File::create(out_path).map_err(|e| e.to_string())?);
    f.write_all(b"icns").map_err(|e| e.to_string())?;
    f.write_all(&total_len.to_be_bytes()).map_err(|e| e.to_string())?;
    f.write_all(b"ic09").map_err(|e| e.to_string())?;
    f.write_all(&chunk_len.to_be_bytes()).map_err(|e| e.to_string())?;
    f.write_all(&png_bytes).map_err(|e| e.to_string())?;
    f.flush().map_err(|e| e.to_string())
}

fn write_ico_sample(rgba: &[u8], w: u32, h: u32, out_path: &Path) -> Result<(), String> {
    let icon_dim = w.min(h).clamp(16, 256);
    let img = RgbaImage::from_raw(w, h, rgba.to_vec()).ok_or_else(|| "invalid rgba".to_string())?;
    let resized = image::imageops::resize(&img, icon_dim, icon_dim, FilterType::Triangle);
    let frame = IcoFrame::as_png(resized.as_raw(), icon_dim, icon_dim, ExtendedColorType::Rgba8)
        .map_err(|e| format!("ICO frame encode failed: {e}"))?;
    let f = BufWriter::new(fs::File::create(out_path).map_err(|e| e.to_string())?);
    IcoEncoder::new(f).encode_images(&[frame]).map_err(|e| format!("ICO write failed: {e}"))
}

fn encode_avif_from_png(src_png: &Path, out_avif: &Path, quality: u8) -> Result<(), String> {
    let q_str = quality.to_string();
    let tries: &[(&str, &[&str])] = &[("avifenc", &["-s", "8", "-j", "all", "-q", q_str.as_str()]), ("magick", &[])];
    run_tool_chain(tries, src_png, out_avif, "AVIF")
}

fn encode_heic_from_png(src_png: &Path, out_heic: &Path, quality: u8) -> Result<(), String> {
    let q_str = quality.to_string();
    let tries: &[(&str, &[&str])] = &[("heif-enc", &["-q", q_str.as_str(), "-o"]), ("magick", &[])];
    run_tool_chain(tries, src_png, out_heic, "HEIC")
}

fn run_tool_chain(tries: &[(&str, &[&str])], src: &Path, dst: &Path, label: &str) -> Result<(), String> {
    let mut last_err = String::new();
    for &(tool, args) in tries {
        let mut cmd = Command::new(tool);
        if tool == "heif-enc" {
            cmd.args(args).arg(dst).arg(src);
        } else {
            cmd.args(args).arg(src).arg(dst);
        }
        match cmd.output() {
            Ok(out) if out.status.success() && dst.is_file() => return Ok(()),
            Ok(out) => last_err = String::from_utf8_lossy(&out.stderr).trim().to_string(),
            Err(e) => last_err = e.to_string(),
        }
    }
    Err(format!("{label} encode failed: {last_err}"))
}

fn rgba_to_rgb(rgba: &[u8]) -> Vec<u8> {
    let (chunks, _) = rgba.as_chunks::<4>();
    let mut rgb = Vec::with_capacity(chunks.len() * 3);
    for px in chunks {
        rgb.extend_from_slice(&px[..3]);
    }
    rgb
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_presets_formats_and_writes_sample_files() -> Result<(), String> {
        let dir = std::env::temp_dir().join(format!("photon_image_viewer_xtask_bench_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        run(&[
            "create-sample-image".to_string(),
            "--out-dir".to_string(),
            dir.to_string_lossy().into_owned(),
            "--presets".to_string(),
            "512".to_string(),
            "--formats".to_string(),
            "png,jpg,icns,ico".to_string(),
            "--overwrite".to_string(),
        ])?;
        assert!(dir.join("sample_512_landscape_512x384.png").is_file());
        assert!(dir.join("sample_512_portrait_384x512.jpg").is_file());
        assert!(dir.join("sample_512_landscape_512x384.icns").is_file());
        assert!(dir.join("sample_512_portrait_384x512.ico").is_file());
        let _ = fs::remove_dir_all(&dir);
        Ok(())
    }
}
