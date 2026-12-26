use crate::cache;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use tokio::process::Command;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BgEngine {
    #[default]
    Auto,
    Ai,
    Fast,
}

impl BgEngine {
    #[allow(dead_code)]
    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "Auto",
            Self::Ai => "AI",
            Self::Fast => "Fast",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BgFill {
    #[default]
    Transparent,
    White,
    Black,
    Green,
}

impl BgFill {
    pub const ALL: [Self; 4] = [Self::Transparent, Self::White, Self::Black, Self::Green];

    pub fn label(self) -> &'static str {
        match self {
            Self::Transparent => "None",
            Self::White => "White",
            Self::Black => "Black",
            Self::Green => "Green",
        }
    }

    pub fn rgba(self) -> Option<[u8; 3]> {
        match self {
            Self::Transparent => None,
            Self::White => Some([255, 255, 255]),
            Self::Black => Some([0, 0, 0]),
            Self::Green => Some([0, 200, 83]),
        }
    }
}

#[derive(Debug, Clone)]
pub struct RemoveBgOptions {
    pub engine: BgEngine,
    pub threshold: f32, // 0.05..0.55 for Fast mode
    pub feather: f32,   // 0.0..1.0 edge softness
    pub trim: bool,
    pub fill: BgFill,
}

impl Default for RemoveBgOptions {
    fn default() -> Self {
        Self {
            engine: BgEngine::Auto,
            threshold: 0.22,
            feather: 0.35,
            trim: false,
            fill: BgFill::Transparent,
        }
    }
}

#[derive(Debug, Clone)]
pub struct RemoveBgResult {
    pub output_path: PathBuf,
    pub width: u32,
    pub height: u32,
    pub engine_used: &'static str,
    pub byte_size: u64,
}

pub fn detect_rembg_python() -> Option<String> {
    let candidates = ["python", "py", "python3"];
    for cmd in candidates {
        let mut c = std::process::Command::new(cmd);
        c.args(["-c", "import rembg, PIL"])
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            c.creation_flags(0x0800_0000);
        }
        if let Ok(st) = c.status() {
            if st.success() {
                return Some(cmd.to_string());
            }
        }
    }
    None
}

pub fn output_path_for(input: &Path, override_root: Option<&str>) -> PathBuf {
    let dir = cache::resolve_downloads_dir(override_root).join("RemoveBG");
    let stem = input
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("image");
    cache::unique_download_path(&dir, &format!("{stem}-nobg.png"))
}

pub async fn remove_background(
    input: &Path,
    opts: RemoveBgOptions,
    python_cmd: Option<&str>,
    ffmpeg_cmd: Option<&str>,
    override_root: Option<&str>,
) -> Result<RemoveBgResult, String> {
    if !input.is_file() {
        return Err("File not found".into());
    }
    let out_path = output_path_for(input, override_root);
    if let Some(parent) = out_path.parent() {
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(|e| e.to_string())?;
    }

    let use_ai = match opts.engine {
        BgEngine::Ai => true,
        BgEngine::Fast => false,
        BgEngine::Auto => python_cmd.is_some(),
    };

    if use_ai {
        let py = python_cmd.ok_or_else(|| "AI engine unavailable (Python rembg not found)".to_string())?;
        match run_rembg_python(py, input, &out_path, &opts).await {
            Ok(res) => return Ok(res),
            Err(e) if opts.engine == BgEngine::Ai => return Err(e),
            Err(_) => {
                // Fall back gracefully to Fast pure-Rust engine if Auto was selected.
            }
        }
    }

    run_fast_rust(input, &out_path, &opts, ffmpeg_cmd).await
}

async fn run_rembg_python(
    py_cmd: &str,
    input: &Path,
    output: &Path,
    opts: &RemoveBgOptions,
) -> Result<RemoveBgResult, String> {
    let script = r#"
import sys, io
from PIL import Image
from rembg import remove

inp, outp, trim_flag, fill_spec = sys.argv[1], sys.argv[2], sys.argv[3] == "1", sys.argv[4]
with open(inp, "rb") as f:
    raw = f.read()
res_bytes = remove(raw)
img = Image.open(io.BytesIO(res_bytes)).convert("RGBA")
if trim_flag:
    bbox = img.getbbox()
    if bbox:
        img = img.crop(bbox)
if fill_spec != "none":
    r, g, b = map(int, fill_spec.split(","))
    bg = Image.new("RGBA", img.size, (r, g, b, 255))
    bg.alpha_composite(img)
    img = bg
img.save(outp, "PNG")
print(f"{img.width}x{img.height}")
"#;
    let fill_spec = match opts.fill.rgba() {
        Some([r, g, b]) => format!("{r},{g},{b}"),
        None => "none".to_string(),
    };
    let mut cmd = Command::new(py_cmd);
    cmd.args([
        "-c",
        script,
        &input.to_string_lossy(),
        &output.to_string_lossy(),
        if opts.trim { "1" } else { "0" },
        &fill_spec,
    ])
    .stdout(Stdio::piped())
    .stderr(Stdio::piped());
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000);

    let out = cmd.output().await.map_err(|e| format!("AI failed: {e}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        let tail = err.lines().last().unwrap_or("AI error").trim();
        return Err(if tail.is_empty() { "AI processing failed".into() } else { tail.chars().take(90).collect() });
    }
    let stdout = String::from_utf8_lossy(&out.stdout);
    let (w, h) = stdout
        .trim()
        .split_once('x')
        .and_then(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?)))
        .unwrap_or((0, 0));
    let byte_size = tokio::fs::metadata(output).await.map(|m| m.len()).unwrap_or(0);
    Ok(RemoveBgResult {
        output_path: output.to_path_buf(),
        width: w,
        height: h,
        engine_used: "AI",
        byte_size,
    })
}

async fn run_fast_rust(
    input: &Path,
    output: &Path,
    opts: &RemoveBgOptions,
    ffmpeg_cmd: Option<&str>,
) -> Result<RemoveBgResult, String> {
    let raw_bytes = tokio::fs::read(input).await.map_err(|e| e.to_string())?;
    let (mut w, mut h, mut rgba) = if cache::sniff_real_image(&raw_bytes).map(|(e, _)| e) == Some("png") {
        decode_png_rgba(&raw_bytes)?
    } else if let Some(ff) = ffmpeg_cmd {
        decode_with_ffmpeg(ff, input).await?
    } else {
        return Err("Install FFmpeg or use PNG for Fast mode".into());
    };

    let thresh = opts.threshold.clamp(0.04, 0.65);
    let feather = opts.feather.clamp(0.0, 1.0);
    let trim = opts.trim;
    let fill = opts.fill;

    let (nw, nh, out_rgba) = tokio::task::spawn_blocking(move || {
        cutout_border_background(&mut rgba, w, h, thresh, feather);
        if let Some((cw, ch, cropped)) = if trim { trim_transparent(&rgba, w, h) } else { None } {
            w = cw;
            h = ch;
            rgba = cropped;
        }
        if let Some(bg) = fill.rgba() {
            composite_solid_bg(&mut rgba, bg);
        }
        (w, h, rgba)
    })
    .await
    .map_err(|e| e.to_string())?;

    let encoded = tokio::task::spawn_blocking(move || encode_png_rgba(nw, nh, &out_rgba))
        .await
        .map_err(|e| e.to_string())??;
    let byte_size = encoded.len() as u64;
    tokio::fs::write(output, encoded)
        .await
        .map_err(|e| e.to_string())?;

    Ok(RemoveBgResult {
        output_path: output.to_path_buf(),
        width: nw,
        height: nh,
        engine_used: "Fast",
        byte_size,
    })
}

async fn decode_with_ffmpeg(ff: &str, input: &Path) -> Result<(u32, u32, Vec<u8>), String> {
    // First sniff dimensions cleanly or ask ffprobe.
    let bytes = tokio::fs::read(input).await.map_err(|e| e.to_string())?;
    let (w, h) = match cache::sniff_image_dimensions(&bytes) {
        Some(dims) => dims,
        None => {
            let ffprobe = ff.replace("ffmpeg", "ffprobe");
            let mut pr = Command::new(&ffprobe);
            pr.args([
                "-v", "error", "-select_streams", "v:0",
                "-show_entries", "stream=width,height",
                "-of", "csv=s=x:p=0",
                &input.to_string_lossy(),
            ])
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
            #[cfg(windows)]
            pr.creation_flags(0x0800_0000);
            let out = pr.output().await.map_err(|e| e.to_string())?;
            let txt = String::from_utf8_lossy(&out.stdout);
            txt.trim()
                .split_once('x')
                .and_then(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?)))
                .ok_or_else(|| "Unsupported image format".to_string())?
        }
    };
    if w == 0 || h == 0 || (w as u64) * (h as u64) > 40_000_000 {
        return Err("Image dimensions out of bounds".into());
    }

    let mut cmd = Command::new(ff);
    cmd.args([
        "-v", "error",
        "-i", &input.to_string_lossy(),
        "-frames:v", "1",
        "-f", "rawvideo",
        "-pix_fmt", "rgba",
        "-",
    ])
    .stdout(Stdio::piped())
    .stderr(Stdio::null());
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000);

    let out = cmd.output().await.map_err(|e| e.to_string())?;
    let expected = (w as usize) * (h as usize) * 4;
    if !out.status.success() || out.stdout.len() != expected {
        return Err("Could not decode image".into());
    }
    Ok((w, h, out.stdout))
}

fn decode_png_rgba(bytes: &[u8]) -> Result<(u32, u32, Vec<u8>), String> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().map_err(|e| format!("PNG error: {e}"))?;
    let buf_size = reader
        .output_buffer_size()
        .ok_or_else(|| "PNG too large".to_string())?;
    let mut buf = vec![0u8; buf_size];
    let info = reader.next_frame(&mut buf).map_err(|e| format!("PNG decode: {e}"))?;
    let src = &buf[..info.buffer_size()];
    let pixels = (info.width as usize) * (info.height as usize);
    let rgba = match info.color_type {
        png::ColorType::Rgba => src.to_vec(),
        png::ColorType::Rgb => {
            let mut out = Vec::with_capacity(pixels * 4);
            for ch in src.chunks_exact(3) {
                out.extend_from_slice(&[ch[0], ch[1], ch[2], 255]);
            }
            out
        }
        png::ColorType::GrayscaleAlpha => {
            let mut out = Vec::with_capacity(pixels * 4);
            for ch in src.chunks_exact(2) {
                out.extend_from_slice(&[ch[0], ch[0], ch[0], ch[1]]);
            }
            out
        }
        png::ColorType::Grayscale => {
            let mut out = Vec::with_capacity(pixels * 4);
            for &g in src {
                out.extend_from_slice(&[g, g, g, 255]);
            }
            out
        }
        _ => return Err("Unsupported PNG color format".into()),
    };
    Ok((info.width, info.height, rgba))
}

fn encode_png_rgba(width: u32, height: u32, rgba: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity((width as usize * height as usize).min(4 * 1024 * 1024));
    {
        let mut encoder = png::Encoder::new(&mut out, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
        writer.write_image_data(rgba).map_err(|e| e.to_string())?;
    }
    Ok(out)
}

/// Fast pure-Rust background removal: samples border colors (corners + edges),
/// flood-fills connected background pixels with perceptual RGB distance, and
/// applies smooth edge feathering around the cutout boundary.
pub fn cutout_border_background(rgba: &mut [u8], w: u32, h: u32, threshold: f32, feather: f32) {
    let wi = w as usize;
    let hi = h as usize;
    if wi == 0 || hi == 0 || rgba.len() < wi * hi * 4 {
        return;
    }

    // Collect reference background colors from the four corners and border midpoints.
    let mut samples: Vec<[f32; 3]> = Vec::new();
    let step_x = (wi / 8).max(1);
    let step_y = (hi / 8).max(1);
    for x in (0..wi).step_by(step_x) {
        samples.push(px_rgb(rgba, x, 0, wi));
        samples.push(px_rgb(rgba, x, hi - 1, wi));
    }
    for y in (0..hi).step_by(step_y) {
        samples.push(px_rgb(rgba, 0, y, wi));
        samples.push(px_rgb(rgba, wi - 1, y, wi));
    }
    // Average dominant cluster (within 40 distance of median-like corner).
    let ref_c = px_rgb(rgba, 0, 0, wi);
    let mut acc = [0.0f32; 3];
    let mut cnt = 0.0f32;
    for s in &samples {
        if color_dist(*s, ref_c) < 0.18 {
            acc[0] += s[0];
            acc[1] += s[1];
            acc[2] += s[2];
            cnt += 1.0;
        }
    }
    let bg_primary = if cnt > 0.0 {
        [acc[0] / cnt, acc[1] / cnt, acc[2] / cnt]
    } else {
        ref_c
    };

    let soft_band = threshold * feather.clamp(0.0, 1.0) * 0.65;
    let hard_max = threshold + soft_band;

    let mut visited = vec![false; wi * hi];
    let mut bg_mask = vec![false; wi * hi];
    let mut queue = VecDeque::new();

    // Seed from entire border.
    for x in 0..wi {
        for y in [0usize, hi - 1] {
            let idx = y * wi + x;
            if !visited[idx] && min_sample_dist(px_rgb(rgba, x, y, wi), bg_primary, &samples) <= hard_max {
                visited[idx] = true;
                queue.push_back((x, y));
            }
        }
    }
    for y in 1..hi.saturating_sub(1) {
        for x in [0usize, wi - 1] {
            let idx = y * wi + x;
            if !visited[idx] && min_sample_dist(px_rgb(rgba, x, y, wi), bg_primary, &samples) <= hard_max {
                visited[idx] = true;
                queue.push_back((x, y));
            }
        }
    }

    while let Some((x, y)) = queue.pop_front() {
        let idx = y * wi + x;
        let c = px_rgb(rgba, x, y, wi);
        let d = color_dist(c, bg_primary);
        if d <= threshold {
            bg_mask[idx] = true;
            rgba[idx * 4 + 3] = 0;
        } else if soft_band > 0.001 && d <= hard_max {
            bg_mask[idx] = true;
            let t = ((d - threshold) / soft_band).clamp(0.0, 1.0);
            let a = (t * t * 255.0).round().clamp(0.0, 255.0) as u8;
            rgba[idx * 4 + 3] = rgba[idx * 4 + 3].min(a);
        } else {
            continue;
        }

        if x > 0 {
            let ni = idx - 1;
            if !visited[ni] {
                visited[ni] = true;
                queue.push_back((x - 1, y));
            }
        }
        if x + 1 < wi {
            let ni = idx + 1;
            if !visited[ni] {
                visited[ni] = true;
                queue.push_back((x + 1, y));
            }
        }
        if y > 0 {
            let ni = idx - wi;
            if !visited[ni] {
                visited[ni] = true;
                queue.push_back((x, y - 1));
            }
        }
        if y + 1 < hi {
            let ni = idx + wi;
            if !visited[ni] {
                visited[ni] = true;
                queue.push_back((x, y + 1));
            }
        }
    }

    // Soften 1px fringe on opaque pixels directly touching transparent background.
    if feather > 0.05 {
        let factor = (1.0 - feather * 0.45).clamp(0.45, 0.95);
        for y in 1..hi.saturating_sub(1) {
            for x in 1..wi.saturating_sub(1) {
                let idx = y * wi + x;
                if bg_mask[idx] {
                    continue;
                }
                let touches_bg = bg_mask[idx - 1]
                    || bg_mask[idx + 1]
                    || bg_mask[idx - wi]
                    || bg_mask[idx + wi];
                if touches_bg {
                    let a = rgba[idx * 4 + 3] as f32;
                    rgba[idx * 4 + 3] = (a * factor).round().clamp(0.0, 255.0) as u8;
                }
            }
        }
    }
}

#[inline]
fn px_rgb(rgba: &[u8], x: usize, y: usize, w: usize) -> [f32; 3] {
    let i = (y * w + x) * 4;
    [
        rgba[i] as f32 / 255.0,
        rgba[i + 1] as f32 / 255.0,
        rgba[i + 2] as f32 / 255.0,
    ]
}

#[inline]
fn color_dist(a: [f32; 3], b: [f32; 3]) -> f32 {
    let dr = a[0] - b[0];
    let dg = a[1] - b[1];
    let db = a[2] - b[2];
    // Weighted perceptual distance (human eye is most sensitive to green).
    (dr * dr * 0.299 + dg * dg * 0.587 + db * db * 0.114).sqrt()
}

fn min_sample_dist(c: [f32; 3], primary: [f32; 3], _samples: &[[f32; 3]]) -> f32 {
    color_dist(c, primary)
}

pub fn trim_transparent(rgba: &[u8], w: u32, h: u32) -> Option<(u32, u32, Vec<u8>)> {
    let wi = w as usize;
    let hi = h as usize;
    let mut min_x = wi;
    let mut min_y = hi;
    let mut max_x = 0usize;
    let mut max_y = 0usize;
    let mut found = false;

    for y in 0..hi {
        for x in 0..wi {
            if rgba[(y * wi + x) * 4 + 3] > 8 {
                found = true;
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x);
                max_y = max_y.max(y);
            }
        }
    }
    if !found {
        return None;
    }
    let nw = max_x - min_x + 1;
    let nh = max_y - min_y + 1;
    if nw == wi && nh == hi {
        return None;
    }
    let mut out = vec![0u8; nw * nh * 4];
    for row in 0..nh {
        let src_start = ((min_y + row) * wi + min_x) * 4;
        let dst_start = row * nw * 4;
        out[dst_start..dst_start + nw * 4].copy_from_slice(&rgba[src_start..src_start + nw * 4]);
    }
    Some((nw as u32, nh as u32, out))
}

fn composite_solid_bg(rgba: &mut [u8], bg: [u8; 3]) {
    for px in rgba.chunks_exact_mut(4) {
        let a = px[3] as f32 / 255.0;
        px[0] = (px[0] as f32 * a + bg[0] as f32 * (1.0 - a)).round().clamp(0.0, 255.0) as u8;
        px[1] = (px[1] as f32 * a + bg[1] as f32 * (1.0 - a)).round().clamp(0.0, 255.0) as u8;
        px[2] = (px[2] as f32 * a + bg[2] as f32 * (1.0 - a)).round().clamp(0.0, 255.0) as u8;
        px[3] = 255;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fast_cutout_removes_solid_background_and_preserves_subject() {
        let w = 16u32;
        let h = 16u32;
        let mut rgba = vec![0u8; (w * h * 4) as usize];
        // White background with a solid red square in center.
        for y in 0..h {
            for x in 0..w {
                let i = ((y * w + x) * 4) as usize;
                if (5..11).contains(&x) && (5..11).contains(&y) {
                    rgba[i..i + 4].copy_from_slice(&[220, 30, 30, 255]);
                } else {
                    rgba[i..i + 4].copy_from_slice(&[255, 255, 255, 255]);
                }
            }
        }
        cutout_border_background(&mut rgba, w, h, 0.2, 0.2);
        assert_eq!(rgba[3], 0); // corner transparent
        let center_a = rgba[((8 * w + 8) * 4 + 3) as usize];
        assert_eq!(center_a, 255); // subject opaque

        let (tw, th, trimmed) = trim_transparent(&rgba, w, h).unwrap();
        assert_eq!((tw, th), (6, 6));
        assert_eq!(trimmed.len(), 6 * 6 * 4);
    }

    #[test]
    fn png_encode_decode_round_trips() {
        let mut rgba = vec![0u8; 4 * 4 * 4];
        rgba[0..4].copy_from_slice(&[12, 34, 56, 200]);
        let enc = encode_png_rgba(4, 4, &rgba).unwrap();
        let (w, h, dec) = decode_png_rgba(&enc).unwrap();
        assert_eq!((w, h), (4, 4));
        assert_eq!(&dec[0..4], &[12, 34, 56, 200]);
    }
}
