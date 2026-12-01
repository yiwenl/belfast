import type { CompatibilityPose, SkeletonManager } from "kinetic";
import type { HandLandmarkManager } from "digit";
import type { HandFrame } from "./fingertips";

export type LocalCameraMode = "local-digit" | "local-kinect";

export async function startLocalCamera(
  mode: LocalCameraMode,
  signal: AbortSignal,
  onHands: (frame: HandFrame, video: HTMLVideoElement) => void,
  onPoses: (poses: CompatibilityPose[], video: HTMLVideoElement) => void,
  onError: (error: unknown) => void,
) {
  const { CameraManager, SkeletonManager } = await import("kinetic");
  if (signal.aborted) return;
  if (!navigator.mediaDevices?.getUserMedia)
    throw new Error("Camera access requires localhost or HTTPS.");
  const camera = new CameraManager();
  const { video } = camera;
  let stream: MediaStream | undefined;
  let detector: HandLandmarkManager | SkeletonManager | undefined;
  function release() {
    for (const track of stream?.getTracks() ?? []) track.stop();
    camera.dispose();
    video.remove();
    detector?.dispose();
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

    if (mode === "local-digit") {
      const { HandLandmarkManager } = await import("digit");
      if (signal.aborted) return;
      detector = new HandLandmarkManager({ numHands: 2, mirror: false });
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
    } else {
      detector = new SkeletonManager({ modelType: "full", mirror: true });
      detector.addEventListener(
        SkeletonManager.EVENTS.SKELETON_DETECTED,
        ({ detail }) => onPoses(detail.poses, video),
        { signal },
      );
      detector.addEventListener(
        SkeletonManager.EVENTS.ERROR,
        ({ detail }) => onError(detail.error),
        {
          signal,
        },
      );
    }
    await detector.init(camera);
  } finally {
    // Digit can finish creating its model after dispose() was called.
    if (signal.aborted) release();
  }
}
