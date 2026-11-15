export function download(blob: Blob, filename: string) {
  const url = URL.createObjectURL(blob);
  const link = document.createElement("a");
  link.href = url;
  link.download = filename;
  link.click();
  setTimeout(() => URL.revokeObjectURL(url), 10_000);
}

export function savePng(canvas: HTMLCanvasElement, filename: string): Promise<void> {
  // Called immediately after the WebGPU frame, before the browser releases its canvas texture.
  return new Promise((resolve, reject) =>
    canvas.toBlob((blob) => {
      if (!blob) {
        reject(new Error("Canvas capture returned no image"));
        return;
      }
      download(blob, filename);
      resolve();
    }, "image/png"),
  );
}
