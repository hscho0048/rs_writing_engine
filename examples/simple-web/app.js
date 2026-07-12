import { mergeBounds, redrawCanvas } from "./canvas-renderer.js";

const PAGE_ID = "page_001";
const DOCUMENT_ID = "demo_document";
const ALL_TOOLS = [
  "pen",
  "pencil",
  "highlighter",
  "eraser",
  "lasso",
  "shape",
  "text",
];

const canvas = document.querySelector("#writingCanvas");
const context = canvas.getContext("2d");
const statusEl = document.querySelector("#status");
const toolButtons = [...document.querySelectorAll(".tool-button")];
const runToolTestButton = document.querySelector("#runToolTestButton");
const indexButton = document.querySelector("#indexButton");
const searchButton = document.querySelector("#searchButton");
const pdfButton = document.querySelector("#pdfButton");
const ocrText = document.querySelector("#ocrText");
const searchText = document.querySelector("#searchText");
const searchResults = document.querySelector("#searchResults");
const testLog = document.querySelector("#testLog");

let wasmModule = null;
let engine = null;
let activeTool = "pen";
let activePointerId = null;
let revision = 0;
let committedItems = new Map();
let previewItems = new Map();
let selectedStrokeIds = new Set();
let searchBoxes = [];
let lastInkBounds = null;

boot();

async function boot() {
  setControlsEnabled(false);
  resizeCanvasToElement();
  window.addEventListener("resize", resizeCanvasToElement);

  try {
    wasmModule = await import("../../pkg/writing_engine.js");
    await wasmModule.default();
    resetEngine();
    setControlsEnabled(true);
    setStatus("WASM connected");
  } catch (error) {
    setStatus("Build pkg first");
    appendLog("Missing ../../pkg/writing_engine.js");
    console.error(error);
  }

  bindEvents();
  redraw();
}

function bindEvents() {
  toolButtons.forEach((button) => {
    button.addEventListener("click", () => {
      setActiveTool(button.dataset.tool);
    });
  });

  canvas.addEventListener("pointerdown", (event) => {
    if (!engine) {
      return;
    }
    activePointerId = event.pointerId;
    canvas.setPointerCapture(event.pointerId);
    sendPointerEvent("pointer_down", event);
  });

  canvas.addEventListener("pointermove", (event) => {
    if (!engine || activePointerId !== event.pointerId) {
      return;
    }
    sendPointerEvent("pointer_move", event);
  });

  canvas.addEventListener("pointerup", (event) => {
    if (!engine || activePointerId !== event.pointerId) {
      return;
    }
    sendPointerEvent("pointer_up", event);
    activePointerId = null;
  });

  canvas.addEventListener("pointercancel", (event) => {
    if (!engine) {
      return;
    }
    sendPointerEvent("pointer_cancel", event);
    activePointerId = null;
  });

  runToolTestButton.addEventListener("click", runAllToolTest);
  indexButton.addEventListener("click", indexText);
  searchButton.addEventListener("click", search);
  pdfButton.addEventListener("click", exportPdf);
}

function resetEngine() {
  const rect = canvas.getBoundingClientRect();
  engine = new wasmModule.WasmWritingEngine(DOCUMENT_ID, "Frontend Demo", rect.width, rect.height);
  revision = 0;
  committedItems = new Map();
  previewItems = new Map();
  selectedStrokeIds = new Set();
  searchBoxes = [];
  lastInkBounds = null;
  searchResults.replaceChildren();
  redraw();
}

function setControlsEnabled(enabled) {
  runToolTestButton.disabled = !enabled;
  indexButton.disabled = !enabled;
  searchButton.disabled = !enabled;
  pdfButton.disabled = !enabled;
  toolButtons.forEach((button) => {
    button.disabled = !enabled;
  });
}

function setActiveTool(tool) {
  activeTool = tool;
  toolButtons.forEach((item) => item.classList.toggle("active", item.dataset.tool === tool));
  setStatus(`Tool: ${tool}`);
}

function resizeCanvasToElement() {
  const rect = canvas.getBoundingClientRect();
  const ratio = window.devicePixelRatio || 1;
  canvas.width = Math.max(1, Math.floor(rect.width * ratio));
  canvas.height = Math.max(1, Math.floor(rect.height * ratio));
  context.setTransform(ratio, 0, 0, ratio, 0, 0);
  redraw();
}

function sendPointerEvent(eventType, pointerEvent) {
  const point = canvasPoint(pointerEvent);
  sendEngineEvent({
    eventType,
    tool: activeTool,
    pointerId: pointerEvent.pointerId,
    pointerType: pointerType(pointerEvent),
    x: point.x,
    y: point.y,
    pressure: pointerEvent.pressure || null,
    tiltX: pointerEvent.tiltX || null,
    tiltY: pointerEvent.tiltY || null,
    twist: pointerEvent.twist || null,
    contactWidth: pointerEvent.width || null,
    contactHeight: pointerEvent.height || null,
    buttons: pointerEvent.buttons || 0,
    stylusButton: stylusButton(pointerEvent),
    isPrimary: pointerEvent.isPrimary,
  });
}

function sendEngineEvent({
  eventType,
  tool,
  pointerId,
  pointerType = "mouse",
  x,
  y,
  pressure = 0.7,
  tiltX = null,
  tiltY = null,
  twist = null,
  contactWidth = null,
  contactHeight = null,
  buttons = 0,
  stylusButton = null,
  isEraserTip = false,
  isPrimary = true,
}) {
  const event = {
    event_type: eventType,
    document_id: DOCUMENT_ID,
    page_id: PAGE_ID,
    pointer_id: pointerId,
    pointer_type: pointerType,
    x,
    y,
    pressure,
    tilt_x: tiltX,
    tilt_y: tiltY,
    azimuth: null,
    altitude: null,
    twist,
    timestamp: Date.now(),
    tool_type: tool,
    scale: 1,
    offset_x: 0,
    offset_y: 0,
    contact_width: contactWidth,
    contact_height: contactHeight,
    buttons,
    stylus_button: stylusButton,
    is_eraser_tip: isEraserTip,
    is_primary: isPrimary,
  };

  const packet = JSON.parse(engine.handle_pointer_event_json(JSON.stringify(event)));
  applyRenderPacket(packet);
  setStatus(`revision ${revision}`);
  return packet;
}

function pointerType(event) {
  if (event.pointerType === "pen") {
    return "pen";
  }
  if (event.pointerType === "touch") {
    return "touch";
  }
  if (event.pointerType === "mouse") {
    return "mouse";
  }
  return "unknown";
}

function stylusButton(event) {
  if (event.pointerType !== "pen") {
    return null;
  }
  if (event.button === 5 || (event.buttons & 32) !== 0) {
    return "eraser";
  }
  if (event.button === 2 || (event.buttons & 2) !== 0) {
    return "barrel";
  }
  return null;
}

function canvasPoint(event) {
  const rect = canvas.getBoundingClientRect();
  return {
    x: event.clientX - rect.left,
    y: event.clientY - rect.top,
  };
}

function applyRenderPacket(packet) {
  revision = packet.revision ?? revision;

  for (const id of packet.deleted_stroke_ids ?? []) {
    committedItems.delete(id);
    previewItems.delete(id);
    selectedStrokeIds.delete(id);
  }

  for (const item of packet.render_items ?? []) {
    if (item.is_preview) {
      previewItems.set(item.stroke_id, item);
    } else {
      committedItems.set(item.stroke_id, item);
      previewItems.delete(item.stroke_id);
      if (item.layer !== "selection") {
        lastInkBounds = mergeBounds(lastInkBounds, item.bounding_box);
      }
    }
  }

  if (packet.selected_stroke_ids) {
    selectedStrokeIds = new Set(packet.selected_stroke_ids);
  }

  redraw();
}

function redraw() {
  redrawCanvas({
    canvas,
    context,
    committedItems,
    previewItems,
    selectedStrokeIds,
    searchBoxes,
  });
}

function indexText() {
  const text = ocrText.value.trim();
  if (!engine || !text) {
    return null;
  }

  const bbox = lastInkBounds || {
    x: 24,
    y: 24,
    width: 360,
    height: 80,
  };
  const result = {
    page_id: PAGE_ID,
    block_id: `block_${Date.now()}`,
    text,
    confidence: 0.96,
    bbox,
    stroke_ids: [...committedItems.keys()],
  };

  engine.apply_ocr_result_json(JSON.stringify(result));
  setStatus("Indexed text");
  return result;
}

function search() {
  const text = searchText.value.trim();
  if (!engine || !text) {
    return [];
  }

  const query = {
    text,
    page_id: PAGE_ID,
    case_sensitive: false,
    limit: 10,
    min_confidence: 0,
  };

  const results = JSON.parse(engine.search_json(JSON.stringify(query)));
  searchBoxes = results.map((result) => result.bbox);
  renderResults(results);
  redraw();
  setStatus(`${results.length} search results`);
  return results;
}

function renderResults(results) {
  searchResults.replaceChildren();

  if (!results.length) {
    const empty = document.createElement("div");
    empty.className = "result-item";
    empty.textContent = "No search results";
    searchResults.append(empty);
    return;
  }

  for (const result of results) {
    const item = document.createElement("div");
    item.className = "result-item";

    const snippet = document.createElement("div");
    snippet.className = "result-snippet";
    snippet.textContent = result.snippet;

    const meta = document.createElement("div");
    meta.className = "result-meta";
    meta.textContent = `${result.page_id} - ${Math.round(result.confidence * 100)}%`;

    item.append(snippet, meta);
    searchResults.append(item);
  }
}

function exportPdf() {
  if (!engine) {
    return null;
  }

  const bytes = exportPdfBytes();
  const blob = new Blob([bytes], { type: "application/pdf" });
  const url = URL.createObjectURL(blob);
  const link = document.createElement("a");
  link.href = url;
  link.download = "writing-engine-demo.pdf";
  link.click();
  URL.revokeObjectURL(url);
  setStatus("PDF exported");
  return bytes;
}

function exportPdfBytes() {
  const options = {
    title: "Writing Engine Demo",
    include_background: true,
    include_writing: true,
    include_highlighter: true,
    include_ocr_text: true,
    include_annotations: true,
  };
  return engine.export_pdf_bytes(JSON.stringify(options));
}

function runAllToolTest() {
  if (!engine) {
    return;
  }

  resetEngine();
  testLog.replaceChildren();
  appendLog("Running tool test...");

  const writingTools = ["pen", "pencil", "highlighter", "shape"];
  writingTools.forEach((tool, index) => {
    const before = committedItems.size;
    drawSyntheticStroke(tool, 90, 80 + index * 54, 330, 108 + index * 54, 1000 + index);
    const after = committedItems.size;
    appendLog(`${tool}: ${after > before ? "rendered" : "failed"}`);
  });

  const textBefore = committedItems.size;
  sendEngineEvent({
    eventType: "pointer_down",
    tool: "text",
    pointerId: 3000,
    x: 420,
    y: 120,
  });
  appendLog(`text: ${committedItems.size > textBefore ? "anchor rendered" : "failed"}`);

  const eraserBefore = committedItems.size;
  drawSyntheticStroke("eraser", 100, 82, 190, 94, 4000);
  appendLog(`eraser: deleted ${Math.max(0, eraserBefore - committedItems.size)} item(s)`);

  const lassoPacket = drawSyntheticLasso(70, 120, 370, 390, 5000);
  appendLog(`lasso: selected ${(lassoPacket.selected_stroke_ids || []).length} item(s)`);

  indexText();
  const results = search();
  appendLog(`search: ${results.length} result(s)`);

  const pdfBytes = exportPdfBytes();
  appendLog(`pdf: ${pdfBytes.length} byte(s)`);
  appendLog(`tools covered: ${ALL_TOOLS.join(", ")}`);
  setStatus("All tool test complete");
}

function drawSyntheticStroke(tool, x1, y1, x2, y2, pointerId) {
  sendEngineEvent({ eventType: "pointer_down", tool, pointerId, x: x1, y: y1 });
  sendEngineEvent({
    eventType: "pointer_move",
    tool,
    pointerId,
    x: (x1 + x2) / 2,
    y: (y1 + y2) / 2,
  });
  return sendEngineEvent({ eventType: "pointer_up", tool, pointerId, x: x2, y: y2 });
}

function drawSyntheticLasso(x1, y1, x2, y2, pointerId) {
  const points = [
    [x1, y1],
    [x2, y1],
    [x2, y2],
    [x1, y2],
    [x1, y1],
  ];
  sendEngineEvent({
    eventType: "pointer_down",
    tool: "lasso",
    pointerId,
    x: points[0][0],
    y: points[0][1],
  });
  points.slice(1, -1).forEach(([x, y]) => {
    sendEngineEvent({ eventType: "pointer_move", tool: "lasso", pointerId, x, y });
  });
  return sendEngineEvent({
    eventType: "pointer_up",
    tool: "lasso",
    pointerId,
    x: points[points.length - 1][0],
    y: points[points.length - 1][1],
  });
}

function appendLog(message) {
  const line = document.createElement("div");
  line.className = "log-line";
  line.textContent = message;
  testLog.append(line);
}

function setStatus(value) {
  statusEl.textContent = value;
}
