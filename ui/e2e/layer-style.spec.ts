import type { Page } from "@playwright/test";

import { expect, test } from "./support";

type Style = Record<string, { blend: { enabled: boolean; opacity: number } } | boolean | null>;
type Command = { kind: string; params: { ids?: number[]; style?: Style | null; paste?: boolean } };
type Preview = { style: { layer: number; style: Style | null } | null };

const canvas = '[data-testid="gpu-viewport"]';

const styleCommands = (page: Page) =>
  page.evaluate(() =>
    (
      window as unknown as { __fake: { imageCommands: { kind: string }[] } }
    ).__fake.imageCommands.filter((c) => c.kind.startsWith("image.style.")),
  ) as Promise<Command[]>;
const lastPreview = (page: Page) =>
  page.evaluate(() => {
    const all = (window as unknown as { __fake: { imagePreviews: unknown[] } }).__fake
      .imagePreviews;
    return all.at(-1) ?? null;
  }) as Promise<Preview | null>;

async function newPicture(page: Page) {
  await page.keyboard.press("Control+n");
  await page.getByRole("button", { name: "Create" }).click();
  await expect(page.getByRole("tree", { name: "Layer list" })).toBeVisible();
  await expect(page.locator(canvas)).toBeVisible();
}

async function openStyle(page: Page) {
  await page.getByRole("menuitem", { name: "Layer", exact: true }).click();
  await page.getByRole("menuitem", { name: /^Layer style/ }).click();
  await expect(page.getByRole("dialog", { name: "Layer style" })).toBeVisible();
}

test.describe("layer style dialog", () => {
  test("shows effects live on the canvas and commits one step on OK", async ({ page }) => {
    await newPicture(page);
    await openStyle(page);
    const dialog = page.getByRole("dialog", { name: "Layer style" });
    // the picture stays visible beside the panel: it replaces the side panel, no overlay
    await expect(page.locator(canvas)).toBeVisible();

    await dialog.getByRole("checkbox", { name: "Drop shadow", exact: true }).check();
    await expect(dialog.getByTestId("effect-settings")).toContainText("Drop shadow");
    // the canvas shows the style through a preview, the document has none yet
    await expect.poll(async () => (await lastPreview(page))?.style?.style?.dropShadow).toBeTruthy();
    expect(await styleCommands(page)).toHaveLength(0);

    await dialog.getByRole("checkbox", { name: "Stroke", exact: true }).check();
    await expect.poll(async () => (await lastPreview(page))?.style?.style?.stroke).toBeTruthy();

    // changing a setting keeps the preview in step
    await dialog.getByRole("slider", { name: "Blend opacity" }).fill("40");
    await expect
      .poll(
        async () =>
          (
            (await lastPreview(page))?.style?.style?.stroke as {
              blend: { opacity: number };
            } | null
          )?.blend.opacity,
      )
      .toBeCloseTo(0.4);

    // preview off shows the stored style again
    await dialog.getByRole("checkbox", { name: "Preview", exact: true }).uncheck();
    await expect.poll(async () => (await lastPreview(page))?.style ?? null).toBeNull();
    await dialog.getByRole("checkbox", { name: "Preview", exact: true }).check();

    await dialog.getByRole("button", { name: "OK", exact: true }).click();
    await expect(dialog).toBeHidden();
    await expect
      .poll(async () => (await styleCommands(page)).map((c) => c.kind))
      .toEqual(["image.style.set"]);
    const set = (await styleCommands(page))[0];
    expect(set?.params.style?.dropShadow).toBeTruthy();
    expect(set?.params.style?.stroke).toBeTruthy();
    // the preview is cleared once the step is in
    await expect.poll(async () => (await lastPreview(page))?.style ?? null).toBeNull();

    // the layer shows an fx badge that names the effects
    const badge = page.getByTestId("fx-badge").first();
    await expect(badge).toBeVisible();
    await expect(badge).toHaveAttribute("aria-label", /Drop shadow/);
    await expect(badge).toHaveAttribute("aria-label", /Stroke/);
  });

  test("cancel leaves the picture alone", async ({ page }) => {
    await newPicture(page);
    await openStyle(page);
    const dialog = page.getByRole("dialog", { name: "Layer style" });
    await dialog.getByRole("checkbox", { name: "Outer glow", exact: true }).check();
    await expect.poll(async () => (await lastPreview(page))?.style?.style?.outerGlow).toBeTruthy();
    await dialog.getByRole("button", { name: "Cancel", exact: true }).click();
    await expect(dialog).toBeHidden();
    expect(await styleCommands(page)).toHaveLength(0);
    await expect.poll(async () => (await lastPreview(page))?.style ?? null).toBeNull();
    await expect(page.getByTestId("fx-badge")).toHaveCount(0);

    // escape cancels too
    await openStyle(page);
    await page
      .getByRole("dialog", { name: "Layer style" })
      .getByRole("checkbox", { name: "Satin", exact: true })
      .check();
    await page.keyboard.press("Escape");
    await expect(page.getByRole("dialog", { name: "Layer style" })).toBeHidden();
    expect(await styleCommands(page)).toHaveLength(0);
  });

  test("a saved style starts the dialog, and copy, paste and clear work from the layer menu", async ({
    page,
  }) => {
    await newPicture(page);
    await openStyle(page);
    const dialog = page.getByRole("dialog", { name: "Layer style" });
    await dialog.getByLabel("Start from a style").selectOption({ label: "Soft shadow" });
    await expect(dialog.getByRole("checkbox", { name: "Drop shadow", exact: true })).toBeChecked();
    await dialog.getByRole("button", { name: "OK", exact: true }).click();
    await expect(page.getByTestId("fx-badge").first()).toBeVisible();

    const layer = page.getByRole("tree", { name: "Layer list" }).getByRole("treeitem").first();
    await layer.click({ button: "right" });
    await page.getByRole("menuitem", { name: /^Copy layer style/ }).click();
    await layer.click({ button: "right" });
    await page.getByRole("menuitem", { name: /^Clear layer style/ }).click();
    await expect(page.getByTestId("fx-badge")).toHaveCount(0);
    await layer.click({ button: "right" });
    await page.getByRole("menuitem", { name: /^Paste layer style/ }).click();
    await expect(page.getByTestId("fx-badge").first()).toBeVisible();
    expect((await styleCommands(page)).map((c) => c.kind)).toEqual([
      "image.style.set",
      "image.style.set",
      "image.style.set",
    ]);
    expect((await styleCommands(page)).at(-1)?.params.paste).toBe(true);
  });
});
