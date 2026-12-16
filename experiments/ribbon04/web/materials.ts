import { createCanvas, seededPatternRandom } from "./patterns/helpers.js";
import { patternGenerators } from "./patterns/index.js";

const tileSize = 256;
const padding = 2;
const cellSize = tileSize + 2 * padding;
const columns = 4;
const atlasSize = columns * cellSize;
const patternCount = 15;

export function paletteColorHex(palette: number[], index: number) {
  const hex = palette.slice(index * 3, index * 3 + 3).map((channel) =>
    Math.round(channel * 255)
      .toString(16)
      .padStart(2, "0"),
  );
  return `#${hex.join("")}`;
}

// Duplicate the edge texels and corners so filtering stays within the material.
function writeTile(ctx: CanvasRenderingContext2D, tile: HTMLCanvasElement, index: number) {
  const x = (index % columns) * cellSize + padding;
  const y = Math.floor(index / columns) * cellSize + padding;
  const end = tileSize - 1;
  ctx.drawImage(tile, x, y);
  ctx.drawImage(tile, 0, 0, 1, tileSize, x - padding, y, padding, tileSize);
  ctx.drawImage(tile, end, 0, 1, tileSize, x + tileSize, y, padding, tileSize);
  ctx.drawImage(tile, 0, 0, tileSize, 1, x, y - padding, tileSize, padding);
  ctx.drawImage(tile, 0, end, tileSize, 1, x, y + tileSize, tileSize, padding);
  for (const [sx, sy, dx, dy] of [
    [0, 0, -padding, -padding],
    [end, 0, tileSize, -padding],
    [0, end, -padding, tileSize],
    [end, end, tileSize, tileSize],
  ]) {
    ctx.drawImage(tile, sx, sy, 1, 1, x + dx, y + dy, padding, padding);
  }
}

export function buildPatternAtlas(): Uint8Array {
  const { ctx } = createCanvas(atlasSize, atlasSize);
  const { canvas: tile, ctx: tileContext } = createCanvas(tileSize, tileSize);
  const rng = seededPatternRandom("ribbon04:materials");
  ctx.fillStyle = "#ffffff";
  ctx.fillRect(0, 0, atlasSize, atlasSize);

  for (let index = 0; index < patternCount; index++) {
    const generate = patternGenerators[index % patternGenerators.length];
    const pattern = generate(tileSize, tileSize, 1, "#000000", "#ffffff", rng);
    tileContext.fillStyle = "#ffffff";
    tileContext.fillRect(0, 0, tileSize, tileSize);
    tileContext.save();
    tileContext.translate(tileSize / 2, tileSize / 2);
    tileContext.rotate(((index % 4) * Math.PI) / 2);
    tileContext.drawImage(pattern, -tileSize / 2, -tileSize / 2);
    tileContext.restore();
    writeTile(ctx, tile, index);
  }

  const { buffer } = ctx.getImageData(0, 0, atlasSize, atlasSize).data;
  return new Uint8Array(buffer);
}
