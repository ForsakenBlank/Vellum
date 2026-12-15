import type { Page } from "@playwright/test";

import { expect, test } from "./support";

type Node = {
  at: [number, number];
  handleIn: [number, number];
  handleOut: [number, number];
  smooth: boolean;
};
type Path = { subpaths: { nodes: Node[]; closed: boolean; op: string }[] };
type Command = {
  kind: string;
  params: {
    id?: number;
    path?: Path;
    work?: boolean;
    name?: string;
    shape?: { items: { geometry: { type: string; path?: Path } }[]; fill: number[] | null };
    text?: { text: string; frame: { type: string; path?: Path } };
  };
};

const canvas = '[data-testid="gpu-viewport"]';

const commandsOf = (page: Page) =>
  page.evaluate(
    () => (window as unknown as { __fake: { imageCommands: unknown[] } }).__fake.imageCommands,
  ) as Promise<Command[]>;
const lastOf = async (page: Page, kind: string) =>
  (await commandsOf(page)).filter((c) => c.kind === kind).at(-1) ?? null;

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

test.describe("pen and paths", () => {
  test("draws a pen path and turns it into a shape", async ({ page }) => {
    await newPicture(page);
    await page.keyboard.press("p");
    await expect(page.getByRole("button", { name: /^Pen and curvature pen/ })).toHaveAttribute(
      "aria-pressed",
      "true",
    );

    // two corners, then a drag that pulls out curve handles
    const a = await at(page, 0.3, 0.3);
    const b = await at(page, 0.7, 0.3);
    const c = await at(page, 0.5, 0.7);
    await page.mouse.click(a.x, a.y);
    await page.mouse.click(b.x, b.y);
    await page.mouse.move(c.x, c.y);
    await page.mouse.down();
    await page.mouse.move(c.x + 60, c.y, { steps: 4 });
    await page.mouse.up();

    // each anchor lands in one work path, which the paths panel lists
    await expect
      .poll(
        async () => (await lastOf(page, "image.path.save"))?.params.path?.subpaths[0]?.nodes.length,
      )
      .toBe(3);
    const drawn = await lastOf(page, "image.path.save");
    expect(drawn?.params.work).toBe(true);
    const curve = drawn?.params.path?.subpaths[0]?.nodes[2];
    expect(curve?.smooth).toBe(true);
    expect(curve && curve.handleOut[0] > curve.at[0]).toBe(true);
    expect(curve && curve.handleIn[0] < curve.at[0]).toBe(true);
    const paths = page.getByRole("region", { name: "Paths" });
    await expect(paths.getByRole("button", { name: "Work Path", exact: true })).toBeVisible();

    // clicking the first anchor closes the path
    await page.mouse.click(a.x, a.y);
    await expect
      .poll(async () => (await lastOf(page, "image.path.save"))?.params.path?.subpaths[0]?.closed)
      .toBe(true);
    const closed = (await lastOf(page, "image.path.save"))?.params.path;
    expect(closed?.subpaths).toHaveLength(1);
    expect(closed?.subpaths[0]?.nodes).toHaveLength(3);

    // direct selection drags one anchor and leaves the others where they were
    await page.keyboard.press("a");
    await page.keyboard.press("Shift+A");
    await expect(page.getByRole("radio", { name: "Direct selection" })).toHaveAttribute(
      "aria-checked",
      "true",
    );
    await page.mouse.move(b.x, b.y);
    await page.mouse.down();
    await page.mouse.move(b.x + 40, b.y + 30, { steps: 4 });
    await page.mouse.up();
    await expect
      .poll(async () => {
        const nodes = (await lastOf(page, "image.path.save"))?.params.path?.subpaths[0]?.nodes;
        return nodes ? nodes[1]?.at[0] !== closed?.subpaths[0]?.nodes[1]?.at[0] : false;
      })
      .toBe(true);
    const moved = (await lastOf(page, "image.path.save"))?.params.path?.subpaths[0]?.nodes;
    expect(moved?.[0]?.at).toEqual(closed?.subpaths[0]?.nodes[0]?.at);
    expect(moved?.[1]?.at[1]).toBeGreaterThan(closed?.subpaths[0]?.nodes[1]?.at[1] ?? 0);

    // make shape turns the path into a new shape layer with the shape tool's fill
    await page.keyboard.press("p");
    await page
      .getByRole("toolbar", { name: "Tool options" })
      .getByRole("button", { name: "Shape", exact: true })
      .click();
    await expect.poll(async () => (await lastOf(page, "image.shape.add")) !== null).toBe(true);
    const added = await lastOf(page, "image.shape.add");
    const geometry = added?.params.shape?.items[0]?.geometry;
    expect(geometry?.type).toBe("path");
    expect(geometry?.path?.subpaths[0]?.nodes).toHaveLength(3);
    expect(geometry?.path?.subpaths[0]?.closed).toBe(true);
    expect(added?.params.shape?.fill).not.toBeNull();
    const tree = page.getByRole("tree", { name: "Layer list" });
    await expect(tree.getByText(added?.params.name ?? "Shape 1")).toBeVisible();
    // the paths panel now also offers the new layer's shape path
    await expect(paths.getByRole("button", { name: /shape path$/ })).toBeVisible();

    // the type tool sets text along the pen's path. its options bar is shorter, so the
    // view grows; the view keeps its middle, so points move with the middle
    const before = await page.locator(canvas).boundingBox();
    await page.keyboard.press("t");
    await expect(page.getByLabel("Text size").first()).toBeVisible();
    const after = await page.locator(canvas).boundingBox();
    if (!before || !after) throw new Error("the viewport is not on screen");
    const shift = {
      x: after.x + after.width / 2 - (before.x + before.width / 2),
      y: after.y + after.height / 2 - (before.y + before.height / 2),
    };
    // halfway along the straight first segment, from a to where b was dragged
    const onPath = {
      x: (a.x + b.x + 40) / 2 + shift.x,
      y: (a.y + b.y + 30) / 2 + shift.y,
    };
    await page.mouse.click(onPath.x, onPath.y);
    await expect(page.getByTestId("type-input")).toBeFocused();
    await page.keyboard.type("On a path");
    await page.keyboard.press("Enter");
    await expect.poll(async () => (await lastOf(page, "image.text.add")) !== null).toBe(true);
    const text = (await lastOf(page, "image.text.add"))?.params.text;
    expect(text?.text).toBe("On a path");
    expect(text?.frame.type).toBe("path");
  });

  test("draws a rectangle and rounds its live corners", async ({ page }) => {
    await newPicture(page);
    await page.keyboard.press("u");
    const bar = page.getByRole("toolbar", { name: "Tool options" });
    await bar.getByRole("radio", { name: "Rectangle" }).click();
    await bar.getByRole("radio", { name: "Dashed" }).click();
    await bar.getByLabel("Stroke on").check();
    const a = await at(page, 0.2, 0.2);
    const b = await at(page, 0.6, 0.6);
    await page.mouse.move(a.x, a.y);
    await page.mouse.down();
    await page.mouse.move(b.x, b.y, { steps: 5 });
    await page.mouse.up();
    await expect.poll(async () => (await lastOf(page, "image.shape.add")) !== null).toBe(true);
    const added = await lastOf(page, "image.shape.add");
    const shape = added?.params.shape as unknown as {
      items: { geometry: { type: string; w: number; radii: number[] } }[];
      stroke: { dash: number[] } | null;
    };
    expect(shape.items[0]?.geometry.type).toBe("rect");
    expect(shape.stroke?.dash.length).toBeGreaterThan(0);
    expect(added?.params.name).toBe("Rectangle 1");

    // the top left knob sits 8 screen pixels inside the corner; dragging it in rounds
    // every corner
    const knob = await at(page, 0.2, 0.2);
    await page.mouse.move(knob.x + 8, knob.y + 8);
    await page.mouse.down();
    await page.mouse.move(knob.x + 40, knob.y + 40, { steps: 4 });
    await page.mouse.up();
    await expect
      .poll(async () => {
        const set = await lastOf(page, "image.shape.set");
        const radii = (
          set?.params.shape as unknown as { items: { geometry: { radii: number[] } }[] } | undefined
        )?.items[0]?.geometry.radii;
        return radii ? radii.every((r) => r > 0 && r === radii[0]) : false;
      })
      .toBe(true);
  });
});
