export function saveJpg(canvas: HTMLCanvasElement, filename: string): Promise<void> {
  // Capture immediately after the WebGPU frame, before its canvas texture is released.
  return new Promise((resolve, reject) => {
    canvas.toBlob(
      (blob) => {
        if (!blob) {
          reject(new Error("Canvas capture returned no image"));
          return;
        }
        const url = URL.createObjectURL(blob);
        const link = document.createElement("a");
        link.href = url;
        link.download = filename;
        link.click();
        setTimeout(() => URL.revokeObjectURL(url), 10_000);
        resolve();
      },
      "image/jpeg",
      0.95,
    );
  });
}
