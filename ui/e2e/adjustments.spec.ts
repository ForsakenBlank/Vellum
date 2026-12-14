import type { Page } from "@playwright/test";

import { expect, mod, test } from "./support";

type Sent = { kind: string; params: Record<string, unknown> };

const sent = (page: Page) =>
  page.evaluate(
    () => (window as unknown as { __fake: { imageCommands: Sent[] } }).__fake.imageCommands,
  );

const previews = (page: Page) =>
  page.evaluate(
    () => (window as unknown as { __fake: { imagePreviews: unknown[] } }).__fake.imagePreviews,
  );

async function newPicture(page: Page) {
  await page.keyboard.press(`${mod}+n`);
  await page.getByRole("button", { name: "Create" }).click();
  await expect(page.getByTestId("adjustments")).toBeVisible();
}

/** the numbers in the curve editor's input and output boxes */
async function point(page: Page) {
  const input = Number(await page.getByLabel("Input", { exact: true }).inputValue());
  const output = Number(await page.getByLabel("Output", { exact: true }).inputValue());
  return { input, output };
}

test.describe("adjustments", () => {
  test("adds a curves layer, bends the curve and edits it live", async ({ page }) => {
    await newPicture(page);
    await page.getByTestId("adjustments").getByRole("button", { name: "Curves" }).click();

    // the layer is above the background and its properties are open, with the graph
    await expect(page.getByText("Curves 1", { exact: true })).toBeVisible();
    await expect(page.getByTestId("properties")).toContainText("Properties: Curves");
    const graph = page.getByTestId("curve-graph");
    await expect(graph).toBeVisible();
    await expect(page.getByTestId("curve-point")).toHaveCount(2);

    // press in the middle of the graph and drag up: a point appears and follows the pointer
    await graph.scrollIntoViewIfNeeded();
    const box = await graph.boundingBox();
    if (!box) throw new Error("the graph is not on screen");
    const at = (x: number, y: number) => ({
      x: box.x + box.width * x,
      y: box.y + box.height * (1 - y),
    });
    await page.mouse.move(at(0.5, 0.5).x, at(0.5, 0.5).y);
    await page.mouse.down();
    await page.mouse.move(at(0.5, 0.6).x, at(0.5, 0.6).y, { steps: 4 });
    await page.mouse.move(at(0.5, 0.7).x, at(0.5, 0.7).y, { steps: 4 });
    await page.mouse.up();
    await expect(page.getByTestId("curve-point")).toHaveCount(3);
    await expect.poll(async () => (await point(page)).output).toBeGreaterThan(165);
    const moved = await point(page);
    expect(moved.input).toBeGreaterThan(120);
    expect(moved.input).toBeLessThan(136);
    expect(moved.output).toBeLessThan(195);

    // rust heard about it: one add, then settings changes carrying the three point curve
    await expect
      .poll(async () => (await sent(page)).filter((c) => c.kind === "image.adjustment.set").length)
      .toBeGreaterThan(0);
    const commands = await sent(page);
    expect(commands[0]?.kind).toBe("image.adjustment.add");
    expect(commands[0]?.params).toMatchObject({ kind: "effect.curves" });
    const last = commands.filter((c) => c.kind === "image.adjustment.set").at(-1);
    const curve = (last?.params.params as { rgb: { type: string; value: number[][] } }).rgb;
    expect(curve.type).toBe("curve");
    expect(curve.value).toHaveLength(3);
    expect(curve.value[1]?.[1]).toBeGreaterThan(0.65);

    // typing in the output box moves the selected point
    await page.getByLabel("Output", { exact: true }).fill("200");
    await expect.poll(async () => (await point(page)).output).toBe(200);

    // the red channel has its own curve
    await page.getByRole("radio", { name: /^Red/ }).click();
    await expect(page.getByTestId("curve-point")).toHaveCount(2);
    await page.mouse.click(at(0.3, 0.2).x, at(0.3, 0.2).y);
    await expect(page.getByTestId("curve-point")).toHaveCount(3);
    await expect
      .poll(async () => {
        const all = await sent(page);
        return all.some(
          (c) => c.kind === "image.adjustment.set" && "red" in (c.params.params as object),
        );
      })
      .toBe(true);

    // the point can be taken away again with Delete
    await graph.focus();
    await page.keyboard.press("Delete");
    await expect(page.getByTestId("curve-point")).toHaveCount(2);
  });

  test("levels has a histogram, three sliders and a number for each", async ({ page }) => {
    await newPicture(page);
    await page.getByTestId("adjustments").getByRole("button", { name: "Levels" }).click();
    const editor = page.getByTestId("levels-editor");
    await expect(editor).toBeVisible();
    await expect(editor.getByRole("img", { name: "RGB histogram" })).toBeVisible();
    const black = editor.getByRole("slider", { name: "Black point" });
    await black.focus();
    for (let i = 0; i < 5; i++) await page.keyboard.press("ArrowRight");
    await expect(editor.getByLabel("Input black")).toHaveValue("5");
    await expect(black).toHaveAttribute("aria-valuenow", "5");
    await editor.getByLabel("Gamma").fill("1.5");
    await expect
      .poll(async () => {
        const all = await sent(page);
        const set = all.filter((c) => c.kind === "image.adjustment.set");
        return set.map((c) => Object.keys(c.params.params as object)).flat();
      })
      .toEqual(expect.arrayContaining(["input_black", "gamma"]));
  });

  test("sliders for any other adjustment come from the catalogue", async ({ page }) => {
    await newPicture(page);
    await page.getByTestId("adjustments").getByRole("button", { name: "Exposure" }).click();
    const props = page.getByTestId("properties");
    await expect(props.getByLabel("Exposure value")).toBeVisible();
    await props.getByLabel("Exposure value").fill("1.5");
    await expect
      .poll(async () => {
        const set = (await sent(page)).filter((c) => c.kind === "image.adjustment.set").at(-1);
        return (set?.params.params as { exposure?: { value: number } } | undefined)?.exposure
          ?.value;
      })
      .toBe(1.5);
    // a changed slider offers a reset, and a preset can be saved and picked again
    await expect(props.getByRole("button", { name: "Reset Exposure" })).toBeVisible();
    await props.getByRole("button", { name: "Save these settings as a preset" }).click();
    await props.getByLabel("Preset name").fill("Bright");
    await props.getByRole("button", { name: "Save the preset" }).click();
    await expect(props.getByLabel("Preset", { exact: true })).toHaveValue("Bright");
    await props.getByRole("button", { name: "Delete this preset" }).click();
    await expect(props.getByLabel("Preset", { exact: true })).toHaveValue("");
  });

  test("the Image menu has the auto adjustments", async ({ page }) => {
    await newPicture(page);
    await page.getByRole("menuitem", { name: "Image" }).click();
    await expect(page.getByRole("menuitem", { name: "Auto contrast" })).toBeVisible();
    await expect(page.getByRole("menuitem", { name: "Equalize" })).toBeVisible();
    await expect(page.getByRole("menuitem", { name: "Enhance" })).toBeVisible();
    await page.getByRole("menuitem", { name: "Auto tone" }).click();
    await expect
      .poll(async () => (await sent(page)).at(-1)?.params)
      .toMatchObject({ derive: { auto: "tone" } });
  });

  test("camera raw previews live, flips between before and after, and applies as a layer", async ({
    page,
  }) => {
    await newPicture(page);
    await page
      .getByTestId("adjustments")
      .getByRole("button", { name: /Camera Raw/ })
      .click();
    const raw = page.getByTestId("camera-raw");
    await expect(raw).toBeVisible();
    // every section from the plan is there
    for (const name of [
      "White balance",
      "Tone",
      "Presence",
      "Color mixer",
      "Color grading",
      "Detail",
      "Lens corrections",
      "Effects",
    ]) {
      await expect(raw.getByRole("button", { name, exact: true })).toBeVisible();
    }
    await expect(raw.getByRole("button", { name: "As adjustment layer" })).toBeDisabled();

    await raw.getByLabel("Temperature value").fill("40");
    await expect
      .poll(async () => {
        const last = (await previews(page)).at(-1) as {
          filter: { kind: string; params: Record<string, unknown>; split: unknown } | null;
        };
        return last.filter;
      })
      .toMatchObject({ kind: "effect.camera_raw", split: null });

    await raw.getByRole("radio", { name: "Before" }).click();
    await expect
      .poll(async () => ((await previews(page)).at(-1) as { filter: unknown }).filter)
      .toBeNull();
    await raw.getByRole("radio", { name: "Split" }).click();
    await expect
      .poll(
        async () =>
          ((await previews(page)).at(-1) as { filter: { split: number } | null }).filter?.split,
      )
      .toBe(0.5);
    await raw.getByRole("radio", { name: "After" }).click();

    await raw.getByRole("button", { name: "As adjustment layer" }).click();
    await expect(raw).toBeHidden();
    const add = (await sent(page)).at(-1);
    expect(add?.kind).toBe("image.adjustment.add");
    expect(add?.params).toMatchObject({
      kind: "effect.camera_raw",
      params: { temperature: { type: "float", value: 40 } },
    });
    // the preview is dropped with the dialog
    await expect
      .poll(async () => ((await previews(page)).at(-1) as { filter: unknown }).filter)
      .toBeNull();
  });
});
