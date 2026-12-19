import { Pane } from "tweakpane";

export type CanvasSize = "a5" | "full";

export interface SvgExportOptions {
  dotRadiusMm: number;
  minSpacingMm: number;
}

export function createControls(
  onCanvasSizeChange: (size: CanvasSize) => void,
  onOffsetYChange: (offsetY: number) => void,
  onExportSvg: (options: SvgExportOptions) => number | void,
  initialCanvasSize: CanvasSize = "full",
) {
  const state: {
    size: CanvasSize;
    offsetY: number;
    dotRadiusMm: number;
    minSpacingMm: number;
    lastCircles: string;
  } = {
    size: initialCanvasSize,
    offsetY: 0,
    dotRadiusMm: 0.22,
    minSpacingMm: 0.25,
    lastCircles: "—",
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

  pane
    .addBinding(state, "offsetY", {
      label: "Position Y",
      min: -0.5,
      max: 0.5,
      step: 0.005,
    })
    .on("change", () => onOffsetYChange(state.offsetY));

  const svgFolder = pane.addFolder({ title: "SVG Export (A5 Portrait)" });
  svgFolder.addBinding(state, "dotRadiusMm", {
    label: "Dot radius (mm)",
    min: 0.08,
    max: 0.6,
    step: 0.02,
  });
  svgFolder.addBinding(state, "minSpacingMm", {
    label: "Min spacing (mm)",
    min: 0,
    max: 1.5,
    step: 0.01,
  });
  svgFolder.addBinding(state, "lastCircles", {
    label: "Last circles",
    readonly: true,
  });
  svgFolder.addButton({ title: "Export A5 SVG" }).on("click", () => {
    const count = onExportSvg({
      dotRadiusMm: state.dotRadiusMm,
      minSpacingMm: state.minSpacingMm,
    });
    if (typeof count === "number") {
      state.lastCircles = count.toLocaleString();
      pane.refresh();
    }
  });

  return {
    dispose() {
      pane.dispose();
    },
  };
}
