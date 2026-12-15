import type { Page } from "@playwright/test";

import { expect, nextSave, test } from "./support";

type Frame = {
  options: {
    format: string;
    quality: number;
    scale: number;
    target: { amount: number; unit: string } | null;
  };
  view: { x: number; y: number; w: number; h: number };
};

const canvas = '[data-testid="gpu-viewport"]';
const frames = (page: Page) =>
  page.evaluate(
    () => (window as unknown as { __fake: { webFrames: unknown[] } }).__fake.webFrames,
  ) as Promise<Frame[]>;
const outputs = (page: Page) =>
  page.evaluate(
    () => (window as unknown as { __fake: { outputs: unknown[] } }).__fake.outputs,
  ) as Promise<{ kind: string; path?: string; options: Frame["options"] }[]>;

async function newPicture(page: Page) {
  await page.keyboard.press("Control+n");
  await page.getByRole("button", { name: "Create" }).click();
  await expect(page.getByRole("tree", { name: "Layer list" })).toBeVisible();
  await expect(page.locator(canvas)).toBeVisible();
}

async function openWeb(page: Page) {
  await page.getByRole("menuitem", { name: "File", exact: true }).click();
  await page.getByRole("menuitem", { name: /^Save for web/ }).click();
  await expect(page.getByTestId("save-for-web")).toBeVisible();
}

const sizeOf = async (page: Page) => (await page.getByTestId("web-size").textContent()) ?? "";

test.describe("save for web", () => {
  test("shows both sides, the real size and time, and refetches when a setting changes", async ({
    page,
  }) => {
    await newPicture(page);
    await openWeb(page);
    const dialog = page.getByRole("dialog", { name: "Save for web" });
    await expect(dialog.getByTestId("web-original")).toContainText("Original");
    await expect(dialog.getByTestId("web-optimised")).toContainText("Optimised");
    await expect(dialog.getByTestId("web-original")).toContainText("6000 × 4000 px");

    // the engine's size and time are shown as they came
    await expect(page.getByTestId("web-time")).toHaveText("42 ms");
    const first = await sizeOf(page);
    expect(first).toMatch(/(KB|MB)$/);
    await expect(dialog.getByTestId("web-optimised")).toContainText(/ · .* · encoded in 42 ms/);
    // a 24 megapixel picture is far over what the panes take whole, so only a part is asked for
    const asked = await frames(page);
    expect(asked.length).toBeGreaterThan(0);
    expect(asked[0]?.view.w).toBeLessThanOrEqual(2048);
    await expect(dialog.getByText(/only the part in view is previewed/)).toBeVisible();

    // both panes draw the pixels the engine sent
    await expect(dialog.getByTestId("web-original").locator("canvas")).toBeVisible();
    await expect(dialog.getByTestId("web-optimised").locator("canvas")).toBeVisible();

    // png has no quality, jpeg has
    await dialog.getByRole("radio", { name: "JPEG" }).click();
    await expect.poll(async () => (await frames(page)).at(-1)?.options.format).toBe("jpeg");
    await expect(dialog.getByRole("slider", { name: "Quality" })).toBeVisible();
    await expect.poll(() => sizeOf(page)).not.toBe(first);
    const jpeg = await sizeOf(page);
    // a lower quality asks again and the size changes
    const before = (await frames(page)).length;
    await dialog.getByRole("slider", { name: "Quality" }).fill("20");
    await expect.poll(async () => (await frames(page)).length).toBeGreaterThan(before);
    expect((await frames(page)).at(-1)?.options.quality).toBe(20);
    await expect.poll(() => sizeOf(page)).not.toBe(jpeg);

    // another format asks again
    await dialog.getByRole("radio", { name: "WebP" }).click();
    await expect.poll(async () => (await frames(page)).at(-1)?.options.format).toBe("webp");

    // a smaller size is another picture
    await dialog.getByRole("combobox", { name: "Size of the saved picture" }).selectOption("50");
    await expect.poll(async () => (await frames(page)).at(-1)?.options.scale).toBe(50);
    await expect(dialog.getByTestId("web-original")).toContainText("3000 × 2000 px");
  });

  test("zoom and pan are shared by the two sides", async ({ page }) => {
    await newPicture(page);
    await openWeb(page);
    const dialog = page.getByRole("dialog", { name: "Save for web" });
    await expect(dialog.getByTestId("web-original").locator("canvas")).toBeVisible();
    await dialog.getByRole("button", { name: "100%", exact: true }).click();
    await expect(dialog.getByLabel("Zoom", { exact: true })).toHaveText("100%");
    const transform = (side: string) =>
      dialog
        .getByTestId(side)
        .locator("canvas")
        .evaluate((c) => (c as HTMLElement).style.transform);
    expect(await transform("web-original")).toBe(await transform("web-optimised"));

    // dragging one pane moves both
    const before = await transform("web-original");
    const box = await dialog.getByTestId("web-original").getByRole("img").boundingBox();
    if (!box) throw new Error("pane is not on screen");
    await page.mouse.move(box.x + 50, box.y + 50);
    await page.mouse.down();
    await page.mouse.move(box.x + 120, box.y + 90, { steps: 4 });
    await page.mouse.up();
    const after = await transform("web-original");
    expect(after).not.toBe(before);
    expect(await transform("web-optimised")).toBe(after);

    // the wheel zooms both
    await page.mouse.move(box.x + 100, box.y + 100);
    await page.mouse.wheel(0, -300);
    await expect(dialog.getByLabel("Zoom", { exact: true })).not.toHaveText("100%");
    expect(await transform("web-original")).toBe(await transform("web-optimised"));
  });

  test("export to a size asks for it and the saved file is the one that was previewed", async ({
    page,
  }) => {
    await newPicture(page);
    await openWeb(page);
    const dialog = page.getByRole("dialog", { name: "Save for web" });
    await expect(page.getByTestId("web-size")).toBeVisible();

    await dialog.getByRole("checkbox", { name: "Fit under a size" }).check();
    await dialog.getByRole("spinbutton", { name: "Size", exact: true }).fill("0.2");
    await expect
      .poll(async () => (await frames(page)).at(-1)?.options.target)
      .toEqual({ amount: 0.2, unit: "MB" });
    // the file is not bigger than what was asked for
    await expect.poll(() => sizeOf(page)).toMatch(/^(1\d\d|200) KB$/);

    await nextSave(page, "/fake/out/photo.webp");
    await dialog.getByRole("radio", { name: "WebP" }).click();
    await dialog.getByRole("button", { name: "Save…" }).click();
    await expect(dialog).toBeHidden();
    await expect.poll(async () => (await outputs(page)).length).toBe(1);
    const saved = (await outputs(page))[0];
    expect(saved?.kind).toBe("web");
    expect(saved?.path).toBe("/fake/out/photo.webp");
    expect(saved?.options.format).toBe("webp");
    expect(saved?.options.target).toEqual({ amount: 0.2, unit: "MB" });
    await expect(page.getByText("Saving for the web")).toBeVisible();
  });

  test("cancelling the save dialog writes nothing", async ({ page }) => {
    await newPicture(page);
    await openWeb(page);
    const dialog = page.getByRole("dialog", { name: "Save for web" });
    await expect(page.getByTestId("web-size")).toBeVisible();
    await nextSave(page, "");
    await dialog.getByRole("button", { name: "Save…" }).click();
    expect(await outputs(page)).toHaveLength(0);
  });

  test("the file menu saves a photoshop file as a job", async ({ page }) => {
    await newPicture(page);
    await nextSave(page, "/fake/out/art.psd");
    await page.getByRole("menuitem", { name: "File", exact: true }).click();
    await page.getByRole("menuitem", { name: /^Save as Photoshop file/ }).click();
    await expect.poll(async () => (await outputs(page)).map((o) => o.kind)).toEqual(["psd"]);
    expect((await outputs(page))[0]?.path).toBe("/fake/out/art.psd");
  });
});
