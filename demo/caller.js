import init, { layoutJson } from "./pkg/nodelinkviz.js";

const SVG = "http://www.w3.org/2000/svg";

const cards = [
  ["tick", "Tick", "#8eb4f0"],
  ["replace", "Replace", "#e08b8b"],
  ["start", "Start", "#e2b657"],
  ["healthy", "Healthy", "#79c79a"],
  ["defer", "Defer", "#e39a62"],
];

const wires = [
  ["tick", "replace", "15s"],
  ["tick", "tick", ""],
  ["tick", "defer", "Occupied"],
  ["replace", "start", "2s + 2s"],
  ["replace", "healthy", "Matches"],
  ["start", "healthy", "Inside 28s"],
  ["start", "defer", "28s"],
  ["healthy", "tick", "Next cron"],
];

const stage = document.querySelector("#stage");
// The direction the lanes run, as Graphviz `rankdir` names it.
let direction = remembered("nodelinkviz-direction", "LR");
// The resize watcher of the canvas on screen.
let watcher = null;

try {
  await init();
  render();
} catch (error) {
  stage.replaceChildren();
  const note = document.createElement("p");
  note.className = "error";
  note.textContent = error instanceof Error ? error.message : String(error);
  stage.append(note);
}

function render() {
  draw(JSON.parse(stored(spec())));
}

function remembered(key, fallback) {
  try {
    return localStorage.getItem(key) || fallback;
  } catch (error) {
    return fallback;
  }
}

function remember(key, value) {
  try {
    localStorage.setItem(key, value);
  } catch (error) {
    /* the choice holds until the page closes */
  }
}

function stored(body) {
  const key = "nodelinkviz-layout-v2:" + JSON.stringify(body);
  try {
    const hit = localStorage.getItem(key);
    if (hit) return hit;
  } catch (error) {
    return layoutJson(JSON.stringify(body));
  }
  const laid = layoutJson(JSON.stringify(body));
  try {
    localStorage.setItem(key, laid);
  } catch (error) {
    /* the drawing still shows; the next open lays it out again */
  }
  return laid;
}

function spec() {
  const measure = document.createElement("canvas").getContext("2d");
  measure.font = "600 15px ui-sans-serif, system-ui, sans-serif";
  return {
    nodes: cards.map(([id, title]) => ({
      id,
      width: Math.ceil(measure.measureText(title).width) + 36,
      height: 48,
    })),
    edges: wires.map(([source, target]) => ({
      id: `${source}-${target}`,
      source,
      target,
    })),
    options: {
      nodeGap: 28,
      laneGap: 108,
      edgeGap: 16,
      nodeRadius: 12,
      bendRadius: 16,
      sweeps: 6,
      direction,
    },
  };
}

function draw(laid) {
  const tint = new Map(cards.map(([id, , color]) => [id, color]));
  const title = new Map(cards.map(([id, name]) => [id, name]));
  const ends = new Map(wires.map(([source, target]) => [`${source}-${target}`, [source, target]]));
  const names = new Map(wires.map(([source, target, name]) => [`${source}-${target}`, name]));

  const width = laid.width + 64;
  const height = laid.height + 64;
  const svg = el("svg", {
    viewBox: `${-32} ${-32} ${width} ${height}`,
    width,
    height,
    role: "img",
    "aria-label": "Rounded cards joined by rounded arrows",
  });
  const shafts = el("g", {});
  const heads = el("g", {});
  svg.append(shafts);

  const paths = [];
  const tips = [];
  const hits = [];
  const nodes = [];
  for (const node of laid.nodes) {
    const group = el("g", { class: "card", "data-id": node.id });
    group.style.setProperty("--tint", tint.get(node.id));
    group.append(el("rect", {
      x: node.x,
      y: node.y,
      width: node.width,
      height: node.height,
      rx: node.radius,
      ry: node.radius,
    }));
    const label = el("text", {
      x: node.x + node.width / 2,
      y: node.y + node.height / 2,
      "text-anchor": "middle",
      "dominant-baseline": "central",
    });
    label.textContent = title.get(node.id);
    group.append(label);
    group.addEventListener("pointerenter", () => highlight(node.id));
    group.addEventListener("pointerleave", () => highlight(null));
    nodes.push(group);
    svg.append(group);
  }
  svg.append(heads);
  const captions = el("g", {});
  svg.append(captions);

  // The shaft is painted under the cards, so it leaves from behind the border.
  // The tip is painted after them, set back so it only just meets the box.
  const tags = [];
  const placedLabels = [];
  for (const edge of laid.edges) {
    const [source, target] = ends.get(edge.id);
    const d = pathData(edge.segments);
    const path = el("path", {
      class: "wire",
      d: shaftData(edge.segments),
      "data-source": source,
      "data-target": target,
    });
    const tip = el("path", {
      class: "tip",
      d: tipPath(edge.segments),
      "data-source": source,
      "data-target": target,
    });
    const hit = el("path", {
      class: "wire-hit",
      d,
      "data-source": source,
      "data-target": target,
    });
    hit.addEventListener("pointerenter", () => highlightEdge(source, target));
    hit.addEventListener("pointerleave", () => highlight(null));
    const tag = edgeLabel(names.get(edge.id), edge.segments, source, target, placedLabels);
    paths.push(path);
    tips.push(tip);
    hits.push(hit);
    tags.push(tag);
    shafts.append(path);
    heads.append(tip);
    if (tag) captions.append(tag);
  }
  for (const hit of hits) svg.append(hit);

  function highlight(id) {
    apply(id === null ? null : { card: id });
  }

  function highlightEdge(source, target) {
    apply({ source, target });
  }

  function apply(focus) {
    if (focus) stage.dataset.hot = "1";
    else delete stage.dataset.hot;
    const ends = new Set();
    if (focus?.card) {
      for (const path of paths) {
        if (path.dataset.source === focus.card || path.dataset.target === focus.card) {
          ends.add(path.dataset.source);
          ends.add(path.dataset.target);
        }
      }
    } else if (focus) {
      ends.add(focus.source);
      ends.add(focus.target);
    }
    for (let i = 0; i < paths.length; i++) {
      const path = paths[i];
      const tip = tips[i];
      const touches = ends.has(path.dataset.source) || ends.has(path.dataset.target);
      const chosen = focus?.card
        ? touches
        : focus !== null && path.dataset.source === focus.source && path.dataset.target === focus.target;
      const near = Boolean(focus && !focus.card && touches && !chosen);
      for (const part of [path, tip, tags[i]]) {
        if (!part) continue;
        part.classList.toggle("on", Boolean(chosen));
        part.classList.toggle("near", near);
      }
      if (focus && !focus.card && chosen) {
        shafts.append(path);
        heads.append(tip);
      }
    }
    for (const group of nodes) {
      const id = group.dataset.id;
      group.classList.toggle("on", focus?.card === id || (focus && !focus.card && ends.has(id)));
      group.classList.toggle("touch", Boolean(focus?.card) && ends.has(id) && id !== focus.card);
    }
  }

  mount(svg, width, height);
}

function mount(svg, width, height) {
  const canvas = document.createElement("div");
  canvas.id = "canvas";
  const sizer = document.createElement("div");
  sizer.append(svg);
  canvas.append(sizer);
  const bar = document.createElement("div");
  bar.className = "zoom";
  let scale = 1;
  // 1 means the drawing is fitted to the pane. Zooming changes it, and a
  // later resize or full screen keeps that same relationship to the pane.
  let zoom = 1;
  const place = (recenter) => {
    const scaledWidth = width * scale;
    const scaledHeight = height * scale;
    svg.style.transform = `scale(${scale})`;
    sizer.style.width = `${scaledWidth}px`;
    sizer.style.height = `${scaledHeight}px`;
    const extraX = canvas.clientWidth - scaledWidth;
    const extraY = canvas.clientHeight - scaledHeight;
    sizer.style.marginLeft = extraX > 0 ? `${extraX / 2}px` : "0px";
    sizer.style.marginTop = extraY > 0 ? `${extraY / 2}px` : "0px";
    if (extraX > 0) canvas.scrollLeft = 0;
    else if (recenter) canvas.scrollLeft = (scaledWidth - canvas.clientWidth) / 2;
    if (extraY > 0) canvas.scrollTop = 0;
    else if (recenter) canvas.scrollTop = (scaledHeight - canvas.clientHeight) / 2;
  };
  const fittedScale = () => {
    const paneW = canvas.clientWidth;
    const paneH = canvas.clientHeight;
    if (paneW <= 0 || paneH <= 0) return 0;
    return Math.min(paneW / width, paneH / height);
  };
  const followViewport = () => {
    const fitted = fittedScale();
    if (fitted <= 0) return;
    const [low, high] = limits();
    scale = Math.min(high, Math.max(low, zoom * fitted));
    place(true);
  };
  // From half the fitted size, so the whole drawing can sit small in the
  // pane, up to eight times life size or the fitted size, whichever is more.
  const limits = () => {
    const fitted = fittedScale();
    return [Math.max(0.02, fitted / 2), Math.max(8, fitted)];
  };
  // Zoom so the drawing point under (px, py) in the pane stays put.
  const zoomAt = (factor, px, py) => {
    const fitted = fittedScale();
    if (fitted <= 0) return;
    const [low, high] = limits();
    const left = parseFloat(sizer.style.marginLeft) || 0;
    const top = parseFloat(sizer.style.marginTop) || 0;
    const dx = (canvas.scrollLeft + px - left) / scale;
    const dy = (canvas.scrollTop + py - top) / scale;
    scale = Math.min(high, Math.max(low, scale * factor));
    zoom = scale / fitted;
    place(false);
    const nextLeft = parseFloat(sizer.style.marginLeft) || 0;
    const nextTop = parseFloat(sizer.style.marginTop) || 0;
    canvas.scrollLeft = dx * scale + nextLeft - px;
    canvas.scrollTop = dy * scale + nextTop - py;
  };
  const zoomBy = (factor) => zoomAt(factor, canvas.clientWidth / 2, canvas.clientHeight / 2);
  // A trackpad pinch arrives as a wheel event with ctrlKey set. Ctrl or Cmd
  // with a mouse wheel zooms too. In full screen a two-finger swipe or a
  // wheel pans the drawing; Shift turns a vertical wheel sideways. Outside
  // full screen a plain wheel scrolls the page.
  canvas.addEventListener("wheel", (event) => {
    const unit = event.deltaMode === 1 ? 16 : event.deltaMode === 2 ? canvas.clientHeight : 1;
    if (event.ctrlKey || event.metaKey) {
      event.preventDefault();
      const box = canvas.getBoundingClientRect();
      const factor = Math.exp(-event.deltaY * unit * 0.0025);
      zoomAt(factor, event.clientX - box.left, event.clientY - box.top);
      return;
    }
    if (document.fullscreenElement !== stage) return;
    event.preventDefault();
    let dx = event.deltaX * unit;
    let dy = event.deltaY * unit;
    if (event.shiftKey && dx === 0) {
      dx = dy;
      dy = 0;
    }
    canvas.scrollLeft += dx;
    canvas.scrollTop += dy;
  }, { passive: false });
  for (const [label, factor, name] of [["−", 1 / 1.25, "Zoom out"], ["+", 1.25, "Zoom in"]]) {
    const button = document.createElement("button");
    button.type = "button";
    button.textContent = label;
    button.setAttribute("aria-label", name);
    button.addEventListener("click", () => zoomBy(factor));
    bar.append(button);
  }
  const fit = document.createElement("button");
  fit.type = "button";
  fit.className = "fit";
  fit.textContent = "fit";
  fit.setAttribute("aria-label", "Fit");
  fit.addEventListener("click", () => {
    zoom = 1;
    followViewport();
  });
  bar.append(fit);
  const turn = document.createElement("button");
  turn.type = "button";
  turn.className = "fit";
  turn.textContent = direction === "TB" ? "↓ TB" : "→ LR";
  turn.setAttribute("aria-label", direction === "TB" ? "Lay out left to right" : "Lay out top to bottom");
  turn.addEventListener("click", () => {
    direction = direction === "TB" ? "LR" : "TB";
    remember("nodelinkviz-direction", direction);
    render();
  });
  bar.append(turn);
  const full = document.createElement("button");
  full.type = "button";
  full.className = "full";
  const enterIcon = corners("M2.2 6.2V2.2H6.2M9.8 2.2h4v4M13.8 9.8v4h-4M6.2 13.8h-4v-4");
  const exitIcon = corners("M6.2 2.2v4h-4M9.8 2.2v4h4M13.8 9.8h-4v4M2.2 9.8h4v4");
  const paintFull = () => {
    const on = document.fullscreenElement === stage;
    full.replaceChildren(on ? exitIcon() : enterIcon());
    full.setAttribute("aria-label", on ? "Exit full screen" : "Full screen");
  };
  full.addEventListener("click", () => {
    if (document.fullscreenElement) document.exitFullscreen();
    else stage.requestFullscreen();
  });
  document.addEventListener("fullscreenchange", () => {
    paintFull();
    requestAnimationFrame(followViewport);
  });
  paintFull();
  bar.append(full);
  let drag = null;
  canvas.addEventListener("pointerdown", (event) => {
    if (event.button !== 0 || event.target.closest(".card")) return;
    drag = {
      x: event.clientX,
      y: event.clientY,
      left: canvas.scrollLeft,
      top: canvas.scrollTop,
    };
    canvas.setPointerCapture(event.pointerId);
    canvas.classList.add("panning");
  });
  canvas.addEventListener("pointermove", (event) => {
    if (!drag) return;
    canvas.scrollLeft = drag.left - (event.clientX - drag.x);
    canvas.scrollTop = drag.top - (event.clientY - drag.y);
  });
  const endDrag = () => {
    drag = null;
    canvas.classList.remove("panning");
  };
  canvas.addEventListener("pointerup", endDrag);
  canvas.addEventListener("pointercancel", endDrag);
  stage.replaceChildren(bar, canvas);
  // A redraw in the other direction replaces the canvas; stop watching the old one.
  watcher?.disconnect();
  watcher = new ResizeObserver(followViewport);
  watcher.observe(canvas);
  followViewport();
}

// The shaft starts far enough inside the card that its round cap ends on the
// inner edge of the border. The border then covers the line up to its own
// outer edge, so the visible stroke leaves the box on that edge.
function shaftData(segments) {
  const out = departure(segments);
  if (!out) return pathData(segments);
  const under = 1.6 / 2 + 1.7 / 2;
  const x = out.x - out.ux * under;
  const y = out.y - out.uy * under;
  return `M${num(x)} ${num(y)}` + pathData(segments).replace(/^M/, "L");
}

function departure(segments) {
  if (segments.length < 2) return null;
  const start = segments[0];
  const next = segments[1];
  let ux = next.x - start.x;
  let uy = next.y - start.y;
  if (next.kind === "arc") {
    const rx = start.x - next.cx;
    const ry = start.y - next.cy;
    if (next.clockwise) {
      ux = -ry;
      uy = rx;
    } else {
      ux = ry;
      uy = -rx;
    }
  }
  const length = Math.hypot(ux, uy);
  if (length < 1e-6) return null;
  return { x: start.x, y: start.y, ux: ux / length, uy: uy / length };
}

function corners(d) {
  return () => {
    const icon = el("svg", { viewBox: "0 0 16 16", "aria-hidden": "true" });
    icon.append(el("path", {
      d,
      fill: "none",
      stroke: "currentColor",
      "stroke-width": "1.6",
      "stroke-linecap": "round",
      "stroke-linejoin": "round",
    }));
    return icon;
  };
}

function edgeLabel(name, segments, source, target, placed) {
  const at = labelAnchor(segments);
  if (!at || !name) return null;
  const width = Math.ceil(name.length * 6.4) + 12;
  const height = 16;
  let top = at.vertical ? at.y - height / 2 : at.y - height - 3;
  const left = at.vertical ? at.x + 4 : at.x - width / 2;
  for (let step = 0; step < 6; step++) {
    const hit = placed.some((box) => (
      left < box.left + box.width && left + width > box.left
      && top < box.top + box.height && top + height > box.top
    ));
    if (!hit) break;
    top -= height + 2;
  }
  placed.push({ left, top, width, height });
  const group = el("g", {
    class: "tag",
    "data-source": source,
    "data-target": target,
  });
  group.append(el("rect", {
    x: left,
    y: top,
    width,
    height,
    rx: 4,
  }));
  const text = el("text", {
    x: left + width / 2,
    y: top + 12,
    "text-anchor": "middle",
  });
  text.textContent = name;
  group.append(text);
  return group;
}

// The longest straight run, preferring the first long one that leaves the
// source, so two arrows into one card do not stack their captions on the same
// approach. A horizontal run carries the caption above it; a vertical run,
// as in a top-to-bottom layout, carries it to the right.
function labelAnchor(segments) {
  let best = null;
  let bestLen = 0;
  for (let i = 1; i < segments.length; i++) {
    const previous = segments[i - 1];
    const step = segments[i];
    if (step.kind !== "line") continue;
    const dx = step.x - previous.x;
    const dy = step.y - previous.y;
    const vertical = Math.abs(dx) < Math.abs(dy);
    const len = vertical ? Math.abs(dy) : Math.abs(dx);
    const spot = { x: previous.x + dx * 0.45, y: previous.y + dy * 0.45, vertical };
    if (!best || len > bestLen) {
      best = spot;
      bestLen = len;
    }
    if (len >= 48) return spot;
  }
  return bestLen >= 24 ? best : null;
}

function pathData(segments) {
  let d = "";
  for (let i = 0; i < segments.length; i++) {
    const step = segments[i];
    const x = num(step.x);
    const y = num(step.y);
    if (i === 0 || step.kind === "line") {
      d += `${i === 0 ? "M" : "L"}${x} ${y}`;
    } else {
      const sweep = step.clockwise ? 1 : 0;
      d += `A${num(step.radius)} ${num(step.radius)} 0 0 ${sweep} ${x} ${y}`;
    }
  }
  return d;
}

// Same triangle the marker used to draw. Its point sits on the outside of the
// card stroke instead of continuing into the fill.
function tipPath(segments) {
  const aim = heading(segments);
  if (!aim) return "";
  const scale = (7 / 10) * 1.7;
  const pull = 0.8 + scale;
  const ox = aim.x - aim.ux * pull;
  const oy = aim.y - aim.uy * pull;
  const points = [[1, 1.2], [9, 5], [1, 8.8]];
  const commands = points.map(([mx, my], index) => {
    const along = (mx - 8) * scale;
    const across = (my - 5) * scale;
    const x = ox + aim.ux * along - aim.uy * across;
    const y = oy + aim.uy * along + aim.ux * across;
    return `${index === 0 ? "M" : "L"}${num(x)} ${num(y)}`;
  });
  return `${commands.join("")}Z`;
}

function heading(segments) {
  if (segments.length < 2) return null;
  const end = segments[segments.length - 1];
  const prev = segments[segments.length - 2];
  let ux = end.x - prev.x;
  let uy = end.y - prev.y;
  if (end.kind === "arc") {
    const rx = end.x - end.cx;
    const ry = end.y - end.cy;
    if (end.clockwise) {
      ux = -ry;
      uy = rx;
    } else {
      ux = ry;
      uy = -rx;
    }
  }
  const length = Math.hypot(ux, uy);
  if (length < 1e-6) return null;
  return { x: end.x, y: end.y, ux: ux / length, uy: uy / length };
}

function el(name, attrs) {
  const node = document.createElementNS(SVG, name);
  for (const [key, value] of Object.entries(attrs)) node.setAttribute(key, String(value));
  return node;
}

function num(value) {
  return Number(value).toFixed(2);
}
