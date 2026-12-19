import defaults from "./effects.json";
import { Pane } from "tweakpane";
import init, { ExperimentApp } from "../pkg/experiment";
import { createFpsMeter } from "../../template/web/fps";
import { bindOrbitInput } from "../../template/web/input";
import "./style.css";

type Lens = { lens_mm: number; sensor_mm: number };
type Metadata = {
  cameras: { wide: Lens; stage_34: Lens };
  lightmap: { file: string };
};

const canvas = document.querySelector<HTMLCanvasElement>("canvas")!;
const output = { portrait: canvas.classList.contains("portrait") };
const status = document.querySelector<HTMLElement>("#status")!;
const errorOutput = document.querySelector<HTMLElement>("#error")!;
const fpsLabel = document.querySelector<HTMLElement>("#fps")!;
const fps = createFpsMeter(fpsLabel);
const lifetime = new AbortController();
const { signal } = lifetime;
let app: ExperimentApp | undefined;
let pane: Pane | undefined;
let detachInput: (() => void) | undefined;
let animationFrame = 0;
let statusTimeout = 0;

function dispose() {
  if (signal.aborted) return;
  lifetime.abort();
  cancelAnimationFrame(animationFrame);
  clearTimeout(statusTimeout);
  fps.dispose();
  detachInput?.();
  pane?.dispose();
  app?.free();
}

function reportError(error: unknown) {
  if (signal.aborted) return;
  status.hidden = true;
  errorOutput.hidden = false;
  errorOutput.textContent = error instanceof Error ? error.message : String(error);
  dispose();
}

function horizontalFov({ lens_mm, sensor_mm }: Lens) {
  return (2 * Math.atan(sensor_mm / (2 * lens_mm)) * 180) / Math.PI;
}

function setupControls(scene: ExperimentApp, cameras: Metadata["cameras"]) {
  pane = new Pane({
    title: "Abandoned Theater",
    container: document.querySelector<HTMLElement>("#controls")!,
    expanded: window.innerWidth >= 940 && window.innerHeight >= 540,
  });
  pane
    .addBinding(output, "portrait", {
      label: "Size",
      options: { "Full browser": false, "1080 × 1920": true },
    })
    .on("change", ({ value }) => {
      canvas.classList.toggle("portrait", value);
      scene.leave();
    });
  const camera = pane.addFolder({ title: "Camera" });
  const view = { stage: true, fov: horizontalFov(cameras.stage_34) };
  const preset = camera.addBinding(view, "stage", {
    label: "Preset",
    options: { Wide: false, "Stage 3/4": true },
  });
  const fov = camera.addBinding(view, "fov", {
    label: "HFOV (°)",
    min: 20,
    max: 100,
    format: (degrees: number) => degrees.toFixed(1),
  });
  function reset() {
    scene.setPreset(view.stage);
    view.fov = horizontalFov(view.stage ? cameras.stage_34 : cameras.wide);
    fov.refresh();
  }
  preset.on("change", reset);
  fov.on("change", () => scene.setFov(view.fov));
  camera.addButton({ title: "Reset camera" }).on("click", reset);

  const particles = pane.addFolder({ title: "Particles & Filament", expanded: false });
  const dust = {
    count: 255_000,
    size: 1.71,
    brightness: 4.29,
    speed: 0.55,
    lifeScale: 0.6,
    filamentInfluence: 1,
    updraft: 0.42,
    strength: 2.8,
    radius: 0.22,
    buoyancy: 0.55,
    debug: false,
  };
  for (const [key, label, min, max, step] of [
    ["count", "Count", 10_000, 500_000, 1000],
    ["size", "Size", 0.1, 4, 0.01],
    ["brightness", "Brightness", 0, 5, 0.01],
    ["speed", "Speed", 0.1, 1, 0.01],
    ["lifeScale", "Life (×)", 0.1, 2, 0.01],
    ["filamentInfluence", "Filament influence", 0, 3, 0.01],
    ["updraft", "Updraft", 0, 1.5, 0.01],
    ["strength", "Vortex", 0, 6, 0.01],
    ["radius", "Ring (m)", 0.08, 1.2, 0.01],
    ["buoyancy", "Buoyancy", 0, 2, 0.01],
  ] as const) {
    particles.addBinding(dust, key, { label, min, max, step });
  }
  particles.addBinding(dust, "debug", { label: "Show rings" });
  const applyParticles = () => scene.setParticles(JSON.stringify(dust));
  particles.on("change", applyParticles);
  applyParticles();

  const fluid = pane.addFolder({ title: "Fluid 3D", expanded: false });
  const flow = { enabled: true, force: 12, radius: 1.15, influence: 1.8, vorticity: 6 };
  fluid.addBinding(flow, "enabled", { label: "Enabled" });
  for (const [key, label, min, max, step] of [
    ["force", "Force", 0, 40, 0.1],
    ["radius", "Brush (m)", 0.2, 3, 0.01],
    ["influence", "Influence", 0, 5, 0.01],
    ["vorticity", "Vorticity", 0, 30, 0.1],
  ] as const) {
    fluid.addBinding(flow, key, { label, min, max, step });
  }
  function applyFluid() {
    scene.setFluid(flow.enabled, flow.force, flow.radius, flow.influence, flow.vorticity);
  }
  fluid.on("change", applyFluid);
  fluid.addButton({ title: "Clear fluid" }).on("click", () => scene.clearFluid());
  applyFluid();

  const effects = { ...defaults };
  const applyEffects = () => scene.setEffects(JSON.stringify(effects));
  const lighting = pane.addFolder({ title: "Lighting & Volume", expanded: false });
  const fog = pane.addFolder({ title: "Volumetric Fog", expanded: false });
  const post = pane.addFolder({ title: "Post-processing", expanded: false });
  const range = { min: 0, max: 4, step: 0.01 };
  lighting.addBinding(effects, "lightmap", { label: "Lightmap", ...range });
  lighting.addBinding(effects, "specular", { label: "Specular", ...range });
  lighting.addBinding(effects, "other_crts", { label: "Other CRTs", ...range });
  lighting.addBinding(effects, "light_enabled", { label: "Dust light" });
  lighting.addBinding(effects, "light_strength", { label: "Strength", ...range, max: 5 });
  lighting.addBinding(effects, "light_radius", {
    label: "Radius (m)",
    ...range,
    min: 0.25,
    max: 5,
  });

  fog.addBinding(effects, "fog_enabled", { label: "Enabled" });
  fog.addBinding(effects, "fog_density", { label: "Density", min: 0, max: 0.2, step: 0.001 });
  fog.addBinding(effects, "screen_beams", { label: "CRT beams", ...range, max: 5 });
  fog.addBinding(effects, "particle_scatter", { label: "Scatter", ...range, max: 5 });
  fog.addBinding(effects, "fog_speed", { label: "Speed", ...range });

  const display = window.matchMedia("(dynamic-range: high)");
  const hdrCanvas = scene.hdrCanvas();
  const defaultHdr = () => defaults.hdr_output && hdrCanvas && display.matches;
  effects.hdr_output = defaultHdr();
  const hdr = post.addBinding(effects, "hdr_output", {
    label: "Output",
    options: { HDR: true, SDR: false },
    disabled: !hdrCanvas,
  });
  const peak = post.addBinding(effects, "hdr_peak", {
    label: "HDR peak ×",
    min: 1,
    max: 6,
    step: 0.1,
    disabled: !effects.hdr_output,
  });
  hdr.on("change", () => {
    peak.disabled = !effects.hdr_output;
  });
  display.addEventListener(
    "change",
    () => {
      effects.hdr_output = defaultHdr();
      hdr.refresh();
      peak.disabled = !effects.hdr_output;
      applyEffects();
    },
    { signal },
  );
  post.addBinding(effects, "bloom_enabled", { label: "HDR bloom" });
  post.addBinding(effects, "bloom_intensity", { label: "Intensity", ...range, max: 1 });
  post.addBinding(effects, "bloom_radius", { label: "Radius", ...range, max: 1 });
  post.addBinding(effects, "bloom_threshold", { label: "Threshold", ...range });
  post.addBinding(effects, "exposure", { label: "Exposure", ...range, min: 0.01 });
  post.addBinding(effects, "grain", { label: "Film grain", min: 0, max: 0.2, step: 0.001 });
  post
    .addBinding({ show: !fpsLabel.hidden }, "show", { label: "Show FPS" })
    .on("change", ({ value }) => {
      fpsLabel.hidden = !value;
    });
  for (const folder of [lighting, fog, post]) folder.on("change", applyEffects);
  applyEffects();
}

function bindFluidHover(scene: ExperimentApp) {
  const leave = () => scene.leave();
  canvas.addEventListener(
    "pointermove",
    (event) => {
      if (event.pointerType !== "mouse" || event.buttons !== 0) return leave();
      const { left, top, width, height } = canvas.getBoundingClientRect();
      scene.hover(event.clientX - left, event.clientY - top, width, height);
    },
    { signal },
  );
  for (const type of ["pointerleave", "pointercancel", "lostpointercapture"]) {
    canvas.addEventListener(type, leave, { signal, passive: true });
  }
  window.addEventListener("blur", leave, { signal });
  window.addEventListener("resize", leave, { signal });
}

async function onKeyDown(event: KeyboardEvent) {
  const key = event.key.toLowerCase();
  if (
    !pane ||
    (key !== "f" && key !== "h") ||
    event.repeat ||
    event.isComposing ||
    event.metaKey ||
    event.ctrlKey ||
    event.altKey ||
    event.shiftKey ||
    (event.target instanceof HTMLElement &&
      (event.target.isContentEditable ||
        event.target.matches("input:not([type=checkbox]), textarea")))
  ) {
    return;
  }

  event.preventDefault();
  if (key === "h") {
    pane.hidden = !pane.hidden;
    return;
  }
  try {
    if (document.fullscreenElement) await document.exitFullscreen();
    else await document.documentElement.requestFullscreen();
  } catch (error) {
    if (signal.aborted) return;
    console.warn("Abandoned Theater fullscreen:", error);
    status.textContent = "Fullscreen unavailable here. Try opening this page in Chrome.";
    status.hidden = false;
    clearTimeout(statusTimeout);
    statusTimeout = window.setTimeout(() => {
      status.hidden = true;
    }, 3500);
  }
}

async function asset(file: string) {
  const response = await fetch(import.meta.env.BASE_URL + file, { signal });
  if (!response.ok) throw new Error(`Unable to load ${file} (HTTP ${response.status})`);
  return response;
}

async function bytes(file: string) {
  const response = await asset(file);
  return new Uint8Array(await response.arrayBuffer());
}

async function start() {
  if (!("gpu" in navigator)) {
    throw new Error("Open this page in a WebGPU-capable browser using localhost or HTTPS.");
  }
  const response = await asset("crt_screens.json");
  const text = await response.text();
  const metadata: Metadata = JSON.parse(text);
  const [glb, lightmap] = await Promise.all([
    bytes("abandoned_theater.glb"),
    bytes(metadata.lightmap.file),
    init(),
  ]);
  if (signal.aborted) return;
  status.textContent = "Preparing scene…";
  const scene = await ExperimentApp.create(canvas, glb, lightmap, text);
  if (signal.aborted) {
    scene.free();
    return;
  }
  app = scene;
  detachInput = bindOrbitInput(canvas, scene);
  bindFluidHover(scene);
  setupControls(scene, metadata.cameras);
  window.addEventListener("keydown", onKeyDown, { signal });
  status.hidden = true;

  function frame(timestampMs: number) {
    try {
      if (output.portrait) scene.resize(1080, 1920, 1);
      else scene.resize(canvas.clientWidth, canvas.clientHeight, window.devicePixelRatio);
      scene.frame(timestampMs);
      fps.tick(timestampMs);
      animationFrame = requestAnimationFrame(frame);
    } catch (error) {
      reportError(error);
    }
  }
  animationFrame = requestAnimationFrame(frame);
}

window.addEventListener(
  "pagehide",
  (event) => {
    if (!event.persisted) dispose();
  },
  { signal },
);
import.meta.hot?.dispose(dispose);
void start().catch(reportError);
