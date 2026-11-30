use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use image::RgbaImage;

const MAX_WIDTH: u32 = 640;

type Frame = (RgbaImage, (u32, u32));

pub struct VideoBackground {
    url: String,
    fps_cap: u32,
    latest: Arc<Mutex<Option<Frame>>>,
    child: Arc<Mutex<Option<Child>>>,
    stop: Arc<AtomicBool>,
}

impl VideoBackground {
    pub fn start(url: &str, cache_dir: &Path, fps_cap: u32) -> Self {
        let latest = Arc::new(Mutex::new(None));
        let child = Arc::new(Mutex::new(None));
        let stop = Arc::new(AtomicBool::new(false));

        let worker = {
            let (url, cache_dir) = (url.to_string(), cache_dir.to_path_buf());
            let (latest, child, stop) = (latest.clone(), child.clone(), stop.clone());

            move || decode(&url, &cache_dir, fps_cap, &latest, &child, &stop)
        };

        if let Err(e) = std::thread::Builder::new()
            .name("OverlayVideo".into())
            .spawn(worker)
        {
            tracing::error!("overlay: failed to spawn the video thread: {e}");
        }

        Self {
            url: url.to_string(),
            fps_cap,
            latest,
            child,
            stop,
        }
    }

    pub fn url(&self) -> &str {
        &self.url
    }

    pub fn fps_cap(&self) -> u32 {
        self.fps_cap
    }

    pub fn take_frame(&self) -> Option<Frame> {
        self.latest.lock().unwrap().take()
    }
}

impl Drop for VideoBackground {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);

        //killing ffmpeg also kills the blocked read in the video thread
        if let Some(mut child) = self.child.lock().unwrap().take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

fn find_tool(name: &str) -> Option<PathBuf> {
    let file_name = if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_string()
    };
    let paths = std::env::var_os("PATH")?;

    std::env::split_paths(&paths)
        .map(|dir| dir.join(&file_name))
        .find(|candidate| candidate.is_file())
}

fn command(program: &Path) -> Command {
    let mut command = Command::new(program);

    command.stdin(Stdio::null());

    //no console window on bimbows
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;

        command.creation_flags(0x08000000);
    }

    command
}

//
fn resolve_file(url: &str, cache_dir: &Path) -> Option<PathBuf> {
    if let Some(local) = renderer::render::local_media_path(url) {
        if !local.is_file() {
            tracing::warn!("overlay: video file {url} not found");
            return None;
        }

        return std::path::absolute(&local).ok();
    }

    let cached = cache_path(url, cache_dir);

    if cached.is_file() {
        return Some(cached);
    }

    let bytes = renderer::render::fetch_media(url)?;

    std::fs::create_dir_all(cache_dir).ok()?;

    std::fs::write(&cached, bytes)
        .inspect_err(|e| tracing::warn!("overlay: failed to cache the video: {e}"))
        .ok()?;

    Some(cached)
}

fn cache_path(url: &str, cache_dir: &Path) -> PathBuf {
    use std::hash::{Hash, Hasher};

    let mut hasher = std::collections::hash_map::DefaultHasher::new();

    url.hash(&mut hasher);

    let extension = url
        .split(['?', '#'])
        .next()
        .and_then(|path| path.rsplit_once('.'))
        .map(|(_, extension)| extension.to_ascii_lowercase())
        .filter(|extension| {
            extension.len() <= 4 && extension.chars().all(|ch| ch.is_ascii_alphanumeric())
        })
        .unwrap_or_else(|| "mp4".to_string());

    cache_dir.join(format!("mousepad-{:016x}.{extension}", hasher.finish()))
}

//"file:" + path
fn ffmpeg_input(path: &Path) -> String {
    format!("file:{}", path.display())
}

struct VideoInfo {
    width: u32,
    height: u32,
    fps: Option<f64>,
}

fn probe(ffmpeg: &Path, file: &Path) -> Option<VideoInfo> {
    match find_tool("ffprobe") {
        Some(ffprobe) => probe_with_ffprobe(&ffprobe, file),
        None => probe_with_ffmpeg(ffmpeg, file),
    }
}

fn probe_with_ffprobe(ffprobe: &Path, file: &Path) -> Option<VideoInfo> {
    let output = command(ffprobe)
        .args([
            "-v",
            "error",
            "-protocol_whitelist",
            "file",
            "-select_streams",
            "v:0",
        ])
        .args([
            "-show_entries",
            "stream=width,height,avg_frame_rate",
            "-of",
            "csv=p=0:s=x",
        ])
        .arg(ffmpeg_input(file))
        .output()
        .ok()?;

    //1920x1080x30000/1001
    let text = String::from_utf8_lossy(&output.stdout);
    let mut parts = text.trim().split('x');
    let width = parts.next()?.parse().ok()?;
    let height = parts.next()?.parse().ok()?;
    let fps = parts.next().and_then(parse_rate);

    Some(VideoInfo { width, height, fps })
}

fn parse_rate(text: &str) -> Option<f64> {
    let (numerator, denominator) = text.split_once('/').unwrap_or((text, "1"));
    let rate = numerator.trim().parse::<f64>().ok()? / denominator.trim().parse::<f64>().ok()?;

    (rate.is_finite() && rate > 0.0).then_some(rate)
}

//without ffprobe "ffmpeg -i" prints "stream #0:0: video: h264 .., WxH, .."
fn probe_with_ffmpeg(ffmpeg: &Path, file: &Path) -> Option<VideoInfo> {
    let output = command(ffmpeg)
        .args(["-hide_banner", "-protocol_whitelist", "file", "-i"])
        .arg(ffmpeg_input(file))
        .output()
        .ok()?;

    let text = String::from_utf8_lossy(&output.stderr);
    let line = text.lines().find(|line| line.contains("Video:"))?;

    line.split([',', ' '])
        .filter_map(|token| token.split_once('x'))
        .find_map(|(width, height)| {
            let (width, height) = (width.parse().ok()?, height.parse().ok()?);

            Some(VideoInfo {
                width,
                height,
                fps: None,
            })
        })
}

fn output_size(info: &VideoInfo) -> (u32, u32) {
    let width = info.width.clamp(2, MAX_WIDTH) & !1;
    let height =
        ((info.height as f64 * width as f64 / info.width.max(1) as f64).round() as u32).max(2) & !1;

    (width, height)
}

fn decode(
    url: &str,
    cache_dir: &Path,
    fps_cap: u32,
    latest: &Mutex<Option<Frame>>,
    child_slot: &Mutex<Option<Child>>,
    stop: &AtomicBool,
) {
    let Some(ffmpeg) = find_tool("ffmpeg") else {
        tracing::info!(
            "overlay: no ffmpeg in PATH"
        );
        return;
    };

    let Some(file) = resolve_file(url, cache_dir) else {
        return;
    };

    let Some(info) = probe(&ffmpeg, &file) else {
        tracing::warn!("overlay: ffmpeg couldn't read the video {url}");
        return;
    };

    let (width, height) = output_size(&info);

    //TODO: i think slowing down is okak for now
    let fps = match (fps_cap, info.fps) {
        (0, _) => None,
        (cap, Some(native)) if native <= cap as f64 => None,
        (cap, _) => Some(cap),
    };

    let filter = match fps {
        Some(fps) => format!("fps={fps},scale={width}:{height}"),
        None => format!("scale={width}:{height}"),
    };

    let spawned = command(&ffmpeg)
        .args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-nostdin",
            "-protocol_whitelist",
            "file",
        ])
        .args(["-re", "-stream_loop", "-1", "-i"])
        .arg(ffmpeg_input(&file))
        .args([
            "-an", "-vf", &filter, "-f", "rawvideo", "-pix_fmt", "rgba", "pipe:1",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn();

    let mut child = match spawned {
        Ok(child) => child,

        Err(e) => {
            tracing::warn!("overlay: failed to start ffmpeg: {e}");
            return;
        }
    };

    let Some(mut stdout) = child.stdout.take() else {
        let _ = child.kill();
        return;
    };

    *child_slot.lock().unwrap() = Some(child);

    //schizo check.. probably a better way to do this
    if stop.load(Ordering::Relaxed) {
        if let Some(mut child) = child_slot.lock().unwrap().take() {
            let _ = child.kill();
            let _ = child.wait();
        }

        return;
    }

    tracing::info!(
        "overlay: playing the mouse_pad video through ffmpeg ({}x{} -> {width}x{height})",
        info.width,
        info.height
    );

    let native_size = (info.width, info.height);
    let mut buffer = vec![0u8; width as usize * height as usize * 4];

    while !stop.load(Ordering::Relaxed) && stdout.read_exact(&mut buffer).is_ok() {
        if let Some(frame) = RgbaImage::from_raw(width, height, buffer.clone()) {
            *latest.lock().unwrap() = Some((frame, native_size));
        }
    }

    if !stop.load(Ordering::Relaxed) {
        tracing::warn!("overlay: ffmpeg stopped playing the mouse_pad video");
    }
}
