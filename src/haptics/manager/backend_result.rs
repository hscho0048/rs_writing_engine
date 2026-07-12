use crate::haptics::types::HapticsError;

pub(super) fn haptics_error_result(error: &HapticsError) -> &'static str {
    match error {
        HapticsError::Unsupported
        | HapticsError::NoNativePointerId
        | HapticsError::NotPen
        | HapticsError::BackendUnavailable => "no_pen_device_or_controller",
        HapticsError::WaveformUnsupported => "unsupported_waveform",
        HapticsError::Platform(_) => "send_failed",
    }
}
