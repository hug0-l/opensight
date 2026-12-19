//! Asynchronous export job runner backing `/api/export/*`.
//!
//! Keeps the synchronous `/api/transcode` route unchanged while adding
//! start/status/cancel/clear endpoints. Each job runs FFmpeg as a child process
//! that can be killed by `/api/export/cancel`; cancelled and failed jobs remove
//! the partial output file. Progress is derived from FFmpeg `-progress pipe:1`
//! timestamps against the probed input duration.
use std::io::{BufRead, BufReader, Read};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Validated request handed to the job runner.
#[derive(Clone, Debug)]
pub struct ExportRequest {
    pub input: String,
    pub output: String,
    pub args: Vec<String>,
    pub encode_opts: Option<crate::hwaccel::EncodeOptions>,
    pub explicit_encoder: Option<String>,
    pub hw_decode: Option<String>,
}

struct Job {
    id: u64,
    status: String,
    input: String,
    output: String,
    args: Vec<String>,
    progress: Option<f64>,
    size: Option<u64>,
    error: String,
    started_at: u64,
    finished_at: Option<u64>,
    cancel_requested: bool,
    encoder: Option<String>,
    hardware: Option<bool>,
    hw_decode_requested: Option<String>,
    hw_decode_used: Option<String>,
    hw_decode_fallback: bool,
    attempts: u32,
    cancel: Arc<AtomicBool>,
    child: Arc<Mutex<Option<Child>>>,
}

impl Job {
    fn to_json(&self) -> Value {
        json!({
            "id": self.id,
            "kind": "export job",
            "status": self.status,
            "input": self.input,
            "output": self.output,
            "args": self.args,
            "progress": self.progress,
            "size": self.size,
            "error": self.error,
            "started_at": self.started_at,
            "finished_at": self.finished_at,
            "cancel_requested": self.cancel_requested,
            "encoder": self.encoder,
            "hardware": self.hardware,
            "hw_decode": {
                "requested": self.hw_decode_requested,
                "used": self.hw_decode_used,
                "fallback": self.hw_decode_fallback,
            },
            "attempts": self.attempts,
        })
    }
}

struct Inner {
    jobs: Mutex<Vec<Job>>,
    next_id: AtomicU64,
}

/// Shared job registry stored in `UiState`.
#[derive(Clone)]
pub struct ExportRegistry {
    inner: Arc<Inner>,
}

impl Default for ExportRegistry {
    fn default() -> Self {
        Self::new()
    }
}

fn lock_jobs(inner: &Arc<Inner>) -> std::sync::MutexGuard<'_, Vec<Job>> {
    match inner.jobs.lock() {
        Ok(g) => g,
        Err(p) => p.into_inner(),
    }
}

impl ExportRegistry {
    pub fn new() -> Self {
        Self {
            inner: Arc::new(Inner { jobs: Mutex::new(Vec::new()), next_id: AtomicU64::new(1) }),
        }
    }

    /// Register a job and spawn its worker thread. Returns the job JSON with its id.
    pub fn start(&self, req: ExportRequest) -> Value {
        let id = self.inner.next_id.fetch_add(1, Ordering::SeqCst);
        let cancel = Arc::new(AtomicBool::new(false));
        let child: Arc<Mutex<Option<Child>>> = Arc::new(Mutex::new(None));
        let job = Job {
            id,
            status: "running".into(),
            input: req.input.clone(),
            output: req.output.clone(),
            args: req.args.clone(),
            progress: None,
            size: None,
            error: String::new(),
            started_at: now_ms(),
            finished_at: None,
            cancel_requested: false,
            encoder: None,
            hardware: None,
            hw_decode_requested: req.hw_decode.clone(),
            hw_decode_used: None,
            hw_decode_fallback: false,
            attempts: 0,
            cancel: Arc::clone(&cancel),
            child: Arc::clone(&child),
        };
        let snapshot = job.to_json();
        lock_jobs(&self.inner).push(job);
        let inner = Arc::clone(&self.inner);
        std::thread::spawn(move || run_job(inner, id, req, cancel, child));
        snapshot
    }

    pub fn list_json(&self) -> Value {
        let jobs = lock_jobs(&self.inner);
        Value::Array(jobs.iter().map(Job::to_json).collect())
    }

    pub fn status_json(&self, id: u64) -> Option<Value> {
        lock_jobs(&self.inner).iter().find(|j| j.id == id).map(Job::to_json)
    }

    /// Request cancellation: set the cancel flag and kill the running child.
    pub fn cancel(&self, id: u64) -> Result<Value, (u16, String)> {
        let jobs = lock_jobs(&self.inner);
        let Some(job) = jobs.iter().find(|j| j.id == id) else {
            return Err((404, format!("export job {id} not found")));
        };
        if job.status != "running" {
            return Ok(job.to_json());
        }
        job.cancel.store(true, Ordering::SeqCst);
        if let Ok(mut slot) = job.child.lock() {
            if let Some(child) = slot.as_mut() {
                let _ = child.kill();
            }
        }
        let mut out = job.to_json();
        if let Some(obj) = out.as_object_mut() {
            obj.insert("cancel_requested".into(), json!(true));
        }
        Ok(out)
    }

    /// Remove finished (not running) jobs from the registry; returns the count removed.
    pub fn clear_finished(&self) -> usize {
        let mut jobs = lock_jobs(&self.inner);
        let before = jobs.len();
        jobs.retain(|j| j.status == "running");
        before - jobs.len()
    }
}

fn update_job<F: FnOnce(&mut Job)>(inner: &Arc<Inner>, id: u64, f: F) {
    let mut jobs = lock_jobs(inner);
    if let Some(job) = jobs.iter_mut().find(|j| j.id == id) {
        f(job);
    }
}

fn has_video_codec_arg(args: &[String]) -> bool {
    args.iter().any(|a| a == "-c:v" || a == "-vcodec" || a == "-codec:v")
}

fn build_ffmpeg_args(
    req: &ExportRequest,
    opts: Option<&crate::hwaccel::EncodeOptions>,
    inject: bool,
    encoder: Option<&str>,
    is_hw: bool,
    encoder_extras: &[String],
    decode_api: Option<&str>,
) -> Vec<String> {
    let mut args: Vec<String> = vec![
        "-hide_banner".into(),
        "-loglevel".into(),
        "error".into(),
        "-y".into(),
        "-nostdin".into(),
        "-progress".into(),
        "pipe:1".into(),
        "-nostats".into(),
    ];
    if let Some(o) = opts {
        args.extend(o.global_args());
    }
    if let Some(api) = decode_api {
        args.push("-hwaccel".into());
        args.push(api.to_string());
    }
    args.push("-i".into());
    args.push(req.input.clone());
    args.extend(req.args.iter().cloned());
    if inject {
        if let Some(enc) = encoder {
            args.extend(["-c:v".into(), enc.to_string()]);
            args.extend(encoder_extras.iter().cloned());
            if !is_hw && (enc == "libx264" || enc == "libx265") {
                args.extend(["-preset".into(), "veryfast".into(), "-pix_fmt".into(), "yuv420p".into()]);
            }
            if let Some(o) = opts {
                if let Some(bitrate) = &o.bitrate {
                    args.extend([
                        "-b:v".into(), bitrate.clone(),
                        "-maxrate".into(), bitrate.clone(),
                        "-bufsize".into(), bitrate.clone(),
                    ]);
                }
            }
            let has_audio = req
                .args
                .iter()
                .any(|a| a == "-c:a" || a == "-acodec" || a == "-codec:a" || a == "-an");
            if !has_audio {
                args.extend(["-c:a".into(), "aac".into(), "-b:a".into(), "128k".into()]);
            }
        }
    }
    if let Some(o) = opts {
        args.extend(["-threads".into(), o.threads.max(1).to_string()]);
    }
    args.push(req.output.clone());
    args
}

enum AttemptOutcome {
    Success,
    Cancelled,
    Failed(String),
}

fn run_attempt(
    inner: &Arc<Inner>,
    id: u64,
    args: &[String],
    cancel: &Arc<AtomicBool>,
    child_slot: &Arc<Mutex<Option<Child>>>,
    duration_ms: Option<f64>,
    low_priority: bool,
) -> AttemptOutcome {
    let mut cmd = Command::new(crate::ffmpeg::ffmpeg_bin());
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    crate::hwaccel::apply_low_priority(&mut cmd, low_priority);
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => return AttemptOutcome::Failed(format!("ffmpeg not runnable: {e}")),
    };
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    if let Ok(mut slot) = child_slot.lock() {
        *slot = Some(child);
    }
    let inner_out = Arc::clone(inner);
    let stdout_thread = std::thread::spawn(move || {
        if let Some(out) = stdout {
            let reader = BufReader::new(out);
            for line in reader.lines().map_while(Result::ok) {
                let line = line.trim();
                let value = line
                    .strip_prefix("out_time_us=")
                    .or_else(|| line.strip_prefix("out_time_ms="));
                if let (Some(raw), Some(dur)) = (value, duration_ms) {
                    if dur > 0.0 {
                        if let Ok(us) = raw.trim().parse::<f64>() {
                            if us.is_finite() && us >= 0.0 {
                                let p = (us / 1000.0 / dur).clamp(0.0, 0.999);
                                update_job(&inner_out, id, |job| job.progress = Some(p));
                            }
                        }
                    }
                }
            }
        }
    });
    let mut err_pipe = stderr;
    let stderr_thread = std::thread::spawn(move || {
        let mut s = String::new();
        if let Some(pipe) = err_pipe.as_mut() {
            let _ = pipe.read_to_string(&mut s);
        }
        s
    });

    let mut exit_status = None;
    let mut cancelled = false;
    loop {
        if cancel.load(Ordering::SeqCst) {
            cancelled = true;
            break;
        }
        if let Ok(mut slot) = child_slot.lock() {
            if let Some(ch) = slot.as_mut() {
                match ch.try_wait() {
                    Ok(Some(st)) => {
                        exit_status = Some(st);
                        *slot = None;
                    }
                    Ok(None) => {}
                    Err(e) => {
                        *slot = None;
                        drop(slot);
                        let _ = stdout_thread.join();
                        let stderr = stderr_thread.join().unwrap_or_default();
                        return AttemptOutcome::Failed(format!("wait ffmpeg: {e}: {}", stderr.trim()));
                    }
                }
            }
        }
        if exit_status.is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    if cancelled || cancel.load(Ordering::SeqCst) {
        if let Ok(mut slot) = child_slot.lock() {
            if let Some(mut ch) = slot.take() {
                let _ = ch.kill();
                let _ = ch.wait();
            }
        }
        let _ = stdout_thread.join();
        let _ = stderr_thread.join();
        let _ = std::fs::remove_file(&current_output(args));
        return AttemptOutcome::Cancelled;
    }
    let _ = stdout_thread.join();
    let stderr = stderr_thread.join().unwrap_or_default();
    match exit_status {
        Some(st) if st.success() => AttemptOutcome::Success,
        Some(_) => {
            let _ = std::fs::remove_file(current_output(args));
            AttemptOutcome::Failed(format!("ffmpeg failed: {}", stderr.trim()))
        }
        None => {
            let _ = std::fs::remove_file(current_output(args));
            AttemptOutcome::Failed(format!("ffmpeg terminated unexpectedly: {}", stderr.trim()))
        }
    }
}

fn current_output(args: &[String]) -> String {
    args.last().cloned().unwrap_or_default()
}

fn run_job(
    inner: Arc<Inner>,
    id: u64,
    req: ExportRequest,
    cancel: Arc<AtomicBool>,
    child_slot: Arc<Mutex<Option<Child>>>,
) {
    // Probe input duration for progress reporting (optional).
    let duration_ms: Option<f64> = crate::ffmpeg::probe_json(&req.input)
        .ok()
        .and_then(|p| p["format"]["duration"].as_str().and_then(|s| s.parse::<f64>().ok()))
        .filter(|v| v.is_finite() && *v > 0.0)
        .map(|secs| secs * 1000.0);

    let output = req.output.clone();
    let finish_cancelled = |inner: &Arc<Inner>| {
        let _ = std::fs::remove_file(&output);
        update_job(inner, id, |job| {
            job.status = "cancelled".into();
            job.error = "cancelled by user".into();
            job.cancel_requested = true;
            job.progress = None;
            job.finished_at = Some(now_ms());
            job.size = None;
            if let Ok(mut slot) = job.child.lock() {
                *slot = None;
            }
        });
    };
    let finish_error = |inner: &Arc<Inner>, msg: String| {
        let _ = std::fs::remove_file(&output);
        update_job(inner, id, |job| {
            job.status = "error".into();
            job.error = msg;
            job.finished_at = Some(now_ms());
            job.progress = None;
            if let Ok(mut slot) = job.child.lock() {
                *slot = None;
            }
        });
    };

    if cancel.load(Ordering::SeqCst) {
        finish_cancelled(&inner);
        return;
    }

    // Build candidate encoder list.
    enum Encoding {
        Legacy,
        Injected { encoder: String, hardware: bool, vendor: String, inject: bool, opts: crate::hwaccel::EncodeOptions },
    }
    let mut encodings: Vec<Encoding> = Vec::new();
    let mut low_priority = false;
    if let Some(opts_in) = req.encode_opts.clone() {
        let mut eff = opts_in;
        if let Some(ex) = &req.explicit_encoder {
            if !ex.trim().is_empty() {
                eff.encoder = Some(ex.trim().to_string());
            }
        }
        low_priority = eff.low_priority;
        let codec = crate::hwaccel::requested_codec(&eff).unwrap_or_else(|| "h264".to_string());
        let resolved = match crate::hwaccel::resolve_encoder(&codec, &eff) {
            Ok(r) => r,
            Err(e) => {
                finish_error(&inner, e);
                return;
            }
        };
        let inject = !has_video_codec_arg(&req.args);
        let (encoder, hardware, vendor) = resolved;
        if inject && hardware && !eff.force_gpu {
            let cpu = crate::hwaccel::cpu_encoder(&codec).to_string();
            encodings.push(Encoding::Injected { encoder: cpu, hardware: false, vendor: "cpu".into(), inject, opts: eff.clone() });
            encodings.insert(0, Encoding::Injected { encoder, hardware: true, vendor, inject, opts: eff });
        } else {
            encodings.push(Encoding::Injected { encoder, hardware, vendor, inject, opts: eff });
        }
    } else {
        encodings.push(Encoding::Legacy);
    }
    let requested_decode = req
        .hw_decode
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("none"));
    let mut decode_candidates: Vec<Option<String>> = Vec::new();
    if let Some(api) = requested_decode {
        decode_candidates.push(Some(api.to_string()));
        decode_candidates.push(None);
    } else {
        decode_candidates.push(None);
    }

    let mut attempts: u32 = 0;
    let mut last_err: Option<String> = None;
    for dec in &decode_candidates {
        for encoding in &encodings {
            if cancel.load(Ordering::SeqCst) {
                finish_cancelled(&inner);
                return;
            }
            attempts += 1;
            update_job(&inner, id, |job| {
                job.attempts = attempts;
                job.hw_decode_used = dec.clone();
                job.hw_decode_fallback = false;
                job.progress = None;
            });
            let mut permit: Option<crate::hwaccel::JobPermit> = None;
            let (args, encoder_name, is_hw, vendor) = match encoding {
                Encoding::Legacy => (
                    build_ffmpeg_args(&req, None, false, None, false, &[], dec.as_deref()),
                    None,
                    false,
                    "custom".to_string(),
                ),
                Encoding::Injected { encoder, hardware, vendor, inject, opts } => {
                    let extras = match opts.encoder_args(encoder) {
                        Ok(v) => v,
                        Err(e) => {
                            finish_error(&inner, e);
                            return;
                        }
                    };
                    permit = match crate::hwaccel::acquire_job(encoder, opts.threads, None) {
                        Ok(s) => Some(s),
                        Err(e) => {
                            finish_error(&inner, e);
                            return;
                        }
                    };
                    let args = build_ffmpeg_args(&req, Some(opts), *inject, Some(encoder), *hardware, &extras, dec.as_deref());
                    (args, Some(encoder.clone()), *hardware, vendor.clone())
                }
            };
            update_job(&inner, id, |job| {
                job.encoder = encoder_name.clone();
                job.hardware = encoder_name.as_ref().map(|_| is_hw);
                if !is_hw && encoder_name.is_some() {
                    job.hardware = Some(false);
                }
                let _ = &vendor;
            });
            let outcome = run_attempt(&inner, id, &args, &cancel, &child_slot, duration_ms, low_priority);
            drop(permit);
            match outcome {
                AttemptOutcome::Success => {
                    let size = std::fs::metadata(&req.output).ok().map(|m| m.len());
                    update_job(&inner, id, |job| {
                        job.status = "ok".into();
                        job.error.clear();
                        job.progress = Some(1.0);
                        job.size = size;
                        job.finished_at = Some(now_ms());
                        job.hw_decode_used = dec.clone();
                        job.hw_decode_fallback = requested_decode.is_some() && dec.is_none();
                    });
                    return;
                }
                AttemptOutcome::Cancelled => {
                    finish_cancelled(&inner);
                    return;
                }
                AttemptOutcome::Failed(msg) => {
                    let _ = std::fs::remove_file(&req.output);
                    last_err = Some(msg);
                    // Continue to the next candidate (CPU encoder fallback and/or CPU decode).
                }
            }
        }
    }
    finish_error(&inner, last_err.unwrap_or_else(|| "ffmpeg failed".into()));
}
