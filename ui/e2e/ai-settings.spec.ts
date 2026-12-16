import { expect, mod, test } from "./support";

test.describe("ai settings", () => {
  test("lists models with sizes and deletes one", async ({ page }) => {
    await page.keyboard.press(`${mod}+k`);
    await page.getByRole("combobox").fill("ai models");
    await page
      .getByRole("option", { name: /Models/ })
      .first()
      .click();
    const settings = page.getByRole("dialog", { name: "Settings" });
    await expect(settings.getByText("ONNX Runtime 1.22.0")).toBeVisible();
    const list = settings.getByRole("list", { name: "AI models" });
    const lite = list.getByRole("listitem", { name: "BiRefNet Lite" });
    await expect(lite).toContainText("224 MB");
    await expect(list.getByRole("listitem", { name: "LaMa" })).toContainText("208 MB download");

    await lite.getByRole("button", { name: "Delete BiRefNet Lite" }).click();
    await page.getByRole("button", { name: "Delete", exact: true }).click();
    await expect(lite.getByRole("button", { name: /^Download/ })).toBeVisible();
    await expect(settings.getByText(/^0 B used in/)).toBeVisible();

    await settings.getByRole("radio", { name: "Processor", exact: true }).click();
    await expect(settings.getByRole("radio", { name: "Processor", exact: true })).toHaveAttribute(
      "aria-checked",
      "true",
    );
  });
});
