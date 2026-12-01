import { FingertipWindow } from "./fingertips";
import { startLocalCamera, type LocalCameraMode } from "./local-camera";

type WindowPoints = { center: number; left: number; right: number };
export type KineticMode = "off" | "websocket" | LocalCameraMode;
type WindowRectangle = {
  windowX: number;
  windowY: number;
  windowWidth: number;
  windowHeight: number;
};
type SkeletonFrame = {
  timestamp: number;
  space: string;
  body: boolean;
  hands: number;
  points: WindowPoints | null;
};

export interface KineticWindowMapping {
  xSpan: number;
  offsetX: number;
  widthScale: number;
  fingertipScale: number;
  smoothing: number;
}

function isObject(value: unknown): value is Record<string, unknown> {
  return value !== null && typeof value === "object" && !Array.isArray(value);
}

function isFiniteNumber(value: unknown): value is number {
  return typeof value === "number" && Number.isFinite(value);
}

function readFrame(message: unknown): SkeletonFrame | null {
  if (typeof message === "string") {
    try {
      message = JSON.parse(message);
    } catch {
      return null;
    }
  }
  if (
    !isObject(message) ||
    message.type !== "skeleton" ||
    !isFiniteNumber(message.timestamp) ||
    message.timestamp < 0 ||
    typeof message.mirror !== "boolean" ||
    !isObject(message.video) ||
    !isFiniteNumber(message.video.width) ||
    !isFiniteNumber(message.video.height) ||
    message.video.width <= 0 ||
    message.video.height <= 0 ||
    !Array.isArray(message.poses) ||
    message.poses.length > 1
  )
    return null;

  const { width, height } = message.video;
  const frame: SkeletonFrame = {
    timestamp: message.timestamp,
    space: `${width}:${height}:${message.mirror}`,
    body: false,
    hands: 0,
    points: null,
  };
  if (!message.poses.length) return frame;
  const pose: unknown = message.poses[0];
  if (!isObject(pose) || !Array.isArray(pose.keypoints) || pose.keypoints.length !== 33) {
    return null;
  }
  const points: unknown[] = pose.keypoints;
  function centerX(names: string[]): number | null {
    let x = 0;
    for (const name of names) {
      const point = points.find((value) => isObject(value) && value.name === name);
      if (
        !isObject(point) ||
        !isFiniteNumber(point.x) ||
        !isFiniteNumber(point.y) ||
        point.x < 0 ||
        point.x > width ||
        point.y < 0 ||
        point.y > height ||
        (point.score !== undefined &&
          (!isFiniteNumber(point.score) || point.score < 0.5 || point.score > 1))
      )
        return null;
      x += point.x;
    }
    // Kinetic applies mirroring before exposing image landmarks.
    return x / (names.length * width);
  }
  const shoulders = centerX(["left_shoulder", "right_shoulder"]);
  const hips = centerX(["left_hip", "right_hip"]);
  // Keep upper-body framing usable when the hips are outside the camera image.
  const center = shoulders === null ? null : hips === null ? shoulders : (shoulders + hips) * 0.5;
  const left = centerX(["left_wrist", "left_index", "left_pinky"]);
  const right = centerX(["right_wrist", "right_index", "right_pinky"]);
  frame.body = center !== null;
  frame.hands = Number(left !== null) + Number(right !== null);
  if (center !== null && left !== null && right !== null) {
    frame.points = { center, left: Math.min(left, right), right: Math.max(left, right) };
  }
  return frame;
}

export function bindKineticWindow(
  mapping: KineticWindowMapping,
  onWindow: (x: number, width: number) => void,
  onCorners: (xy: Float32Array | null) => void,
) {
  const status = { connection: "Off", hands: 0 };
  const listeners = new AbortController();
  const url = new URL("/kinetic-ws", location.href);
  url.protocol = location.protocol === "https:" ? "wss:" : "ws:";
  let mode: KineticMode = "off";
  let socket: WebSocket | undefined;
  let cameraSession: AbortController | undefined;
  let retry: number | undefined;
  let connectingSince = 0;
  let lastFrameAt = 0;
  let lastTimestamp: number | undefined;
  let space: string | undefined;
  let target: WindowPoints | null = null;
  let filtered: WindowPoints = { center: 0, left: 0, right: 0 };
  let fingertips = new FingertipWindow();
  const corners = new Float32Array(8);
  const restCorners = new Float32Array(8);
  let originY = 0;
  let lastUpdateAt = performance.now();

  function clearTracking() {
    target = null;
    fingertips.clearTarget();
    status.hands = 0;
    lastFrameAt = 0;
  }

  function disconnect() {
    clearTimeout(retry);
    retry = undefined;
    const previous = socket;
    socket = undefined;
    previous?.close();
    cameraSession?.abort();
    cameraSession = undefined;
    clearTracking();
    lastTimestamp = undefined;
    space = undefined;
  }

  function receive(message: unknown) {
    const frame = readFrame(message);
    if (!frame) {
      clearTracking();
      status.connection = "Invalid tracking frame";
      return;
    }
    if (frame.timestamp === lastTimestamp) return;
    if (frame.space !== space || (lastTimestamp !== undefined && frame.timestamp < lastTimestamp)) {
      clearTracking();
    }
    lastTimestamp = frame.timestamp;
    lastFrameAt = performance.now();
    space = frame.space;
    target = frame.points;
    status.hands = frame.hands;
    status.connection = target ? "Tracking" : frame.body ? "Waiting for palms" : "Waiting for body";
  }

  function connectSocket() {
    if (mode !== "websocket" || listeners.signal.aborted || document.hidden || socket) return;
    status.connection = "Connecting…";
    connectingSince = performance.now();
    let current: WebSocket;
    try {
      current = new WebSocket(url);
    } catch {
      status.connection = "Connection blocked";
      retry = window.setTimeout(connectSocket, 2000);
      return;
    }
    socket = current;
    current.addEventListener("open", () => {
      if (socket === current) status.connection = "Waiting for tracking";
    });
    current.addEventListener("message", (event: MessageEvent<unknown>) => {
      if (socket === current) receive(event.data);
    });
    current.addEventListener("error", () => {
      if (socket === current) current.close();
    });
    current.addEventListener("close", () => {
      if (socket !== current) return;
      disconnect();
      status.connection = "Disconnected · retrying";
      retry = window.setTimeout(connectSocket, 2000);
    });
  }

  async function startCamera(source: LocalCameraMode) {
    const session = new AbortController();
    cameraSession = session;
    const { signal } = session;
    status.connection = "Starting local camera…";
    function cameraError(error: unknown) {
      if (signal.aborted) return;
      disconnect();
      status.connection = `Camera error · ${error instanceof Error ? error.message : String(error)}`;
    }
    try {
      await startLocalCamera(
        source,
        signal,
        (frame, video) => {
          lastFrameAt = performance.now();
          status.hands = frame.landmarks.length;
          status.connection = fingertips.read(frame, video)
            ? "Tracking fingertips"
            : status.hands === 2
              ? "Spread four fingertips"
              : "Show both hands";
        },
        (poses, video) =>
          receive({
            type: "skeleton",
            timestamp: performance.now(),
            video: { width: video.videoWidth, height: video.videoHeight },
            mirror: true,
            poses,
          }),
        cameraError,
      );
      if (!signal.aborted && !lastFrameAt)
        status.connection = source === "local-digit" ? "Show both hands" : "Waiting for body";
    } catch (error) {
      cameraError(error);
    }
  }

  function changeSource() {
    disconnect();
    lastUpdateAt = performance.now();
    if (mode === "off") status.connection = "Off";
    else if (document.hidden) status.connection = "Hidden · suspended";
    else if (mode === "websocket") connectSocket();
    else void startCamera(mode);
  }
  document.addEventListener("visibilitychange", changeSource, { signal: listeners.signal });

  return {
    status,
    setMode(value: KineticMode, rectangle: WindowRectangle) {
      if (mode === value) return;
      mode = value;
      // Animate acquisition from the current window instead of snapping to the first frame.
      const { windowX: x, windowY: y, windowWidth: width, windowHeight: height } = rectangle;
      const left = x - width * 0.5;
      const right = x + width * 0.5;
      const bottom = y - height * 0.5;
      const top = y + height * 0.5;
      filtered = { center: x, left, right };
      corners.set([left, bottom, right, bottom, right, top, left, top]);
      restCorners.set(corners);
      fingertips = new FingertipWindow();
      originY = y;
      changeSource();
    },
    update(now: number) {
      if (mode === "off") return;
      const dt = Math.max(0, now - lastUpdateAt) / 1000;
      lastUpdateAt = now;
      if (socket?.readyState === WebSocket.CONNECTING && now - connectingSince > 8000)
        socket.close();
      if (lastFrameAt && now - lastFrameAt > 500) {
        clearTracking();
        status.connection = "Waiting for tracking";
      }
      const alpha =
        mapping.smoothing > 0 ? 1 - Math.exp(-Math.min(dt, 0.1) / mapping.smoothing) : 1;
      if (mode === "local-digit") {
        if (status.hands < 2) {
          const next = fingertips.returnToRectangle(corners, restCorners, dt);
          if (next !== undefined) onCorners(next);
        } else if (fingertips.update(corners, mapping, originY, alpha)) {
          onCorners(corners);
        }
        return;
      }
      if (!target) return;
      const center = (target.center - 0.5) * mapping.xSpan + mapping.offsetX;
      const next = {
        center,
        left: center + (target.left - target.center) * mapping.xSpan * mapping.widthScale,
        right: center + (target.right - target.center) * mapping.xSpan * mapping.widthScale,
      };
      for (const key of ["center", "left", "right"] as const) {
        filtered[key] += (next[key] - filtered[key]) * alpha;
      }
      onWindow(
        Math.max(-6, Math.min(6, filtered.center)),
        Math.max(0.25, Math.min(12, filtered.right - filtered.left)),
      );
    },
    dispose() {
      mode = "off";
      listeners.abort();
      disconnect();
    },
  };
}
