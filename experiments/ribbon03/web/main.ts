import init, { ExperimentApp } from "../pkg/experiment";
import { createFpsMeter } from "./fps";
import { bindOrbitInput } from "./input";
import { createControls, type CanvasSize } from "./controls";
import { createProfile } from "./profile";
import { saveJpg } from "./export";
import "./style.css";

const canvas = document.querySelector<HTMLCanvasElement>("canvas")!;
const fps = createFpsMeter(document.querySelector<HTMLElement>("#fps")!);
const profileLabel = new URLSearchParams(window.location.search).get("profile");
const profile =
  profileLabel === null ? undefined : createProfile(canvas, profileLabel || "baseline");
let app: ExperimentApp | undefined;
let detachInput: (() => void) | undefined;
let detachShortcuts: (() => void) | undefined;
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
  detachShortcuts?.();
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
  console.error("Ribbon 03:", error);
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
    if (!profileLabel?.startsWith("mouse-circle") && !profileLabel?.startsWith("mouse-idle")) {
      detachInput = bindOrbitInput(canvas, created);
    }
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

    let pendingJpg = false;
    let savingJpg = false;
    let profileStopped = false;

    function frame(timestampMs: number) {
      animationFrame = 0;
      if (disposed) return;
      try {
        const cpuStart = performance.now();
        if (canvasSize === "1080x1920") {
          created.resize(1080, 1920, 1);
        } else {
          created.resize(canvas.clientWidth, canvas.clientHeight, 1.5);
        }
        // Use the current clock so input received earlier in this RAF is not dated in the future.
        profile?.input(created);
        created.frame(profile?.timestamp() ?? performance.now());
        if (pendingJpg) {
          pendingJpg = false;
          savingJpg = true;
          void saveJpg(canvas, `ribbon03-${Date.now()}.jpg`)
            .catch(reportError)
            .finally(() => {
              savingJpg = false;
            });
        }
        fps.tick(timestampMs);
        if (profileStopped) return;
        if (profile?.tick(timestampMs, performance.now() - cpuStart)) {
          profileStopped = true;
          return;
        }
        animationFrame = requestAnimationFrame(frame);
      } catch (error) {
        reportError(error);
      }
    }
    const onKeyDown = (event: KeyboardEvent) => {
      const key = event.key.toLowerCase();
      if ((event.metaKey || event.ctrlKey) && key === "s") {
        event.preventDefault();
        if (event.repeat || pendingJpg || savingJpg) return;
        pendingJpg = true;
        // A finished profile needs one redraw to restore WebGPU's canvas texture for capture.
        if (animationFrame === 0) animationFrame = requestAnimationFrame(frame);
        return;
      }
      if (
        event.repeat ||
        event.isComposing ||
        event.metaKey ||
        event.ctrlKey ||
        event.altKey ||
        event.shiftKey ||
        (key !== "f" && key !== "h") ||
        event
          .composedPath()
          .some(
            (target) =>
              target instanceof HTMLElement &&
              (target.isContentEditable || target.matches("input, textarea, select")),
          )
      ) {
        return;
      }
      event.preventDefault();
      if (key === "h") {
        document.body.classList.toggle("gui-hidden");
      } else if (document.fullscreenElement) {
        void document.exitFullscreen().catch((error: unknown) => {
          console.warn("Ribbon 03 fullscreen:", error);
        });
      } else if (document.fullscreenEnabled) {
        void document.documentElement.requestFullscreen().catch((error: unknown) => {
          console.warn("Ribbon 03 fullscreen:", error);
        });
      }
    };
    window.addEventListener("keydown", onKeyDown);
    detachShortcuts = () => window.removeEventListener("keydown", onKeyDown);
    animationFrame = requestAnimationFrame(frame);
  } catch (error) {
    reportError(error);
  }
}

window.addEventListener("pagehide", onPageHide);
import.meta.hot?.dispose(dispose);
void start();
