type PatternGenerator = (
  width: number,
  height: number,
  scale: number,
  foreground: string,
  background: string,
  rng: () => number,
) => HTMLCanvasElement;

export const patternGenerators: PatternGenerator[];
