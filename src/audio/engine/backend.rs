//! Audio output backend trait, Rodio WASAPI Shared backend, and CPAL output device enumeration.

use super::BeatsAudioSource;
use cpal::traits::{DeviceTrait, HostTrait};
use rodio::{OutputStream, OutputStreamHandle, Sink};

/// Audio output backend trait implemented by RodioWasapiSharedBackend and WasapiExclusiveBackend.
pub trait AudioBackend {
    fn open_stream(
        &mut self,
        device_name: Option<&str>,
        sample_rate: u32,
        source: BeatsAudioSource,
    ) -> Result<(), String>;
    fn stop_stream(&mut self);
}

pub struct RodioWasapiSharedBackend {
    _stream: Option<OutputStream>,
    _handle: Option<OutputStreamHandle>,
    sink: Option<Sink>,
}

impl RodioWasapiSharedBackend {
    pub fn new() -> Self {
        Self {
            _stream: None,
            _handle: None,
            sink: None,
        }
    }
}

impl AudioBackend for RodioWasapiSharedBackend {
    fn open_stream(
        &mut self,
        device_name: Option<&str>,
        _sample_rate: u32,
        source: BeatsAudioSource,
    ) -> Result<(), String> {
        self.stop_stream();
        let host = cpal::default_host();
        let (stream, handle) = if let Some(name) = device_name {
            let dev = host
                .output_devices()
                .ok()
                .and_then(|mut devs| devs.find(|d| d.name().ok().as_deref() == Some(name)))
                .ok_or_else(|| format!("audio output device '{name}' is not available"))?;
            OutputStream::try_from_device(&dev)
                .map_err(|e| format!("failed to open device '{name}': {e}"))?
        } else {
            OutputStream::try_default()
                .map_err(|e| format!("failed to open default audio output: {e}"))?
        };
        let sink = Sink::try_new(&handle).map_err(|e| format!("failed to create sink: {e}"))?;
        sink.append(source);
        sink.play();
        self._stream = Some(stream);
        self._handle = Some(handle);
        self.sink = Some(sink);
        Ok(())
    }

    fn stop_stream(&mut self) {
        if let Some(s) = self.sink.take() {
            s.stop();
        }
        self._handle = None;
        self._stream = None;
    }
}

pub fn list_output_devices() -> Vec<String> {
    let host = cpal::default_host();
    let mut names = Vec::new();
    if let Ok(devs) = host.output_devices() {
        for d in devs {
            if let Ok(n) = d.name() {
                if !names.contains(&n) {
                    names.push(n);
                }
            }
        }
    }
    names
}
