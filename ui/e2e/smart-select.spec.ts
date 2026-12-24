import type { Page } from "@playwright/test";

import { expect, mod, test } from "./support";

interface Fake {
  hovers: [number, number][];
  objectClicks: { at: [number, number]; mode?: string; keep?: boolean }[];
  noAi: boolean;
}

const canvas = '[data-testid="gpu-viewport"]';

const read = <K extends keyof Fake>(page: Page, key: K) =>
  page.evaluate(
    (k) => (window as unknown as { __fake: Record<string, unknown> }).__fake[k],
    key,
  ) as Promise<Fake[K]>;
const finish = (page: Page) =>
  page.evaluate(() => {
    (window as unknown as { __fake: { finishJobs: () => void } }).__fake.finishJobs();
  });

async function newPicture(page: Page) {
  await page.keyboard.press(`${mod}+n`);
  await page.getByRole("button", { name: "Create" }).click();
  await expect(page.getByRole("tree", { name: "Layer list" })).toBeVisible();
  await expect(page.locator(canvas)).toBeVisible();
}

async function point(page: Page, fx: number, fy: number) {
  const box = await page.locator(canvas).boundingBox();
  if (!box) throw new Error("the viewport is not on screen");
  return { x: box.x + box.width * fx, y: box.y + box.height * fy };
}

async function hover(page: Page, fx: number, fy: number) {
  const p = await point(page, fx, fy);
  await page.mouse.move(p.x, p.y);
}

/** true if the overlay draws something a few pixels off a point, clear of the pointer */
async function highlighted(page: Page, fx: number, fy: number) {
  const at = await point(page, fx, fy);
  const p = { x: at.x + 4, y: at.y + 4 };
  const alpha = await page.evaluate(
    ({ x, y, sel }) => {
      const over = document.querySelector(sel)?.nextElementSibling as HTMLCanvasElement;
      const box = over.getBoundingClientRect();
      const k = over.width / box.width;
      const px = over.getContext("2d")?.getImageData((x - box.x) * k, (y - box.y) * k, 1, 1).data;
      return px?.[3] ?? 0;
    },
    { ...p, sel: canvas },
  );
  return alpha > 0;
}

const clicks = (page: Page) => read(page, "objectClicks");
const options = (page: Page) => page.getByRole("radiogroup", { name: "Selection mode" });

test.describe("smart select", () => {
  test("hovering shows the object, clicks add and take away", async ({ page }) => {
    await newPicture(page);
    await page.keyboard.press("n");
    await expect(page.getByRole("button", { name: /^Smart select/ })).toHaveAttribute(
      "aria-pressed",
      "true",
    );
    await expect(
      page.getByRole("status").getByText("Downloading Segment Anything 2.1 (tiny)").first(),
    ).toBeVisible();
    // nothing to ask before the layer was looked at
    await hover(page, 0.5, 0.5);
    expect(await read(page, "hovers")).toHaveLength(0);
    await finish(page);
    await expect(page.getByText("Point at an object and click to select it")).toBeVisible();

    await hover(page, 0.45, 0.5);
    await expect.poll(() => highlighted(page, 0.45, 0.5)).toBe(true);
    expect(await clicks(page)).toHaveLength(0);
    await page.mouse.down();
    await page.mouse.up();
    await expect.poll(async () => (await clicks(page)).map((c) => c.mode)).toEqual(["add"]);

    const at = await point(page, 0.5, 0.5);
    await page.keyboard.down("Alt");
    await page.mouse.click(at.x, at.y);
    await page.keyboard.up("Alt");
    await page.keyboard.down("Shift");
    await page.mouse.click(at.x, at.y);
    await page.keyboard.up("Shift");
    await expect
      .poll(async () => (await clicks(page)).map((c) => c.mode))
      .toEqual(["add", "subtract", "add"]);

    // with "New" a plain click starts over, and shift still adds
    await options(page).getByRole("radio", { name: "New" }).click();
    await page.mouse.click(at.x, at.y);
    await expect.poll(async () => (await clicks(page)).at(-1)?.mode).toBe("replace");
    // each click is one step: four of them
    await page.getByRole("tab", { name: "History" }).click();
    const steps = page.getByText("Smart select", { exact: true });
    await expect(steps).toHaveCount(4);
  });

  test("the highlight goes when the pointer leaves", async ({ page }) => {
    await newPicture(page);
    await page.keyboard.press("n");
    await finish(page);
    await expect(page.getByText("Point at an object and click to select it")).toBeVisible();
    await hover(page, 0.5, 0.5);
    await expect.poll(() => highlighted(page, 0.5, 0.5)).toBe(true);
    await page.getByRole("tree", { name: "Layer list" }).hover();
    await expect.poll(() => highlighted(page, 0.5, 0.5)).toBe(false);
  });

  test("getting ready can be stopped, and started again by hand", async ({ page }) => {
    await newPicture(page);
    await page.keyboard.press("n");
    await page.getByRole("button", { name: "Stop", exact: true }).click();
    await expect(page.getByText("Vellum has to look at this layer once first")).toBeVisible();
    await page.getByRole("button", { name: "Look at the layer" }).click();
    await finish(page);
    await expect(page.getByText("Point at an object and click to select it")).toBeVisible();
  });

  test("without the ai tools it says so", async ({ page }) => {
    await page.evaluate(() => {
      (window as unknown as { __fake: Fake }).__fake.noAi = true;
    });
    await newPicture(page);
    await page.keyboard.press("n");
    await expect(page.getByRole("alert").filter({ hasText: "The AI tools are off" })).toBeVisible();
  });
});

test.describe("clicking objects in remove background", () => {
  test("a click keeps or erases what the hover shows", async ({ page }) => {
    await newPicture(page);
    await page.getByRole("button", { name: "Remove background" }).click();
    await finish(page);
    const panel = page.getByRole("dialog", { name: "Remove background" });
    await expect(panel.getByRole("button", { name: "Done" })).toBeEnabled();
    // the brush is still what the mode opens with, and nothing was looked at for it
    await expect(panel.getByRole("radio", { name: "Brush" })).toHaveAttribute(
      "aria-checked",
      "true",
    );
    await page.keyboard.press("c");
    await expect(panel.getByText("Downloading Segment Anything 2.1 (tiny)")).toBeVisible();
    await expect(panel.getByLabel("Hardness", { exact: true })).toBeHidden();
    await finish(page);
    await expect(panel.getByText("to see what a click would keep")).toBeVisible();

    await hover(page, 0.5, 0.5);
    await expect.poll(() => highlighted(page, 0.5, 0.5)).toBe(true);
    const at = await point(page, 0.5, 0.5);
    await page.mouse.click(at.x, at.y);
    await page.keyboard.press("x");
    await expect(panel.getByText("to see what a click would erase")).toBeVisible();
    await page.mouse.click(at.x, at.y);
    await page.keyboard.down("Alt");
    await page.mouse.click(at.x, at.y);
    await page.keyboard.up("Alt");
    await expect
      .poll(async () => (await clicks(page)).map((c) => c.keep))
      .toEqual([true, false, true]);

    // clicks and strokes are cleared together
    await panel.getByRole("button", { name: "Clear touch ups" }).click();
    await expect(panel.getByRole("button", { name: "Clear touch ups" })).toBeHidden();
  });
});

test.describe("select menu", () => {
  test("selects the subject or the sky, and can be stopped", async ({ page }) => {
    await newPicture(page);
    const status = page.getByRole("status").filter({ hasText: "Select sky" });

    await page.getByRole("menuitem", { name: "Select", exact: true }).click();
    await page.getByRole("menuitem", { name: "Select sky" }).click();
    await expect(status).toBeVisible();
    await finish(page);
    await expect(status).toHaveCount(0);
    await page.getByRole("tab", { name: "History" }).click();
    const steps = page.getByRole("region", { name: "History" });
    await expect(steps.getByText("Select sky")).toBeVisible();

    await page.getByRole("menuitem", { name: "Select", exact: true }).click();
    await page.getByRole("menuitem", { name: "Select subject" }).click();
    await page.getByRole("button", { name: "Stop" }).click();
    await finish(page);
    await expect(steps.getByText("Select subject")).toHaveCount(0);
  });
});
