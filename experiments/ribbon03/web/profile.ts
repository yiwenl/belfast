const WARMUP_FRAMES = 600;
const SAMPLE_FRAMES = 1800;
const RECOVERY_FRAMES = 600;
const BATCH_FRAMES = 300;
const MOUSE_FRAMES = WARMUP_FRAMES + SAMPLE_FRAMES + RECOVERY_FRAMES;
const CIRCLE_PERIOD_SECONDS = 1.2;
const CIRCLE_RADIUS_RATIO = 0.2;
type MousePhase = "warmup" | "interaction" | "recovery";

/** Opt-in, repeatable frame sequence; normal playback keeps its real clock. */
export function createProfile(canvas: HTMLCanvasElement, label: string) {
  const circle = label.startsWith("mouse-circle");
  const mouseProfile = circle || label.startsWith("mouse-idle");
  const output = document.createElement("pre");
  output.id = "profile";
  output.style.cssText =
    "position:fixed;bottom:16px;left:16px;margin:0;padding:12px;background:#fffe;color:#222;max-height:45vh;overflow:auto;font:12px monospace;pointer-events:none";
  document.body.append(output);
  let frame = 0;
  let previous = 0;
  let cpuTotal = 0;
  let invalid = false;
  let inputPhase: MousePhase | undefined;
  let batchDuration = 0;
  let batchCpu = 0;
  let batchIntervals = 0;
  const batches: {
    phase: MousePhase;
    startFrame: number;
    endFrameExclusive: number;
    frames: number;
    measuredIntervals: number;
    durationMs: number;
    averageFps: number;
    meanCpuSubmitMs: number;
  }[] = [];
  const intervals: number[] = [];
  const size = [1080, 1920];
  const phase = (): MousePhase =>
    frame < WARMUP_FRAMES
      ? "warmup"
      : frame < WARMUP_FRAMES + SAMPLE_FRAMES
        ? "interaction"
        : "recovery";
  const invalidate = () => {
    invalid = true;
    output.textContent = "Profile invalid: page visibility changed. Reload to restart.";
  };
  document.addEventListener("visibilitychange", invalidate);

  return {
    timestamp: () => (frame * 1000) / 60,
    input(app: {
      mouseMove(x: number, y: number, width: number, height: number): void;
      clearMouse(): void;
    }) {
      if (!mouseProfile || invalid || frame >= MOUSE_FRAMES) return;
      const currentPhase = phase();
      if (currentPhase !== inputPhase) {
        app.clearMouse();
        inputPhase = currentPhase;
      }
      if (!circle || currentPhase !== "interaction") return;
      const width = canvas.clientWidth;
      const height = canvas.clientHeight;
      const radius = CIRCLE_RADIUS_RATIO * Math.min(width, height);
      const angle = ((frame - WARMUP_FRAMES) / 60 / CIRCLE_PERIOD_SECONDS) * Math.PI * 2;
      // clearMouse makes the first position establish the same baseline as manual hover.
      app.mouseMove(
        width / 2 + Math.cos(angle) * radius,
        height / 2 + Math.sin(angle) * radius,
        width,
        height,
      );
    },
    tick(timestampMs: number, cpuMs: number) {
      if (invalid) return true;
      if (canvas.width !== size[0] || canvas.height !== size[1]) {
        invalidate();
        output.textContent = "Profile invalid: canvas size changed. Reload to restart.";
        return true;
      }
      if (mouseProfile) {
        if (frame > 0) {
          const interval = timestampMs - previous;
          intervals.push(interval);
          batchDuration += interval;
          batchIntervals += 1;
        }
        previous = timestampMs;
        cpuTotal += cpuMs;
        batchCpu += cpuMs;
        const completedFrames = frame + 1;
        if (completedFrames % BATCH_FRAMES === 0) {
          batches.push({
            phase: phase(),
            startFrame: completedFrames - BATCH_FRAMES,
            endFrameExclusive: completedFrames,
            frames: BATCH_FRAMES,
            measuredIntervals: batchIntervals,
            durationMs: batchDuration,
            averageFps: (batchIntervals * 1000) / batchDuration,
            meanCpuSubmitMs: batchCpu / BATCH_FRAMES,
          });
          batchDuration = 0;
          batchCpu = 0;
          batchIntervals = 0;
        }
        if (completedFrames === MOUSE_FRAMES) {
          const totalMs = intervals.reduce((sum, ms) => sum + ms, 0);
          const phaseFps = Object.fromEntries(
            (["warmup", "interaction", "recovery"] as const).map((name) => {
              const matching = batches.filter((batch) => batch.phase === name);
              const duration = matching.reduce((sum, batch) => sum + batch.durationMs, 0);
              const count = matching.reduce((sum, batch) => sum + batch.measuredIntervals, 0);
              return [name, (count * 1000) / duration];
            }),
          );
          output.textContent = JSON.stringify(
            {
              label,
              mode: circle ? "mouse-circle" : "mouse-idle",
              averageFps: (intervals.length * 1000) / totalMs,
              meanFrameMs: totalMs / intervals.length,
              meanCpuSubmitMs: cpuTotal / MOUSE_FRAMES,
              phaseFps,
              batches,
              frames: MOUSE_FRAMES,
              measuredIntervals: intervals.length,
              warmupFrames: WARMUP_FRAMES,
              interactionFrames: SAMPLE_FRAMES,
              recoveryFrames: RECOVERY_FRAMES,
              phases: [
                { phase: "warmup", startFrame: 0, endFrameExclusive: WARMUP_FRAMES },
                {
                  phase: "interaction",
                  startFrame: WARMUP_FRAMES,
                  endFrameExclusive: WARMUP_FRAMES + SAMPLE_FRAMES,
                },
                {
                  phase: "recovery",
                  startFrame: WARMUP_FRAMES + SAMPLE_FRAMES,
                  endFrameExclusive: MOUSE_FRAMES,
                },
              ],
              path: {
                enabled: circle,
                center: "canvas CSS center",
                radius: `${CIRCLE_RADIUS_RATIO} * min(canvas.clientWidth, canvas.clientHeight)`,
                periodSeconds: CIRCLE_PERIOD_SECONDS,
                initialAngleRadians: 0,
                firstPosition: "baseline",
                clock: "simulated",
              },
              simulationStep: "1/60 s",
              canvas: size,
              canvasCss: [canvas.clientWidth, canvas.clientHeight],
              particles: 4352,
              trailLength: 410,
              historyCapacity: 800,
              userAgent: navigator.userAgent,
            },
            null,
            2,
          );
          output.dataset.complete = "true";
          frame += 1;
          return true;
        }
        if (completedFrames % 60 === 0) {
          const currentFps = batchIntervals ? (batchIntervals * 1000) / batchDuration : undefined;
          output.textContent = [
            `Profile ${label}: ${phase()} ${completedFrames}/${MOUSE_FRAMES}`,
            ...batches.map(
              (batch, index) =>
                `Batch ${index + 1} ${batch.phase}: ${batch.averageFps.toFixed(2)} FPS, ${batch.meanCpuSubmitMs.toFixed(2)} ms CPU`,
            ),
            ...(currentFps === undefined
              ? []
              : [
                  `Batch ${batches.length + 1} ${phase()}: ${currentFps.toFixed(2)} FPS (in progress)`,
                ]),
          ].join("\n");
        }
        frame += 1;
        return false;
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
            particles: 4352,
            trailLength: 410,
            historyCapacity: 800,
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
