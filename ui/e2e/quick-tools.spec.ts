import type { Page } from "@playwright/test";

import { centreOf, dragFiles, dropFiles, expect, mod, test } from "./support";

async function openTool(page: Page, tool: string, files: string[]) {
  const card = await centreOf(page, `[data-drop-tool="${tool}"]`);
  await dragFiles(page, files, card.x, card.y);
  await dropFiles(page, files, card.x, card.y);
}

async function finishJobs(page: Page) {
  await page.evaluate(() => {
    (window as unknown as { __fake: { finishJobs: () => void } }).__fake.finishJobs();
  });
}

test.describe("export to size", () => {
  test("plans, runs and hands back a file to paste", async ({ page }) => {
    await openTool(page, "export_to_size", ["/media/holiday.mp4"]);
    const run = page.getByRole("button", { name: "Export to 10 MB" });
    await expect(run).toBeVisible();
    await expect(page.getByText("1280×720, 1180 kbps picture")).toBeVisible();

    // a preset chip changes the target, and undo puts it back
    await page.getByRole("button", { name: /Discord\s*20 MiB/ }).click();
    await expect(page.getByRole("button", { name: "Export to 20 MiB" })).toBeVisible();
    await page.getByRole("button", { name: /^Undo/ }).click();
    await expect(run).toBeVisible();

    await page.getByRole("radio", { name: "Keep frame rate" }).click();
    await expect(page.getByText("(keepFps)")).toBeVisible();

    await run.click();
    const files = page.getByRole("complementary", { name: "Files" });
    await expect(files.getByRole("progressbar")).toBeVisible();
    await expect(files.getByText("Encoding (pass 2 of 2)")).toBeVisible();

    await finishJobs(page);
    await expect(files.getByText("9.4 MB · 80% smaller")).toBeVisible();
    await expect(files.getByText("9.4 MB of the 9.7 MB allowed")).toBeVisible();
    await expect(files.getByText(/Scaled down from 1920×1080/)).toBeVisible();

    await files.getByRole("button", { name: "Copy as file" }).click();
    await expect(page.getByText("Paste holiday (10 MB).mp4 into a chat")).toBeVisible();
    const copied = await page.evaluate(
      () => (window as unknown as { __fake: { copied: string[] } }).__fake.copied,
    );
    expect(copied).toEqual(["/media/holiday (10 MB).mp4"]);
  });

  test("files dropped on the list join the batch", async ({ page }) => {
    await openTool(page, "export_to_size", ["/media/a.mp4"]);
    const files = page.getByRole("complementary", { name: "Files" });
    await expect(files.getByText("1 file", { exact: true })).toBeVisible();

    const list = await centreOf(page, '[aria-label="Files"]');
    await dragFiles(page, ["/media/b.png", "/media/c.wav"], list.x, list.y);
    await expect(page.getByText("Add 2 files to this batch")).toBeVisible();
    await dropFiles(page, ["/media/b.png", "/media/c.wav"], list.x, list.y);
    await expect(files.getByText("3 files", { exact: true })).toBeVisible();

    await files.getByRole("button", { name: "Remove from the batch" }).first().click();
    await expect(files.getByText("2 files", { exact: true })).toBeVisible();
    await expect(files.getByText("a.mp4")).toHaveCount(0);
  });
});

test.describe("video to gif", () => {
  test("estimates the size and switches format", async ({ page }) => {
    await openTool(page, "video_to_gif", ["/media/holiday.mp4"]);
    await expect(page.getByText("About")).toBeVisible();
    await expect(page.getByText("2.4 MB")).toBeVisible();
    await expect(page.getByRole("slider", { name: "Start of the clip" })).toBeVisible();

    await page.getByRole("radio", { name: "320" }).click();
    await expect(page.getByText(/320×270/)).toBeVisible();

    await page.getByLabel("Top text").fill("when it compiles");
    await page.getByRole("radio", { name: "WebP" }).click();
    const run = page.getByRole("button", { name: "Make WebP" });
    await expect(run).toBeVisible();

    await run.click();
    await finishJobs(page);
    await expect(page.getByText(/As an MP4 this would be about 0.6 MB/)).toBeVisible();
  });

  test("the trim handles move by one frame with the arrow keys", async ({ page }) => {
    await openTool(page, "video_to_gif", ["/media/holiday.mp4"]);
    const start = page.getByRole("slider", { name: "Start of the clip" });
    await start.focus();
    await page.keyboard.press("ArrowRight");
    await page.keyboard.press("ArrowRight");
    // 29.97 frames a second, two frames in
    await expect(start).toHaveAttribute("aria-valuetext", "0:00.07");
    await page.keyboard.press("Shift+ArrowRight");
    await expect(start).toHaveAttribute("aria-valuetext", "0:01.07");
  });
});

test.describe("convert", () => {
  test("says when it can copy instead of re-encoding", async ({ page }) => {
    await openTool(page, "convert", ["/media/holiday.mp4"]);
    await page.getByRole("radio", { name: /^MKV/ }).click();
    await expect(page.getByText(/Instant: the streams already suit MKV/)).toBeVisible();
    await page.getByRole("button", { name: "Turn", exact: true }).click();
    await expect(page.getByText(/Instant/)).toHaveCount(0);
    await expect(page.getByRole("button", { name: "Convert to MKV" })).toBeVisible();
  });

  test("joins the list into one file with one job", async ({ page }) => {
    await openTool(page, "convert", ["/media/a.mp4", "/media/b.mp4"]);
    await page.getByRole("radio", { name: "Join" }).click();
    await expect(page.getByText(/joined in the order of the list/)).toBeVisible();
    // pictures and gifs are not offered when joining
    await expect(page.getByRole("radio", { name: /^GIF/ })).toHaveCount(0);
    await page.getByRole("button", { name: "Join into MP4" }).click();
    const files = page.getByRole("complementary", { name: "Files" });
    await expect(files.getByRole("progressbar")).toHaveCount(1);
  });

  test("renames from a pattern, and undo brings the old names back", async ({ page }) => {
    await openTool(page, "convert", ["/media/IMG_1.mp4", "/media/IMG_2.mp4"]);
    await page.getByRole("radio", { name: "Rename" }).click();
    await page.getByLabel("Pattern").fill("holiday {n}");
    const preview = page.getByRole("list", { name: "New names" });
    await expect(preview.getByText("holiday 01.mp4")).toBeVisible();
    await expect(preview.getByText("holiday 02.mp4")).toBeVisible();

    await page.getByLabel("Pattern").fill("{nmae}");
    await expect(page.getByText("{nmae} is not a tag")).toBeVisible();
    await expect(page.getByRole("button", { name: "Rename 0 files" })).toBeDisabled();

    await page.getByLabel("Pattern").fill("trip {n}");
    await page.getByRole("button", { name: "Rename 2 files" }).click();
    const files = page.getByRole("complementary", { name: "Files" });
    await expect(files.getByText("trip 01.mp4")).toBeVisible();
    await page.getByRole("button", { name: /^Undo/ }).click();
    await expect(files.getByText("IMG_1.mp4")).toBeVisible();
  });
});

test.describe("export settings", () => {
  test("presets can be edited and reset", async ({ page }) => {
    await page.keyboard.press(`${mod}+k`);
    await page.getByRole("combobox").fill("size presets");
    await page
      .getByRole("option", { name: /Size presets/ })
      .first()
      .click();
    await expect(page.getByRole("dialog", { name: "Settings" })).toBeVisible();
    const presets = page.getByRole("list", { name: "Size presets" });
    await expect(presets.getByLabel("Preset name")).toHaveCount(7);
    await presets.getByRole("button", { name: "Remove WhatsApp" }).click();
    await expect(presets.getByLabel("Preset name")).toHaveCount(6);
    await page.getByRole("button", { name: "Reset to defaults" }).click();
    await expect(presets.getByLabel("Preset name")).toHaveCount(7);
  });
});

test.describe("batch remove background", () => {
  test("cuts out a list of photos and opens one to fix its mask", async ({ page }) => {
    await openTool(page, "remove_background", ["/media/cup.jpg", "/media/shoe.jpg"]);
    const files = page.getByRole("complementary", { name: "Files" });
    await expect(files.getByText("2 files", { exact: true })).toBeVisible();

    await page.getByRole("radio", { name: "Colour" }).click();
    await expect(page.getByLabel("Colour", { exact: true }).last()).toBeVisible();
    await page.getByRole("radio", { name: "Transparent" }).click();
    await page.getByRole("radio", { name: "JPG" }).click();
    await expect(page.getByText(/the removed parts turn white/)).toBeVisible();
    await page.getByRole("radio", { name: "PNG" }).click();

    await files.getByRole("button", { name: "Remove 2 backgrounds" }).click();
    await expect(files.getByRole("progressbar", { name: "Progress of cup.jpg" })).toBeVisible();
    await expect(files.getByRole("status")).toHaveText("0 of 2 done");

    await finishJobs(page);
    await expect(files.getByRole("status")).toHaveText("2 of 2 done");
    await files.getByRole("button", { name: "Fix mask" }).first().click();
    await expect(page.getByRole("tab", { name: /cup\.jpg/ })).toHaveAttribute(
      "aria-selected",
      "true",
    );
    await expect(page.getByTestId("cutout")).toBeVisible();
  });
});
