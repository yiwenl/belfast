export interface OrbitTarget {
  pointerDown(x: number, y: number, button: number, pan: boolean): void;
  pointerMove(x: number, y: number, width: number, height: number): void;
  pointerUp(): void;
  mouseMove(x: number, y: number, width: number, height: number): void;
  clearMouse(): void;
  scroll(delta: number): void;
}

/** Forward browser events only. Orbit, pan, zoom and damping are calculated in Rust. */
export function bindOrbitInput(canvas: HTMLCanvasElement, app: OrbitTarget): () => void {
  const listeners = new AbortController();
  const options = { signal: listeners.signal };
  let pointerId: number | null = null;
  let buttonMask = 0;

  function finishDrag() {
    app.clearMouse();
    if (pointerId === null) return;
    const previous = pointerId;
    pointerId = null;
    app.pointerUp();
    if (canvas.hasPointerCapture(previous)) canvas.releasePointerCapture(previous);
  }

  canvas.addEventListener(
    "pointerdown",
    (event) => {
      app.clearMouse();
      if (pointerId !== null || (event.button !== 0 && event.button !== 1)) return;
      event.preventDefault();
      pointerId = event.pointerId;
      buttonMask = event.button === 0 ? 1 : 4;
      canvas.setPointerCapture(pointerId);
      const rect = canvas.getBoundingClientRect();
      app.pointerDown(
        event.clientX - rect.left,
        event.clientY - rect.top,
        event.button,
        event.shiftKey,
      );
    },
    options,
  );

  canvas.addEventListener(
    "pointermove",
    (event) => {
      if (pointerId !== null) {
        app.clearMouse();
        if (event.pointerId !== pointerId) return;
        if (!(event.buttons & buttonMask)) {
          finishDrag();
          return;
        }
        const rect = canvas.getBoundingClientRect();
        app.pointerMove(
          event.clientX - rect.left,
          event.clientY - rect.top,
          rect.width,
          rect.height,
        );
        return;
      }
      if (event.pointerType !== "mouse" || event.buttons !== 0) {
        app.clearMouse();
        return;
      }
      const rect = canvas.getBoundingClientRect();
      const x = event.clientX - rect.left;
      const y = event.clientY - rect.top;
      if (
        !Number.isFinite(x + y + rect.width + rect.height) ||
        rect.width <= 0 ||
        rect.height <= 0 ||
        x < 0 ||
        x > rect.width ||
        y < 0 ||
        y > rect.height
      ) {
        app.clearMouse();
        return;
      }
      app.mouseMove(x, y, rect.width, rect.height);
    },
    options,
  );

  for (const type of ["pointerup", "pointercancel", "lostpointercapture"] as const) {
    canvas.addEventListener(
      type,
      (event) => {
        if (event.pointerId === pointerId) finishDrag();
        else app.clearMouse();
      },
      options,
    );
  }
  canvas.addEventListener("pointerleave", () => app.clearMouse(), options);
  window.addEventListener("blur", finishDrag, options);
  window.addEventListener("scroll", () => app.clearMouse(), options);
  canvas.addEventListener(
    "wheel",
    (event) => {
      event.preventDefault();
      app.clearMouse();
      const scale = event.deltaMode === 1 ? 16 : event.deltaMode === 2 ? canvas.clientHeight : 1;
      app.scroll(event.deltaY * scale);
    },
    { ...options, passive: false },
  );

  return () => {
    finishDrag();
    listeners.abort();
  };
}
