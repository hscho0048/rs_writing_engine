export function redrawCanvas({
  canvas,
  context,
  committedItems,
  previewItems,
  selectedStrokeIds,
  searchBoxes,
}) {
  if (!context) {
    return;
  }
  const rect = canvas.getBoundingClientRect();
  context.clearRect(0, 0, rect.width, rect.height);

  drawPageGrid(context, rect.width, rect.height);
  [...committedItems.values()].forEach((item) => drawItem(context, item));
  [...previewItems.values()].forEach((item) => drawItem(context, item));
  drawSelectedItems(context, committedItems, selectedStrokeIds);
  searchBoxes.forEach((box) => drawSearchBox(context, box));
}

export function mergeBounds(current, next) {
  if (!next) return current;
  if (!current) return { ...next };
  const x1 = Math.min(current.x, next.x);
  const y1 = Math.min(current.y, next.y);
  const x2 = Math.max(current.x + current.width, next.x + next.width);
  const y2 = Math.max(current.y + current.height, next.y + next.height);
  return { x: x1, y: y1, width: x2 - x1, height: y2 - y1 };
}

function drawPageGrid(context, width, height) {
  context.save();
  context.fillStyle = "#ffffff";
  context.fillRect(0, 0, width, height);
  context.strokeStyle = "#edf1ee";
  context.lineWidth = 1;
  for (let y = 32; y < height; y += 32) {
    context.beginPath();
    context.moveTo(0, y);
    context.lineTo(width, y);
    context.stroke();
  }
  context.restore();
}

function drawItem(context, item) {
  if (item.layer === "text") {
    drawTextAnchor(context, item);
    return;
  }
  const points = item.render_points?.length ? item.render_points : item.points;
  if (!points?.length) {
    return;
  }

  context.save();
  context.globalAlpha = item.opacity ?? 1;
  context.strokeStyle = item.color || "#000000";
  context.lineCap = "round";
  context.lineJoin = "round";
  context.globalCompositeOperation = item.blend_mode === "multiply" ? "multiply" : "source-over";

  if (points.length === 1) {
    const width = points[0].width || item.width || 4;
    context.beginPath();
    context.lineWidth = width;
    context.moveTo(points[0].x, points[0].y);
    context.lineTo(points[0].x + 0.01, points[0].y);
    context.stroke();
    context.restore();
    return;
  }

  for (let index = 1; index < points.length; index += 1) {
    const previous = points[index - 1];
    const current = points[index];
    const tiltBoost = Math.min(6, Math.hypot(current.tilt_x || 0, current.tilt_y || 0) / 18);
    const width = ((previous.width || item.width || 4) + (current.width || item.width || 4)) / 2 + tiltBoost;
    context.beginPath();
    context.lineWidth = width;
    context.moveTo(previous.x, previous.y);
    context.lineTo(current.x, current.y);
    context.stroke();
  }

  context.restore();
}

function drawTextAnchor(context, item) {
  const point = item.points?.[0] || item.bounding_box;
  context.save();
  context.fillStyle = item.color || "#000000";
  context.font = `${Math.max(14, item.width || 16)}px system-ui, sans-serif`;
  context.fillText("Text", point.x, point.y);
  context.restore();
}

function drawSelectedItems(context, committedItems, selectedStrokeIds) {
  context.save();
  context.strokeStyle = "#0f8f7d";
  context.lineWidth = 2;
  for (const strokeId of selectedStrokeIds) {
    const item = committedItems.get(strokeId);
    if (!item) {
      continue;
    }
    const rect = item.bounding_box;
    context.strokeRect(rect.x - 4, rect.y - 4, rect.width + 8, rect.height + 8);
  }
  context.restore();
}

function drawSearchBox(context, rect) {
  context.save();
  context.strokeStyle = "#d59b00";
  context.lineWidth = 2;
  context.setLineDash([6, 4]);
  context.strokeRect(rect.x, rect.y, rect.width, rect.height);
  context.restore();
}
