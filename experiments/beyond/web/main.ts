import init, { ExperimentApp } from "../pkg/experiment";
import { Pane } from "tweakpane";
import type { BindingApi, FolderApi } from "@tweakpane/core";
import { bindOrbitInput } from "./input";
import { bindKineticWindow, type KineticMode } from "./kinetic-window";
import { generateTerrain } from "./terrain";
import { DEFAULT_HASH, newHash } from "./hash";
import { download, savePng } from "./export";
import "./style.css";

const canvas = document.querySelector<HTMLCanvasElement>("canvas")!;
const quickControls = document.querySelector<HTMLElement>("#quick-controls")!;
const quickMode = document.querySelector<HTMLSelectElement>("#quick-mode")!;
const fpsReadout = document.querySelector<HTMLElement>("#fps")!;
const fullControls = document.querySelector<HTMLElement>("#controls")!;
const url = new URL(location.href);
const requestedSteps = Number(url.searchParams.get("steps") ?? 2400);
const cameraDefaults = {
  yaw: -24.475147247314453,
  pitch: 4.262268543243408,
  distance: 28,
  fov: 42,
  orthoBound: 5.9066667556762695,
};
const values = {
  renderScale: 1.5,
  seed: url.searchParams.get("seed") || DEFAULT_HASH,
  rangeMode: 0,
  height: 2.8,
  width: 0.5,
  rounding: 0,
  levels: 3,
  direction: -145,
  noise: 0.095,
  noiseFloor: 0.1,
  scale: 1,
  inertia: 0.15,
  capacity: 5,
  erosion: 0.8,
  deposition: 0.22,
  evaporation: 0.015,
  gravity: 4,
  water: 1,
  lifetime: 200,
  settling: 0.2,
  repose: 0.18,
  paused: url.searchParams.get("paused") === "1",
  speed: 6,
  iterations: Number.isFinite(requestedSteps)
    ? Math.max(0, Math.min(50000, Math.floor(requestedSteps)))
    : 2400,
  before: false,
  lightYaw: -74,
  lightPitch: 17,
  roughness: 1,
  envGain: 1.3,
  metallic: 0,
  shadows: false,
  meshColor: "#999999",
  detailHeight: true,
  heightIntensity: 0.098,
  heightUvScale: 0.85,
  microDetail: 0.81,
  windowX: 0,
  windowY: 1.5,
  windowZ: 0,
  windowWidth: 5.5,
  windowHeight: 3.5,
  areaIntensity: 8.3,
  areaShadows: true,
  fastAreaShadows: true,
  fog: true,
  fogHalfResolution: true,
  fogIntensity: 0.066,
  fogSpeed: 0.019,
  fogFrequency: 2.05,
  fogSpread: 15,
  heightmap: false,
  debugView: 0,
  debugGain: 1.6,
  ...cameraDefaults,
  orthographic: true,
};
let app: ExperimentApp | undefined;
let pane: Pane | undefined;
let statusFolder: FolderApi | undefined;
const feedback = { status: "Loading WebGPU…", steps: 0, fps: 0, error: "" };
let detach: (() => void) | undefined;
let frameId = 0;
let disposed = false;
let pendingPng = false;
let pendingHeights = false;
let refreshingCamera = false;
let fingertipCorners: Float32Array | null = null;
const cameraBindings: BindingApi[] = [];
const trackedWindowBindings: BindingApi[] = [];
const listeners = new AbortController();
const kinetic = {
  mode: "off" as KineticMode,
  xSpan: 12,
  offsetX: 0,
  widthScale: 1,
  fingertipScale: 1.5,
  smoothing: 0.18,
};
const dust = {
  enabled: false,
  count: 250000,
  intensity: 0.28,
  radius: 0.009,
  speed: 0.03,
  spread: 1.35,
};
const post = {
  ao: false,
  aoIntensity: 0.6,
  aoRadius: 0.35,
  aoBias: 0.015,
  aoPower: 1.5,
  dof: true,
  focus: 28,
  aperture: 0.025,
  maxBlur: 12,
  bloom: false,
  bloomIntensity: 0.08,
  bloomRadius: 0.7,
  bloomThreshold: 0.65,
  grain: true,
  grainIntensity: 0.12,
  grainSize: 1,
};
const kineticInput = bindKineticWindow(
  kinetic,
  (x, width) => {
    values.windowX = x;
    values.windowWidth = width;
    applyWindow();
  },
  (xy) => {
    fingertipCorners = xy;
    applyWindow();
  },
);

function message(text: string) {
  feedback.status = text;
}
function showFullControls(show: boolean) {
  fullControls.hidden = !show;
  quickControls.hidden = show;
}
function fail(error: unknown) {
  feedback.error = error instanceof Error ? error.message : String(error);
  message("Unable to render");
  if (statusFolder) {
    statusFolder.expanded = true;
    showFullControls(true);
  }
  pane?.refresh();
  console.error(error);
}
function applyView() {
  const mesh = Number.parseInt(values.meshColor.slice(1), 16);
  app?.setView(
    new Float32Array([
      values.lightYaw,
      values.lightPitch,
      +values.shadows,
      +values.heightmap,
      values.debugView,
      values.debugGain,
      +values.before,
      values.height,
      values.speed,
      values.iterations,
      values.roughness,
      values.envGain,
      values.metallic,
      ((mesh >> 16) & 255) / 255,
      ((mesh >> 8) & 255) / 255,
      (mesh & 255) / 255,
      values.areaIntensity,
      +values.areaShadows,
      +values.fastAreaShadows,
      +values.detailHeight,
      values.heightIntensity,
      values.heightUvScale,
      +values.fog,
      values.fogIntensity,
      values.fogSpeed,
      values.fogFrequency,
      values.fogSpread,
      values.microDetail,
      +values.fogHalfResolution,
    ]),
  );
  app?.setPaused(values.paused);
}
function applyWindow() {
  if (fingertipCorners) {
    app?.setWindowCorners(fingertipCorners, values.windowZ);
    return;
  }
  app?.setWindow(
    values.windowX,
    values.windowY,
    values.windowZ,
    values.windowWidth,
    values.windowHeight,
  );
}
function applyPost() {
  app?.setPostProcessing(
    new Float32Array([
      +post.ao,
      post.aoIntensity,
      post.aoRadius,
      post.aoBias,
      post.aoPower,
      +post.dof,
      post.focus,
      post.aperture,
      post.maxBlur,
      +post.bloom,
      post.bloomIntensity,
      post.bloomRadius,
      post.bloomThreshold,
      +post.grain,
      post.grainIntensity,
      post.grainSize,
    ]),
  );
}
function applyKinetic() {
  const digit = kinetic.mode === "local-digit";
  const bodyTracking = kinetic.mode === "websocket" || kinetic.mode === "local-kinect";
  for (const binding of trackedWindowBindings) {
    binding.hidden = digit;
    binding.disabled = bodyTracking && (binding.key === "windowX" || binding.key === "windowWidth");
  }
  if (!digit) fingertipCorners = null;
  kineticInput.setMode(kinetic.mode, values);
  applyWindow();
}
function applyDust() {
  app?.setDust(dust.enabled ? dust.count : 0, dust.intensity, dust.radius, dust.speed, dust.spread);
}
function applyErosion() {
  app?.setErosion(
    new Float32Array([
      values.inertia,
      values.capacity,
      values.erosion,
      values.deposition,
      values.evaporation,
      values.gravity,
      values.water,
      values.lifetime,
      values.settling,
      values.repose,
    ]),
  );
}
function applyProjection() {
  if (!refreshingCamera) app?.setProjection(values.orthographic, values.fov, values.orthoBound);
}
function applyCamera() {
  if (!refreshingCamera) app?.setCamera(values.yaw, values.pitch, values.distance);
}
function reset() {
  if (!app) return;
  const { heights, seeds } = generateTerrain(values);
  app.resetTerrain(heights, seeds);
  applyView();
  applyErosion();
  const next = new URL(location.href);
  next.searchParams.set("seed", values.seed);
  history.replaceState(null, "", next);
  message("Seeded terrain regenerated");
}
function filename(extension: string, steps: number, seed = values.seed) {
  return `beyond-${seed.replace(/[^a-z0-9_-]/gi, "").slice(0, 18)}-${steps}.${extension}`;
}
function capturePng() {
  pendingPng = true;
}
async function saveHeights() {
  if (!app) return;
  try {
    const settings = {
      ...values,
      windowCorners: fingertipCorners ? Array.from(fingertipCorners) : undefined,
      kinetic: { ...kinetic },
      post: { ...post, dust: { ...dust } },
      steps: app.steps(),
      camera: Array.from(app.cameraState()),
    };
    const data = (await app.readHeights()) as Float32Array;
    if (disposed) return;
    download(
      new Blob(
        [
          JSON.stringify({
            settings,
            channels: ["height", "initial", "soil", "erosion"],
            data: Array.from(data),
          }),
        ],
        { type: "application/json" },
      ),
      filename("json", settings.steps, settings.seed),
    );
    message("Height data saved");
  } catch (error) {
    fail(error);
  }
}

function createPane() {
  pane = new Pane({
    title: "Beyond",
    container: fullControls,
  });
  pane.addBinding(values, "renderScale", {
    label: "Render scale",
    options: { "1×": 1, "1.5×": 1.5, "2×": 2 },
  });
  pane.addBinding(values, "fogHalfResolution", { label: "Half-res fog" }).on("change", applyView);
  pane.addBinding(feedback, "fps", { label: "FPS", readonly: true, interval: 250 });
  const aperture = pane.addFolder({ title: "Window" });
  for (const [key, label, min, max, step] of [
    ["windowWidth", "Width", 0.25, 12, 0.05],
    ["windowHeight", "Height", 0.25, 6, 0.05],
    ["windowX", "Position X", -6, 6, 0.05],
    ["windowY", "Position Y", -1, 6, 0.05],
    ["windowZ", "Position Z", -6, 6, 0.05],
  ] as const) {
    const binding = aperture
      .addBinding(values, key, { label, min, max, step })
      .on("change", applyWindow);
    if (key !== "windowZ") trackedWindowBindings.push(binding);
  }
  aperture
    .addBinding(values, "areaIntensity", { label: "Light intensity", min: 0, max: 20, step: 0.1 })
    .on("change", applyView);
  aperture.addBinding(values, "areaShadows", { label: "Light shadows" }).on("change", applyView);
  aperture
    .addBinding(values, "fastAreaShadows", { label: "Fast area shadows" })
    .on("change", applyView);

  const tracking = pane.addFolder({ title: "Kinetic window" });
  const modes = {
    Off: "off",
    WebSocket: "websocket",
    "Local camera - Digit": "local-digit",
    "Local camera - Kinect": "local-kinect",
  } satisfies Record<string, KineticMode>;
  quickMode.replaceChildren(
    ...Object.entries(modes)
      .filter(([, mode]) => mode !== "websocket")
      .map(([label, mode]) => new Option(label, mode)),
  );
  // An active WebSocket mode appears as a read-only selection in the compact view.
  const activeSocket = new Option("WebSocket", modes.WebSocket);
  activeSocket.disabled = true;
  activeSocket.hidden = true;
  const trackingMode = tracking.addBinding(kinetic, "mode", {
    label: "Mode",
    options: modes,
  });
  const fingertipScale = tracking.addBinding(kinetic, "fingertipScale", {
    label: "Fingertip scale",
    min: 0.5,
    max: 3,
    step: 0.05,
    hidden: kinetic.mode !== "local-digit",
  });
  trackingMode.on("change", () => {
    if (kinetic.mode === "websocket") quickMode.add(activeSocket);
    else activeSocket.remove();
    quickMode.value = kinetic.mode;
    fingertipScale.hidden = kinetic.mode !== "local-digit";
    applyKinetic();
  });
  quickMode.addEventListener(
    "change",
    () => {
      kinetic.mode = quickMode.value as KineticMode;
      trackingMode.refresh();
    },
    { signal: listeners.signal },
  );
  for (const [key, label, min, max, step] of [
    ["xSpan", "X span", 1, 24, 0.1],
    ["offsetX", "X offset", -6, 6, 0.05],
    ["widthScale", "Width scale", 0.1, 3, 0.05],
    ["smoothing", "Smoothing (s)", 0, 1, 0.01],
  ] as const)
    tracking.addBinding(kinetic, key, { label, min, max, step });
  tracking.addBinding(kineticInput.status, "connection", {
    label: "Status",
    readonly: true,
    interval: 250,
  });
  tracking.addBinding(kineticInput.status, "hands", {
    label: "Tracked hands",
    readonly: true,
    interval: 250,
  });

  const fog = pane.addFolder({ title: "Volumetric fog" });
  fog.addBinding(values, "fog", { label: "Enabled" }).on("change", applyView);
  for (const [key, label, min, max, step] of [
    ["fogIntensity", "Intensity", 0, 0.1, 0.001],
    ["fogSpeed", "Speed", 0, 0.1, 0.001],
    ["fogFrequency", "Noise frequency", 0.2, 3, 0.05],
    ["fogSpread", "Spread (°)", 0, 45, 1],
  ] as const)
    fog.addBinding(values, key, { label, min, max, step }).on("change", applyView);

  const effects = pane.addFolder({ title: "Post-processing" });
  const ao = effects.addFolder({ title: "Ambient occlusion", expanded: false });
  ao.addBinding(post, "ao", { label: "Enabled" }).on("change", applyPost);
  for (const [key, label, min, max, step] of [
    ["aoIntensity", "Intensity", 0, 2, 0.05],
    ["aoRadius", "Radius", 0.02, 2, 0.01],
    ["aoBias", "Bias", 0, 0.1, 0.001],
    ["aoPower", "Power", 0.5, 4, 0.05],
  ] as const)
    ao.addBinding(post, key, { label, min, max, step }).on("change", applyPost);

  const dof = effects.addFolder({ title: "Depth of field", expanded: false });
  dof.addBinding(post, "dof", { label: "Enabled" }).on("change", applyPost);
  for (const [key, label, min, max, step] of [
    ["focus", "Focus distance", 0.1, 80, 0.1],
    ["aperture", "Aperture", 0, 0.1, 0.001],
    ["maxBlur", "Max blur (px)", 0, 32, 1],
  ] as const)
    dof.addBinding(post, key, { label, min, max, step }).on("change", applyPost);

  const motes = effects.addFolder({ title: "Light particles", expanded: false });
  motes.addBinding(dust, "enabled", { label: "Enabled" }).on("change", applyDust);
  for (const [key, label, min, max, step] of [
    ["count", "Count", 0, 250000, 4000],
    ["intensity", "Intensity", 0, 1.5, 0.01],
    ["radius", "Grain radius", 0.002, 0.04, 0.001],
    ["spread", "Leak spread", 0.2, 6, 0.05],
    ["speed", "Drift speed", 0, 0.2, 0.002],
  ] as const)
    motes.addBinding(dust, key, { label, min, max, step }).on("change", applyDust);

  const bloom = effects.addFolder({ title: "Bloom", expanded: false });
  bloom.addBinding(post, "bloom", { label: "Enabled" }).on("change", applyPost);
  for (const [key, label, min, max, step] of [
    ["bloomIntensity", "Intensity", 0, 0.3, 0.005],
    ["bloomRadius", "Radius", 0, 1, 0.01],
    ["bloomThreshold", "Threshold", 0, 1, 0.01],
  ] as const)
    bloom.addBinding(post, key, { label, min, max, step }).on("change", applyPost);

  const grain = effects.addFolder({ title: "Film grain", expanded: false });
  grain.addBinding(post, "grain", { label: "Enabled" }).on("change", applyPost);
  for (const [key, label, min, max, step] of [
    ["grainIntensity", "Intensity", 0, 0.35, 0.005],
    ["grainSize", "Grain size", 1, 4, 0.1],
  ] as const)
    grain.addBinding(post, key, { label, min, max, step }).on("change", applyPost);

  const mountain = pane.addFolder({ title: "Mountain range", expanded: false });
  const ridgeBindings: BindingApi[] = [];
  mountain
    .addBinding(values, "rangeMode", {
      label: "Initial shape",
      options: { "Lateral range": 0, "Radial range": 1, Noise: 2 },
    })
    .on("change", (event) => {
      for (const binding of ridgeBindings) binding.hidden = values.rangeMode === 2;
      if (event.last) reset();
    });
  mountain.addBinding(values, "seed", { label: "Seed / fxhash" }).on("change", (event) => {
    if (event.last) reset();
  });
  for (const [key, label, min, max, step] of [
    ["height", "Height", 0.8, 4.5, 0.05],
    ["width", "Ridge width", 0.15, 0.5, 0.01],
    ["scale", "Scale", 0.5, 2, 0.05],
    ["rounding", "Ridge rounding", 0, 0.3, 0.01],
    ["levels", "Branch levels", 1, 5, 1],
    ["direction", "Direction", -180, 180, 1],
    ["noise", "Surface noise", 0, 0.35, 0.005],
    ["noiseFloor", "Noise floor", 0, 0.4, 0.01],
  ] as const) {
    const binding = mountain
      .addBinding(values, key, { label, min, max, step })
      .on("change", (event) => {
        if (event.last) reset();
      });
    if (key === "width" || key === "rounding" || key === "levels") ridgeBindings.push(binding);
  }
  mountain.addButton({ title: "New seed" }).on("click", () => {
    values.seed = newHash();
    pane?.refresh();
    reset();
  });
  mountain.addButton({ title: "Reset same seed" }).on("click", reset);

  const simulation = pane.addFolder({ title: "Erosion", expanded: false });
  simulation.addBinding(values, "paused", { label: "Paused" }).on("change", applyView);
  simulation
    .addBinding(values, "iterations", { label: "Stop at step", min: 0, max: 50000, step: 1 })
    .on("change", applyView);
  simulation
    .addBinding(values, "speed", { label: "Steps / frame", min: 1, max: 16, step: 1 })
    .on("change", applyView);
  simulation.addButton({ title: "Single batch" }).on("click", () => app?.advance(values.speed));
  const physics = simulation.addFolder({ title: "Water & sediment", expanded: false });
  for (const [key, label, min, max, step] of [
    ["inertia", "Inertia", 0, 0.95, 0.01],
    ["capacity", "Carry capacity", 0.1, 12, 0.1],
    ["erosion", "Erode rate", 0, 0.8, 0.01],
    ["deposition", "Deposit rate", 0.01, 1, 0.01],
    ["evaporation", "Evaporation", 0.001, 0.08, 0.001],
    ["gravity", "Gravity", 0.1, 12, 0.1],
    ["water", "Water / drop", 0.1, 3, 0.1],
    ["lifetime", "Max lifetime", 20, 400, 1],
    ["settling", "Soil settling", 0, 0.25, 0.01],
    ["repose", "Soil slope", 0, 0.6, 0.01],
  ] as const)
    physics.addBinding(values, key, { label, min, max, step }).on("change", applyErosion);
  simulation.addButton({ title: "Reset erosion" }).on("click", reset);

  const heightDetail = pane.addFolder({ title: "Terrain detail", expanded: true });
  heightDetail.addBinding(values, "detailHeight", { label: "Enabled" }).on("change", applyView);
  heightDetail
    .addBinding(values, "heightIntensity", {
      label: "Height crags",
      min: 0,
      max: 0.25,
      step: 0.002,
    })
    .on("change", applyView);
  heightDetail
    .addBinding(values, "heightUvScale", { label: "UV scale", min: 0.5, max: 6, step: 0.05 })
    .on("change", applyView);
  heightDetail
    .addBinding(values, "microDetail", { label: "Micro detail", min: 0, max: 2, step: 0.02 })
    .on("change", applyView);

  const lighting = pane.addFolder({ title: "Material & HDR", expanded: false });
  for (const [key, label, min, max, step] of [
    ["envGain", "Environment", 0, 2, 0.05],
    ["lightYaw", "HDR azimuth", -180, 180, 1],
    ["lightPitch", "HDR elevation", 5, 85, 1],
    ["roughness", "Roughness", 0, 1, 0.01],
    ["metallic", "Metallic", 0, 1, 0.01],
  ] as const)
    lighting.addBinding(values, key, { label, min, max, step }).on("change", applyView);
  lighting.addBinding(values, "meshColor", { label: "Material color" }).on("change", applyView);
  lighting.addBinding(values, "shadows", { label: "HDR shadows" }).on("change", applyView);

  const camera = pane.addFolder({ title: "Camera", expanded: false });
  const projection = camera.addBinding(values, "orthographic", { label: "Orthographic" });
  const fov = camera
    .addBinding(values, "fov", {
      label: "FOV (°)",
      min: 25,
      max: 90,
      step: 1,
      hidden: values.orthographic,
    })
    .on("change", applyProjection);
  const bounds = camera
    .addBinding(values, "orthoBound", {
      label: "Bounds ±",
      min: 4.5,
      max: 30,
      step: 0.1,
      hidden: !values.orthographic,
    })
    .on("change", applyProjection);
  const distance = camera
    .addBinding(values, "distance", {
      label: "Distance",
      min: 21,
      max: 40,
      step: 0.5,
      hidden: values.orthographic,
    })
    .on("change", applyCamera);
  cameraBindings.push(bounds, distance);
  for (const [key, label, min, max] of [
    ["yaw", "Orbit", -75, 75],
    ["pitch", "Elevation", 0, 89],
  ] as const)
    cameraBindings.push(
      camera.addBinding(values, key, { label, min, max, step: 1 }).on("change", applyCamera),
    );
  projection.on("change", () => {
    fov.hidden = values.orthographic;
    bounds.hidden = !values.orthographic;
    distance.hidden = values.orthographic;
    applyProjection();
  });
  camera.addButton({ title: "Reset camera" }).on("click", () => {
    Object.assign(values, cameraDefaults);
    app?.resetCamera();
    pane?.refresh();
  });

  const debug = pane.addFolder({ title: "Height map", expanded: false });
  debug.addBinding(values, "before", { label: "Before erosion" }).on("change", applyView);
  debug.addBinding(values, "heightmap", { label: "Show height map" }).on("change", applyView);
  debug
    .addBinding(values, "debugView", {
      label: "Channel",
      options: { Height: 0, Initial: 1, Change: 2, Soil: 3, Erosion: 4 },
    })
    .on("change", applyView);
  debug
    .addBinding(values, "debugGain", { label: "Gain", min: 0.1, max: 10, step: 0.1 })
    .on("change", applyView);
  pane.addButton({ title: "Save PNG" }).on("click", capturePng);
  pane.addButton({ title: "Save height data" }).on("click", () => {
    pendingHeights = true;
  });
  statusFolder = pane.addFolder({ title: "Status", expanded: false });
  for (const key of ["status", "steps", "error"] as const)
    statusFolder.addBinding(feedback, key, {
      readonly: true,
      interval: 250,
    });
}

function dispose() {
  if (disposed) return;
  disposed = true;
  cancelAnimationFrame(frameId);
  listeners.abort();
  kineticInput.dispose();
  detach?.();
  pane?.dispose();
  app?.free();
  app = undefined;
}
async function start() {
  try {
    createPane();
    applyKinetic();
    if (!("gpu" in navigator))
      throw new Error("WebGPU is unavailable. Use a WebGPU browser on localhost or HTTPS.");
    await init();
    if (disposed) return;
    const created = await ExperimentApp.create(canvas);
    if (disposed) {
      created.free();
      return;
    }
    app = created;
    detach = bindOrbitInput(canvas, created);
    reset();
    applyCamera();
    applyProjection();
    applyWindow();
    applyPost();
    applyDust();
    message("Loading environment…");
    const detailPromise = (async () => {
      const res = await fetch(`${import.meta.env.BASE_URL}terrain_detail_4k.png`, {
        signal: listeners.signal,
      });
      if (!res.ok) throw new Error(`Detail map failed to load (${res.status})`);
      const bitmap = await createImageBitmap(await res.blob(), { colorSpaceConversion: "none" });
      try {
        if (disposed) return;
        const off = document.createElement("canvas");
        off.width = bitmap.width;
        off.height = bitmap.height;
        const ctx = off.getContext("2d", { willReadFrequently: true });
        if (!ctx) throw new Error("2D context unavailable for detail map");
        ctx.drawImage(bitmap, 0, 0);
        const image = ctx.getImageData(0, 0, bitmap.width, bitmap.height);
        if (disposed) return;
        created.setDetailMap(
          bitmap.width,
          bitmap.height,
          new Uint8Array(image.data.buffer, image.data.byteOffset, image.data.byteLength),
        );
      } finally {
        bitmap.close();
      }
    })();
    const response = await fetch(`${import.meta.env.BASE_URL}ludwikowice_farmland_2k.hdr`, {
      signal: listeners.signal,
    });
    if (!response.ok) throw new Error(`HDR map failed to load (${response.status})`);
    const environment = await response.arrayBuffer();
    if (disposed) return;
    created.setEnvironment(new Uint8Array(environment));
    applyView();
    void detailPromise.catch((error) => {
      if (!disposed) fail(error);
    });
    let frames = 0;
    let lastMeter = performance.now();
    function frame(now: number) {
      if (disposed) return;
      try {
        created.resize(canvas.clientWidth, canvas.clientHeight, values.renderScale);
        kineticInput.update(now);
        const rendered = created.frame(now);
        frames++;
        if (now - lastMeter > 500) {
          feedback.fps = Math.round((frames * 1000) / (now - lastMeter));
          fpsReadout.textContent = `${feedback.fps} FPS`;
          frames = 0;
          lastMeter = now;
          const camera = created.cameraState();
          refreshingCamera = true;
          [values.yaw, values.pitch, values.distance] = camera;
          values.orthoBound = camera[6];
          for (const binding of cameraBindings) binding.refresh();
          for (const binding of trackedWindowBindings) binding.refresh();
          refreshingCamera = false;
          const steps = created.steps();
          feedback.steps = steps;
          message(
            values.before
              ? "Initial terrain · simulation continues unless paused"
              : values.paused
                ? "Paused"
                : steps >= values.iterations
                  ? "Erosion complete"
                  : "Eroding…",
          );
        }
        if (rendered && pendingPng) {
          pendingPng = false;
          void savePng(canvas, filename("png", created.steps())).then(
            () => message("PNG saved"),
            (error) => fail(error),
          );
        }
        if (rendered && pendingHeights) {
          // Capture settings and heights together after displacement has been submitted.
          pendingHeights = false;
          void saveHeights();
        }
        frameId = requestAnimationFrame(frame);
      } catch (error) {
        fail(error);
      }
    }
    frameId = requestAnimationFrame(frame);
  } catch (error) {
    if (!disposed) fail(error);
  }
}
window.addEventListener(
  "keydown",
  (event) => {
    if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === "s") {
      event.preventDefault();
      capturePng();
    }
    if (event.key !== "/" || event.ctrlKey || event.metaKey || event.altKey || event.isComposing)
      return;
    const target = event.target;
    if (
      target instanceof HTMLElement &&
      (target.isContentEditable || target.matches("input[type=text], textarea"))
    )
      return;
    event.preventDefault();
    if (!event.repeat) showFullControls(fullControls.hidden);
  },
  { signal: listeners.signal },
);
window.addEventListener(
  "pagehide",
  (event) => {
    if (!event.persisted) dispose();
  },
  { signal: listeners.signal },
);
import.meta.hot?.dispose(dispose);
void start();
