import type { Page } from "@playwright/test";

import { expect, mod, nextDialog, test } from "./support";

type Sent = { kind: string; params: Record<string, unknown> };
type Preview = {
  filter: { kind: string; replace: number | null; params: Record<string, unknown> } | null;
};

const fakeOf = (page: Page) =>
  page.evaluate(() => {
    const fake = (
      window as unknown as {
        __fake: { imageCommands: Sent[]; imagePreviews: unknown[]; thumbnailAsks: string[][] };
      }
    ).__fake;
    return {
      commands: fake.imageCommands,
      previews: fake.imagePreviews as Preview[],
      asks: fake.thumbnailAsks,
    };
  });

const commandsOf = async (page: Page, kind: string) =>
  (await fakeOf(page)).commands.filter((c) => c.kind === kind);

async function newPicture(page: Page) {
  await page.keyboard.press(`${mod}+n`);
  await page.getByRole("button", { name: "Create" }).click();
  await expect(page.getByRole("tree", { name: "Layer list" })).toBeVisible();
}

async function menu(page: Page, bar: string, item: string) {
  await page.getByRole("menuitem", { name: bar, exact: true }).click();
  await page.getByRole("menuitem", { name: item }).click();
}

test.describe("filters and smart objects", () => {
  test("applies a smart filter, edits it and hides it", async ({ page }) => {
    await newPicture(page);

    // a plain layer has no badge until it is made a smart object
    await expect(page.getByTestId("smart-badge")).toHaveCount(0);
    await menu(page, "Layer", "Convert to smart object");
    await expect(page.getByTestId("smart-badge")).toBeVisible();
    await expect(page.getByTestId("smart-badge")).toHaveAccessibleName(/kept inside this document/);

    // the gallery lists every filter and fills its tiles with thumbnails of the layer
    await menu(page, "Filter", "Filter gallery");
    const gallery = page.getByTestId("filter-gallery");
    await expect(gallery).toBeVisible();
    await expect(gallery.getByRole("option", { name: /Gaussian Blur/ })).toBeVisible();
    await expect.poll(async () => (await fakeOf(page)).asks.flat().length).toBeGreaterThan(20);
    expect((await fakeOf(page)).asks.flat()).toContain("blur.gaussian");
    expect((await fakeOf(page)).asks.flat()).not.toContain("camera_raw");

    // categories narrow the grid, a search looks in all of them
    await gallery.getByRole("radio", { name: "Distort", exact: true }).click();
    await expect(gallery.getByRole("option", { name: /Wave/ })).toBeVisible();
    await expect(gallery.getByRole("option", { name: /Gaussian Blur/ })).toHaveCount(0);
    await gallery.getByLabel("Search filters").fill("gauss");
    await expect(gallery.getByRole("option").first()).toContainText("Gaussian Blur");
    await gallery.getByRole("option", { name: /Gaussian Blur/ }).click();

    // moving a slider shows the filter on the canvas live, and nothing is in the history yet
    const radius = gallery.getByLabel("Radius value");
    await radius.fill("12");
    await expect
      .poll(async () => {
        const last = (await fakeOf(page)).previews.at(-1)?.filter;
        return last ? [last.kind, last.replace, JSON.stringify(last.params.radius)] : null;
      })
      .toEqual(["effect.gaussian_blur", null, JSON.stringify({ type: "float", value: 12 })]);
    expect(await commandsOf(page, "image.filter.apply")).toHaveLength(0);

    // ok adds it to the smart object as one step, and the gallery closes
    await gallery.getByRole("button", { name: "OK" }).click();
    await expect(gallery).toBeHidden();
    const applied = await commandsOf(page, "image.filter.apply");
    expect(applied).toHaveLength(1);
    expect(applied[0]?.params).toMatchObject({
      entry: "blur.gaussian",
      params: { radius: { type: "float", value: 12 } },
    });
    // the preview was taken down with the dialog
    await expect.poll(async () => (await fakeOf(page)).previews.at(-1)?.filter ?? null).toBeNull();

    // the smart filter sits under the smart object
    const filter = page.getByTestId("smart-filter-1");
    await expect(filter).toContainText("Gaussian Blur");
    await expect(page.getByTestId("smart-filters-header")).toBeVisible();

    // double clicking it reopens its settings, previewed in place of the stored filter
    await filter.dblclick();
    await expect(gallery).toBeVisible();
    await expect(gallery.getByRole("heading", { name: "Gaussian Blur", level: 2 })).toBeVisible();
    await expect(gallery.getByRole("listbox", { name: "Filters" })).toHaveCount(0);
    await expect(gallery.getByLabel("Radius value")).toHaveValue("12.0 px");
    await gallery.getByLabel("Radius value").fill("30");
    await expect.poll(async () => (await fakeOf(page)).previews.at(-1)?.filter?.replace).toBe(1);
    // ok is for changes, so it waits until there is one; cancel leaves the filter alone
    await gallery.getByRole("button", { name: "Cancel" }).click();
    await expect(gallery).toBeHidden();
    expect(await commandsOf(page, "image.smart.filter.set")).toHaveLength(0);

    await filter.dblclick();
    await gallery.getByLabel("Radius value").fill("30");
    await gallery.getByRole("button", { name: "OK" }).click();
    await expect(gallery).toBeHidden();
    const edited = await commandsOf(page, "image.smart.filter.set");
    expect(edited).toHaveLength(1);
    expect(edited[0]?.params).toMatchObject({
      filter: 1,
      params: { radius: { type: "float", value: 30 } },
    });

    // fade and blend live in a small popover on the row
    await filter.getByRole("button", { name: /Blending options/ }).click();
    await page.getByLabel("Smart filter blend mode").selectOption("multiply");
    await expect
      .poll(async () => (await commandsOf(page, "image.smart.filter.set")).at(-1)?.params)
      .toMatchObject({ filter: 1, blend: "multiply" });
    await page.getByLabel("Smart filter fade").fill("40");
    await expect
      .poll(async () => (await commandsOf(page, "image.smart.filter.set")).at(-1)?.params)
      .toMatchObject({ filter: 1, opacity: 0.4 });
    await page.keyboard.press("Escape");

    // the eye hides just this filter; it stays in the list, dimmed
    await filter.getByRole("button", { name: "Hide this smart filter" }).click();
    await expect(filter.getByRole("button", { name: "Show this smart filter" })).toBeVisible();
    expect((await commandsOf(page, "image.smart.filter.set")).at(-1)?.params).toMatchObject({
      filter: 1,
      visible: false,
    });
    await expect(filter).toHaveClass(/opacity-60/);

    // and undo brings it back
    await page.keyboard.press(`${mod}+z`);
    await expect(filter.getByRole("button", { name: "Hide this smart filter" })).toBeVisible();
  });

  test("adds filters in order, reorders them and hides them all at once", async ({ page }) => {
    await newPicture(page);
    await menu(page, "Layer", "Convert to smart object");
    for (const [search, title] of [
      ["gauss", "Gaussian Blur"],
      ["emboss", "Emboss"],
    ] as const) {
      await menu(page, "Filter", "Filter gallery");
      const gallery = page.getByTestId("filter-gallery");
      await gallery.getByLabel("Search filters").fill(search);
      await gallery.getByRole("option", { name: new RegExp(title) }).dblclick();
      await expect(gallery).toBeHidden();
    }

    // the last one applied is on top
    const rows = page.locator("[data-sf-layer]");
    await expect(rows).toHaveCount(2);
    await expect(rows.nth(0)).toContainText("Emboss");
    await expect(rows.nth(1)).toContainText("Gaussian Blur");

    // dragging the bottom row above the top one moves it to the end of the list
    // the panel scrolls, so bring the pair into view before aiming the mouse at them
    await rows.nth(1).scrollIntoViewIfNeeded();
    const bottom = await rows.nth(1).boundingBox();
    const top = await rows.nth(0).boundingBox();
    if (!bottom || !top) throw new Error("the filter rows are not on screen");
    await page.mouse.move(bottom.x + 130, bottom.y + bottom.height / 2);
    await page.mouse.down();
    await page.mouse.move(bottom.x + 130, top.y + 4, { steps: 6 });
    await page.mouse.up();
    await expect
      .poll(async () => (await commandsOf(page, "image.smart.filter.set")).at(-1)?.params)
      .toMatchObject({ filter: 1, index: 1 });
    await expect(rows.nth(0)).toContainText("Gaussian Blur");

    // one eye for the whole stack
    await page.getByRole("button", { name: "Hide all smart filters" }).click();
    await expect
      .poll(async () => (await commandsOf(page, "image.smart.filter.set")).at(-1)?.params)
      .toMatchObject({ allVisible: false });
    await expect(page.getByRole("button", { name: "Show all smart filters" })).toBeVisible();
  });

  test("places linked files, shows a missing one and relinks it", async ({ page }) => {
    await newPicture(page);
    await nextDialog(page, ["/pictures/logo.png"]);
    await menu(page, "File", "Place linked");
    await expect.poll(async () => (await commandsOf(page, "image_place")).length).toBe(1);
    expect((await commandsOf(page, "image_place"))[0]?.params).toEqual({
      path: "/pictures/logo.png",
      linked: true,
    });
    const badge = page.getByTestId("smart-badge");
    await expect(badge).toHaveAccessibleName("Smart object, linked to logo.png");

    // the file goes missing: the badge says so, and relinking points it at another file
    await page.evaluate(() => {
      (window as unknown as { __fake: { missingFiles: string[] } }).__fake.missingFiles.push(
        "/pictures/logo.png",
      );
      window.dispatchEvent(new Event("focus"));
    });
    await expect(badge).toHaveAccessibleName(/which is missing/);
    await page.getByRole("treeitem", { name: /logo/ }).click({ button: "right" });
    await nextDialog(page, ["/pictures/logo-new.png"]);
    await page.getByRole("menuitem", { name: "Relink to file…" }).click();
    await expect
      .poll(async () => (await commandsOf(page, "image.smart.replace")).at(-1)?.params)
      .toMatchObject({ path: "/pictures/logo-new.png" });
  });

  test("edits the contents in a tab and updates the layer when saved", async ({ page }) => {
    await newPicture(page);
    await menu(page, "Layer", "Convert to smart object");
    await page.getByRole("button", { name: "Background pixels" }).dblclick();
    await expect.poll(async () => (await commandsOf(page, "image_open_contents")).length).toBe(1);
    await expect(page.getByRole("tab", { name: /Background contents/ })).toBeVisible();

    // saving the inner picture replaces the smart object's contents in the first one
    await page.keyboard.press(`${mod}+s`);
    await expect
      .poll(async () => (await commandsOf(page, "image.smart.replace")).length)
      .toBeGreaterThan(0);
  });

  test("rasterizing takes the badge and the filters away", async ({ page }) => {
    await newPicture(page);
    await menu(page, "Layer", "Convert to smart object");
    await menu(page, "Filter", "Filter gallery");
    const gallery = page.getByTestId("filter-gallery");
    await gallery.getByRole("option", { name: /Emboss/ }).dblclick();
    await expect(page.getByTestId("smart-filter-1")).toBeVisible();
    await menu(page, "Layer", "Rasterize layer");
    await expect(page.getByTestId("smart-badge")).toHaveCount(0);
  });
});
