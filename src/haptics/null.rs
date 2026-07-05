use super::types::{
    HapticTool, HapticWaveform, HapticsBackend, HapticsCapabilities, HapticsError, HapticsResult,
    NativePointerId,
};

/// Backend for non-Windows builds and for builds without the `stylus-haptics`
/// feature: reports nothing supported and every operation is a quiet no-op.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopHapticsBackend;

impl HapticsBackend for NoopHapticsBackend {
    fn is_supported(&self, _pointer_id: NativePointerId) -> bool {
        false
    }

    fn detect_capabilities(&mut self, _pointer_id: NativePointerId) -> HapticsCapabilities {
        HapticsCapabilities::unsupported()
    }

    fn start_tool_feedback(
        &mut self,
        _pointer_id: NativePointerId,
        _tool: HapticTool,
    ) -> HapticsResult<HapticWaveform> {
        // Truthful: nothing was sent, so no waveform can be reported as sent.
        Err(HapticsError::Unsupported)
    }

    fn stop_feedback(&mut self, _pointer_id: NativePointerId) -> HapticsResult<()> {
        Ok(())
    }

    fn stop_all(&mut self) {}

    fn pulse_click(&mut self, _pointer_id: NativePointerId) -> HapticsResult<()> {
        Ok(())
    }

    fn pulse_success(&mut self, _pointer_id: NativePointerId) -> HapticsResult<()> {
        Ok(())
    }

    fn pulse_error(&mut self, _pointer_id: NativePointerId) -> HapticsResult<()> {
        Ok(())
    }
}
