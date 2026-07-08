use super::*;

// ── Synchronized audio recording metadata ──────────────────────────────────

fn audio_event(
    event_type: InputEventType,
    x: f32,
    y: f32,
    timestamp: u64,
    time_ms: u64,
) -> InputEvent {
    let mut event = tool_event(event_type, ToolType::Pen, 700, x, y, timestamp);
    event.audio_session_id = Some("recording_test".to_string());
    event.audio_time_ms = Some(time_ms);
    event
}

#[test]
fn stroke_committed_during_recording_carries_audio_metadata() {
    let mut engine = WritingEngine::new("document_001", "Notebook", 1080.0, 1920.0);

    engine.handle_pointer_event(audio_event(
        InputEventType::PointerDown,
        10.0,
        10.0,
        1,
        1500,
    ));
    engine.handle_pointer_event(audio_event(
        InputEventType::PointerMove,
        60.0,
        10.0,
        2,
        1550,
    ));
    let packet =
        engine.handle_pointer_event(audio_event(InputEventType::PointerUp, 120.0, 10.0, 3, 1600));

    let page = engine.document().get_page("page_001").unwrap();
    assert_eq!(page.strokes.len(), 1);
    let stroke = &page.strokes[0];
    assert_eq!(stroke.audio_session_id.as_deref(), Some("recording_test"));
    // Metadata is captured when the stroke starts (pointer down).
    assert_eq!(stroke.audio_time_ms, Some(1500));

    // RenderItem exposes the metadata for the frontend highlight/seek path.
    let item = packet
        .render_items
        .iter()
        .find(|item| !item.is_preview)
        .expect("commit packet has committed render item");
    assert_eq!(item.audio_session_id.as_deref(), Some("recording_test"));
    assert_eq!(item.audio_time_ms, Some(1500));
}

#[test]
fn undo_redo_preserves_audio_metadata() {
    let mut engine = WritingEngine::new("document_001", "Notebook", 1080.0, 1920.0);

    engine.handle_pointer_event(audio_event(
        InputEventType::PointerDown,
        10.0,
        10.0,
        1,
        2000,
    ));
    engine.handle_pointer_event(audio_event(
        InputEventType::PointerMove,
        60.0,
        10.0,
        2,
        2050,
    ));
    engine.handle_pointer_event(audio_event(InputEventType::PointerUp, 120.0, 10.0, 3, 2100));

    engine.undo();
    assert!(engine
        .document()
        .get_page("page_001")
        .unwrap()
        .strokes
        .is_empty());

    engine.redo();
    let page = engine.document().get_page("page_001").unwrap();
    assert_eq!(page.strokes.len(), 1);
    assert_eq!(
        page.strokes[0].audio_session_id.as_deref(),
        Some("recording_test")
    );
    assert_eq!(page.strokes[0].audio_time_ms, Some(2000));
}

#[test]
fn partial_eraser_replacements_preserve_audio_metadata() {
    let mut engine = WritingEngine::new("document_001", "Notebook", 1080.0, 1920.0);

    engine.handle_pointer_event(audio_event(
        InputEventType::PointerDown,
        10.0,
        100.0,
        1,
        3000,
    ));
    engine.handle_pointer_event(audio_event(
        InputEventType::PointerMove,
        80.0,
        100.0,
        2,
        3040,
    ));
    engine.handle_pointer_event(audio_event(
        InputEventType::PointerMove,
        160.0,
        100.0,
        3,
        3080,
    ));
    engine.handle_pointer_event(audio_event(
        InputEventType::PointerUp,
        240.0,
        100.0,
        4,
        3120,
    ));

    let erase_packet = engine.handle_pointer_event(tool_event(
        InputEventType::PointerDown,
        ToolType::Eraser,
        701,
        120.0,
        100.0,
        5,
    ));
    assert!(!erase_packet.render_items.is_empty());

    let page = engine.document().get_page("page_001").unwrap();
    assert!(!page.strokes.is_empty(), "partial erase leaves fragments");
    for stroke in &page.strokes {
        assert_eq!(
            stroke.audio_session_id.as_deref(),
            Some("recording_test"),
            "replacement fragment keeps audio_session_id"
        );
        assert_eq!(
            stroke.audio_time_ms,
            Some(3000),
            "replacement fragment keeps audio_time_ms"
        );
    }
}

// ── Per-document audio recording management ─────────────────────────────────

fn sample_recording(recording_id: &str, title: &str) -> AudioRecording {
    AudioRecording {
        recording_id: recording_id.to_string(),
        document_id: "document_001".to_string(),
        title: title.to_string(),
        file_name: format!("{recording_id}.webm"),
        mime_type: "audio/webm".to_string(),
        created_at: 100,
        started_at_unix_ms: 1_000,
        duration_ms: 5_000,
    }
}

#[test]
fn upsert_audio_recording_appends_then_replaces_by_id() {
    let mut document = DocumentData::new("document_001", "Notebook", 720.0, 960.0);
    document.upsert_audio_recording(sample_recording("rec_a", "Recording 1"));
    document.upsert_audio_recording(sample_recording("rec_b", "Recording 2"));
    assert_eq!(document.audio_recordings.len(), 2);

    // Re-saving the same id replaces, never duplicates.
    let mut updated = sample_recording("rec_a", "Recording 1");
    updated.duration_ms = 9_999;
    document.upsert_audio_recording(updated);
    assert_eq!(document.audio_recordings.len(), 2);
    let stored = document
        .audio_recordings
        .iter()
        .find(|entry| entry.recording_id == "rec_a")
        .unwrap();
    assert_eq!(stored.duration_ms, 9_999);
}

#[test]
fn rename_audio_recording_updates_only_title() {
    let mut document = DocumentData::new("document_001", "Notebook", 720.0, 960.0);
    document.upsert_audio_recording(sample_recording("rec_a", "Recording 1"));
    let before = document.audio_recordings[0].clone();

    assert!(document.rename_audio_recording("rec_a", "Lecture intro"));
    let after = &document.audio_recordings[0];
    assert_eq!(after.title, "Lecture intro");
    // Everything else — especially the storage file name — is untouched.
    assert_eq!(after.file_name, before.file_name);
    assert_eq!(after.mime_type, before.mime_type);
    assert_eq!(after.duration_ms, before.duration_ms);
    assert_eq!(after.started_at_unix_ms, before.started_at_unix_ms);

    assert!(!document.rename_audio_recording("missing", "x"));
}

#[test]
fn remove_audio_recording_returns_entry_and_leaves_others() {
    let mut document = DocumentData::new("document_001", "Notebook", 720.0, 960.0);
    document.upsert_audio_recording(sample_recording("rec_a", "Recording 1"));
    document.upsert_audio_recording(sample_recording("rec_b", "Recording 2"));

    let removed = document.remove_audio_recording("rec_a").unwrap();
    assert_eq!(removed.file_name, "rec_a.webm");
    assert_eq!(document.audio_recordings.len(), 1);
    assert_eq!(document.audio_recordings[0].recording_id, "rec_b");

    assert!(document.remove_audio_recording("rec_a").is_none());
}

#[test]
fn audio_recording_without_title_deserializes_with_default() {
    // Recordings saved before rename support have no `title` field.
    let json = r#"{
        "recording_id": "rec_old",
        "document_id": "document_001",
        "file_name": "rec_old.webm",
        "mime_type": "audio/webm",
        "created_at": 1,
        "started_at_unix_ms": 2,
        "duration_ms": 3
    }"#;
    let recording: AudioRecording = serde_json::from_str(json).unwrap();
    assert_eq!(recording.title, "");
    assert_eq!(recording.recording_id, "rec_old");
}
