    use std::sync::{Arc, Mutex};

    use super::super::null::NoopHapticsBackend;
    use super::super::types::{HapticsError, HapticsResult};
    use super::*;

    #[derive(Default)]
    struct Log {
        detect_calls: usize,
        starts: Vec<(u32, HapticTool)>,
        intensity_starts: Vec<(u32, HapticTool, f32)>,
        stops: Vec<u32>,
        stop_alls: usize,
        pulses: Vec<&'static str>,
    }

    struct FakeBackend {
        supported: bool,
        waveforms: Vec<HapticWaveform>,
        supports_intensity: bool,
        fail_start: bool,
        // Simulates a device whose feedback list lacks the continuous
        // waveform: the backend "sends" a one-shot Click instead.
        substitute_click: bool,
        log: Arc<Mutex<Log>>,
    }

    impl FakeBackend {
        fn new(supported: bool, waveforms: Vec<HapticWaveform>) -> (Self, Arc<Mutex<Log>>) {
            let log = Arc::new(Mutex::new(Log::default()));
            (
                Self {
                    supported,
                    waveforms,
                    supports_intensity: false,
                    fail_start: false,
                    substitute_click: false,
                    log: log.clone(),
                },
                log,
            )
        }

        fn caps(&self) -> HapticsCapabilities {
            HapticsCapabilities {
                supported: self.supported,
                supports_intensity: self.supports_intensity,
                supports_play_count: false,
                supports_duration: false,
                supported_waveforms: self.waveforms.clone(),
            }
        }
    }

    impl HapticsBackend for FakeBackend {
        fn is_supported(&self, _pointer_id: NativePointerId) -> bool {
            self.supported
        }

        fn detect_capabilities(&mut self, _pointer_id: NativePointerId) -> HapticsCapabilities {
            self.log.lock().unwrap().detect_calls += 1;
            self.caps()
        }

        fn start_tool_feedback(
            &mut self,
            pointer_id: NativePointerId,
            tool: HapticTool,
        ) -> HapticsResult<HapticWaveform> {
            if self.fail_start {
                return Err(HapticsError::BackendUnavailable);
            }
            self.log.lock().unwrap().starts.push((pointer_id.0, tool));
            if self.substitute_click {
                return Ok(HapticWaveform::Click);
            }
            let caps = self.caps();
            waveform_for_tool(tool, &caps).ok_or(HapticsError::WaveformUnsupported)
        }

        fn start_tool_feedback_with_intensity(
            &mut self,
            pointer_id: NativePointerId,
            tool: HapticTool,
            intensity: f32,
        ) -> HapticsResult<HapticWaveform> {
            if self.fail_start {
                return Err(HapticsError::BackendUnavailable);
            }
            self.log
                .lock()
                .unwrap()
                .intensity_starts
                .push((pointer_id.0, tool, intensity));
            let caps = self.caps();
            waveform_for_tool(tool, &caps).ok_or(HapticsError::WaveformUnsupported)
        }

        fn stop_feedback(&mut self, pointer_id: NativePointerId) -> HapticsResult<()> {
            self.log.lock().unwrap().stops.push(pointer_id.0);
            Ok(())
        }

        fn stop_all(&mut self) {
            self.log.lock().unwrap().stop_alls += 1;
        }

        fn pulse_click(&mut self, _pointer_id: NativePointerId) -> HapticsResult<()> {
            self.log.lock().unwrap().pulses.push("click");
            Ok(())
        }

        fn pulse_success(&mut self, _pointer_id: NativePointerId) -> HapticsResult<()> {
            self.log.lock().unwrap().pulses.push("success");
            Ok(())
        }

        fn pulse_error(&mut self, _pointer_id: NativePointerId) -> HapticsResult<()> {
            self.log.lock().unwrap().pulses.push("error");
            Ok(())
        }
    }

    const PEN: NativePointerId = NativePointerId(7);

    fn ink_backend() -> (FakeBackend, Arc<Mutex<Log>>) {
        FakeBackend::new(
            true,
            vec![
                HapticWaveform::InkContinuous,
                HapticWaveform::EraserContinuous,
                HapticWaveform::Click,
                HapticWaveform::Success,
            ],
        )
    }

    fn begin(tool: HapticTool) -> HapticCue {
        begin_at(tool, None, 0)
    }

    fn begin_at(tool: HapticTool, pressure: Option<f32>, timestamp: u64) -> HapticCue {
        HapticCue::StrokeBegin {
            pointer: Some(PEN),
            tool: Some(tool),
            pressure,
            timestamp,
        }
    }

    fn update(tool: HapticTool, pressure: Option<f32>, timestamp: u64) -> HapticCue {
        HapticCue::StrokeUpdate {
            pointer: Some(PEN),
            tool: Some(tool),
            pressure,
            timestamp,
        }
    }
