import type { Page } from "@playwright/test";

import { expect, finishJobs, mod, openTool, test } from "./support";

const canvas = '[data-testid="gpu-viewport"]';

interface Mark {
  points: [number, number][];
  size: number;
}

const removed = (page: Page) =>
  page.evaluate(() => (window as unknown as { __fake: { removed: Mark[][] } }).__fake.removed);

async function newPicture(page: Page) {
  await page.keyboard.press(`${mod}+n`);
  await page.getByRole("button", { name: "Create" }).click();
  await expect(page.getByRole("tree", { name: "Layer list" })).toBeVisible();
  await expect(page.locator(canvas)).toBeVisible();
}

async function at(page: Page, fx: number, fy: number) {
  const box = await page.locator(canvas).boundingBox();
  if (!box) throw new Error("the viewport is not on screen");
  return { x: box.x + box.width * fx, y: box.y + box.height * fy };
}

async function stroke(page: Page, from: [number, number], to: [number, number]) {
  const [a, b] = [await at(page, ...from), await at(page, ...to)];
  await page.mouse.move(a.x, a.y);
  await page.mouse.down();
  await page.mouse.move(b.x, b.y, { steps: 5 });
  await page.mouse.up();
}

/** how red the overlay is at a point, clear of the pointer */
async function marked(page: Page, fx: number, fy: number) {
  const p = await at(page, fx, fy);
  const px = await page.evaluate(
    ({ x, y, sel }) => {
      const over = document.querySelector(sel)?.nextElementSibling as HTMLCanvasElement;
      const box = over.getBoundingClientRect();
      const k = over.width / box.width;
      const at = over.getContext("2d")?.getImageData((x - box.x) * k, (y - box.y) * k, 1, 1).data;
      return [at?.[0] ?? 0, at?.[3] ?? 0];
    },
    { ...p, sel: canvas },
  );
  return (px[0] ?? 0) > 200 && (px[1] ?? 0) > 60;
}

const status = (page: Page, title: string) =>
  page.getByRole("status").filter({ hasText: title }).first();
const layers = (page: Page) => page.getByRole("tree", { name: "Layer list" });

test.describe("object remover", () => {
  test("a stroke removes what it covers, on a new layer", async ({ page }) => {
    await newPicture(page);
    await page.keyboard.press("k");
    await stroke(page, [0.4, 0.5], [0.6, 0.5]);
    await expect.poll(async () => (await removed(page)).length).toBe(1);
    const [marks] = await removed(page);
    expect(marks).toHaveLength(1);
    expect(marks?.[0]?.points.length).toBeGreaterThan(2);
    // the paint stays until the job is done
    await expect(status(page, "Remove object")).toBeVisible();
    await expect.poll(() => marked(page, 0.5, 0.5)).toBe(true);
    await finishJobs(page);
    await expect(layers(page).getByText("Removed object 1")).toBeVisible();
    await expect.poll(() => marked(page, 0.5, 0.5)).toBe(false);
    await expect(status(page, "Remove object")).toHaveCount(0);
  });

  test("several strokes can go together, or be cleared", async ({ page }) => {
    await newPicture(page);
    await page.keyboard.press("k");
    await page.getByLabel("Remove after each stroke").uncheck();
    const go = page.getByRole("button", { name: "Remove", exact: true });
    await expect(go).toBeDisabled();
    await stroke(page, [0.3, 0.3], [0.4, 0.3]);
    await page.keyboard.press("Escape");
    await expect(go).toBeDisabled();
    await stroke(page, [0.3, 0.3], [0.4, 0.3]);
    await stroke(page, [0.6, 0.6], [0.7, 0.6]);
    expect(await removed(page)).toHaveLength(0);
    await go.click();
    await expect.poll(async () => (await removed(page))[0]?.length).toBe(2);
    await expect(go).toBeDisabled();
  });

  test("stopping takes the paint away and leaves the picture", async ({ page }) => {
    await newPicture(page);
    await page.keyboard.press("k");
    await stroke(page, [0.4, 0.5], [0.6, 0.5]);
    await expect(status(page, "Remove object")).toBeVisible();
    await page.getByRole("button", { name: "Stop", exact: true }).click();
    await expect(status(page, "Remove object")).toHaveCount(0);
    await expect.poll(() => marked(page, 0.5, 0.5)).toBe(false);
    await expect(layers(page).getByText("Removed object 1")).toHaveCount(0);
  });

  test("the menu removes the selection, or picks the tool", async ({ page }) => {
    await newPicture(page);
    await page.getByRole("menuitem", { name: "Image", exact: true }).click();
    await page.getByRole("menuitem", { name: "Remove object" }).click();
    await expect(page.getByText("Paint over what should go")).toBeVisible();
    await expect(page.getByLabel("Remove after each stroke")).toBeVisible();
    expect(await removed(page)).toHaveLength(0);
    // select sky leaves a selection behind in the stand in
    await page.getByRole("menuitem", { name: "Select", exact: true }).click();
    await page.getByRole("menuitem", { name: "Select sky" }).click();
    await finishJobs(page);
    await page.getByRole("button", { name: "Remove selection" }).click();
    await expect.poll(() => removed(page)).toEqual([[]]);
  });
});

test.describe("upscale, faces and noise", () => {
  test("upscale asks how much and then grows the picture", async ({ page }) => {
    await newPicture(page);
    await page.getByRole("menuitem", { name: "Image", exact: true }).click();
    await page.getByRole("menuitem", { name: "Upscale" }).click();
    const dialog = page.getByRole("dialog", { name: "Upscale" });
    await expect(dialog.getByText(/after \d+ × \d+ px/)).toBeVisible();
    const before = await dialog.getByText(/after \d+ × \d+ px/).textContent();
    const [w, h] =
      /Now (\d+) × (\d+)/
        .exec(before ?? "")
        ?.slice(1)
        .map(Number) ?? [];
    await dialog.getByRole("radio", { name: "4x" }).click();
    const wanted = `${String((w ?? 0) * 4)} × ${String((h ?? 0) * 4)} px`;
    await expect(dialog.getByText(wanted)).toBeVisible();
    await dialog.getByRole("button", { name: "Upscale" }).click();
    await expect(status(page, "Upscale")).toContainText("Part 3 of 12");
    await finishJobs(page);
    await expect(page.getByText(`${wanted} ·`)).toBeVisible();
  });

  test("faces and noise land on layers of their own", async ({ page }) => {
    await newPicture(page);
    for (const [item, layer] of [
      ["Restore faces", "Restored faces 1"],
      ["Reduce noise", "Reduced noise 1"],
    ] as const) {
      await page.getByRole("menuitem", { name: "Image", exact: true }).click();
      await page.getByRole("menuitem", { name: item }).click();
      await expect(status(page, item)).toBeVisible();
      await finishJobs(page);
      await expect(layers(page).getByText(layer)).toBeVisible();
    }
  });

  test("a batch of photos is upscaled from the home card", async ({ page }) => {
    await openTool(page, "upscale", ["/media/cup.jpg", "/media/shoe.jpg"]);
    const files = page.getByRole("complementary", { name: "Files" });
    await page.getByRole("radio", { name: "4x" }).click();
    await page.getByRole("radio", { name: "Best detail" }).click();
    await files.getByRole("button", { name: "Upscale 2 photos" }).click();
    await expect(files.getByRole("status")).toHaveText("0 of 2 done");
    await finishJobs(page);
    await expect(files.getByRole("status")).toHaveText("2 of 2 done");
    await expect(files.getByText("8000 by 6000 pixels").first()).toBeVisible();
  });
});
