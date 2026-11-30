//! Audio output devices.
//!
//! macOS: Core Audio through `cpal` (default output device, its default
//! configuration; f32 output, or a conversion to the device's integer format).
//! The data callback only locks the mixer with `try_lock` (it is the sole user
//! while a stream exists, so the lock is never contended; a poisoned or busy
//! lock yields silence) and catches panics so audio can never take the game
//! down. A stream on the default device follows the system default by itself
//! (cpal reports that as `DeviceChanged`, which needs nothing from us); fatal
//! stream errors (device gone, stream invalidated) set a flag and the game
//! thread drops the stream and reopens the current default device, or stays
//! silent until one opens.
//!
//! Every other platform (and `SOVEREIGN_NO_AUDIO=1`) gets no device: the game
//! runs with the null backend and never builds the sound bank.

use super::mixer::Mixer;
use std::sync::{Arc, Mutex};

pub type SharedMixer = Arc<Mutex<Box<Mixer>>>;

/// Fill `out` from the mixer; silence if it is unavailable or panicked.
/// After a panic the mixer's state is suspect, so `dead` keeps it silent for
/// the rest of the stream instead of panicking (and printing) every callback.
#[allow(dead_code)]
fn fill(mixer: &SharedMixer, out: &mut [f32], channels: usize, dead: &mut bool) {
    if *dead {
        out.fill(0.0);
        return;
    }
    let ok = match mixer.try_lock() {
        Ok(mut m) => {
            let r = flush_denormals(|| std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| m.render(out, channels))).is_ok());
            *dead = !r;
            r
        }
        Err(_) => false,
    };
    if !ok {
        out.fill(0.0);
    }
}

/// Run `f` with denormal numbers flushed to zero (FPCR.FZ on AArch64), so
/// decaying filter, envelope and reverb states never hit slow subnormal
/// arithmetic; the thread's previous mode is restored afterwards. Elsewhere the
/// DSP code's own anti-denormal measures apply and `f` runs unchanged.
#[allow(dead_code)]
#[inline]
fn flush_denormals<R>(f: impl FnOnce() -> R) -> R {
    #[cfg(target_arch = "aarch64")]
    {
        let old: u64;
        // SAFETY: reading and writing FPCR only changes this thread's floating-point
        // mode (bit 24 = flush-to-zero); it is restored before returning.
        unsafe {
            std::arch::asm!("mrs {}, fpcr", out(reg) old, options(nomem, nostack, preserves_flags));
            std::arch::asm!("msr fpcr, {}", in(reg) old | (1 << 24), options(nomem, nostack, preserves_flags));
        }
        let r = f();
        unsafe {
            std::arch::asm!("msr fpcr, {}", in(reg) old, options(nomem, nostack, preserves_flags));
        }
        r
    }
    #[cfg(not(target_arch = "aarch64"))]
    {
        f()
    }
}

#[cfg(target_os = "macos")]
mod imp {
    use super::{fill, SharedMixer};
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;

    /// Largest device buffer converted in one go for integer formats (frames × channels).
    const SCRATCH: usize = 16384;

    pub struct Device {
        stream: Option<cpal::Stream>,
        failed: Arc<AtomicBool>,
        rate: u32,
        name: String,
    }

    impl Device {
        pub fn rate(&self) -> u32 {
            self.rate
        }
        pub fn name(&self) -> &str {
            &self.name
        }
        /// The stream reported a fatal error (e.g. no output device left).
        pub fn failed(&self) -> bool {
            self.failed.load(Ordering::Relaxed)
        }
        pub fn pause(&mut self) {
            if let Some(s) = &self.stream {
                let _ = s.pause();
            }
        }
    }

    impl Drop for Device {
        fn drop(&mut self) {
            if let Some(s) = self.stream.take() {
                let _ = s.pause();
                drop(s);
            }
        }
    }

    fn build<T, F>(dev: &cpal::Device, cfg: cpal::StreamConfig, mixer: SharedMixer, failed: Arc<AtomicBool>, convert: F) -> Result<cpal::Stream, cpal::Error>
    where
        T: cpal::SizedSample + Send + 'static,
        F: Fn(f32) -> T + Send + 'static,
    {
        let channels = cfg.channels as usize;
        let mut scratch = vec![0.0f32; SCRATCH];
        let mut dead = false;
        let err_flag = failed.clone();
        dev.build_output_stream::<T, _, _>(
            cfg,
            move |out: &mut [T], _info: &cpal::OutputCallbackInfo| {
                let mut done = 0;
                while done < out.len() {
                    let n = ((out.len() - done).min(SCRATCH) / channels.max(1)) * channels.max(1);
                    if n == 0 {
                        break;
                    }
                    fill(&mixer, &mut scratch[..n], channels, &mut dead);
                    for (o, s) in out[done..done + n].iter_mut().zip(&scratch[..n]) {
                        *o = convert(*s);
                    }
                    done += n;
                }
                for o in out[done..].iter_mut() {
                    *o = convert(0.0);
                }
            },
            move |e: cpal::Error| {
                // reroutes and buffer under-runs are informational; the rest needs a new stream
                if !matches!(e.kind(), cpal::ErrorKind::DeviceChanged | cpal::ErrorKind::Xrun | cpal::ErrorKind::RealtimeDenied) {
                    err_flag.store(true, Ordering::Relaxed);
                }
            },
            None,
        )
    }

    /// Open the default output device and start streaming from `mixer`.
    pub fn open(mixer: &SharedMixer) -> Result<Device, String> {
        let host = cpal::default_host();
        let dev = host.default_output_device().ok_or_else(|| "no default output device".to_string())?;
        let sup = dev.default_output_config().map_err(|e| format!("default output config: {e}"))?;
        let cfg = sup.config();
        let rate = cfg.sample_rate;
        let name = dev.description().map(|d| d.to_string()).unwrap_or_else(|_| "output".into());
        // no stream exists yet, so this lock is free; sounds requested before a
        // failed stream died are stale by now (settings and objects still apply)
        if let Ok(mut m) = mixer.lock() {
            m.set_rate(rate);
            m.drain_stale();
        }
        let failed = Arc::new(AtomicBool::new(false));
        let m = mixer.clone();
        let f = failed.clone();
        use cpal::SampleFormat as S;
        let stream = match sup.sample_format() {
            S::F32 => build::<f32, _>(&dev, cfg, m, f, |x| x),
            S::F64 => build::<f64, _>(&dev, cfg, m, f, |x| x as f64),
            S::I16 => build::<i16, _>(&dev, cfg, m, f, |x| (x.clamp(-1.0, 1.0) * i16::MAX as f32) as i16),
            S::I32 => build::<i32, _>(&dev, cfg, m, f, |x| (x.clamp(-1.0, 1.0) as f64 * i32::MAX as f64) as i32),
            S::U16 => build::<u16, _>(&dev, cfg, m, f, |x| ((x.clamp(-1.0, 1.0) * 0.5 + 0.5) * u16::MAX as f32) as u16),
            other => return Err(format!("unsupported sample format {other:?}")),
        }
        .map_err(|e| format!("build stream: {e}"))?;
        stream.play().map_err(|e| format!("start stream: {e}"))?;
        Ok(Device { stream: Some(stream), failed, rate, name })
    }
}

#[cfg(not(target_os = "macos"))]
mod imp {
    use super::SharedMixer;

    /// No output device on this platform (the null backend).
    pub struct Device {
        _never: std::convert::Infallible,
    }

    impl Device {
        pub fn rate(&self) -> u32 {
            match self._never {}
        }
        pub fn name(&self) -> &str {
            match self._never {}
        }
        pub fn failed(&self) -> bool {
            match self._never {}
        }
        pub fn pause(&mut self) {
            match self._never {}
        }
    }

    pub fn open(_mixer: &SharedMixer) -> Result<Device, String> {
        Err("audio output is only implemented for macOS; using the null backend".into())
    }
}

pub use imp::{open, Device};

/// Audio disabled by the environment (`SOVEREIGN_NO_AUDIO=1`).
pub fn disabled_by_env() -> bool {
    std::env::var_os("SOVEREIGN_NO_AUDIO").is_some_and(|v| !v.is_empty() && v != "0")
}
