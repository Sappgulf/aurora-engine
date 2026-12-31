import { test, expect } from "@playwright/test";
import { PNG } from "pngjs";

const state = (page) => page.evaluate(() => JSON.parse(window.auroraState?.() ?? "null"));
const diagnostics = (page) => page.evaluate(() => JSON.parse(window.auroraDiagnostics?.() ?? "null"));

async function openDemo(page, path, testInfo) {
  const pageErrors = [];
  page.on("pageerror", (error) => pageErrors.push(error.message));
  page.on("console", (message) => {
    if (message.type() === "error" && /WebGPU|wgpu|validation error|panic/i.test(message.text())) {
      pageErrors.push(message.text());
    }
  });
  await page.goto(path);
  await expect.poll(() => diagnostics(page), { timeout: 30_000 }).not.toBeNull();
  const startup = await page.evaluate(() => ({
    wall_ms_to_first_frame_check: Math.round(performance.now()),
    wasm: performance.getEntriesByType("resource")
      .filter(({ name }) => new URL(name).pathname.endsWith(".wasm"))
      .map(({ name, decodedBodySize }) => ({ file: new URL(name).pathname, bytes: decodedBodySize })),
  }));
  expect(startup.wasm.reduce((sum, { bytes }) => sum + bytes, 0)).toBeGreaterThan(0);
  await testInfo.attach("startup", { body: JSON.stringify(startup, null, 2), contentType: "application/json" });
  return pageErrors;
}

async function measure(page, testInfo, name) {
  const report = await page.evaluate(async () => {
    const adapter = await navigator.gpu.requestAdapter();
    const info = adapter?.info;
    const samples = [];
    let lastFrame = -1;
    const warmup = performance.now() + 750;
    const until = warmup + 2_000;
    while (performance.now() < until) {
      await new Promise(requestAnimationFrame);
      const sample = JSON.parse(window.auroraDiagnostics());
      if (sample.frame !== lastFrame && performance.now() >= warmup) {
        samples.push(sample);
      }
      lastFrame = sample.frame;
    }
    const percentile = (sorted, ratio) => sorted[Math.ceil(sorted.length * ratio) - 1];
    const summarize = (key) => {
      const sorted = samples.map((sample) => sample[key]).sort((a, b) => a - b);
      return { p50: percentile(sorted, 0.5), p95: percentile(sorted, 0.95), p99: percentile(sorted, 0.99) };
    };
    return {
      viewport: { width: innerWidth, height: innerHeight, dpr: devicePixelRatio },
      adapter: { vendor: info?.vendor, architecture: info?.architecture, isFallback: info?.isFallbackAdapter },
      intervals: samples.length,
      phases_ms: Object.fromEntries(
        ["frame_ms", "fixed_cpu_ms", "update_cpu_ms", "render_cpu_ms", "sprite_upload_cpu_ms"]
          .map((key) => [key, summarize(key)]),
      ),
      last_sample: samples.at(-1),
    };
  });
  expect(report.intervals).toBeGreaterThan(8);
  expect(report.phases_ms.frame_ms.p95).toBeGreaterThan(0);
  await testInfo.attach(name, { body: JSON.stringify(report, null, 2), contentType: "application/json" });
}

test("physics lab drags and undoes an obstacle, runs a checkpoint, steps, and replays", async ({ page }, testInfo) => {
  const errors = await openDemo(page, "/physics/", testInfo);
  const canvas = page.locator("canvas");
  await canvas.focus();
  await page.keyboard.press("F2");
  await expect.poll(async () => (await state(page)).editing).toBe(true);

  const box = await canvas.boundingBox();
  const zoom = Math.min(box.width / 1240, box.height / 680) * 0.94;
  const platform = { x: box.x + box.width / 2 - 400 * zoom, y: box.y + box.height / 2 + 58 * zoom };
  await page.mouse.move(platform.x, platform.y);
  await page.mouse.down();
  await expect.poll(async () => (await state(page)).selection).toBe("OneWay(0)");
  await page.mouse.move(platform.x + 35, platform.y - 18, { steps: 4 });
  await page.mouse.up();
  await expect.poll(async () => (await state(page)).can_undo).toBe(true);
  await page.keyboard.press("z");
  await expect.poll(async () => (await state(page)).can_redo).toBe(true);
  await page.keyboard.press("y");
  await expect.poll(async () => (await state(page)).status).toBe("REDONE");
  await page.keyboard.press("Enter");
  await expect.poll(async () => (await state(page)).status).toBe("CHECKPOINT PLAYTEST");

  await page.keyboard.press("p");
  await expect.poll(async () => (await state(page)).paused).toBe(true);
  const { tick } = await state(page);
  await page.keyboard.press("n");
  await expect.poll(async () => (await state(page)).tick).toBe(tick + 1);

  await page.keyboard.press("F9");
  await expect.poll(async () => (await state(page)).status).toBe("RECORDING");
  await page.keyboard.down("d");
  await expect.poll(async () => (await state(page)).tick).toBeGreaterThan(24);
  await page.keyboard.up("d");
  await page.keyboard.press("F9");
  await expect.poll(async () => (await state(page)).status).toBe("RECORDING READY");
  await page.keyboard.press("F10");
  await expect.poll(async () => (await state(page)).status).toBe("REPLAY MATCH");

  await measure(page, testInfo, "physics-lab");
  expect(errors).toEqual([]);
});

test("lighting studio renders the embedded texture and changes the rendered pixels", async ({ page }, testInfo) => {
  const errors = await openDemo(page, "/studio/", testInfo);
  const canvas = page.locator("canvas");
  await canvas.focus();
  await expect.poll(async () => (await state(page)).textured_parts).toBe(1);
  await expect.poll(async () => (await diagnostics(page)).mesh_draw_calls).toBe(4);
  await page.keyboard.press("Space");
  await expect.poll(async () => (await state(page)).orbit).toBe(false);
  const before = PNG.sync.read(await canvas.screenshot({ path: testInfo.outputPath("lighting.png") }));
  await page.keyboard.press("i");
  await expect.poll(async () => (await state(page)).environment).toBe(false);
  const after = PNG.sync.read(await canvas.screenshot());
  const changed = before.data.filter((byte, index) => Math.abs(byte - after.data[index]) > 8).length;
  expect(changed).toBeGreaterThan(1000);
  await page.keyboard.press("s");
  await expect.poll(async () => (await diagnostics(page)).shadow_draw_calls).toBe(0);
  await page.keyboard.press("]");
  await expect.poll(async () => (await state(page)).exposure_quarter_stops).toBe(1);
  await page.keyboard.press("i");
  await page.keyboard.press("s");

  await measure(page, testInfo, "lighting-studio");
  await page.setViewportSize({ width: 390, height: 844 });
  await expect(canvas).toBeVisible();
  await canvas.screenshot({ path: testInfo.outputPath("lighting-phone.png") });
  expect(errors).toEqual([]);
});

test("platformer and Last Light still play through their normal entry points", async ({ page }, testInfo) => {
  const errors = await openDemo(page, "/platformer/", testInfo);
  await page.locator("canvas").click();
  await page.keyboard.press("Enter");
  await expect.poll(async () => (await state(page)).screen).toBe("playing");
  await page.keyboard.down("d");
  await expect.poll(async () => (await state(page)).ticks).toBeGreaterThan(20);
  await page.keyboard.up("d");
  await measure(page, testInfo, "platformer");

  const tacticalErrors = await openDemo(page, "/last-light/", testInfo);
  await expect.poll(async () => (await state(page)).screen).toBe("mission_select");
  await page.keyboard.press("Enter");
  await expect.poll(async () => (await state(page)).screen).toBe("briefing");
  await page.keyboard.press("Space");
  await expect.poll(async () => (await state(page)).screen).toBe("tactical");
  await page.evaluate(() => window.auroraGame("engage_kind", JSON.stringify({ attacker: "engineer", target: "bell_mine" })));
  await expect.poll(async () => (await state(page)).combat.engagement?.target).toBeTruthy();
  await expect.poll(async () => (await state(page)).visible_fog_cells).toBeGreaterThan(0);
  await measure(page, testInfo, "last-light-combat");
  expect([...errors, ...tacticalErrors]).toEqual([]);
});
