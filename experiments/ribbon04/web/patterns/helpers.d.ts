export function createCanvas(
  width: number,
  height: number,
): { canvas: HTMLCanvasElement; ctx: CanvasRenderingContext2D };

export function seededPatternRandom(seed: string): () => number;
