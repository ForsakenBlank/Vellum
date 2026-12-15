import type { Page } from "@playwright/test";

import { expect, test } from "./support";

type Text = {
  text: string;
  size: number;
  align: string;
  warp: { style: string; bend: number } | null;
  font: { family: string; weight: number; italic: boolean };
  features: Record<string, number>;
  variations: Record<string, number>;
};
type Command = { kind: string; params: { text?: Text; id?: number } };
type Preview = { text: { layer: number | null; text: Text } | null };

const canvas = '[data-testid="gpu-viewport"]';

const commandsOf = (page: Page) =>
  page.evaluate(
    () => (window as unknown as { __fake: { imageCommands: unknown[] } }).__fake.imageCommands,
  ) as Promise<Command[]>;
const lastPreview = (page: Page) =>
  page.evaluate(() => {
    const all = (window as unknown as { __fake: { imagePreviews: unknown[] } }).__fake
      .imagePreviews;
    return all.at(-1) ?? null;
  }) as Promise<Preview | null>;
const textCommands = async (page: Page) =>
  (await commandsOf(page)).filter((c) => c.kind.startsWith("image.text."));

async function newPicture(page: Page) {
  await page.keyboard.press("Control+n");
  await page.getByRole("button", { name: "Create" }).click();
  await expect(page.getByRole("tree", { name: "Layer list" })).toBeVisible();
  await expect(page.locator(canvas)).toBeVisible();
}

async function at(page: Page, fx: number, fy: number) {
  const box = await page.locator(canvas).boundingBox();
  if (!box) throw new Error("the viewport is not on screen");
  return { x: box.x + box.width * fx, y: box.y + box.height * fy };
}

test.describe("type tool", () => {
  test("types, styles and edits a text layer", async ({ page }) => {
    await newPicture(page);
    await page.keyboard.press("t");
    await expect(page.getByRole("button", { name: /^Type: click for a line/ })).toHaveAttribute(
      "aria-pressed",
      "true",
    );
    // big text, so it is easy to click on at the zoom that fits the picture
    const size = page.getByRole("toolbar", { name: "Tool options" }).getByLabel("Text size");
    await size.fill("600");
    await expect(page.getByLabel("Size value")).toHaveValue("600");

    // a click starts point text with the caret in a hidden field that takes the keyboard
    const spot = await at(page, 0.25, 0.5);
    await page.mouse.click(spot.x, spot.y);
    const input = page.getByTestId("type-input");
    await expect(input).toBeFocused();
    await page.keyboard.type("Hello");
    // the canvas shows it through the preview; the document has no text yet
    await expect.poll(async () => (await lastPreview(page))?.text?.text.text).toBe("Hello");
    expect(await textCommands(page)).toHaveLength(0);
    await expect(
      page.getByText("Enter commits, Shift Enter starts a new line, Esc cancels"),
    ).toBeVisible();

    // enter commits it as one new text layer, and the preview goes
    await page.keyboard.press("Enter");
    await expect
      .poll(async () => (await textCommands(page)).map((c) => c.kind))
      .toEqual(["image.text.add"]);
    const added = (await textCommands(page))[0]?.params.text;
    expect(added?.text).toBe("Hello");
    expect(added?.size).toBe(600);
    await expect.poll(async () => (await lastPreview(page))?.text ?? null).toBeNull();
    const tree = page.getByRole("tree", { name: "Layer list" });
    await expect(tree.getByText("Hello", { exact: true })).toBeVisible();

    // the character panel changes the picked text layer
    const panel = page.getByRole("region", { name: "Character and paragraph" });
    await expect(panel.getByText("Changes the picked text layer")).toBeVisible();
    await panel.getByLabel("Font family").fill("Inter");
    await expect
      .poll(async () => (await textCommands(page)).at(-1)?.params.text?.font.family)
      .toBe("Inter");
    // inter is a variable font with small caps: its axes and features show up
    await panel.getByLabel("Weight value").fill("700");
    await expect
      .poll(async () => (await textCommands(page)).at(-1)?.params.text?.variations.wght)
      .toBe(700);
    await panel.getByLabel("Small caps").check();
    await expect
      .poll(async () => (await textCommands(page)).at(-1)?.params.text?.features.smcp)
      .toBe(1);
    await panel.getByRole("radio", { name: "Centre" }).click();
    await expect
      .poll(async () => (await textCommands(page)).at(-1)?.params.text?.align)
      .toBe("center");
    await panel.getByRole("radio", { name: "Align left" }).click();

    // a double click with another tool edits the layer, with the caret where it landed
    await page.keyboard.press("v");
    const onText = { x: spot.x + 20, y: spot.y - 25 };
    await page.mouse.dblclick(onText.x, onText.y);
    await expect(page.getByRole("button", { name: /^Type: click for a line/ })).toHaveAttribute(
      "aria-pressed",
      "true",
    );
    await expect(input).toBeFocused();
    await expect.poll(async () => (await lastPreview(page))?.text?.layer).not.toBeNull();
    // end of the line, then add a word
    await page.keyboard.press("End");
    await page.keyboard.type(" world");
    await expect.poll(async () => (await lastPreview(page))?.text?.text.text).toBe("Hello world");
    // select the first word with the keyboard and type over it
    await page.keyboard.press("Home");
    for (let i = 0; i < 5; i++) await page.keyboard.press("Shift+ArrowRight");
    await page.keyboard.type("Howdy");
    await expect.poll(async () => (await lastPreview(page))?.text?.text.text).toBe("Howdy world");
    // typing undoes inside the text without touching the document
    await page.keyboard.press("Control+z");
    await expect.poll(async () => (await lastPreview(page))?.text?.text.text).toBe("Hello world");
    await page.keyboard.press("Control+Shift+z");
    await expect.poll(async () => (await lastPreview(page))?.text?.text.text).toBe("Howdy world");
    await page.keyboard.press("Enter");
    await expect
      .poll(async () => (await textCommands(page)).at(-1)?.params.text?.text)
      .toBe("Howdy world");
    const edit = (await textCommands(page)).at(-1);
    expect(edit?.kind).toBe("image.text.set");
    expect(edit?.params.text?.font.family).toBe("Inter");
    await expect(tree.getByText("Howdy world", { exact: true })).toBeVisible();

    // escape drops new text without a trace
    const before = (await textCommands(page)).length;
    const empty = await at(page, 0.6, 0.85);
    await page.mouse.click(empty.x, empty.y);
    await expect(input).toBeFocused();
    await page.keyboard.type("gone");
    await expect.poll(async () => (await lastPreview(page))?.text?.text.text).toBe("gone");
    await page.keyboard.press("Escape");
    await expect.poll(async () => (await lastPreview(page))?.text ?? null).toBeNull();
    expect(await textCommands(page)).toHaveLength(before);
  });

  test("bends text with warp text and picks fonts in the browser", async ({ page }) => {
    await newPicture(page);
    await page.keyboard.press("t");
    const spot = await at(page, 0.3, 0.5);
    await page.mouse.click(spot.x, spot.y);
    await page.keyboard.type("Wavy");
    await page.keyboard.press("Enter");
    await expect.poll(async () => (await textCommands(page)).length).toBe(1);

    // warp text takes over the side panels and previews; ok commits one step
    await page.getByRole("menuitem", { name: "Type", exact: true }).click();
    await page.getByRole("menuitem", { name: "Warp text" }).click();
    const warp = page.getByTestId("warp-text");
    await expect(warp).toBeVisible();
    await warp.getByLabel("Warp style").selectOption("flag");
    await expect
      .poll(
        async () =>
          ((await lastPreview(page))?.text?.text as { warp?: { style: string } } | undefined)?.warp
            ?.style,
      )
      .toBe("flag");
    await warp.getByLabel("Bend value").fill("-40");
    await warp.getByRole("button", { name: "OK" }).click();
    await expect
      .poll(async () => (await textCommands(page)).at(-1)?.params.text?.warp)
      .toMatchObject({ style: "flag", bend: -40 });
    await expect(warp).toBeHidden();

    // the font browser lists installed fonts, keeps favourites and downloads google fonts
    await page.getByRole("button", { name: /^Font: .*Open the font browser/ }).click();
    const browser = page.getByTestId("font-browser");
    await expect(browser).toBeVisible();
    await browser.getByLabel("Search fonts").fill("dejavu");
    await browser.getByRole("button", { name: "Add DejaVu Serif to favourites" }).click();
    await browser.getByRole("button", { name: "Use DejaVu Serif" }).click();
    await expect
      .poll(async () => (await textCommands(page)).at(-1)?.params.text?.font.family)
      .toBe("DejaVu Serif");
    await browser.getByLabel("Search fonts").fill("");
    await browser.getByRole("radio", { name: "Favourites" }).click();
    await expect(browser.getByRole("button", { name: "Use DejaVu Serif" })).toBeVisible();
    await expect(browser.getByRole("button", { name: "Use Inter" })).toBeHidden();
    await browser.getByRole("tab", { name: "Google Fonts" }).click();
    await browser.getByRole("button", { name: "Download" }).first().click();
    await expect
      .poll(async () => (await commandsOf(page)).some((c) => c.kind === "image_download_font"))
      .toBe(true);
  });
});
