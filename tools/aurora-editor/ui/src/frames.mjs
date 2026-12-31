// WebGPU capture must run synchronously inside the frame that acknowledged
// the request. Bound the entire wait even when the viewport stops drawing.
export function waitForFrame(child, read, timeout) {
  return new Promise((resolve, reject) => {
    let handle = child.requestAnimationFrame(check);
    const timer = setTimeout(() => {
      child.cancelAnimationFrame(handle);
      reject(new Error("The viewport is not drawing. Bring the editor window to the front and try again."));
    }, timeout);
    function check() {
      try {
        const result = read();
        if (result === undefined) {
          handle = child.requestAnimationFrame(check);
          return;
        }
        clearTimeout(timer);
        resolve(result);
      } catch (error) {
        clearTimeout(timer);
        reject(error);
      }
    }
  });
}
