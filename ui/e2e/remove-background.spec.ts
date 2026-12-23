import type { Page } from "@playwright/test";

import { centreOf, dragFiles, dropFiles, expect, mod, nextDialog, test } from "./support";

interface Fake {
  openPictures: boolean;
  noSubject: boolean;
  finishJobs: () => void;
  cutouts: { layer: unknown; quality: string }[];
  strokes: {
    settings: { keep: boolean; size: number; cutout: number };
    points: unknown[];
    ended: boolean;
  }[];
  imageCommands: { kind: string; params: Record<string, unknown> }[];
  imagePreviews: { cutout: { layer: number; view: string } | null }[];
}

const canvas = '[data-testid="gpu-viewport"]';

const read = <K extends keyof Fake>(page: Page, key: K) =>
  page.evaluate(
    (k) => (window as unknown as { __fake: Record<string, unknown> }).__fake[k],
    key,
  ) as Promise<Fake[K]>;
const set = (page: Page, patch: Partial<Pick<Fake, "openPictures" | "noSubject">>) =>
  page.evaluate((p) => {
    Object.assign((window as unknown as { __fake: object }).__fake, p);
  }, patch);
const finish = (page: Page) =>
  page.evaluate(() => {
    (window as unknown as { __fake: { finishJobs: () => void } }).__fake.finishJobs();
  });

const panel = (page: Page) => page.getByRole("dialog", { name: "Remove background" });
const shownView = async (page: Page) => (await read(page, "imagePreviews")).at(-1)?.cutout?.view;
const lastSettings = async (page: Page) =>
  (await read(page, "imageCommands")).filter((c) => c.kind === "image.cutout.set").at(-1)?.params;

async function newPicture(page: Page) {
  await page.keyboard.press(`${mod}+n`);
  await page.getByRole("button", { name: "Create" }).click();
  await expect(page.getByRole("tree", { name: "Layer list" })).toBeVisible();
  await expect(page.locator(canvas)).toBeVisible();
}

/** a new picture with its background removed and the mode open */
async function cutOut(page: Page) {
  await newPicture(page);
  await page.getByRole("button", { name: "Remove background" }).click();
  await expect(panel(page).getByRole("progressbar")).toBeVisible();
  await finish(page);
  await expect(panel(page).getByRole("radio", { name: "Keep", exact: true }).first()).toBeEnabled();
}

async function drag(page: Page, fx: number, fy: number) {
  const box = await page.locator(canvas).boundingBox();
  if (!box) throw new Error("the viewport is not on screen");
  const [x, y] = [box.x + box.width * fx, box.y + box.height * fy];
  await page.mouse.move(x, y);
  await page.mouse.down();
  await page.mouse.move(x + 30, y + 10, { steps: 4 });
  await page.mouse.up();
}

const strokesDone = async (page: Page) =>
  (await read(page, "strokes")).filter((s) => s.ended).length;

test.describe("remove background", () => {
  test("a photo dropped on the home card is cut out straight away", async ({ page }) => {
    await set(page, { openPictures: true });
    const card = await centreOf(page, '[data-drop-tool="remove_background"]');
    await dragFiles(page, ["/photos/cat.jpg"], card.x, card.y);
    await dropFiles(page, ["/photos/cat.jpg"], card.x, card.y);

    await expect(page.getByRole("tab", { name: /cat\.jpg/ })).toBeVisible();
    await expect(panel(page)).toBeVisible();
    await expect(panel(page).getByText("Downloading BiRefNet, only this once")).toBeVisible();
    expect(await read(page, "cutouts")).toEqual([{ layer: 1, quality: "best" }]);
    // nothing to paint on or adjust until the mask is there
    await expect(panel(page).getByRole("button", { name: "Done" })).toBeDisabled();

    await finish(page);
    await expect(panel(page).getByRole("progressbar")).toBeHidden();
    await expect(panel(page).getByRole("button", { name: "Done" })).toBeEnabled();
    expect(await shownView(page)).toBe("overlay");
    await panel(page).getByRole("button", { name: "Done" }).click();
    await expect(panel(page)).toBeHidden();
    // the mask stays, and the same button now opens it again without a new search
    await page.getByRole("button", { name: "Touch up the cutout" }).click();
    await expect(panel(page).getByLabel("Softness", { exact: true })).toBeVisible();
    expect(await read(page, "cutouts")).toHaveLength(1);
  });

  test("clicking the home card asks for a photo", async ({ page }) => {
    await set(page, { openPictures: true });
    await nextDialog(page, ["/photos/dog.png"]);
    await page.locator('[data-drop-tool="remove_background"]').click();
    await expect(panel(page)).toBeVisible();
    expect(await read(page, "cutouts")).toHaveLength(1);
  });

  test("keep and erase brushes paint the mask", async ({ page }) => {
    await cutOut(page);
    await drag(page, 0.3, 0.4);
    await expect.poll(() => strokesDone(page)).toBe(1);
    // x swaps the brushes, alt swaps them for one stroke
    await page.keyboard.press("x");
    await expect(panel(page).getByRole("radio", { name: "Erase" })).toHaveAttribute(
      "aria-checked",
      "true",
    );
    await drag(page, 0.5, 0.5);
    await expect.poll(() => strokesDone(page)).toBe(2);
    await page.keyboard.down("Alt");
    await drag(page, 0.6, 0.6);
    await page.keyboard.up("Alt");
    await expect.poll(() => strokesDone(page)).toBe(3);
    const strokes = await read(page, "strokes");
    expect(strokes.map((s) => s.settings.keep)).toEqual([true, false, true]);
    expect(strokes[0]?.settings.cutout).toBe(1);
    expect(strokes[0]?.points.length).toBeGreaterThan(1);

    const before = strokes[0]?.settings.size ?? 0;
    await page.keyboard.press("]");
    await drag(page, 0.4, 0.6);
    await expect.poll(() => strokesDone(page)).toBe(4);
    expect((await read(page, "strokes"))[3]?.settings.size).toBeGreaterThan(before);

    await panel(page).getByRole("button", { name: "Clear brush strokes" }).click();
    await expect(panel(page).getByRole("button", { name: "Clear brush strokes" })).toBeHidden();
  });

  test("the views change what the picture shows", async ({ page }) => {
    await cutOut(page);
    const view = panel(page).getByRole("radiogroup", { name: "View" });
    for (const [name, id] of [
      ["Checker", "checkerboard"],
      ["Colour", "color"],
      ["Original", "original"],
    ] as const) {
      await view.getByRole("radio", { name }).click();
      await expect.poll(() => shownView(page)).toBe(id);
    }
    // painting on the original would show nothing, so the mask comes back
    await drag(page, 0.4, 0.4);
    await expect.poll(() => shownView(page)).toBe("overlay");
    await page.keyboard.press("f");
    await expect.poll(() => shownView(page)).toBe("checkerboard");
  });

  test("edge, background and shadow settings", async ({ page }) => {
    await cutOut(page);
    await panel(page).getByLabel("Softness", { exact: true }).fill("40");
    await expect.poll(async () => (await lastSettings(page))?.edge).toBe(0.4);
    await panel(page).getByLabel("Hair and fur", { exact: true }).fill("80");
    // the second change keeps the first
    await expect.poll(() => lastSettings(page)).toMatchObject({ edge: 0.4, hair: 0.8 });

    const background = panel(page).getByRole("radiogroup", { name: "New background" });
    await background.getByRole("radio", { name: "Colour" }).click();
    await expect
      .poll(async () => (await lastSettings(page))?.background)
      .toMatchObject({
        type: "color",
      });
    // a new background shows at once
    await expect.poll(() => shownView(page)).toBe("result");
    await background.getByRole("radio", { name: "Blur" }).click();
    await expect
      .poll(async () => (await lastSettings(page))?.background)
      .toEqual({
        type: "blur",
        amount: 0.4,
      });
    await nextDialog(page, ["/photos/beach.jpg"]);
    await background.getByRole("radio", { name: "Picture" }).click();
    await expect(panel(page).getByText("beach.jpg")).toBeVisible();

    const shadow = panel(page).getByRole("radiogroup", { name: "Shadow" });
    await shadow.getByRole("radio", { name: "Add" }).click();
    await expect
      .poll(async () => (await lastSettings(page))?.shadow)
      .toMatchObject({
        type: "drop",
      });
    await shadow.getByRole("radio", { name: "Keep" }).click();
    await expect
      .poll(async () => (await lastSettings(page))?.shadow)
      .toEqual({
        type: "keep",
        strength: 1,
      });

    // undo goes back one change at a time, and the panel follows
    await page.keyboard.press(`${mod}+z`);
    await expect(shadow.getByRole("radio", { name: "Add" })).toHaveAttribute(
      "aria-checked",
      "true",
    );
  });

  test("cancel puts the picture back, and that can be taken back", async ({ page }) => {
    await cutOut(page);
    await drag(page, 0.4, 0.4);
    await expect.poll(() => strokesDone(page)).toBe(1);
    await panel(page).getByRole("button", { name: "Cancel" }).click();
    await expect(panel(page)).toBeHidden();
    await expect(page.getByRole("button", { name: "Remove background" })).toBeVisible();
    await page.getByRole("button", { name: "Bring the cutout back" }).click();
    await expect(page.getByRole("button", { name: "Touch up the cutout" })).toBeVisible();
  });

  test("the search can be stopped and started again", async ({ page }) => {
    await newPicture(page);
    await page.getByRole("button", { name: "Remove background" }).click();
    await panel(page).getByRole("button", { name: "Stop" }).click();
    await expect(panel(page).getByText("Nothing is cut out yet")).toBeVisible();
    await finish(page);
    await panel(page).getByRole("radio", { name: "Faster" }).click();
    await panel(page).getByRole("button", { name: "Find the subject" }).click();
    await finish(page);
    await expect(panel(page).getByRole("button", { name: "Done" })).toBeEnabled();
    expect((await read(page, "cutouts")).map((c) => c.quality)).toEqual(["best", "fast"]);
  });

  test("with no subject found the brushes take over", async ({ page }) => {
    await newPicture(page);
    await set(page, { noSubject: true });
    await page.getByRole("button", { name: "Remove background" }).click();
    await finish(page);
    await expect(panel(page).getByRole("alert")).toContainText("No clear subject");
    await panel(page).getByRole("button", { name: "Cut out by hand" }).click();
    await expect(panel(page).getByRole("alert")).toBeHidden();
    await drag(page, 0.2, 0.3);
    await expect.poll(() => strokesDone(page)).toBe(1);
    expect((await read(page, "strokes"))[0]?.settings.keep).toBe(false);
  });
});
