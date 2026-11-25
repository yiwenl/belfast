import type { KineticWindowMapping } from "./kinetic-window";

type Point = { x: number; y: number };
type HandFrame = {
  landmarks: Point[][];
  handedness?: { categoryName: string; score?: number }[][];
};

const fingerIds = [0, 1, 2, 3];
const RETURN_SECONDS = 1;

function isConvexCCW(xy: Float32Array, order: number[], minAltitude = 0) {
  for (let i = 0; i < 4; i++) {
    const a = order[i] * 2;
    const b = order[(i + 1) % 4] * 2;
    const c = order[(i + 2) % 4] * 2;
    const dx = xy[c] - xy[a];
    const dy = xy[c + 1] - xy[a + 1];
    const turn = (xy[b] - xy[a]) * dy - (xy[b + 1] - xy[a + 1]) * dx;
    if (!(turn > minAltitude * Math.hypot(dx, dy))) return false;
  }
  return true;
}

function convexOrder(xy: Float32Array, minAltitude = 0) {
  const x = (xy[0] + xy[2] + xy[4] + xy[6]) / 4;
  const y = (xy[1] + xy[3] + xy[5] + xy[7]) / 4;
  const angle = (id: number) => Math.atan2(xy[id * 2 + 1] - y, xy[id * 2] - x);
  const order = [...fingerIds].sort((a, b) => angle(a) - angle(b));
  return isConvexCCW(xy, order, minAltitude) ? order : null;
}

// Match corners by the shortest travel while keeping their counterclockwise order.
function nearestOrder(order: number[], xy: Float32Array, displayed: Float32Array) {
  let bestDistance = Infinity;
  let bestOffset = 0;
  for (let offset = 0; offset < 4; offset++) {
    let distance = 0;
    for (let i = 0; i < 4; i++) {
      const id = order[(i + offset) % 4];
      const dx = xy[id * 2] - displayed[i * 2];
      const dy = xy[id * 2 + 1] - displayed[i * 2 + 1];
      distance += dx * dx + dy * dy;
    }
    if (distance < bestDistance) {
      bestOffset = offset;
      bestDistance = distance;
    }
  }
  return order.slice(bestOffset).concat(order.slice(0, bestOffset));
}

function diagonalPose(xy: Float32Array, order: number[]) {
  const points = order.map((id) => ({ x: xy[id * 2], y: xy[id * 2 + 1] }));
  const [a, b, c, d] = points;
  const ux = c.x - a.x;
  const uy = c.y - a.y;
  const vx = d.x - b.x;
  const vy = d.y - b.y;
  const cross = ux * vy - uy * vx;
  const along = ((b.x - a.x) * vy - (b.y - a.y) * vx) / cross;
  const x = a.x + along * ux;
  const y = a.y + along * uy;
  return {
    x,
    y,
    heading: Math.atan2(-uy, -ux),
    opening: Math.atan2(cross, ux * vx + uy * vy),
    radii: points.map((p) => Math.hypot(p.x - x, p.y - y)),
  };
}

function tweenToRectangle(displayed: Float32Array, rectangle: Float32Array) {
  // Opposite corners stay on opposite rays of the diagonals, so even a tilted, narrow window stays convex.
  const from = diagonalPose(displayed, fingerIds);
  const to = diagonalPose(rectangle, nearestOrder(fingerIds, rectangle, displayed));
  const rotation = to.heading - from.heading;
  const turn = Math.atan2(Math.sin(rotation), Math.cos(rotation));
  return (t: number) => {
    const mix = (a: number, b: number) => a + (b - a) * t;
    const x = mix(from.x, to.x);
    const y = mix(from.y, to.y);
    const heading = from.heading + turn * t;
    const opening = mix(from.opening, to.opening);
    for (let i = 0; i < 4; i++) {
      const angle = heading + (i % 2) * opening + (i >= 2 ? Math.PI : 0);
      const radius = mix(from.radii[i], to.radii[i]);
      displayed[i * 2] = x + radius * Math.cos(angle);
      displayed[i * 2 + 1] = y + radius * Math.sin(angle);
    }
  };
}

export class FingertipWindow {
  private wrists: Point[] | null = null;
  private firstHandLabel: "Left" | "Right" | undefined;
  private target: { xy: Float32Array; order: number[] } | null = null;
  private order: number[] | null = null;
  private filtered = new Float32Array(8);
  private returning: { elapsed: number; move: (t: number) => void } | null = null;

  clearTarget() {
    this.target = null;
  }

  returnToRectangle(displayed: Float32Array, rectangle: Float32Array, dt: number) {
    if (!this.returning) {
      if (!this.order) return; // Already at rest or no gesture has been displayed yet.
      this.returning = { elapsed: 0, move: tweenToRectangle(displayed, rectangle) };
      this.order = null; // Seed the next gesture from the visible corners, even mid-return.
    } else {
      this.returning.elapsed += dt;
    }
    const t = this.returning.elapsed / RETURN_SECONDS;
    if (t >= 1) {
      displayed.set(rectangle);
      this.returning = null;
      return null; // Restore the rectangular rendering path at the exact endpoint.
    }
    this.returning.move(t * t * (3 - 2 * t));
    return displayed;
  }

  read(frame: HandFrame, video: HTMLVideoElement) {
    this.clearTarget();
    const { landmarks, handedness } = frame;
    const { videoWidth, videoHeight } = video;
    if (landmarks.length !== 2 || !videoWidth || !videoHeight) return false;
    const aspect = videoHeight / videoWidth;
    const labels = landmarks.map((_, i) => {
      const label = handedness?.[i]?.[0];
      return label &&
        (label.score ?? 1) >= 0.5 &&
        (label.categoryName === "Left" || label.categoryName === "Right")
        ? label.categoryName
        : undefined;
    });
    const left =
      labels[0] === labels[1] ? undefined : labels[0] === "Left" || labels[1] === "Right" ? 0 : 1;
    const wrists = landmarks.map((hand) => hand[0]);
    const haveWrists = wrists.every((p) => p && Number.isFinite(p.x) && Number.isFinite(p.y));
    const distance = (a: Point, b: Point) => Math.hypot(a.x - b.x, (a.y - b.y) * aspect);
    let first: number;
    if (left !== undefined && (this.firstHandLabel || !this.wrists)) {
      first = this.firstHandLabel === "Right" ? 1 - left : left;
    } else if (haveWrists && this.wrists) {
      // Duplicate/missing labels: compare both wrist assignments in image pixels.
      const same = distance(wrists[0], this.wrists[0]) + distance(wrists[1], this.wrists[1]);
      const swap = distance(wrists[0], this.wrists[1]) + distance(wrists[1], this.wrists[0]);
      if (Math.abs(same - swap) <= 4 / videoWidth) return false;
      first = same < swap ? 0 : 1;
    } else if (haveWrists && distance(wrists[0], wrists[1]) > 4 / videoWidth) {
      first =
        wrists[0].x < wrists[1].x || (wrists[0].x === wrists[1].x && wrists[0].y < wrists[1].y)
          ? 0
          : 1;
    } else {
      return false;
    }
    if (left !== undefined) this.firstHandLabel = left === first ? "Left" : "Right";
    if (haveWrists) this.wrists = [wrists[first], wrists[1 - first]];

    // Each hand keeps its own thumb and index slots regardless of its event-array index.
    const xy = new Float32Array(8);
    let index = 0;
    for (const hand of [landmarks[first], landmarks[1 - first]]) {
      for (const landmark of [4, 8]) {
        const tip = hand[landmark];
        if (
          !tip ||
          !Number.isFinite(tip.x) ||
          !Number.isFinite(tip.y) ||
          tip.x < 0 ||
          tip.x > 1 ||
          tip.y < 0 ||
          tip.y > 1
        )
          return false;
        xy[index++] = 0.5 - tip.x;
        xy[index++] = (0.5 - tip.y) * aspect;
      }
    }
    // A corner within two image pixels of its neighbors' diagonal is ambiguous.
    const order = convexOrder(xy, 2 / videoWidth);
    if (!order) return false;
    this.target = { xy, order };
    return true;
  }

  update(displayed: Float32Array, mapping: KineticWindowMapping, originY: number, alpha: number) {
    if (!this.target) return false;
    this.returning = null;
    const xy = this.target.xy;
    const span = mapping.xSpan * mapping.fingertipScale;
    const world = new Float32Array(8);
    for (let i = 0; i < 8; i += 2) {
      world[i] = mapping.offsetX + xy[i] * span * mapping.widthScale;
      world[i + 1] = originY + xy[i + 1] * span;
    }
    if (!this.order) {
      this.order = nearestOrder(this.target.order, world, displayed);
      for (let i = 0; i < 4; i++) {
        const id = this.order[i];
        this.filtered[id * 2] = displayed[i * 2];
        this.filtered[id * 2 + 1] = displayed[i * 2 + 1];
      }
    }
    // Filter by physical fingertip. Reordering the polygon never transfers a filter to another tip.
    for (let i = 0; i < 8; i++) this.filtered[i] += (world[i] - this.filtered[i]) * alpha;
    if (!isConvexCCW(this.filtered, this.order)) {
      const order = convexOrder(this.filtered);
      if (!order) return false;
      this.order = order;
    }
    for (let i = 0; i < 4; i++) {
      const id = this.order[i];
      displayed[i * 2] = this.filtered[id * 2];
      displayed[i * 2 + 1] = this.filtered[id * 2 + 1];
    }
    return true;
  }
}

export async function startHandCamera(
  signal: AbortSignal,
  onHands: (frame: HandFrame, video: HTMLVideoElement) => void,
  onError: (error: unknown) => void,
) {
  const [{ HandLandmarkManager }, { CameraManager }] = await Promise.all([
    import("digit"),
    import("kinetic"),
  ]);
  if (signal.aborted) return;
  if (!navigator.mediaDevices?.getUserMedia)
    throw new Error("Camera access requires localhost or HTTPS.");
  const camera = new CameraManager();
  const { video } = camera;
  const detector = new HandLandmarkManager({ numHands: 2, mirror: false });
  let stream: MediaStream | undefined;
  function release() {
    for (const track of stream?.getTracks() ?? []) track.stop();
    camera.dispose();
    video.remove();
    detector.dispose();
  }
  signal.addEventListener("abort", release, { once: true });
  try {
    // Own the stream before awaiting playback, even if permission arrives after a mode switch.
    stream = await navigator.mediaDevices.getUserMedia({
      audio: false,
      video: { facingMode: "user", width: { ideal: 1280 }, height: { ideal: 720 } },
    });
    if (signal.aborted) return;
    stream
      .getVideoTracks()[0]
      ?.addEventListener("ended", () => onError(new Error("Camera disconnected")), { signal });
    video.muted = true;
    video.classList.add("kinetic-preview");
    video.setAttribute("aria-label", "Mirrored local camera preview");
    video.srcObject = stream;
    document.body.prepend(video);
    await video.play();
    if (signal.aborted) return;
    detector.addEventListener(
      HandLandmarkManager.EVENTS.HAND_DETECTED,
      (event) => onHands((event as CustomEvent<HandFrame>).detail, video),
      { signal },
    );
    detector.addEventListener(
      HandLandmarkManager.EVENTS.ERROR,
      (event) => onError((event as CustomEvent<unknown>).detail),
      { signal },
    );
    await detector.init(camera);
  } finally {
    // Digit can finish creating its model after dispose() was called.
    if (signal.aborted) release();
  }
}
