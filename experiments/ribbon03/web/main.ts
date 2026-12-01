import init, { ExperimentApp } from "../pkg/experiment";
import { createFpsMeter } from "./fps";
import { bindOrbitInput } from "./input";
import { createControls, type CanvasSize } from "./controls";
import { createProfile } from "./profile";
import "./style.css";

const canvas = document.querySelector<HTMLCanvasElement>("canvas")!;
const status = document.querySelector<HTMLElement>("#status")!;
const errorOutput = document.querySelector<HTMLElement>("#error")!;
const fps = createFpsMeter(document.querySelector<HTMLElement>("#fps")!);
const profileLabel = new URLSearchParams(window.location.search).get("profile");
const profile =
  profileLabel === null ? undefined : createProfile(canvas, profileLabel || "baseline");
let app: ExperimentApp | undefined;
let detachInput: (() => void) | undefined;
let controls: ReturnType<typeof createControls> | undefined;
let canvasSize: CanvasSize = profile ? "1080x1920" : "full";
let animationFrame = 0;
let disposed = false;

function dispose() {
  if (disposed) return;
  disposed = true;
  cancelAnimationFrame(animationFrame);
  fps.dispose();
  profile?.dispose();
  detachInput?.();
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
    canvas.classList.toggle("portrait", canvasSize === "1080x1920");
    controls = createControls(
      created,
      reportError,
      (size) => {
        canvasSize = size;
        canvas.classList.toggle("portrait", size === "1080x1920");
      },
      canvasSize,
    );

    function frame(timestampMs: number) {
      if (disposed) return;
      try {
        const cpuStart = performance.now();
        if (canvasSize === "1080x1920") {
          created.resize(1080, 1920, 1);
        } else {
          created.resize(canvas.clientWidth, canvas.clientHeight, 1.5);
        }
        // Use the current clock so input received earlier in this RAF is not dated in the future.
        created.frame(profile?.timestamp() ?? performance.now());
        fps.tick(timestampMs);
        status.hidden = true;
        if (profile?.tick(timestampMs, performance.now() - cpuStart)) return;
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
