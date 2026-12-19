import init, { ExperimentApp } from "../pkg/experiment";
import { createControls, type CanvasSize } from "./controls";
import { createFpsMeter } from "./fps";
import { bindOrbitInput } from "./input";
import "./style.css";

const stage = document.querySelector<HTMLElement>("#stage")!;
const canvas = document.querySelector<HTMLCanvasElement>("canvas")!;
const status = document.querySelector<HTMLElement>("#status")!;
const errorOutput = document.querySelector<HTMLElement>("#error")!;
const fps = createFpsMeter(document.querySelector<HTMLElement>("#fps")!);
let app: ExperimentApp | undefined;
let controls: ReturnType<typeof createControls> | undefined;
let detachInput: (() => void) | undefined;
let detachKeys: (() => void) | undefined;
let canvasSize: CanvasSize = "full";
let animationFrame = 0;
let disposed = false;

function dispose() {
  if (disposed) return;
  disposed = true;
  cancelAnimationFrame(animationFrame);
  fps.dispose();
  detachKeys?.();
  detachInput?.();
  document.body.classList.remove("gui-hidden");
  controls?.dispose();
  controls = undefined;
  app?.free();
  app = undefined;
  window.removeEventListener("pagehide", onPageHide);
}

function onPageHide(event: PageTransitionEvent) {
  // A persisted page resumes its existing RAF when restored from the back/forward cache.
  if (!event.persisted) dispose();
}

function reportError(error: unknown) {
  if (disposed) return;
  status.hidden = true;
  errorOutput.hidden = false;
  errorOutput.textContent = error instanceof Error ? error.message : String(error);
  dispose();
}

function downloadSvg(svgMarkup: string, filename: string) {
  const blob = new Blob([svgMarkup], { type: "image/svg+xml;charset=utf-8" });
  const url = URL.createObjectURL(blob);
  const link = document.createElement("a");
  link.href = url;
  link.download = filename;
  link.click();
  setTimeout(() => URL.revokeObjectURL(url), 1000);
}

function isEditableTarget(target: EventTarget | null): boolean {
  return (
    target instanceof HTMLInputElement ||
    target instanceof HTMLTextAreaElement ||
    target instanceof HTMLSelectElement
  );
}

function bindKeys(target: ExperimentApp): () => void {
  const listeners = new AbortController();
  window.addEventListener(
    "keydown",
    (event) => {
      if (event.repeat || event.metaKey || event.ctrlKey || event.altKey) return;
      if (isEditableTarget(event.target)) return;
      if (event.code === "Space") {
        event.preventDefault();
        target.togglePause();
      } else if (event.key === "r" || event.key === "R") {
        target.resetView();
      } else if (event.key === "h" || event.key === "H") {
        document.body.classList.toggle("gui-hidden");
      }
    },
    { signal: listeners.signal },
  );
  return () => listeners.abort();
}

async function start() {
  try {
    if (!("gpu" in navigator)) {
      throw new Error(
        "WebGPU is unavailable. Open this page in a WebGPU-capable browser using localhost or HTTPS.",
      );
    }
    await init();
    if (disposed) return;
    const created = await ExperimentApp.create(canvas);
    if (disposed) {
      created.free();
      return;
    }
    app = created;
    detachInput = bindOrbitInput(canvas, created);
    detachKeys = bindKeys(created);
    stage.classList.toggle("a5", canvasSize === "a5");
    controls = createControls(
      (size) => {
        canvasSize = size;
        stage.classList.toggle("a5", size === "a5");
      },
      (offsetY) => {
        try {
          created.setOffsetY(offsetY);
        } catch (error) {
          reportError(error);
        }
      },
      ({ dotRadiusMm, minSpacingMm }) => {
        try {
          const svg = created.exportSvg(dotRadiusMm, minSpacingMm);
          downloadSvg(svg, `luminet-black-hole-a5-${Date.now()}.svg`);
          return (svg.match(/<circle /g) ?? []).length;
        } catch (error) {
          reportError(error);
          return undefined;
        }
      },
      canvasSize,
    );

    function frame(timestampMs: number) {
      if (disposed) return;
      try {
        created.resize(canvas.clientWidth, canvas.clientHeight, window.devicePixelRatio);
        created.frame(performance.now());
        fps.tick(timestampMs);
        status.hidden = true;
        animationFrame = requestAnimationFrame(frame);
      } catch (error) {
        reportError(error);
      }
    }
    animationFrame = requestAnimationFrame(frame);
  } catch (error) {
    reportError(error);
  }
}

window.addEventListener("pagehide", onPageHide);
import.meta.hot?.dispose(dispose);
void start();
