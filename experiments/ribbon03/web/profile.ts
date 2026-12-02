const WARMUP_FRAMES = 600;
const SAMPLE_FRAMES = 1800;

/** Opt-in, repeatable frame sequence; normal playback keeps its real clock. */
export function createProfile(canvas: HTMLCanvasElement, label: string) {
  const output = document.createElement("pre");
  output.id = "profile";
  output.style.cssText =
    "position:fixed;bottom:16px;left:16px;margin:0;padding:12px;background:#fffe;color:#222;max-height:45vh;overflow:auto;font:12px monospace;pointer-events:none";
  document.body.append(output);
  let frame = 0;
  let previous = 0;
  let cpuTotal = 0;
  let invalid = false;
  const intervals: number[] = [];
  const size = [1080, 1920];
  const invalidate = () => {
    invalid = true;
    output.textContent = "Profile invalid: page visibility changed. Reload to restart.";
  };
  document.addEventListener("visibilitychange", invalidate);

  return {
    timestamp: () => (frame * 1000) / 60,
    tick(timestampMs: number, cpuMs: number) {
      if (invalid) return true;
      if (canvas.width !== size[0] || canvas.height !== size[1]) {
        invalidate();
        output.textContent = "Profile invalid: canvas size changed. Reload to restart.";
        return true;
      }
      if (frame > WARMUP_FRAMES) {
        intervals.push(timestampMs - previous);
        cpuTotal += cpuMs;
      }
      previous = timestampMs;
      if (intervals.length === SAMPLE_FRAMES) {
        const totalMs = intervals.reduce((sum, ms) => sum + ms, 0);
        const sorted = [...intervals].sort((a, b) => a - b);
        const batchFps = Array.from({ length: 6 }, (_, batch) => {
          const duration = intervals
            .slice(batch * 300, (batch + 1) * 300)
            .reduce((a, b) => a + b, 0);
          return (300 * 1000) / duration;
        });
        output.textContent = JSON.stringify(
          {
            label,
            averageFps: (SAMPLE_FRAMES * 1000) / totalMs,
            meanFrameMs: totalMs / SAMPLE_FRAMES,
            p95FrameMs: sorted[Math.ceil(SAMPLE_FRAMES * 0.95) - 1],
            meanCpuSubmitMs: cpuTotal / SAMPLE_FRAMES,
            batchFps,
            frames: SAMPLE_FRAMES,
            warmupFrames: WARMUP_FRAMES,
            simulationStep: "1/60 s",
            canvas: size,
            particles: 4096,
            trailLength: 600,
            userAgent: navigator.userAgent,
          },
          null,
          2,
        );
        output.dataset.complete = "true";
        return true;
      }
      if (frame % 60 === 0) {
        output.textContent =
          frame <= WARMUP_FRAMES
            ? `Profile ${label}: warmup ${frame}/${WARMUP_FRAMES}`
            : `Profile ${label}: sampling ${intervals.length}/${SAMPLE_FRAMES}`;
      }
      frame += 1;
      return false;
    },
    dispose() {
      document.removeEventListener("visibilitychange", invalidate);
      output.remove();
    },
  };
}
