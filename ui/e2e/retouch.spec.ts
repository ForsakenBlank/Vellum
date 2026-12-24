import type { Page } from "@playwright/test";

import { expect, mod, test } from "./support";

type Stroke = {
  settings: { tool: string; retouch: { offset: [number, number]; sampleAll: boolean } };
  points: unknown[];
  ended: boolean;
  cancelled: boolean;
};
type Warp = Record<string, unknown>;

/** the engine calls that open and close the warp, in order. the dev build mounts a dialog
 * twice, so a session may open, close and open again before the person does anything */
const sessionCalls = (warps: Warp[]) =>
  warps.map((w) => w.call as string).filter((c) => c === "begin" || c === "end");
const isOpen = (warps: Warp[]) => sessionCalls(warps).at(-1) === "begin";

const canvas = '[data-testid="gpu-viewport"]';

const strokesOf = (page: Page) =>
  page.evaluate(
    () => (window as unknown as { __fake: { strokes: unknown[] } }).__fake.strokes,
  ) as Promise<Stroke[]>;
const warpsOf = (page: Page) =>
  page.evaluate(
    () => (window as unknown as { __fake: { warps: unknown[] } }).__fake.warps,
  ) as Promise<Warp[]>;

async function newPicture(page: Page) {
  await page.keyboard.press(`${mod}+n`);
  await page.getByRole("button", { name: "Create" }).click();
  await expect(page.getByRole("tree", { name: "Layer list" })).toBeVisible();
  await expect(page.locator(canvas)).toBeVisible();
}

async function menu(page: Page, bar: string, item: string) {
  await page.getByRole("menuitem", { name: bar, exact: true }).click();
  await page.getByRole("menuitem", { name: item }).click();
}

/** a point inside the picture, as a fraction of the canvas */
async function at(page: Page, fx: number, fy: number) {
  const box = await page.locator(canvas).boundingBox();
  if (!box) throw new Error("the viewport is not on screen");
  return { x: box.x + box.width * fx, y: box.y + box.height * fy };
}

async function drag(page: Page, from: { x: number; y: number }, to: { x: number; y: number }) {
  await page.mouse.move(from.x, from.y);
  await page.mouse.down();
  await page.mouse.move((from.x + to.x) / 2, (from.y + to.y) / 2, { steps: 3 });
  await page.mouse.move(to.x, to.y, { steps: 3 });
  await page.mouse.up();
}

test.describe("retouching tools", () => {
  test("clones a few dabs from an alt clicked source", async ({ page }) => {
    await newPicture(page);
    await page.keyboard.press("s");
    const tool = page.getByRole("button", { name: /^Clone stamp/ });
    await expect(tool).toHaveAttribute("aria-pressed", "true");
    await expect(page.getByText("Alt click to pick where to copy from, then paint")).toBeVisible();

    // painting before a source is picked does not start a stroke, and says what to do
    const first = await at(page, 0.7, 0.7);
    await drag(page, first, { x: first.x + 40, y: first.y });
    await expect(page.getByText("Pick a source first")).toBeVisible();
    expect(await strokesOf(page)).toHaveLength(0);

    // alt click picks the source; it paints nothing
    const source = await at(page, 0.3, 0.3);
    await page.keyboard.down("Alt");
    await page.mouse.click(source.x, source.y);
    await page.keyboard.up("Alt");
    expect(await strokesOf(page)).toHaveLength(0);

    // the first stroke fixes the offset from where it starts, later ones keep it when aligned
    await drag(page, first, { x: first.x + 40, y: first.y + 10 });
    const second = await at(page, 0.6, 0.85);
    await drag(page, second, { x: second.x + 30, y: second.y });
    await expect.poll(async () => (await strokesOf(page)).filter((s) => s.ended).length).toBe(2);
    const [a, b] = await strokesOf(page);
    expect(a?.settings.tool).toBe("cloneStamp");
    expect(a?.points.length).toBeGreaterThan(1);
    const offset = a?.settings.retouch.offset ?? [0, 0];
    expect(Math.hypot(offset[0], offset[1])).toBeGreaterThan(10);
    expect(b?.settings.retouch.offset).toEqual(offset);

    // not aligned: each stroke starts from the source point again, so two strokes from
    // the same spot copy from the same place, and not from where the aligned offset says
    await page.getByRole("checkbox", { name: "Aligned" }).uncheck();
    const third = await at(page, 0.5, 0.6);
    await drag(page, third, { x: third.x + 20, y: third.y });
    await drag(page, third, { x: third.x + 20, y: third.y + 15 });
    await expect.poll(async () => (await strokesOf(page)).filter((s) => s.ended).length).toBe(4);
    const strokes = await strokesOf(page);
    expect(strokes[2]?.settings.retouch.offset).toEqual(strokes[3]?.settings.retouch.offset);
    expect(strokes[2]?.settings.retouch.offset).not.toEqual(offset);

    // sample all layers is passed on to the engine
    await page.getByRole("checkbox", { name: "Sample all layers" }).check();
    await drag(page, third, { x: third.x + 10, y: third.y + 10 });
    await expect.poll(async () => (await strokesOf(page)).length).toBe(5);
    expect((await strokesOf(page))[4]?.settings.retouch.sampleAll).toBe(true);
  });

  test("switches between the tools of a group with the shortcuts", async ({ page }) => {
    await newPicture(page);
    const picked = (name: string, group = "Healing tool") =>
      expect(
        page.getByRole("radiogroup", { name: group }).getByRole("radio", { name, exact: true }),
      ).toHaveAttribute("aria-checked", "true");

    await page.keyboard.press("j");
    await expect(page.getByRole("button", { name: /^Healing tools/ })).toHaveAttribute(
      "aria-pressed",
      "true",
    );
    await picked("Healing");
    await page.keyboard.press("Shift+j");
    await picked("Patch");
    await page.keyboard.press("Shift+j");
    await picked("Move");
    await page.keyboard.press("Shift+j");
    await picked("Red eye");
    await expect(page.getByLabel("Pupil size value")).toBeVisible();

    await page.keyboard.press("o");
    await picked("Dodge", "Toning tool");
    await page.keyboard.press("Shift+o");
    await picked("Burn", "Toning tool");
    await page.getByRole("radio", { name: "Sponge", exact: true }).click();
    await expect(page.getByRole("radio", { name: "Desaturate" })).toBeVisible();

    // paint with burn, and the stroke carries the tool and its range
    await page.getByRole("radio", { name: "Burn", exact: true }).click();
    await page.getByRole("radio", { name: "Shadows", exact: true }).click();
    const from = await at(page, 0.4, 0.4);
    await drag(page, from, { x: from.x + 50, y: from.y });
    await expect.poll(async () => (await strokesOf(page)).length).toBe(1);
    const stroke = (await strokesOf(page))[0];
    expect(stroke?.settings.tool).toBe("burn");
    expect((stroke?.settings.retouch as unknown as { range: string }).range).toBe("shadows");
  });

  test("red eye is one command for the box that was dragged", async ({ page }) => {
    await newPicture(page);
    await page.keyboard.press("j");
    await page.getByRole("radio", { name: "Red eye", exact: true }).click();
    const from = await at(page, 0.4, 0.4);
    await drag(page, from, { x: from.x + 60, y: from.y + 30 });
    await expect
      .poll(async () =>
        page.evaluate(
          () =>
            (
              window as unknown as { __fake: { imageCommands: { kind: string }[] } }
            ).__fake.imageCommands.filter((c) => c.kind === "image.retouch.red_eye").length,
        ),
      )
      .toBe(1);
  });
});

test.describe("liquify and puppet warp", () => {
  test("liquify takes over the side panels, previews through the session and commits once", async ({
    page,
  }) => {
    await newPicture(page);
    await menu(page, "Filter", "Liquify");
    const dialog = page.getByTestId("liquify");
    await expect(dialog).toBeVisible();
    // the picture stays on screen and the usual panels make way
    await expect(page.locator(canvas)).toBeVisible();
    await expect(page.getByRole("complementary", { name: "Image panels" })).toHaveCount(0);
    await expect.poll(async () => isOpen(await warpsOf(page))).toBe(true);

    // forward warp pushes along a drag
    const from = await at(page, 0.4, 0.5);
    await drag(page, from, { x: from.x + 120, y: from.y });
    await expect
      .poll(async () => (await warpsOf(page)).filter((w) => w.call === "liquify").length)
      .toBeGreaterThan(0);
    const pushed = (await warpsOf(page)).find((w) => w.call === "liquify");
    expect((pushed?.brush as { tool: string }).tool).toBe("forwardWarp");

    // the freeze mask brush is sent as a brush of its own
    await dialog.getByRole("radio", { name: "Pucker" }).click();
    await dialog.getByRole("radio", { name: "Freeze mask" }).click();
    await drag(page, from, { x: from.x + 40, y: from.y + 40 });
    await expect
      .poll(async () =>
        (await warpsOf(page)).some(
          (w) => w.call === "liquify" && (w.brush as { tool: string }).tool === "freeze",
        ),
      )
      .toBe(true);

    // restore all closes the session and opens a fresh one, nothing is committed
    await dialog.getByRole("button", { name: "Restore all" }).click();
    await expect
      .poll(async () => sessionCalls(await warpsOf(page)).slice(-2))
      .toEqual(["end", "begin"]);
    const restored = (await warpsOf(page)).filter((w) => w.call === "end");
    expect(restored.every((w) => w.keep === false)).toBe(true);

    // ok commits as one step titled liquify
    await drag(page, from, { x: from.x + 60, y: from.y + 20 });
    await dialog.getByRole("button", { name: "OK" }).click();
    await expect(dialog).toBeHidden();
    await expect(page.getByRole("complementary", { name: "Image panels" })).toBeVisible();
    const ends = (await warpsOf(page)).filter((w) => w.call === "end");
    expect(ends.at(-1)).toMatchObject({ keep: true, title: "Liquify" });
  });

  test("cancelling liquify leaves the picture alone", async ({ page }) => {
    await newPicture(page);
    await menu(page, "Filter", "Liquify");
    const dialog = page.getByTestId("liquify");
    await expect(dialog).toBeVisible();
    await dialog.getByRole("button", { name: "Cancel" }).click();
    await expect(dialog).toBeHidden();
    await expect.poll(async () => isOpen(await warpsOf(page))).toBe(false);
    expect((await warpsOf(page)).at(-1)).toMatchObject({ call: "end", keep: false });
  });

  test("face aware sliders reshape the chosen face", async ({ page }) => {
    await newPicture(page);
    await menu(page, "Filter", "Liquify");
    const dialog = page.getByTestId("liquify");
    await dialog.getByRole("button", { name: "Find faces" }).click();
    await expect(dialog.getByRole("status")).toContainText("Looking for faces");
    await page.evaluate(() => {
      (window as unknown as { __fake: { finishJobs: () => void } }).__fake.finishJobs();
    });
    for (const group of ["Eyes", "Nose", "Mouth", "Face shape"]) {
      await expect(dialog.getByRole("group", { name: group })).toBeVisible();
    }

    await dialog.getByRole("radio", { name: "Face 2" }).click();
    await dialog.getByRole("slider", { name: "Smile", exact: true }).fill("60");
    await expect
      .poll(async () => (await warpsOf(page)).filter((w) => w.call === "faces").at(-1)?.shapes)
      .toMatchObject([{ smile: 0 }, { smile: 0.6 }]);

    // restore all puts the sliders back too
    await dialog.getByRole("button", { name: "Restore all" }).click();
    await expect(dialog.getByRole("slider", { name: "Smile", exact: true })).toHaveValue("0");
    await dialog.getByRole("button", { name: "OK" }).click();
    await expect(dialog).toBeHidden();
  });

  test("puppet warp adds pins, bends with them and takes them off with alt click", async ({
    page,
  }) => {
    await newPicture(page);
    await menu(page, "Image", "Puppet warp");
    const dialog = page.getByTestId("puppet-warp");
    await expect(dialog).toBeVisible();
    await expect(dialog.getByText("No pins yet")).toBeVisible();

    const a = await at(page, 0.3, 0.4);
    const b = await at(page, 0.7, 0.4);
    const c = await at(page, 0.5, 0.8);
    for (const p of [a, b, c]) await page.mouse.click(p.x, p.y);
    await expect(dialog.getByText("3 pins")).toBeVisible();

    // dragging a pin moves where it lands but not where it came from
    await drag(page, c, { x: c.x + 50, y: c.y - 40 });
    await expect
      .poll(async () => {
        const last = (await warpsOf(page)).filter((w) => w.call === "puppet").at(-1);
        const pins = (last?.pins ?? []) as { from: number[]; to: number[] }[];
        const moved = pins.find((p) => p.from[0] !== p.to[0] || p.from[1] !== p.to[1]);
        return pins.length === 3 && moved !== undefined;
      })
      .toBe(true);

    // rigidity goes along with the pins
    await dialog.getByLabel("Rigidity value").fill("30");
    await expect
      .poll(async () => {
        const last = (await warpsOf(page)).filter((w) => w.call === "puppet").at(-1);
        return last?.rigidity;
      })
      .toBeCloseTo(0.3, 5);

    // density opens the session again with a finer mesh, and the pins are sent again
    await dialog.getByLabel("Rigidity value").blur();
    await page.mouse.move(5, 5);
    await dialog.getByRole("radio", { name: "More" }).click();
    await expect
      .poll(async () => (await warpsOf(page)).filter((w) => w.call === "begin").at(-1)?.density)
      .toBe(2);

    // alt click takes a pin off
    await page.keyboard.down("Alt");
    await page.mouse.click(a.x, a.y);
    await page.keyboard.up("Alt");
    await expect(dialog.getByText("2 pins")).toBeVisible();

    await dialog.getByRole("button", { name: "OK" }).click();
    await expect(dialog).toBeHidden();
    const ends = (await warpsOf(page)).filter((w) => w.call === "end");
    expect(ends.at(-1)).toMatchObject({ keep: true, title: "Puppet warp" });
  });

  test("a layer that cannot be bent says why", async ({ page }) => {
    await newPicture(page);
    await menu(page, "Layer", "Convert to smart object");
    await menu(page, "Filter", "Liquify");
    await expect(page.getByText("Pick a layer with pixels")).toBeVisible();
    await expect(page.getByTestId("liquify")).toHaveCount(0);
  });
});
