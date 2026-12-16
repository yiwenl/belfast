import { Pane } from "tweakpane";
import type { ExperimentApp } from "../pkg/experiment";
import { buildPatternAtlas, paletteColorHex } from "./materials";
import { COLOR_PRESETS } from "./palettes";

export type CanvasSize = "full" | "1080x1920";

export function createControls(
  app: ExperimentApp,
  onError: (error: unknown) => void,
  onCanvasSizeChange: (size: CanvasSize) => void,
  initialCanvasSize: CanvasSize = "full",
) {
  const canvas: { size: CanvasSize } = { size: initialCanvasSize };
  const palette = { preset: 0, background: 0, backgroundHex: "" };
  const materials = { ratio: 50, scale: 1 };
  const paletteHex = (index: number) =>
    paletteColorHex(COLOR_PRESETS[palette.preset].colors, index).toUpperCase();
  const colorWeights = [10, 60, 20, 10].map((weight, index) => ({
    color: paletteHex(index),
    weight,
  }));
  palette.backgroundHex = paletteHex(palette.background);
  const filament = {
    originX: 0,
    originY: 0.1,
    originZ: 0,
    ringRadius: 1.65,
    coreRadius: 0.24,
    updraft: 0.32,
    xzDrift: 0.14,
    strength: 1.9,
    circulation: 0.1,
    lifetime: 18,
  };
  const debug = { vortex: false };
  const mouseFluid = {
    enabled: true,
    mouseStrength: 13,
    brushRadius: 0.15,
    influence: 2.1,
    volumeSize: 24,
    velocityRetention: 0.985,
    pressureRetention: 0.985,
    pressureIterations: 20,
    vorticity: 2,
    hitRadius: 3.5,
    hitHeight: 20,
  };
  const trail = { count: 4352, length: 410, thickness: 1 };
  const billboard = {
    enabled: false,
    count: 8192,
    size: 0.035,
    speed: 1,
    castShadow: true,
    receiveShadow: true,
  };
  const motion = { speed: 4.7 };
  const lighting = { brightness: 1.16, shadowStrength: 1 };
  const voxelOcclusion = { enabled: true, strength: 1.5 };
  const voxelDebug = { mode: 0 };
  const post = {
    aoEnabled: true,
    aoIntensity: 1,
    aoRadius: 0.3,
    aoBias: 0.006,
    aoPower: 0.85,
    dofEnabled: true,
    autoFocus: true,
    focus: 28,
    aperture: 0.012,
    maxBlur: 5,
    contrast: 1.09,
    grainEnabled: true,
    grainStrength: 0.04,
    grainSize: 1.5,
  };
  const guarded = (update: () => void) => () => {
    try {
      update();
    } catch (error) {
      onError(error);
    }
  };
  const applyFilament = guarded(() => {
    app.setFilament(
      new Float32Array([
        filament.originX,
        filament.originY,
        filament.originZ,
        filament.ringRadius,
        filament.coreRadius,
        filament.updraft,
        filament.xzDrift,
        filament.strength,
        filament.circulation,
        filament.lifetime,
      ]),
    );
  });
  const applyMouseFluid = guarded(() => {
    app.setMouseFluid(
      new Float32Array([
        Number(mouseFluid.enabled),
        mouseFluid.mouseStrength,
        mouseFluid.brushRadius,
        mouseFluid.influence,
        mouseFluid.volumeSize,
        mouseFluid.velocityRetention,
        mouseFluid.pressureRetention,
        mouseFluid.pressureIterations,
        mouseFluid.vorticity,
        mouseFluid.hitRadius,
        mouseFluid.hitHeight,
      ]),
    );
  });
  const applyTrail = guarded(() => app.setTrail(trail.length, trail.thickness));
  const applyMaterials = () => app.setTrailMaterials(materials.ratio / 100, materials.scale);
  const applyParticleCount = guarded(() => app.setParticleCount(trail.count));
  const applyBillboards = guarded(() => {
    app.setBillboards(
      new Float32Array([
        Number(billboard.enabled),
        billboard.count,
        billboard.size,
        billboard.speed,
        Number(billboard.castShadow),
        Number(billboard.receiveShadow),
      ]),
    );
  });
  const applyVoxelOcclusion = guarded(() =>
    app.setVoxelOcclusion(voxelOcclusion.enabled, voxelOcclusion.strength),
  );
  const applyVoxelDebug = guarded(() => app.setVoxelDebug(voxelDebug.mode));
  const applyPost = guarded(() => {
    app.setPostProcessing(
      new Float32Array([
        Number(post.aoEnabled),
        post.aoIntensity,
        post.aoRadius,
        post.aoBias,
        post.aoPower,
        Number(post.dofEnabled),
        Number(post.autoFocus),
        post.focus,
        post.aperture,
        post.maxBlur,
        post.contrast,
        Number(post.grainEnabled),
        post.grainStrength,
        post.grainSize,
      ]),
    );
  });

  app.setPatternAtlas(buildPatternAtlas());
  applyMaterials();
  const pane = new Pane({ title: "Ribbon 04", expanded: window.innerWidth > 600 });
  const applyPalette = (background: number) => {
    const colors = COLOR_PRESETS[palette.preset].colors;
    app.setPalette(new Float32Array(colors), background, Math.random());
    palette.background = background;
    palette.backgroundHex = paletteHex(background);
    colorWeights.forEach((entry, index) => {
      entry.color = paletteHex(index);
    });
    pane.refresh();
  };
  pane
    .addBinding(canvas, "size", {
      label: "Canvas size",
      options: { "1080 × 1920": "1080x1920", "Full browser": "full" },
    })
    .on(
      "change",
      guarded(() => onCanvasSizeChange(canvas.size)),
    );
  pane
    .addBinding(palette, "preset", {
      label: "Color preset",
      options: Object.fromEntries(COLOR_PRESETS.map((preset, index) => [preset.name, index])),
    })
    .on(
      "change",
      guarded(() => applyPalette(Math.floor(Math.random() * 4))),
    );

  pane.addButton({ title: "Reshuffle" }).on(
    "click",
    guarded(() => applyPalette((palette.background + 1 + Math.floor(Math.random() * 3)) % 4)),
  );
  pane
    .addBinding(materials, "ratio", { label: "Pattern ratio (%)", min: 0, max: 100, step: 1 })
    .on("change", guarded(applyMaterials));
  pane
    .addBinding(materials, "scale", { label: "Pattern scale ×", min: 0.25, max: 4, step: 0.05 })
    .on("change", guarded(applyMaterials));

  const colors = pane.addFolder({ title: "Palette weights", expanded: false });
  colors
    .addBinding(palette, "backgroundHex", { label: "Background", disabled: true })
    .element.classList.add("palette-color-preview");
  colorWeights.forEach((entry, index) => {
    colors
      .addBinding(entry, "color", { label: `Color ${index + 1}`, disabled: true })
      .element.classList.add("palette-color-preview");
    colors
      .addBinding(entry, "weight", { label: `Weight ${index + 1}`, min: 0, max: 100, step: 1 })
      .on(
        "change",
        guarded(() =>
          app.setColorWeights(new Float32Array(colorWeights.map(({ weight }) => weight))),
        ),
      );
  });

  const light = pane.addFolder({ title: "Lighting" });
  light
    .addBinding(lighting, "shadowStrength", {
      label: "PCF shadow ×",
      min: 0,
      max: 3,
      step: 0.01,
    })
    .on(
      "change",
      guarded(() => app.setLighting(lighting.brightness, lighting.shadowStrength)),
    );

  const voxel = light.addFolder({ title: "Voxel occlusion" });
  voxel
    .addBinding(voxelOcclusion, "enabled", { label: "Enabled" })
    .on("change", applyVoxelOcclusion);
  voxel
    .addBinding(voxelOcclusion, "strength", {
      label: "Strength",
      min: 0,
      max: 3,
      step: 0.01,
    })
    .on("change", applyVoxelOcclusion);
  voxel
    .addBinding(voxelDebug, "mode", {
      label: "Debug view",
      options: { Normal: 0, "Density voxels": 1, Occlusion: 2 },
    })
    .on("change", applyVoxelDebug);

  const filaments = pane.addFolder({ title: "Filament", expanded: false });
  filaments.addBinding(debug, "vortex", { label: "Debug vortex" }).on(
    "change",
    guarded(() => app.setVortexDebug(debug.vortex)),
  );
  for (const [key, label, min, max, step] of [
    ["originX", "Origin X", -2, 2, 0.01],
    ["originY", "Origin Y", 0, 3, 0.01],
    ["originZ", "Origin Z", -2, 2, 0.01],
    ["ringRadius", "Ring radius", 0.1, 3, 0.01],
    ["coreRadius", "Core radius", 0.02, 1, 0.01],
    ["updraft", "Updraft", 0, 1, 0.01],
    ["xzDrift", "XZ drift", 0, 0.5, 0.01],
    ["strength", "Strength", 0, 5, 0.01],
    ["circulation", "Circulation", 0, 0.3, 0.001],
    ["lifetime", "Lifetime (s)", 1, 30, 0.1],
  ] as const) {
    filaments.addBinding(filament, key, { label, min, max, step }).on("change", applyFilament);
  }

  const fluid = pane.addFolder({ title: "Mouse fluid 3D", expanded: false });
  fluid.addBinding(mouseFluid, "enabled", { label: "Enabled" });
  for (const [key, label, min, max, step] of [
    ["mouseStrength", "Mouse force", 0, 40, 0.5],
    ["brushRadius", "Brush radius", 0.01, 0.3, 0.005],
    ["influence", "Influence ×", 0, 5, 0.05],
    ["volumeSize", "Volume size", 8, 80, 1],
    ["hitRadius", "Hit radius", 0.5, 12, 0.1],
    ["hitHeight", "Hit height", 1, 40, 0.5],
    ["velocityRetention", "Flow persistence", 0, 1, 0.001],
    ["pressureRetention", "Pressure persistence", 0, 1, 0.001],
    ["pressureIterations", "Pressure steps", 1, 80, 1],
    ["vorticity", "Vorticity", 0, 30, 0.1],
  ] as const) {
    fluid.addBinding(mouseFluid, key, { label, min, max, step });
  }
  fluid.on("change", applyMouseFluid);
  fluid.addButton({ title: "Clear fluid" }).on(
    "click",
    guarded(() => app.clearFluid()),
  );

  const trails = pane.addFolder({ title: "Trail" });
  trails
    .addBinding(trail, "count", { label: "Particle count", min: 128, max: 8192, step: 64 })
    .on("change", (event) => {
      if (event.last) applyParticleCount();
    });
  trails
    .addBinding(trail, "length", { label: "Length (samples)", min: 3, max: 800, step: 1 })
    .on("change", applyTrail);
  trails
    .addBinding(trail, "thickness", { label: "Thickness", min: 0.1, max: 5, step: 0.01 })
    .on("change", applyTrail);
  trails.addBinding(motion, "speed", { label: "Flow speed ×", min: 0.25, max: 8, step: 0.05 }).on(
    "change",
    guarded(() => app.setParticleSpeed(motion.speed)),
  );

  const billboards = pane.addFolder({ title: "Billboard particles", expanded: false });
  billboards.addBinding(billboard, "enabled", { label: "Enabled" }).on("change", applyBillboards);
  billboards
    .addBinding(billboard, "count", { label: "Particle count", min: 128, max: 65536, step: 128 })
    .on("change", (event) => {
      if (event.last) applyBillboards();
    });
  billboards
    .addBinding(billboard, "size", { label: "Size (radius)", min: 0.005, max: 0.2, step: 0.005 })
    .on("change", applyBillboards);
  billboards
    .addBinding(billboard, "speed", { label: "Flow speed ×", min: 0, max: 4, step: 0.05 })
    .on("change", applyBillboards);
  billboards
    .addBinding(billboard, "castShadow", { label: "Cast shadow" })
    .on("change", applyBillboards);
  billboards
    .addBinding(billboard, "receiveShadow", { label: "Receive shadow" })
    .on("change", applyBillboards);

  const postProcessing = pane.addFolder({ title: "Post-processing" });
  postProcessing
    .addBinding(lighting, "brightness", {
      label: "Brightness ×",
      min: 0.25,
      max: 2,
      step: 0.01,
    })
    .on(
      "change",
      guarded(() => app.setLighting(lighting.brightness, lighting.shadowStrength)),
    );
  postProcessing
    .addBinding(post, "contrast", { label: "Contrast ×", min: 0, max: 2, step: 0.01 })
    .on("change", applyPost);

  const dof = postProcessing.addFolder({ title: "DOF", expanded: false });
  dof.addBinding(post, "dofEnabled", { label: "Enabled" });
  const autoFocus = dof.addBinding(post, "autoFocus", { label: "Auto focus" });
  const focus = dof.addBinding(post, "focus", {
    label: "Focus distance",
    min: 0.1,
    max: 60,
    step: 0.1,
    disabled: post.autoFocus,
  });
  autoFocus.on("change", () => {
    focus.disabled = post.autoFocus;
  });
  dof.addBinding(post, "aperture", { label: "Aperture", min: 0, max: 0.1, step: 0.001 });
  dof.addBinding(post, "maxBlur", { label: "Max blur (px)", min: 0, max: 24, step: 0.5 });
  dof.on("change", applyPost);

  const ao = postProcessing.addFolder({ title: "SSAO", expanded: false });
  ao.addBinding(post, "aoEnabled", { label: "Enabled" });
  for (const [key, label, min, max, step] of [
    ["aoIntensity", "Intensity", 0, 3, 0.05],
    ["aoRadius", "Radius", 0.02, 2, 0.01],
    ["aoBias", "Bias", 0, 0.1, 0.001],
    ["aoPower", "Power", 0.25, 4, 0.05],
  ] as const) {
    ao.addBinding(post, key, { label, min, max, step });
  }
  ao.on("change", applyPost);

  const grain = postProcessing.addFolder({ title: "Film grain", expanded: false });
  grain.addBinding(post, "grainEnabled", { label: "Enabled" });
  grain.addBinding(post, "grainStrength", { label: "Strength", min: 0, max: 0.3, step: 0.005 });
  grain.addBinding(post, "grainSize", { label: "Size (px)", min: 1, max: 4, step: 0.1 });
  grain.on("change", applyPost);
  return pane;
}
