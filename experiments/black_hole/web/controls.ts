import { Pane } from "tweakpane";

export type CanvasSize = "a5" | "full";

export function createControls(
  onCanvasSizeChange: (size: CanvasSize) => void,
  onExportSvg: (dotRadiusMm: number) => void,
  initialCanvasSize: CanvasSize = "full",
) {
  const state: { size: CanvasSize; dotRadiusMm: number } = {
    size: initialCanvasSize,
    dotRadiusMm: 0.22,
  };

  const pane = new Pane({
    title: "Black Hole",
    expanded: window.innerWidth > 600,
  });

  pane
    .addBinding(state, "size", {
      label: "Canvas size",
      options: {
        "A5 Portrait (148 × 210 mm)": "a5",
        "Full browser": "full",
      },
    })
    .on("change", () => onCanvasSizeChange(state.size));

  const svgFolder = pane.addFolder({ title: "SVG Export (A5 Portrait)" });
  svgFolder.addBinding(state, "dotRadiusMm", {
    label: "Dot radius (mm)",
    min: 0.08,
    max: 0.6,
    step: 0.02,
  });
  svgFolder.addButton({ title: "Export A5 SVG" }).on("click", () => {
    onExportSvg(state.dotRadiusMm);
  });

  return {
    dispose() {
      pane.dispose();
    },
  };
}
