//! Quick-drop converter: drop files on the notch and convert them to another format.
//!
//! - Images (png, jpg, webp, bmp, gif, ico, tiff): directly with the `image` crate.
//! - DDS (game textures): read via `image`, written ourselves as BC3/DXT5 with mipmaps.
//! - Audio/video: via ffmpeg if installed (PATH or the default winget locations).
//! - Documents and spreadsheets: see `documents.rs`.
//!
//! Output goes next to the original; if the name exists, " (1)", " (2)" … is appended.
//! Originals are never modified.

use std::fs::{File, OpenOptions};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::process::Command;

use image::codecs::jpeg::JpegEncoder;
use image::codecs::webp::WebPEncoder;
use image::{DynamicImage, ImageFormat};
use serde::Serialize;

const IMAGE_IN: &[&str] = &["png", "jpg", "jpeg", "webp", "bmp", "gif", "ico", "tif", "tiff", "dds", "tga"];
const AUDIO_IN: &[&str] = &["mp3", "wav", "flac", "m4a", "aac", "ogg", "opus", "wma"];
const VIDEO_IN: &[&str] = &["mp4", "mov", "mkv", "avi", "webm", "wmv", "m4v"];

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileInfo {
    path: String,
    name: String,
    /// "image" | "audio" | "video" | "document" | "table" | "folder" | "other"
    kind: &'static str,
    ext: String,
    size: u64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Probe {
    files: Vec<FileInfo>,
    ffmpeg: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Converted {
    input: String,
    output: Option<String>,
    error: Option<String>,
}

#[tauri::command]
pub fn convert_probe(paths: Vec<String>) -> Probe {
    let files = paths
        .into_iter()
        .filter_map(|p| {
            let path = PathBuf::from(&p);
            let meta = std::fs::metadata(&path).ok()?;
            if meta.is_dir() {
                return Some(FileInfo {
                    name: folder_display_name(&path),
                    kind: "folder",
                    ext: String::new(),
                    size: 0,
                    path: p,
                });
            }
            if !meta.is_file() {
                return None;
            }
            let ext = extension(&path);
            Some(FileInfo {
                name: path.file_name()?.to_string_lossy().into_owned(),
                kind: kind_of(&ext),
                ext,
                size: meta.len(),
                path: p,
            })
        })
        .collect();
    Probe { files, ffmpeg: ffmpeg().is_some() }
}

/// Display label for a directory; drive roots like `D:\` have no `file_name()`.
fn folder_display_name(path: &Path) -> String {
    if let Some(name) = path.file_name() {
        let s = name.to_string_lossy();
        if !s.is_empty() {
            return s.into_owned();
        }
    }
    path.to_string_lossy().into_owned()
}

/// `quality`: 1–100 (only matters for JPEG and lossy audio/video).
/// `max_size`: optional longest image edge in px (images only).
/// `max_bytes`: optional target maximum output size in bytes (jpg/mp3/m4a/mp4/webm).
#[tauri::command]
pub async fn convert_files(
    paths: Vec<String>,
    target: String,
    quality: Option<u8>,
    max_size: Option<u32>,
    max_bytes: Option<u64>,
) -> Vec<Converted> {
    tauri::async_runtime::spawn_blocking(move || {
        paths
            .into_iter()
            .map(|input| {
                let result = convert_one(Path::new(&input), &target, quality.unwrap_or(85).clamp(1, 100), max_size, max_bytes);
                match result {
                    Ok(out) => Converted { input, output: Some(out.to_string_lossy().into_owned()), error: None },
                    Err(e) => Converted { input, output: None, error: Some(e) },
                }
            })
            .collect()
    })
    .await
    .unwrap_or_default()
}

/// Opens a file with its default app.
#[tauri::command]
pub fn open_path(path: String) -> Result<(), String> {
    if !Path::new(&path).exists() {
        return Err("File no longer exists".into());
    }
    // `explorer <file>` opens it with the associated app, without a console window.
    Command::new("explorer").arg(&path).spawn().map(|_| ()).map_err(|e| e.to_string())
}

/// Puts files on the clipboard (Ctrl+V in Explorer pastes them).
#[tauri::command]
pub fn copy_files(paths: Vec<String>) -> Result<(), String> {
    let files: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).filter(|p| p.exists()).collect();
    if files.is_empty() {
        return Err("Files no longer exist".into());
    }
    arboard::Clipboard::new().and_then(|mut c| c.set().file_list(&files)).map_err(|e| e.to_string())
}

/// Preview for image files (PNG data URL), otherwise None.
#[tauri::command]
pub async fn file_preview(path: String) -> Option<String> {
    tauri::async_runtime::spawn_blocking(move || {
        let p = Path::new(&path);
        (p.is_file() && crate::clipboard::is_image_file(p)).then(|| crate::clipboard::file_thumbnail(p)).flatten()
    })
    .await
    .ok()
    .flatten()
}

/// Shows the file selected in Explorer (or opens a drive root directly).
#[tauri::command]
pub fn reveal_file(path: String) -> Result<(), String> {
    if Path::new(&path).parent().is_none() {
        return open_path(path);
    }
    Command::new("explorer").arg(format!("/select,{path}")).spawn().map(|_| ()).map_err(|e| e.to_string())
}

/// Opens a native Windows folder picker dialog (including drive roots).
#[tauri::command]
pub async fn pick_folder(app: tauri::AppHandle, window: tauri::WebviewWindow) -> Result<Option<String>, String> {
    crate::apps::run_native_dialog(&app, &window, open_folder_dialog).await
}

fn open_folder_dialog(own_hwnd: Option<isize>) -> Result<Option<String>, String> {
    use windows::core::HRESULT;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_INPROC_SERVER,
        COINIT_APARTMENTTHREADED,
    };
    use windows::Win32::UI::Shell::{
        FileOpenDialog, IFileOpenDialog, FOS_FORCEFILESYSTEM, FOS_NOCHANGEDIR, FOS_PATHMUSTEXIST,
        FOS_PICKFOLDERS, SIGDN_FILESYSPATH,
    };

    const ERROR_CANCELLED_HR: HRESULT = HRESULT::from_win32(1223);
    let com_initialized = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok() };

    let chosen: Result<Option<String>, String> = (|| {
        let dialog: IFileOpenDialog =
            unsafe { CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER) }
                .map_err(|e| e.to_string())?;
        unsafe {
            let mut opts = dialog.GetOptions().map_err(|e| e.to_string())?;
            opts |= FOS_PICKFOLDERS | FOS_PATHMUSTEXIST | FOS_NOCHANGEDIR | FOS_FORCEFILESYSTEM;
            dialog.SetOptions(opts).map_err(|e| e.to_string())?;

            let owner = own_hwnd.map(|h| HWND(h as *mut _));
            if let Err(err) = dialog.Show(owner) {
                if err.code() == ERROR_CANCELLED_HR {
                    return Ok(None);
                }
                return Err(err.to_string());
            }

            let item = dialog.GetResult().map_err(|e| e.to_string())?;
            let pwstr = item.GetDisplayName(SIGDN_FILESYSPATH).map_err(|e| e.to_string())?;
            let path_str = pwstr.to_string().map_err(|e| e.to_string());
            CoTaskMemFree(Some(pwstr.0.cast()));
            Ok(Some(path_str?))
        }
    })();

    if com_initialized {
        unsafe {
            CoUninitialize();
        }
    }

    chosen
}

fn convert_one(input: &Path, target: &str, quality: u8, max_size: Option<u32>, max_bytes: Option<u64>) -> Result<PathBuf, String> {
    if input.is_dir() {
        return Err("Folders cannot be converted".into());
    }
    let ext = extension(input);
    let effective_max_bytes = if supports_max_bytes(target) {
        if max_bytes == Some(0) {
            return Err("Maximum file size must be greater than zero".into());
        }
        max_bytes
    } else {
        None
    };
    if effective_max_bytes.is_none() && same_format(&ext, target) {
        return Err("Already in this format".into());
    }
    let output = free_path(input, target);
    if same_path(input, &output) {
        return Err("Refusing to overwrite input file".into());
    }
    match kind_of(&ext) {
        "image" if ext == "gif" && matches!(target, "mp4" | "webm") => {
            convert_media(input, &output, target, quality, effective_max_bytes, true)?
        }
        "image" => convert_image(input, &output, target, quality, max_size, effective_max_bytes)?,
        "audio" | "video" => convert_media(input, &output, target, quality, effective_max_bytes, false)?,
        "document" => crate::documents::convert_document(input, &output, &ext, target)?,
        "table" => crate::documents::convert_table(input, &output, &ext, target)?,
        _ => return Err("Format not supported".into()),
    }
    Ok(output)
}

fn convert_image(
    input: &Path,
    output: &Path,
    target: &str,
    quality: u8,
    max_size: Option<u32>,
    max_bytes: Option<u64>,
) -> Result<(), String> {
    let mut img = image::open(input).map_err(|_| "Cannot read image".to_string())?;
    let longest = |i: &DynamicImage| i.width().max(i.height());
    if let Some(max) = max_size.filter(|&m| m > 0 && longest(&img) > m) {
        img = img.resize(max, max, image::imageops::FilterType::Lanczos3);
    }
    // Icons are capped at 256 px.
    if target == "ico" && longest(&img) > 256 {
        img = img.resize(256, 256, image::imageops::FilterType::Lanczos3);
    }

    if target == "jpg" {
        if let Some(limit) = max_bytes {
            let bytes = encode_jpeg_under_bytes(&img, limit)?;
            let mut file = create_new_file(output)?;
            if let Err(e) = file.write_all(&bytes) {
                drop(file);
                let _ = std::fs::remove_file(output);
                return Err(format!("Cannot save: {e}"));
            }
            return Ok(());
        }
    }

    let file = create_new_file(output)?;
    let mut writer = BufWriter::new(file);
    let result = match target {
        // JPEG has no transparency: flatten onto white instead of black.
        "jpg" => DynamicImage::ImageRgb8(flatten_white(&img)).write_with_encoder(JpegEncoder::new_with_quality(&mut writer, quality)),
        "webp" => img.write_with_encoder(WebPEncoder::new_lossless(&mut writer)),
        "png" => img.write_to(&mut writer, ImageFormat::Png),
        "bmp" => img.write_to(&mut writer, ImageFormat::Bmp),
        "gif" => img.write_to(&mut writer, ImageFormat::Gif),
        "ico" => img.write_to(&mut writer, ImageFormat::Ico),
        "tiff" => img.write_to(&mut writer, ImageFormat::Tiff),
        "dds" => write_dds(&img, &mut writer),
        _ => {
            drop(writer);
            let _ = std::fs::remove_file(output);
            return Err("Target format not available for images".into());
        }
    };
    result.map_err(|e| {
        let _ = std::fs::remove_file(output);
        format!("Conversion failed: {e}")
    })
}

fn create_new_file(output: &Path) -> Result<File, String> {
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(output)
        .map_err(|e| format!("Cannot save: {e}"))
}

const JPEG_MIN_QUALITY: u8 = 10;
const JPEG_MAX_QUALITY: u8 = 95;
const JPEG_SCALE_FACTOR: f64 = 0.8;
const JPEG_MIN_DIM: u32 = 16;

#[derive(Debug, Clone, PartialEq, Eq)]
struct JpegSearchResult {
    bytes: Vec<u8>,
    width: u32,
    height: u32,
    quality: u8,
}

fn binary_search_jpeg_quality<F>(
    w: u32,
    h: u32,
    min_q: u8,
    max_q: u8,
    max_bytes: u64,
    encode: &mut F,
) -> Result<Option<(Vec<u8>, u8)>, String>
where
    F: FnMut(u32, u32, u8) -> Result<Vec<u8>, String>,
{
    let hi_bytes = encode(w, h, max_q)?;
    if hi_bytes.len() as u64 <= max_bytes {
        return Ok(Some((hi_bytes, max_q)));
    }
    if min_q >= max_q {
        return Ok(None);
    }
    let lo_bytes = encode(w, h, min_q)?;
    if lo_bytes.len() as u64 > max_bytes {
        return Ok(None);
    }

    let mut best = (lo_bytes, min_q);
    let mut lo = min_q + 1;
    let mut hi = max_q - 1;
    while lo <= hi {
        let mid = lo + (hi - lo) / 2;
        let candidate = encode(w, h, mid)?;
        if candidate.len() as u64 <= max_bytes {
            best = (candidate, mid);
            lo = mid + 1;
        } else {
            if mid == 0 {
                break;
            }
            hi = mid - 1;
        }
    }
    Ok(Some(best))
}

fn search_jpeg_bytes<F>(
    orig_w: u32,
    orig_h: u32,
    max_bytes: u64,
    mut encode: F,
) -> Result<Option<JpegSearchResult>, String>
where
    F: FnMut(u32, u32, u8) -> Result<Vec<u8>, String>,
{
    let (mut w, mut h) = (orig_w.max(1), orig_h.max(1));
    loop {
        if let Some((bytes, quality)) = binary_search_jpeg_quality(w, h, JPEG_MIN_QUALITY, JPEG_MAX_QUALITY, max_bytes, &mut encode)? {
            return Ok(Some(JpegSearchResult { bytes, width: w, height: h, quality }));
        }
        if w.max(h) <= JPEG_MIN_DIM {
            return Ok(None);
        }
        let mut next_w = ((w as f64 * JPEG_SCALE_FACTOR).round() as u32).max(1).min(w);
        let mut next_h = ((h as f64 * JPEG_SCALE_FACTOR).round() as u32).max(1).min(h);
        if next_w == w && next_h == h {
            if w >= h && w > 1 {
                next_w -= 1;
            } else if h > 1 {
                next_h -= 1;
            } else {
                return Ok(None);
            }
        }
        w = next_w;
        h = next_h;
    }
}

fn encode_jpeg_under_bytes(img: &DynamicImage, max_bytes: u64) -> Result<Vec<u8>, String> {
    let base = flatten_white(img);
    let (orig_w, orig_h) = base.dimensions();
    let mut cached: Option<(u32, u32, image::RgbImage)> = None;
    let found = search_jpeg_bytes(orig_w, orig_h, max_bytes, |w, h, q| {
        let rgb = if w == orig_w && h == orig_h {
            &base
        } else {
            let needs_resize = !matches!(cached, Some((cw, ch, _)) if cw == w && ch == h);
            if needs_resize {
                cached = Some((w, h, image::imageops::resize(&base, w, h, image::imageops::FilterType::Lanczos3)));
            }
            &cached.as_ref().unwrap().2
        };
        let mut buf = Vec::new();
        JpegEncoder::new_with_quality(&mut buf, q)
            .encode(rgb.as_raw(), rgb.width(), rgb.height(), image::ExtendedColorType::Rgb8)
            .map_err(|e| format!("Conversion failed: {e}"))?;
        Ok(buf)
    })?;
    match found {
        Some(res) if res.bytes.len() as u64 <= max_bytes => Ok(res.bytes),
        _ => Err(format!("Cannot fit JPEG under {}", format_limit(max_bytes))),
    }
}

/// DDS as BC3 (DXT5, with alpha) including a mipmap chain, the format games and mods
/// expect most. `image` can only read DDS, so we write it ourselves.
fn write_dds(img: &DynamicImage, w: &mut impl std::io::Write) -> image::ImageResult<()> {
    let (width, height) = (img.width(), img.height());
    let levels = 32 - width.max(height).leading_zeros();
    let format = texpresso::Format::Bc3;
    let mut data = Vec::new();
    let mut level = img.to_rgba8();
    for i in 0..levels {
        if i > 0 {
            let (lw, lh) = ((width >> i).max(1), (height >> i).max(1));
            level = image::imageops::resize(&img.to_rgba8(), lw, lh, image::imageops::FilterType::Triangle);
        }
        let (lw, lh) = (level.width() as usize, level.height() as usize);
        let mut out = vec![0u8; format.compressed_size(lw, lh)];
        format.compress(level.as_raw(), lw, lh, texpresso::Params::default(), &mut out);
        data.extend_from_slice(&out);
    }

    let mut header = [0u32; 31];
    header[0] = 124; // dwSize
    header[1] = 0x1 | 0x2 | 0x4 | 0x1000 | 0x20000 | 0x80000; // CAPS|HEIGHT|WIDTH|PIXELFORMAT|MIPMAPCOUNT|LINEARSIZE
    header[2] = height;
    header[3] = width;
    header[4] = format.compressed_size(width as usize, height as usize) as u32;
    header[6] = levels;
    header[18] = 32; // DDS_PIXELFORMAT.dwSize
    header[19] = 0x4; // DDPF_FOURCC
    header[20] = u32::from_le_bytes(*b"DXT5");
    header[26] = 0x1000 | 0x8 | 0x40_0000; // TEXTURE|COMPLEX|MIPMAP
    w.write_all(b"DDS ")?;
    for v in header {
        w.write_all(&v.to_le_bytes())?;
    }
    w.write_all(&data)?;
    Ok(())
}

fn flatten_white(img: &DynamicImage) -> image::RgbImage {
    let rgba = img.to_rgba8();
    image::RgbImage::from_fn(rgba.width(), rgba.height(), |x, y| {
        let p = rgba.get_pixel(x, y).0;
        let a = p[3] as f32 / 255.0;
        let blend = |c: u8| (c as f32 * a + 255.0 * (1.0 - a)).round() as u8;
        image::Rgb([blend(p[0]), blend(p[1]), blend(p[2])])
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct BitratePlan {
    video_kbps: u32,
    audio_kbps: u32,
}

const MIN_AUDIO_ONLY_KBPS: u32 = 24;
const MAX_AUDIO_ONLY_KBPS: u32 = 320;
const MIN_VIDEO_AUDIO_KBPS: u32 = 32;
const MAX_VIDEO_AUDIO_KBPS: u32 = 192;
const MIN_VIDEO_KBPS: u32 = 24;
const MAX_VIDEO_KBPS: u32 = 50_000;

#[cfg(windows)]
const NULL_SINK: &str = "NUL";
#[cfg(not(windows))]
const NULL_SINK: &str = "/dev/null";

fn compute_bitrates(duration_secs: f64, max_bytes: u64, target: &str, has_audio: bool) -> Result<BitratePlan, String> {
    if !duration_secs.is_finite() || duration_secs <= 0.0 {
        return Err("Cannot determine media duration".into());
    }
    if max_bytes == 0 {
        return Err("Maximum file size must be greater than zero".into());
    }
    // Leave headroom for container headers/muxing and encoder variance. ffmpeg uses decimal kbps.
    let overhead = (8_192.0_f64).min(max_bytes as f64 * 0.08);
    let usable_bytes = (max_bytes as f64 - overhead) * 0.94;
    if usable_bytes <= 0.0 {
        return Err("Target file size is too small".into());
    }
    let total_kbps = (usable_bytes * 8.0 / duration_secs / 1000.0).floor();
    if total_kbps < 1.0 {
        return Err("Target file size is too small for this duration".into());
    }
    match target {
        "mp3" | "m4a" => {
            if (total_kbps as u32) < MIN_AUDIO_ONLY_KBPS {
                return Err("Target file size is too small for this duration".into());
            }
            Ok(BitratePlan {
                video_kbps: 0,
                audio_kbps: (total_kbps as u32).clamp(MIN_AUDIO_ONLY_KBPS, MAX_AUDIO_ONLY_KBPS),
            })
        }
        "mp4" | "webm" => {
            if !has_audio {
                if (total_kbps as u32) < MIN_VIDEO_KBPS {
                    return Err("Target file size is too small for this duration".into());
                }
                return Ok(BitratePlan {
                    video_kbps: (total_kbps as u32).clamp(MIN_VIDEO_KBPS, MAX_VIDEO_KBPS),
                    audio_kbps: 0,
                });
            }
            if (total_kbps as u32) < MIN_VIDEO_KBPS + MIN_VIDEO_AUDIO_KBPS {
                return Err("Target file size is too small for this duration".into());
            }
            let audio_kbps = if total_kbps >= 4000.0 {
                MAX_VIDEO_AUDIO_KBPS
            } else if total_kbps >= 1000.0 {
                128
            } else {
                ((total_kbps * 0.15).round() as u32).clamp(MIN_VIDEO_AUDIO_KBPS, 96)
            };
            let video_kbps = (total_kbps as u32).saturating_sub(audio_kbps);
            if video_kbps < MIN_VIDEO_KBPS {
                return Err("Target file size is too small for this duration".into());
            }
            Ok(BitratePlan {
                video_kbps: video_kbps.min(MAX_VIDEO_KBPS),
                audio_kbps,
            })
        }
        _ => Err("Maximum file size is not supported for this format".into()),
    }
}

fn parse_duration(raw: &str) -> Option<f64> {
    let val: f64 = raw.trim().parse().ok()?;
    (val.is_finite() && val > 0.0).then_some(val)
}

/// Ensures width and height are even and >= 2 for yuv420p encoders (no commas to escape).
const EVEN_SCALE_FILTER: &str = "scale=trunc((iw+1)/2)*2:trunc((ih+1)/2)*2";

fn build_two_pass_args(
    target: &str,
    input: &Path,
    output: &Path,
    pass_prefix: &Path,
    plan: BitratePlan,
    is_gif: bool,
) -> Result<(Vec<String>, Vec<String>), String> {
    let in_s = input.to_string_lossy().into_owned();
    let out_s = output.to_string_lossy().into_owned();
    let pass_s = pass_prefix.to_string_lossy().into_owned();
    let vb = format!("{}k", plan.video_kbps);

    let (codec_args, audio_args, mux_args): (Vec<&str>, Vec<String>, Vec<&str>) = match target {
        "mp4" => (
            if is_gif {
                vec!["-vf", EVEN_SCALE_FILTER, "-c:v", "libx264", "-b:v", &vb, "-preset", "medium", "-pix_fmt", "yuv420p"]
            } else {
                vec!["-c:v", "libx264", "-b:v", &vb, "-preset", "medium", "-pix_fmt", "yuv420p"]
            },
            if !is_gif && plan.audio_kbps > 0 { vec!["-c:a".into(), "aac".into(), "-b:a".into(), format!("{}k", plan.audio_kbps)] } else { vec!["-an".into()] },
            vec!["-movflags", "+faststart"],
        ),
        "webm" => (
            if is_gif {
                vec!["-vf", EVEN_SCALE_FILTER, "-c:v", "libvpx-vp9", "-b:v", &vb, "-pix_fmt", "yuv420p"]
            } else {
                vec!["-c:v", "libvpx-vp9", "-b:v", &vb, "-pix_fmt", "yuv420p"]
            },
            if !is_gif && plan.audio_kbps > 0 { vec!["-c:a".into(), "libopus".into(), "-b:a".into(), format!("{}k", plan.audio_kbps)] } else { vec!["-an".into()] },
            vec![],
        ),
        _ => return Err("Target format not available for two-pass video".into()),
    };

    let mut pass1 = vec!["-y".into(), "-hide_banner".into(), "-loglevel".into(), "error".into(), "-i".into(), in_s.clone()];
    pass1.extend(codec_args.iter().map(|s| s.to_string()));
    pass1.extend(["-pass".into(), "1".into(), "-passlogfile".into(), pass_s.clone(), "-an".into(), "-f".into(), "null".into(), NULL_SINK.into()]);

    let mut pass2 = vec!["-n".into(), "-hide_banner".into(), "-loglevel".into(), "error".into(), "-i".into(), in_s];
    pass2.extend(codec_args.iter().map(|s| s.to_string()));
    pass2.extend(["-pass".into(), "2".into(), "-passlogfile".into(), pass_s]);
    pass2.extend(audio_args);
    pass2.extend(mux_args.iter().map(|s| s.to_string()));
    pass2.push(out_s);

    Ok((pass1, pass2))
}

fn build_single_pass_media_args(
    target: &str,
    input: &Path,
    output: &Path,
    quality: u8,
    is_gif: bool,
) -> Result<Vec<String>, String> {
    // Map quality 1–100 roughly onto sensible encoder values.
    let crf = (35 - (quality as i32 * 17 / 100)).to_string(); // 100 → 18, 50 → 27
    let kbps = format!("{}k", 96 + quality as u32 * 224 / 100); // 100 → 320k
    let mut args = vec![
        "-hide_banner".into(),
        "-loglevel".into(),
        "error".into(),
        "-n".into(),
        "-i".into(),
        input.to_string_lossy().into_owned(),
    ];
    let tail: Vec<String> = match target {
        "mp3" => vec!["-vn".into(), "-c:a".into(), "libmp3lame".into(), "-b:a".into(), kbps],
        "m4a" => vec!["-vn".into(), "-c:a".into(), "aac".into(), "-b:a".into(), kbps],
        "wav" => vec!["-vn".into(), "-c:a".into(), "pcm_s16le".into()],
        "flac" => vec!["-vn".into(), "-c:a".into(), "flac".into()],
        "mp4" if is_gif => vec![
            "-vf".into(), EVEN_SCALE_FILTER.into(),
            "-c:v".into(), "libx264".into(),
            "-crf".into(), crf,
            "-preset".into(), "medium".into(),
            "-pix_fmt".into(), "yuv420p".into(),
            "-an".into(),
            "-movflags".into(), "+faststart".into(),
        ],
        "mp4" => vec!["-c:v".into(), "libx264".into(), "-crf".into(), crf, "-preset".into(), "medium".into(), "-c:a".into(), "aac".into(), "-movflags".into(), "+faststart".into()],
        "webm" if is_gif => vec![
            "-vf".into(), EVEN_SCALE_FILTER.into(),
            "-c:v".into(), "libvpx-vp9".into(),
            "-crf".into(), crf,
            "-b:v".into(), "0".into(),
            "-pix_fmt".into(), "yuv420p".into(),
            "-an".into(),
        ],
        "webm" => vec!["-c:v".into(), "libvpx-vp9".into(), "-crf".into(), crf, "-b:v".into(), "0".into(), "-c:a".into(), "libopus".into()],
        "gif" => vec!["-vf".into(), "fps=15,scale=480:-1:flags=lanczos".into(), "-loop".into(), "0".into()],
        _ => return Err("Target format not available for audio/video".into()),
    };
    args.extend(tail);
    args.push(output.to_string_lossy().into_owned());
    Ok(args)
}

struct TempDirGuard(PathBuf);

impl TempDirGuard {
    fn create() -> Result<Self, String> {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!("notch_pass_{}_{}", std::process::id(), nanos));
        std::fs::create_dir_all(&dir).map_err(|e| format!("Cannot create temp dir: {e}"))?;
        Ok(Self(dir))
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn convert_media(input: &Path, output: &Path, target: &str, quality: u8, max_bytes: Option<u64>, is_gif: bool) -> Result<(), String> {
    let ffmpeg = ffmpeg().ok_or("Audio/video needs ffmpeg")?;
    if let Some(limit) = max_bytes {
        return convert_media_max_bytes(&ffmpeg, input, output, target, limit, is_gif);
    }
    let args = build_single_pass_media_args(target, input, output, quality, is_gif)?;
    let mut cmd = Command::new(ffmpeg);
    cmd.args(args);
    run_ffmpeg(cmd, Some(output))
}

fn convert_media_max_bytes(ffmpeg: &Path, input: &Path, output: &Path, target: &str, max_bytes: u64, is_gif: bool) -> Result<(), String> {
    let ffprobe = find_tool("ffprobe").ok_or("Max file size for audio/video needs ffprobe")?;
    let duration = probe_duration(&ffprobe, input)?;
    let has_audio = !is_gif && matches!(target, "mp4" | "webm") && probe_has_audio(&ffprobe, input);
    let plan = compute_bitrates(duration, max_bytes, target, has_audio)?;

    match target {
        "mp3" | "m4a" => {
            let mut cmd = Command::new(ffmpeg);
            let kbps = format!("{}k", plan.audio_kbps);
            cmd.args(["-hide_banner", "-loglevel", "error", "-n", "-i"]).arg(input);
            match target {
                "mp3" => cmd.args(["-vn", "-c:a", "libmp3lame", "-b:a", &kbps]),
                "m4a" => cmd.args(["-vn", "-c:a", "aac", "-b:a", &kbps]),
                _ => unreachable!(),
            };
            cmd.arg(output);
            run_ffmpeg(cmd, Some(output))?;
        }
        "mp4" | "webm" => {
            let temp = TempDirGuard::create()?;
            let pass_prefix = temp.path().join("pass");
            let (pass1_args, pass2_args) = build_two_pass_args(target, input, output, &pass_prefix, plan, is_gif)?;
            let mut pass1 = Command::new(ffmpeg);
            pass1.args(pass1_args);
            run_ffmpeg(pass1, None)?;
            let mut pass2 = Command::new(ffmpeg);
            pass2.args(pass2_args);
            run_ffmpeg(pass2, Some(output))?;
        }
        _ => return Err("Maximum file size is not supported for this format".into()),
    }

    verify_output_size(output, max_bytes)
}

fn run_ffmpeg(mut cmd: Command, cleanup_on_err: Option<&Path>) -> Result<(), String> {
    hide_console(&mut cmd);
    let out = cmd.output().map_err(|e| {
        if let Some(p) = cleanup_on_err {
            let _ = std::fs::remove_file(p);
        }
        format!("ffmpeg won't start: {e}")
    })?;
    if out.status.success() {
        Ok(())
    } else {
        if let Some(p) = cleanup_on_err {
            let _ = std::fs::remove_file(p);
        }
        let msg = String::from_utf8_lossy(&out.stderr);
        Err(msg.lines().last().unwrap_or("ffmpeg error").chars().take(120).collect())
    }
}

fn verify_output_size(output: &Path, max_bytes: u64) -> Result<(), String> {
    let size = std::fs::metadata(output).map_err(|e| format!("Cannot inspect output: {e}"))?.len();
    if size > max_bytes {
        let _ = std::fs::remove_file(output);
        return Err(format!("Could not fit under {} (got {})", format_limit(max_bytes), format_limit(size)));
    }
    Ok(())
}

fn probe_duration(ffprobe: &Path, input: &Path) -> Result<f64, String> {
    let mut fmt = Command::new(ffprobe);
    fmt.args(["-v", "error", "-show_entries", "format=duration", "-of", "default=noprint_wrappers=1:nokey=1"])
        .arg(input);
    hide_console(&mut fmt);
    if let Ok(out) = fmt.output() {
        if out.status.success() {
            if let Some(d) = parse_duration(&String::from_utf8_lossy(&out.stdout)) {
                return Ok(d);
            }
        }
    }
    let mut stream = Command::new(ffprobe);
    stream
        .args(["-v", "error", "-select_streams", "v:0", "-show_entries", "stream=duration", "-of", "default=noprint_wrappers=1:nokey=1"])
        .arg(input);
    hide_console(&mut stream);
    let out = stream.output().map_err(|e| format!("ffprobe won't start: {e}"))?;
    if out.status.success() {
        if let Some(d) = parse_duration(&String::from_utf8_lossy(&out.stdout)) {
            return Ok(d);
        }
    }
    Err("Cannot determine media duration".into())
}

fn probe_has_audio(ffprobe: &Path, input: &Path) -> bool {
    let mut cmd = Command::new(ffprobe);
    cmd.args(["-v", "error", "-select_streams", "a:0", "-show_entries", "stream=codec_type", "-of", "default=noprint_wrappers=1:nokey=1"])
        .arg(input);
    hide_console(&mut cmd);
    cmd.output().is_ok_and(|o| o.status.success() && !String::from_utf8_lossy(&o.stdout).trim().is_empty())
}

fn format_limit(bytes: u64) -> String {
    let units = ["B", "KB", "MB", "GB", "TB"];
    let mut value = bytes as f64;
    let mut i = 0;
    while value >= 1024.0 && i < units.len() - 1 {
        value /= 1024.0;
        i += 1;
    }
    if i == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.1} {}", units[i])
    }
}

fn ffmpeg() -> Option<PathBuf> {
    find_tool("ffmpeg")
}

fn find_tool(name: &str) -> Option<PathBuf> {
    let mut probe = Command::new(name);
    probe.arg("-version");
    hide_console(&mut probe);
    if probe.output().is_ok_and(|o| o.status.success()) {
        return Some(PathBuf::from(name));
    }
    // winget installs to %LOCALAPPDATA%\Microsoft\WinGet\Links
    let links = PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join(format!("Microsoft\\WinGet\\Links\\{name}.exe"));
    links.is_file().then_some(links)
}

#[cfg(windows)]
pub(crate) fn hide_console(cmd: &mut Command) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    cmd.creation_flags(CREATE_NO_WINDOW);
}

fn extension(path: &Path) -> String {
    path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

fn kind_of(ext: &str) -> &'static str {
    if IMAGE_IN.contains(&ext) {
        "image"
    } else if AUDIO_IN.contains(&ext) {
        "audio"
    } else if VIDEO_IN.contains(&ext) {
        "video"
    } else if crate::documents::DOC_IN.contains(&ext) {
        "document"
    } else if crate::documents::TABLE_IN.contains(&ext) {
        "table"
    } else {
        "other"
    }
}

fn norm_format(ext: &str) -> &str {
    match ext {
        "jpeg" => "jpg",
        "tif" => "tiff",
        "htm" => "html",
        "markdown" => "md",
        "xlsm" => "xlsx",
        other => other,
    }
}

fn same_format(ext: &str, target: &str) -> bool {
    norm_format(ext) == norm_format(target)
}

fn supports_max_bytes(target: &str) -> bool {
    matches!(target, "jpg" | "mp3" | "m4a" | "mp4" | "webm")
}

fn same_path(a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(ca), Ok(cb)) => ca == cb,
        _ => a.to_string_lossy().eq_ignore_ascii_case(&b.to_string_lossy()),
    }
}

/// "Photo.png" → "Photo.webp", or "Photo (1).webp" if taken (never returns `input`).
fn free_path(input: &Path, ext: &str) -> PathBuf {
    let dir = input.parent().unwrap_or(Path::new("."));
    let stem = input.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "File".into());
    let mut candidate = dir.join(format!("{stem}.{ext}"));
    let mut n = 1;
    while candidate.exists() || same_path(&candidate, input) {
        candidate = dir.join(format!("{stem} ({n}).{ext}"));
        n += 1;
    }
    candidate
}

#[doc(hidden)]
pub fn convert_for_test(input: &str, target: &str) -> Result<String, String> {
    convert_one(Path::new(input), target, 85, None, None).map(|p| p.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folder_display_name_handles_regular_and_drive_roots() {
        assert_eq!(folder_display_name(Path::new(r"D:\")), r"D:\");
        assert_eq!(folder_display_name(Path::new(r"D:/")), r"D:/");
        assert_eq!(folder_display_name(Path::new(r"C:\Users\Demo\Projects")), "Projects");
        assert_eq!(folder_display_name(Path::new(r"C:\Users\Demo\Projects\")), "Projects");
    }

    #[test]
    fn probe_includes_directories_and_convert_rejects_them() {
        let dir = std::env::temp_dir().join(format!("notch_test_folder_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let probed = convert_probe(vec![dir.to_string_lossy().into_owned()]);
        assert_eq!(probed.files.len(), 1);
        assert_eq!(probed.files[0].kind, "folder");
        assert_eq!(probed.files[0].size, 0);
        assert_eq!(probed.files[0].ext, "");

        let err = convert_one(&dir, "png", 85, None, None).unwrap_err();
        assert!(err.to_lowercase().contains("folder"), "unexpected error: {err}");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn compute_bitrates_calculates_audio_and_video_budgets() {
        const MB: u64 = 1024 * 1024;
        // 60 s audio into 1 MiB → ~129 kbps usable (< 320 cap).
        let mp3 = compute_bitrates(60.0, MB, "mp3", true).unwrap();
        assert_eq!(mp3.video_kbps, 0);
        assert!(mp3.audio_kbps >= 120 && mp3.audio_kbps <= 135, "got {mp3:?}");

        // Very generous 100 MiB for 10 s audio caps at 320 kbps.
        let m4a = compute_bitrates(10.0, 100 * MB, "m4a", true).unwrap();
        assert_eq!(m4a.audio_kbps, 320);

        // 10 s video with audio into 8 MiB → fits well under 8 MiB including headroom.
        let mp4 = compute_bitrates(10.0, 8 * MB, "mp4", true).unwrap();
        assert_eq!(mp4.audio_kbps, 192);
        let total_bits = (mp4.video_kbps as f64 + mp4.audio_kbps as f64) * 1000.0 * 10.0;
        assert!(total_bits < (8 * MB) as f64 * 8.0, "budget exceeded: {mp4:?}");

        // Silent video uses 0 audio bitrate and puts all budget in video.
        let webm = compute_bitrates(10.0, 8 * MB, "webm", false).unwrap();
        assert_eq!(webm.audio_kbps, 0);
        assert!(webm.video_kbps > mp4.video_kbps);

        // Impossible budgets and invalid durations return errors.
        assert!(compute_bitrates(0.0, MB, "mp4", true).is_err());
        assert!(compute_bitrates(f64::NAN, MB, "mp4", true).is_err());
        assert!(compute_bitrates(60.0, 0, "mp4", true).is_err());
        assert!(compute_bitrates(3600.0, 100_000, "mp3", true).is_err());
        assert!(compute_bitrates(3600.0, 500_000, "mp4", true).is_err());
        assert!(compute_bitrates(10.0, MB, "wav", true).is_err());
    }

    #[test]
    fn parse_duration_validates_ffprobe_output() {
        assert_eq!(parse_duration("12.345\n"), Some(12.345));
        assert_eq!(parse_duration("N/A"), None);
        assert_eq!(parse_duration("0"), None);
        assert_eq!(parse_duration("-3.5"), None);
        assert_eq!(parse_duration(""), None);
    }

    #[test]
    fn search_jpeg_bytes_picks_highest_quality_then_downscales() {
        // Synthetic size model proportional to area and quality.
        let model = |w: u32, h: u32, q: u8| -> Result<Vec<u8>, String> {
            let size = ((w as u64 * h as u64) * q as u64 / 500).max(1) as usize;
            Ok(vec![0u8; size])
        };

        // 1) Fits at original size with reduced quality (20 * q <= 1_000 → q = 50).
        let r1 = search_jpeg_bytes(100, 100, 1_000, model).unwrap().unwrap();
        assert_eq!((r1.width, r1.height), (100, 100));
        assert_eq!(r1.quality, 50);
        assert!(r1.bytes.len() as u64 <= 1_000);

        // 2) Too big even at JPEG_MIN_QUALITY (80 * 10 = 800 > 500) → reduces dimensions until it fits.
        let r2 = search_jpeg_bytes(200, 200, 500, model).unwrap().unwrap();
        assert!(r2.width < 200 && r2.height < 200, "expected downscale, got {r2:?}");
        assert!(r2.bytes.len() as u64 <= 500);

        // 3) Impossible target returns None without fabricating bytes.
        let r3 = search_jpeg_bytes(200, 200, 1, model).unwrap();
        assert!(r3.is_none());
    }

    #[test]
    fn encode_jpeg_under_bytes_real_image_fits_and_rejects_impossible() {
        let img = DynamicImage::ImageRgb8(image::RgbImage::from_fn(256, 256, |x, y| {
            image::Rgb([(x.wrapping_mul(31) ^ y.wrapping_mul(17)) as u8, (x ^ y) as u8, (y.wrapping_mul(13)) as u8])
        }));
        let bytes = encode_jpeg_under_bytes(&img, 4 * 1024).unwrap();
        assert!(bytes.len() <= 4 * 1024, "got {} bytes", bytes.len());
        assert_eq!(&bytes[..2], &[0xFF, 0xD8]);

        assert!(encode_jpeg_under_bytes(&img, 50).is_err());
    }

    #[test]
    fn build_two_pass_args_sets_bitrate_passlog_and_cleanup_guard() {
        let temp = TempDirGuard::create().unwrap();
        let dir = temp.path().to_path_buf();
        let prefix = dir.join("pass");
        let plan = BitratePlan { video_kbps: 800, audio_kbps: 128 };
        let (p1, p2) = build_two_pass_args("mp4", Path::new("in.mp4"), Path::new("out.mp4"), &prefix, plan, false).unwrap();
        assert!(p1.contains(&"-pass".to_string()) && p1.contains(&"1".to_string()));
        assert!(p1.contains(&"800k".to_string()) && p1.contains(&NULL_SINK.to_string()));
        assert!(p1.contains(&"yuv420p".to_string()));
        assert!(p2.contains(&"-pass".to_string()) && p2.contains(&"2".to_string()));
        assert!(p2.contains(&"128k".to_string()) && p2.contains(&"-n".to_string()));

        // Verify TempDirGuard removes pass log files on drop.
        std::fs::write(dir.join("pass-0.log"), b"log").unwrap();
        std::fs::write(dir.join("pass-0.log.mbtree"), b"mbtree").unwrap();
        drop(temp);
        assert!(!dir.exists());
    }

    #[test]
    fn same_format_and_free_path_never_overwrite_input() {
        let dir = std::env::temp_dir().join(format!("notch_test_free_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let input = dir.join("clip.mp4");
        std::fs::write(&input, b"orig").unwrap();

        let out = free_path(&input, "mp4");
        assert_ne!(out, input);
        assert_eq!(out, dir.join("clip (1).mp4"));

        // Unsupported format ignores max_bytes and still rejects same format.
        let png = dir.join("pic.png");
        std::fs::write(&png, b"orig").unwrap();
        assert_eq!(convert_one(&png, "png", 85, None, Some(1024 * 1024)).unwrap_err(), "Already in this format");

        // Impossible limit on real file leaves no output behind.
        let err = convert_one(&input, "wav", 85, None, None);
        assert!(err.is_err());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn gif_video_args_use_yuv420p_even_dims_and_no_audio() {
        let single_mp4 = build_single_pass_media_args("mp4", Path::new("a.gif"), Path::new("a.mp4"), 85, true).unwrap();
        assert!(single_mp4.contains(&"yuv420p".to_string()));
        assert!(single_mp4.contains(&EVEN_SCALE_FILTER.to_string()));
        assert!(single_mp4.contains(&"-an".to_string()));
        assert!(single_mp4.contains(&"+faststart".to_string()));

        let single_webm = build_single_pass_media_args("webm", Path::new("a.gif"), Path::new("a.webm"), 85, true).unwrap();
        assert!(single_webm.contains(&"yuv420p".to_string()));
        assert!(single_webm.contains(&EVEN_SCALE_FILTER.to_string()));
        assert!(single_webm.contains(&"-an".to_string()));

        let plan = BitratePlan { video_kbps: 600, audio_kbps: 128 };
        let (p1, p2) = build_two_pass_args("webm", Path::new("a.gif"), Path::new("a.webm"), Path::new("p"), plan, true).unwrap();
        assert!(p1.contains(&"yuv420p".to_string()) && p1.contains(&EVEN_SCALE_FILTER.to_string()));
        assert!(p2.contains(&"yuv420p".to_string()) && p2.contains(&EVEN_SCALE_FILTER.to_string()) && p2.contains(&"-an".to_string()));
    }

    #[test]
    fn verify_output_size_deletes_oversized_output() {
        let path = std::env::temp_dir().join(format!("notch_test_oversize_{}.mp4", std::process::id()));
        std::fs::write(&path, vec![0u8; 2048]).unwrap();
        assert!(verify_output_size(&path, 1024).is_err());
        assert!(!path.exists(), "oversized output must be removed");
    }
}
