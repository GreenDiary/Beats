//! Native Windows WASAPI Exclusive Mode backend for bit-perfect DAC output.
//! Bypasses the Windows Audio Mixer and negotiates the track's exact sample rate directly
//! with the hardware endpoint (32-bit float -> 24-bit in 32-bit -> 32-bit int -> 24-bit packed -> 16-bit int).
use crate::audio::engine::{AudioBackend, BeatsAudioSource};
use std::sync::atomic::AtomicBool;
#[cfg(windows)]
use std::sync::atomic::Ordering;
use std::sync::Arc;

#[cfg(windows)]
use std::sync::mpsc;
#[cfg(windows)]
use std::thread::{self, JoinHandle};
#[cfg(windows)]
use std::time::{Duration, Instant};

pub struct WasapiExclusiveBackend {
    #[cfg(windows)]
    device_lost: Arc<AtomicBool>,
    #[cfg(windows)]
    stop_flag: Option<Arc<AtomicBool>>,
    #[cfg(windows)]
    worker: Option<JoinHandle<()>>,
}

impl WasapiExclusiveBackend {
    pub fn new(device_lost: Arc<AtomicBool>) -> Self {
        #[cfg(not(windows))]
        let _ = device_lost;
        Self {
            #[cfg(windows)]
            device_lost,
            #[cfg(windows)]
            stop_flag: None,
            #[cfg(windows)]
            worker: None,
        }
    }
}

#[cfg(windows)]
fn is_virtual_audio_endpoint(friendly_name: &str) -> bool {
    let lower = friendly_name.to_ascii_lowercase();
    lower.contains("fxsound")
        || lower.contains("fxstudio")
        || lower.contains("voicemeeter")
        || lower.contains("vb-audio")
        || lower.contains("cable input")
        || lower.contains("steelseries sonar")
        || lower.contains("virtual")
}

#[cfg(windows)]
#[derive(Clone, Copy)]
enum SampleEncoding {
    F32,
    I24In32,
    I32,
    I24Packed,
    I16,
}

#[cfg(windows)]
fn read_system_gain(
    endpoint_vol: &Option<windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume>,
) -> f32 {
    let Some(ref ev) = endpoint_vol else {
        return 1.0;
    };
    unsafe {
        if ev.GetMute().map(|b| b.as_bool()).unwrap_or(false) {
            return 0.0;
        }
        if let Ok(scalar) = ev.GetMasterVolumeLevelScalar() {
            if scalar <= 0.0001 {
                return 0.0;
            }
            if scalar >= 0.9999 {
                return 1.0;
            }
        }
        match ev.GetMasterVolumeLevel() {
            Ok(db) => {
                if db >= -0.01 {
                    1.0
                } else {
                    10.0_f32.powf(db / 20.0).clamp(0.0, 1.0)
                }
            }
            Err(_) => 1.0,
        }
    }
}

#[cfg(windows)]
fn encode_stereo_frames(
    source: &mut BeatsAudioSource,
    frames: usize,
    enc: SampleEncoding,
    sys_gain: f32,
    out: &mut Vec<u8>,
) {
    let bpf = match enc {
        SampleEncoding::F32 | SampleEncoding::I24In32 | SampleEncoding::I32 => 8,
        SampleEncoding::I24Packed => 6,
        SampleEncoding::I16 => 4,
    };
    let unity = (sys_gain - 1.0).abs() < 1e-6;
    out.clear();
    out.reserve(frames * bpf);
    for _ in 0..frames {
        let mut l = source.next().unwrap_or(0.0);
        let mut r = source.next().unwrap_or(0.0);
        if !unity {
            l *= sys_gain;
            r *= sys_gain;
        }
        for s in [l, r] {
            match enc {
                SampleEncoding::F32 => {
                    let safe = if s.is_finite() { s } else { 0.0 };
                    out.extend_from_slice(&safe.to_le_bytes());
                }
                SampleEncoding::I24In32 => {
                    // 24-bit signed PCM left-justified (MSB-aligned) in 32-bit container
                    let v = ((s.clamp(-1.0, 1.0) * 8_388_607.0).round() as i32) << 8;
                    out.extend_from_slice(&v.to_le_bytes());
                }
                SampleEncoding::I32 => {
                    let v = (s.clamp(-1.0, 1.0) * 2_147_483_647.0).round() as i32;
                    out.extend_from_slice(&v.to_le_bytes());
                }
                SampleEncoding::I24Packed => {
                    let v = (s.clamp(-1.0, 1.0) * 8_388_607.0).round() as i32;
                    out.push((v & 0xFF) as u8);
                    out.push(((v >> 8) & 0xFF) as u8);
                    out.push(((v >> 16) & 0xFF) as u8);
                }
                SampleEncoding::I16 => {
                    let v = (s.clamp(-1.0, 1.0) * 32_767.0).round() as i16;
                    out.extend_from_slice(&v.to_le_bytes());
                }
            }
        }
    }
}

#[cfg(windows)]
impl AudioBackend for WasapiExclusiveBackend {
    fn open_stream(
        &mut self,
        device_name: Option<&str>,
        sample_rate: u32,
        mut source: BeatsAudioSource,
    ) -> Result<(), String> {
        self.stop_stream();
        self.device_lost.store(false, Ordering::Relaxed);

        let dev_name = device_name.map(|s| s.to_string());
        let stop = Arc::new(AtomicBool::new(false));
        let stop_c = Arc::clone(&stop);
        let lost_c = Arc::clone(&self.device_lost);
        let (init_tx, init_rx) = mpsc::channel::<Result<(), String>>();

        let handle = thread::Builder::new()
            .name("beats-wasapi-excl".into())
            .spawn(move || {
                use wasapi::{DeviceEnumerator, Direction, SampleType, StreamMode, WaveFormat};
                use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
                use windows::Win32::Media::Audio::IAudioRenderClient;
                use windows::Win32::System::Com::CLSCTX_ALL;

                crate::platform::windows::elevate_audio_thread_priority(true);
                let _ = wasapi::initialize_mta();

                let setup = || -> Result<
                    (
                        wasapi::AudioClient,
                        IAudioRenderClient,
                        Option<IAudioEndpointVolume>,
                        Option<wasapi::Handle>,
                        u32,
                        SampleEncoding,
                    ),
                    String,
                > {
                    let enumerator = DeviceEnumerator::new()
                        .map_err(|e| format!("WASAPI enumerator failed: {e}"))?;

                    let device = if let Some(ref name) = dev_name {
                        enumerator
                            .get_device_collection(Direction::Render)
                            .ok()
                            .and_then(|col| col.get_device_with_name(name).ok())
                            .or_else(|| enumerator.get_default_device(Direction::Render).ok())
                            .ok_or_else(|| "No WASAPI render device available".to_string())?
                    } else {
                        enumerator
                            .get_default_device(Direction::Render)
                            .map_err(|e| format!("Default WASAPI device failed: {e}"))?
                    };

                    // Virtual audio enhancers (FxSound, FxStudio, VoiceMeeter, etc.) only mix
                    // in Shared Mode and can silently stall if opened in Exclusive Mode.
                    if let Ok(friendly) = device.get_friendlyname() {
                        if is_virtual_audio_endpoint(&friendly) {
                            return Err(format!(
                                "Virtual audio device '{friendly}' requires Shared Mode"
                            ));
                        }
                    }

                    let mut audio_client = device
                        .get_iaudioclient()
                        .map_err(|e| format!("get_iaudioclient failed: {e}"))?;

                    let candidates = [
                        (32usize, 32usize, SampleType::Float, SampleEncoding::F32),
                        (32, 24, SampleType::Int, SampleEncoding::I24In32),
                        (32, 32, SampleType::Int, SampleEncoding::I32),
                        (24, 24, SampleType::Int, SampleEncoding::I24Packed),
                        (16, 16, SampleType::Int, SampleEncoding::I16),
                    ];

                    let mut negotiated: Option<(WaveFormat, SampleEncoding)> = None;
                    for (store_bits, valid_bits, stype, enc) in candidates {
                        let desired = WaveFormat::new(
                            store_bits,
                            valid_bits,
                            stype,
                            sample_rate as usize,
                            2,
                            None,
                        );
                        if let Ok(accepted) =
                            audio_client.is_supported_exclusive_with_quirks(&desired)
                        {
                            negotiated = Some((accepted, enc));
                            break;
                        }
                    }

                    let (accepted_fmt, encoding) = negotiated.ok_or_else(|| {
                        format!(
                            "Device does not support WASAPI Exclusive Mode at {} Hz",
                            sample_rate
                        )
                    })?;

                    let (def_period, min_period) = audio_client
                        .get_device_period()
                        .map_err(|e| format!("get_device_period failed: {e}"))?;
                    let base_period = def_period.max(min_period).max(100_000);

                    // 1. Try EventsExclusive with driver's default period
                    let mut event_driven = true;
                    let init1 = audio_client.initialize_client(
                        &accepted_fmt,
                        Direction::Render,
                        StreamMode::EventsExclusive {
                            period_hns: def_period.max(min_period),
                        },
                        None,
                    );

                    if init1.is_err() {
                        // 2. Recover from Intel HDA / Realtek AUDCLNT_E_BUFFER_SIZE_NOT_ALIGNED
                        let aligned_hns = audio_client
                            .get_buffer_size()
                            .ok()
                            .filter(|&f| f > 0)
                            .map(|f| ((f as f64) * 10_000_000.0 / (sample_rate as f64)).round() as i64)
                            .unwrap_or(base_period);

                        audio_client = device
                            .get_iaudioclient()
                            .map_err(|e| format!("get_iaudioclient retry failed: {e}"))?;

                        let init2 = audio_client.initialize_client(
                            &accepted_fmt,
                            Direction::Render,
                            StreamMode::EventsExclusive {
                                period_hns: aligned_hns,
                            },
                            None,
                        );

                        if init2.is_err() {
                            // 3. Fallback to PollingExclusive on a fresh IAudioClient
                            event_driven = false;
                            audio_client = device
                                .get_iaudioclient()
                                .map_err(|e| format!("get_iaudioclient poll retry failed: {e}"))?;
                            audio_client
                                .initialize_client(
                                    &accepted_fmt,
                                    Direction::Render,
                                    StreamMode::PollingExclusive {
                                        buffer_duration_hns: base_period * 2,
                                        period_hns: base_period,
                                    },
                                    None,
                                )
                                .map_err(|e| {
                                    format!("WASAPI Exclusive init failed at {sample_rate} Hz: {e}")
                                })?;
                        }
                    }

                    let h_event = if event_driven {
                        Some(
                            audio_client
                                .set_get_eventhandle()
                                .map_err(|e| format!("set_get_eventhandle failed: {e}"))?,
                        )
                    } else {
                        None
                    };

                    let buffer_frames = audio_client
                        .get_buffer_size()
                        .map_err(|e| format!("get_buffer_size failed: {e}"))?;

                    let render_client: IAudioRenderClient = unsafe {
                        audio_client
                            .as_iaudioclient()
                            .GetService()
                            .map_err(|e| format!("IAudioRenderClient GetService failed: {e}"))?
                    };

                    // Activate Windows endpoint volume so Exclusive Mode respects Windows
                    // System Volume/Mute as the 100% ceiling (bit-perfect when Windows is 100%).
                    let endpoint_vol: Option<IAudioEndpointVolume> =
                        unsafe { device.as_immdevice().Activate(CLSCTX_ALL, None).ok() };

                    Ok((
                        audio_client,
                        render_client,
                        endpoint_vol,
                        h_event,
                        buffer_frames,
                        encoding,
                    ))
                };

                let (audio_client, render_client, endpoint_vol, h_event, buffer_frames, encoding) =
                    match setup() {
                        Ok(v) => v,
                        Err(e) => {
                            let _ = init_tx.send(Err(e));
                            return;
                        }
                    };

                let mut byte_buf: Vec<u8> = Vec::with_capacity(buffer_frames as usize * 8);
                let mut sys_gain = read_system_gain(&endpoint_vol);
                let mut last_vol_poll = Instant::now();

                if buffer_frames > 0 {
                    encode_stereo_frames(
                        &mut source,
                        buffer_frames as usize,
                        encoding,
                        sys_gain,
                        &mut byte_buf,
                    );
                    unsafe {
                        if let Ok(ptr) = render_client.GetBuffer(buffer_frames) {
                            std::ptr::copy_nonoverlapping(byte_buf.as_ptr(), ptr, byte_buf.len());
                            let _ = render_client.ReleaseBuffer(buffer_frames, 0);
                        }
                    }
                }

                if let Err(e) = audio_client.start_stream() {
                    let _ = init_tx.send(Err(format!("WASAPI Exclusive start_stream failed: {e}")));
                    return;
                }

                let _ = init_tx.send(Ok(()));

                let mut consecutive_timeouts: u32 = 0;

                while !stop_c.load(Ordering::Relaxed) {
                    let frames_to_write = if let Some(ref ev) = h_event {
                        if ev.wait_for_event(250).is_err() {
                            consecutive_timeouts += 1;
                            if consecutive_timeouts >= 3 {
                                lost_c.store(true, Ordering::Relaxed);
                                break;
                            }
                            continue;
                        }
                        consecutive_timeouts = 0;
                        if stop_c.load(Ordering::Relaxed) {
                            break;
                        }
                        buffer_frames
                    } else {
                        thread::sleep(Duration::from_millis(4));
                        if stop_c.load(Ordering::Relaxed) {
                            break;
                        }
                        match audio_client.get_available_space_in_frames() {
                            Ok(n) => n.min(buffer_frames),
                            Err(_) => {
                                lost_c.store(true, Ordering::Relaxed);
                                break;
                            }
                        }
                    };

                    if frames_to_write == 0 {
                        continue;
                    }
                    if last_vol_poll.elapsed() >= Duration::from_millis(120) {
                        sys_gain = read_system_gain(&endpoint_vol);
                        last_vol_poll = Instant::now();
                    }
                    encode_stereo_frames(
                        &mut source,
                        frames_to_write as usize,
                        encoding,
                        sys_gain,
                        &mut byte_buf,
                    );
                    unsafe {
                        match render_client.GetBuffer(frames_to_write) {
                            Ok(ptr) => {
                                std::ptr::copy_nonoverlapping(
                                    byte_buf.as_ptr(),
                                    ptr,
                                    byte_buf.len(),
                                );
                                if render_client.ReleaseBuffer(frames_to_write, 0).is_err() {
                                    lost_c.store(true, Ordering::Relaxed);
                                    break;
                                }
                            }
                            Err(_) => {
                                lost_c.store(true, Ordering::Relaxed);
                                break;
                            }
                        }
                    }
                }

                let _ = audio_client.stop_stream();
            })
            .map_err(|e| format!("failed to spawn WASAPI exclusive thread: {e}"))?;

        match init_rx.recv() {
            Ok(Ok(())) => {
                self.stop_flag = Some(stop);
                self.worker = Some(handle);
                Ok(())
            }
            Ok(Err(e)) => {
                stop.store(true, Ordering::Relaxed);
                let _ = handle.join();
                Err(e)
            }
            Err(_) => {
                stop.store(true, Ordering::Relaxed);
                let _ = handle.join();
                Err("WASAPI Exclusive audio thread exited during initialization".into())
            }
        }
    }

    fn stop_stream(&mut self) {
        if let Some(flag) = self.stop_flag.take() {
            flag.store(true, Ordering::Relaxed);
        }
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

#[cfg(not(windows))]
impl AudioBackend for WasapiExclusiveBackend {
    fn open_stream(
        &mut self,
        _device_name: Option<&str>,
        _sample_rate: u32,
        _source: BeatsAudioSource,
    ) -> Result<(), String> {
        Err("WASAPI Exclusive Mode is only supported on Windows".into())
    }

    fn stop_stream(&mut self) {}
}

impl Drop for WasapiExclusiveBackend {
    fn drop(&mut self) {
        self.stop_stream();
    }
}
