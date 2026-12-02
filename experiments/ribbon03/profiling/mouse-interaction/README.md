# Sustained mouse interaction

Measured on 2026-12-02 in the local Chrome WebGPU preview. The rendering baseline is `d9a02f5`, with the captured mouse defaults applied: force 5 and influence 2.1. The retained change moves the existing invalid-segment rejection from fragment-only discard to vertex clipping, for both the visible and shadow passes.

## Reproduction

Open `http://localhost:5184/?profile=mouse-circle-replay`. This uses the same `mouseMove` → ray/plane hit → fluid splat path as hover, with a circular path at the CSS canvas center. The radius is 20% of the smaller CSS dimension, with one revolution every 1.2 simulated seconds. Manual pointer input is detached during these controlled runs.

The sequence is 600 warmup frames, 1,800 circle frames, and 600 recovery frames after clearing the pointer baseline. Each simulation step is 1/60 second. The canvas is 1080×1920, with 4,096 particles and 600 history samples; the recorded CSS canvas was 529×941. `?profile=mouse-idle-control` follows the same sequence without injecting mouse motion. Keep the page visible and leave all controls untouched.

The result appears as JSON after 3,000 rendered frames. The first frame has no preceding RAF interval, so it contributes CPU time but not a fabricated frame duration: the first 300-frame batch has 299 intervals, and the other batches have 300.

## Findings

| Run                          | Warmup FPS | Interaction-window FPS | Recovery FPS | Slowest interaction batch |
| ---------------------------- | ---------: | ---------------------: | -----------: | ------------------------: |
| Original rendering, no mouse |      69.92 |                  64.50 |        64.29 |                     63.08 |
| Original rendering, circle   |      67.65 |                  36.04 |        52.92 |                     26.22 |
| Early clipping, same circle  |      71.31 |                  61.24 |        68.18 |                     54.27 |

The circle phase improved by 25.20 FPS (69.9%). With the original rendering, the final recovery batch returned to 64.28 FPS, so this reproduction showed load tied to the deformed trails rather than unbounded accumulation. CPU submission stayed around 0.22–0.26 ms during the original circle phase.

The shader already rejected segments whose neighboring nodes have different particle generations or whose first edge exceeds 0.5 world units. It nevertheless built their tube vertices and sent them through rasterization before the fragment shader discarded them. Continued fluid deformation makes these discarded segments span larger areas, including in the shadow pass. The retained change clips those same segments before rasterization and skips their remaining vertex calculations. Valid segments use the same calculations as before.

Each segment owns eight indexed vertices and does not share them with the next segment. Its skip predicate depends only on its three history nodes, so all six triangles of an invalid segment are clipped together. The shadow entry point preserves the clip result. Existing fragment guards remain as a fallback. The simulation, trail length, particle count, thickness, and post-processing were unchanged between the two circle runs.

## Rejected hypothesis and limits

An opt-in diagnostic GPU pass counted all 2,457,600 history nodes every 300 frames. The slowest original circle batch had zero nodes outside the velocity cache. Across all captured circle samples, the maximum was only 266 nodes (0.0108%), and the counts matched exactly before and after the rendering change. This rules out cache fallback as the main cause in this reproduction. More extreme settings could still exercise that expensive fallback path.

Mouse input stores two positions, splats are cleared each frame and capped at 32, and history is a fixed ring buffer. The fluid grid and pressure iteration count are also fixed. Inspection found no unbounded input queue or increasing particle allocation.

These are end-to-end RAF measurements, one run per condition, not GPU pass timestamps. The change isolates invalid-segment rendering work, but does not separately quantify vertex savings versus rasterization savings. Valid deformed trails can still change rendering cost. The temporary GPU readback probe was removed after diagnosis; the circle/idle replay and batch measurements remain available. No unit tests were written or run.

The captured phase averages, all ten batch FPS/CPU measurements, and history counts are in [summary.json](summary.json).
