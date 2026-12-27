# Changelog

All notable changes to Vellum are listed here. Dates are in YYYY-MM-DD.

## Unreleased

### Phase 8, step 8a: timeline data model (2026-12-27)

Added

- The model the video editor is built on: projects with media, sequences, any number of video and audio tracks, clips with speed and reverse, freeze frames, nested sequences, adjustment layers, transitions, effect stacks and markers. There is no window for it yet.
- Exact time: positions are whole numbers that hold every frame of 23.976, 29.97 and the other usual rates and every audio sample exactly, with drop frame timecode.
- Keyframes with linear, hold and bezier easing for any setting.
- Every change is an undoable command, and timeline projects save to and open from `.vellum` files, autosave and come back after a crash.

Changed

- `.vellum` files open in the workspace that fits what they hold instead of always in the image editor.

### Phase 7, step 7f: colourise, portrait blur, replace sky and copy text (2026-12-27)

Added

- Colourise, in the Image menu: colours a black and white photo with DDColor, or with bolder colours from DeOldify, on a new layer in Color mode. The photo's own light and detail stay, and a selection limits where the colour goes.
- Portrait blur, in the Filter menu: blurs what is nearer or further than the focus, like a wide lens. It is a smart filter, so click the picture to move the focus and change the blur at any time, also by double clicking the filter later. A checkbox shows the depth map it works from.
- Replace sky, in the Image menu: finds the sky, lets you paint the mask right, then puts a picture of your choice in its place on layers of its own and matches the colour of the ground to it. The new sky can be moved and scaled, and the colour match faded.
- Copy text from image, in the Image menu: reads the text in the picture or the selection and shows it in a panel to fix up and copy. English, or French, German, Spanish and other Latin alphabet languages.
- All of these run on this computer as jobs with progress and a Stop button. The models download on first use: DDColor 980 MB, DeOldify 255 MB, Depth Anything 99 MB, PP-OCR about 96 MB.

### Phase 7, step 7e: object remover, upscale and face restore (2026-12-24)

Added

- Object remover (K, or the toolbox): paint over something and it disappears. It starts after each stroke, or paint several places first and press Remove or Enter. With something selected, Remove object in the Image menu (or Remove selection in the options bar) takes that out without painting. Thin things like wires are followed at full size.
- Upscale, in the Image menu: 2x or 4x with Real-ESRGAN, for the whole picture with all its layers, masks and text. Pick Faster or Best detail. It works in overlapping tiles that are blended, so no seams show, and big pictures do not run out of memory.
- Upscale quick tool: drop one photo or many on the card, pick 2x or 4x and a format, and each is saved next to the original.
- Restore faces: finds every face and redraws it sharp with GFPGAN, keeping the photo's own light. A selection picks which faces.
- Reduce noise: cleans up a grainy photo, or the selected part of it.
- The object remover, Restore faces and Reduce noise put their result on a new layer above the current one, so it can be faded, masked or undone. All of these run on this computer as jobs with progress and a Stop button. The models download on first use: LaMa 208 MB, Real-ESRGAN 2 or 34 MB, GFPGAN 340 MB.

Fixed

- Slow edits that change the canvas size keep a cutout's mask adjustable afterwards.

### Phase 7, step 7d: batch background removal and AI selection extras (2026-12-24)

Added

- Batch remove background: drop several photos on the Remove background card (or pick several) to get a list. Choose what goes behind the subjects (nothing, a colour, the blurred original or a picture) and the format (PNG, WebP, AVIF or JPG), and each photo is cut out in turn with its own progress and thumbnail. Results are saved next to the originals and never over an existing file. One photo still opens straight in the editor.
- Fix mask on any batch result opens it with its mask still adjustable. Saving that tab writes the result again with the same format and quality.
- A Select menu, with Select subject and Select sky. Both look at the picture as it shows, run as jobs with a Stop button, and give an ordinary selection.
- Face aware liquify: Find faces in the Liquify panel, then sliders for the eyes (size, distance, tilt), nose (width, length), mouth (smile, width, height) and face shape (width, jawline, chin, forehead). With several faces, pick which one the sliders move. They add to the brush strokes, respect the freeze mask, and commit with OK as one step.
- Face finding uses YuNet and 2DFAN-4 on this computer, a 98 MB download the first time.

Changed

- The Remove background quick tool is now called Remove background from photos in the palette.

### Phase 7, step 7c: click to select (2026-12-24)

Added

- Smart select (N, or the toolbox): point at an object and it lights up, click to add it to the selection, Alt click to take it away. Shift click always adds, also when a plain click is set to start a new selection. The result is an ordinary selection for every other tool, and each click undoes on its own.
- Remove background: switch Touch up to Click objects (C) and click a whole object to keep or erase it. Pointing at it shows first what the click would change, green to keep and red to erase. Clicks and brush strokes mix freely, and the edge sliders still work afterwards.
- Both use Segment Anything 2.1 (tiny) on this computer, a 155 MB download the first time. It looks at each layer once, as a job with progress and a stop button, then answers as the pointer moves.

Changed

- Clear brush strokes in Remove background is now Clear touch ups, and clears clicked objects too.
- Pictures smaller than a model's input are blended up instead of enlarged in blocks, which gives the models a better look at small photos.

Fixed

- The marching ants did not change when a selection changed without its outer bounds changing, such as when a hole was cut in it.

### Phase 7, step 7b: background remover (2026-12-23)

Added

- Remove background: one click (Ctrl Shift K, the Image menu, the button under the layers, or the palette) finds the subject of the current layer with BiRefNet and hides the rest with a layer mask. It runs on this computer as a job with progress and a stop button, and the layer's own pixels are never changed. A faster, smaller model can be picked instead.
- A mode beside the picture to decide what stays: the mask as a red overlay, the subject on a checkerboard or a flat colour, the original, and the finished result (F goes through them). A keep brush and an erase brush paint the mask; X swaps them, and holding Alt swaps them for one stroke.
- Edge softness from a hard cut to a fade, hair and fur, and clean colours, which takes the old background's tint out of the edge.
- New backgrounds: none, a colour, the photo's own background out of focus (with no trace of the subject in it), or a picture. Shadows: none, the one from the photo, or a new drop shadow.
- Everything stays adjustable. The sliders still work after painting, undo, moving the layer, and saving and opening the file. Closing the mode keeps the cutout; Cancel puts the picture back and offers to bring the cutout back.
- When no subject is found, or the AI tools are off, the same brushes cut out by hand.
- The Remove background card on the home screen opens this mode. Drop photos on it, or click it to pick one.

Changed

- Slow image edits can run on a copy of the document first, so nothing else waits for them.
- Waiting for a model shows its download progress in the job that needs it, and stopping that job stops the download too.
- A layer with both a mask and a style is saved to Photoshop files with the two drawn together. Before, the mask cut off the layer's drop shadow.

### Phase 7, step 7a: AI runtime and model manager (2026-12-16)

Added

- ONNX Runtime, found when Vellum starts (next to the app, in the app data folder, or a file you pick), so a missing library turns the AI tools off with a clear message instead of stopping the app. Models run on the best device this computer has: CUDA or DirectML on Windows, Core ML on a Mac, CUDA on Linux, and the processor everywhere. Settings can ask for one device; if it is not there, Vellum says so and uses the next best.
- A registry of every model the AI tools need (background removal, click to select, object remover, upscale, face restore, face finding and landmarks, colourise, depth, text finding and reading), each with its source, size, checksum, licence and purpose.
- Models download the first time a tool needs them, as jobs with progress and cancel. A stopped or broken download carries on from where it stopped, and every file is checked against its checksum before it is used.
- Settings, AI: the device that runs models, the ONNX Runtime in use, and every model with its size, licence, and Download, Stop or Delete.
- Big images are worked on in overlapping tiles that blend into each other, so no seams show. When the graphics card runs out of memory, Vellum tries again in smaller tiles, then on the processor, and a notification says what happened.
- `THIRD_PARTY_LICENSES.md`: the licence of every model and of ONNX Runtime, and whether it can ship. CodeFormer, Depth Anything V2 Base and Large, BRIA RMBG, the InsightFace models and YOLOv8 face cannot, and each has a named replacement.

### Phase 6 review (2026-12-16)

Fixed

- Every brush and retouch stroke failed in debug builds with an overflow message, because the random seed for scatter was multiplied without wrapping. Release builds were not affected.
- After a crash and restore, an Edit contents tab saved as a new file instead of updating its smart object. The link now survives the restore.
- Export layers to files with trim on could make pictures bigger than the canvas, with whatever hung off the edge (a moved layer, a drop shadow). It now cuts at the canvas edge, like Photoshop.
- Artboards saved in a Photoshop file lost their background colour and stopped cutting their contents to their box, so the reopened file looked different. They now go out as a group with a mask and a background layer, and look the same in Vellum, Photoshop and other apps.
- The Info panel and thumbnails showed 16 bit Photoshop files with garbled colours, and refused PSB files. Grey and RGB Photoshop files at 8, 16 and 32 bits now preview correctly.

Checked in the real app

- The parts step 6g did not try, driven through WebDriver on Linux: smart objects and smart filters, retouching strokes in an Edit contents tab, a crash and restore, copy, paste and clear layer style from the Layer menu, export artboards, export layers and save as PSB.

### Phase 6, step 6g: layer styles, Photoshop saving and export dialogs (2026-12-15)

Added

- A Layer style dialog (Layer menu, or click the fx badge) in place of the side column, so the picture stays on screen and refits to the room left: a list of effects with checkboxes (bevel and emboss, stroke, inner shadow, inner glow, satin, colour, gradient and pattern overlay, outer glow, drop shadow) and the settings of the picked one on the right. Every change shows on the canvas while the dialog is open; OK is one step, Cancel and Esc leave the picture as it was. Start from a built in style, save your own, and Reset. A gradient overlay has an Align with layer button, because the engine draws it across the whole picture.
- fx badges on layers that have a style, with the effects named in the tooltip; click one to open the dialog. Right click a layer for Layer style, Copy, Paste, Hide or Show and Clear layer style, also in the Layer menu and the palette.
- A Styles panel with the built in presets and your own: click to apply, save the picked layer's style under a name, delete your own.
- The artboard tool (Shift V): drag to make an artboard, drag its handles to resize it, drag inside to move it, pick its background colour, make one from a group, or remove it.
- File menu: Save as Photoshop file (PSD, or PSB for very large pictures), Export as, Save for web, Export layers to files and Export artboards. Every one of them runs as a job and says so.
- Save for web: the picture as it is and as the file will look, side by side, with one shared zoom and pan (drag, wheel, fit, 100 percent), format and quality, fit under a size (export to X MB) with the usual presets, a smaller size, the real size of the encoded file, how long encoding took, and what the encoder had to change. The file saved is the file shown.
- Export layers to files (trimmed or full size, hidden layers, inside groups, numbered) and Export artboards.
- Engine: the preview request can carry a layer style that stands in for the stored one (`PreviewRequest.style`); the web preview reports its encode time and notes, takes an export to a size and a profile option, and comes as one binary blob (`image_web_frame`); `image_save_web` saves exactly what the preview showed. Older documents and callers are unchanged.

Fixed

- A Photoshop file saved by Vellum could only be read by its owner, because it was written through a private temporary file. It now takes the usual mode, or the mode of the file it replaces.
- The toolbox ran off the bottom of a short window and pushed the page up under the pointer. It now scrolls inside its own column and keeps the colours in reach.

Checked in the real app

- Built and run on Linux under Xvfb with openbox, the window loaded from the Vite dev server and the engine on a software Vulkan adapter. A layered PSD opened through File, Open; a Vibrance adjustment layer, a line of text, a rectangle shape, a layer style on the shape and an artboard were made; the Filter gallery and Liquify were opened and cancelled; Save for web showed both sides, a 9.7 KB JPEG for a 10 KB target ("Scaled down from 900x600 to 533x355"), and the saved file was 9,653 bytes at 533 by 355; Save as Photoshop file wrote a PSD that ImageMagick reads with its layers and the style drawn in, and Vellum reopened it. The session was also restored from autosave after the app was killed.

### Phase 6, step 6f: shapes, pen tools and paths (2026-12-15)

Added

- Shape tools (U, Shift U switches): rectangle with live corners (drag the knobs inside a corner to round all four, Alt for one), ellipse, polygon and star, line with arrowheads at either end, and six built in custom shapes. Shift keeps a shape square or a line at 45 degrees, Alt draws from the middle; Shift or Alt before the drag adds to or cuts from the current shape layer. Shapes draw a new layer or, in path mode, add to the current path.
- Fill, stroke, stroke width, solid, dashed or dotted strokes, and inside, centre or outside alignment in the options bar. With a shape layer picked, they change that layer too.
- The pen (P) and the curvature pen (Shift P): click for corners, drag for curves, Alt while dragging breaks the handles, click the first anchor to close, Enter or Esc ends. The pen adds an anchor on a segment and deletes one it is over; clicking the end of an open path carries on from there. The curvature pen runs a smooth curve through the points you click, and Alt click or double click makes a point a corner.
- Path selection (A) and direct selection (Shift A switches): move whole subpaths, or anchors and handles. Alt on a handle breaks it, Alt click on an anchor turns it between corner and smooth, arrow keys nudge, Delete removes. Moving a shape keeps its live corners.
- A Paths panel: the work path, saved paths and the picked layer's shape and vector mask paths, with fill, stroke, make selection (Shift adds, Alt takes away), work path from selection, make shape, add vector mask, save the work path, new, rename and delete. Combine, subtract, intersect and exclude in the path selection options set how subpaths meet.
- Vector masks: add one from the current path (Layer menu or the paths panel), edit it with the pen and direct selection, and see it in the layers panel next to the pixel mask, with Shift click to turn it off and right click to invert or delete it.
- Make selection, mask or shape buttons in the pen's options bar, and the type tool's text on a path now follows paths drawn with the pen, every live shape and vector masks.
- The engine draws dashed shape strokes, keeps a work path, and fills and strokes paths in one step. Older documents open unchanged.

### Phase 6, step 6e: text tool and fonts (2026-12-15)

Added

- A Type tool (T): click for a line of text, drag for a paragraph box, or click a saved path to type along it. Text is typed straight on the picture with a blinking caret, a selection you can drag or extend with Shift, double and triple click for a word or paragraph, arrow keys (with Ctrl or Alt for words), Home and End, Ctrl+A, local undo while typing, copy, cut and paste, and input methods for non latin scripts. Enter commits one step, Shift Enter starts a new line, Esc cancels. Double click a text layer with any tool to edit it.
- A Character and paragraph panel: font, style, size, leading, tracking, kerning, colour and opacity, alignment and justify, left, right and first line indents, space before and after, OpenType features as checkboxes and variable font axes as sliders.
- A Type options bar with the font, size, alignment, Warp text and commit and cancel buttons while typing.
- A Warp text panel in place of the side column: style, bend and horizontal and vertical distortion, with the picture still visible.
- A font browser in place of the side column: each font previewed in itself, search, preview text, favourites, recent, variable and downloaded filters, and Google Fonts with a Download button that runs as a job.
- A missing fonts dialog listing fonts a document uses but this computer lacks, each with Download (when Google Fonts has it) or Replace.
- A Type menu with these commands, also in the palette.
- The engine draws open text as a preview, answers where every caret goes (`image_text_layout`), and text layers gained paragraph indents and spacing. Older documents open unchanged.

### Phase 6, step 6d: retouching tools, liquify and puppet warp (2026-12-15)

Added

- Clone stamp (S), the healing group (J: spot healing, healing brush, patch, content-aware move, red eye), dodge, burn and sponge (O), and blur, sharpen and smudge in the toolbox, each with its options bar. Shift J and Shift O go through a group's tools. Clone and healing keep the alt clicked source per picture, with an Aligned option, and a sample all layers option.
- A source crosshair, a footprint the size of the brush and a line back to the brush, drawn while hovering and painting with clone stamp and the healing brush. Patch and content-aware move work on a selection you draw and then drag; red eye works on a box you drag or a click.
- A Liquify dialog (Filter menu, Ctrl+Shift+X) in place of the side panels: forward warp, twirl, pucker, bloat, smooth, reconstruct, a freeze mask brush and a thaw brush, with size, density, pressure and rate, pen pressure, restore all and thaw all. The picture previews through the gpu session while you paint, and OK commits one step.
- A Puppet warp dialog (Image menu): click to add pins, drag to bend, alt click or Delete to remove, a mesh drawn over the layer, rigidity and mesh density options, and remove all pins.
- The engine's liquify has a freeze mask (the freeze and thaw brushes), and puppet warp has a rigidity option (rubbery to stiff) and a mesh density option. Both are optional extras on the existing ipc calls.

### Phase 6, step 6c: filter gallery, smart objects and smart filters (2026-12-14)

Added

- A filter gallery in place of the side panels: categories, a search over every category, a grid of live thumbnails of the current layer with each filter on it, and a settings pane built from the node catalogue. The picture previews the filter while a slider moves, with an optional before and after split. OK runs it as one undoable step (on a smart object it adds a smart filter); As smart filter converts the layer first.
- Smart objects in the layers panel: a badge for embedded, linked and missing ones, their smart filters underneath (last applied on top) each with an eye, a blend mode and fade popover, drag to reorder, double click to edit, and the smart filter mask with its own thumbnail. Editing a smart filter previews in place of the stored one and is one step when confirmed.
- Convert to smart object, place embedded, place linked, edit contents, update from file, relink to file and rasterize, in new Layer and Filter menus, the layer's right click menu and the palette. Edit contents opens the pixels in a tab of their own, and saving that tab updates the smart object in its parent as one step.
- Linked smart objects whose file is gone are marked Missing, checked again when the window regains focus.

Fixed

- The live filter preview was drawn twice on smart objects, so an invert preview cancelled itself.
- Filter gallery thumbnails now show the current layer on its own, and a filter that cannot be drawn keeps its place in the answer.

### Phase 6, step 6b: adjustments panel, curves, levels and Camera Raw (2026-12-14)

Added

- An Adjustments panel that adds any adjustment layer above the current layer, and a Properties panel that edits the selected one live. Controls are built from the node catalogue, so a new adjustment needs no new window code. Presets can be picked, saved and deleted.
- Curves and levels editors with the histogram behind them: per channel curves with points to add, drag, nudge and delete, and levels with input, output and midtone handles.
- A Camera Raw panel with every section from the plan, a before and after toggle, a split view, and apply as a smart filter or as an adjustment layer.
- An Image menu with auto tone, auto contrast, auto colour, equalize and enhance (also in the palette).
- The preview can now split down the middle, so a filter shows on one side only.

Fixed

- A new picture opened in a tab that was not selected.

### Phase 6, first part: the engine and document side of the image editor tools (2026-11-22)

Added (in the engine and documents; the panels, dialogs and tools in the window still need building, see PLAN.md phase 6)

- Every adjustment from the plan as a render node with a GPU kernel and a matching CPU path: brightness/contrast, levels, curves, exposure, vibrance, hue/saturation, colour balance, black and white, photo filter, channel mixer, colour lookup (.cube files and built in looks), invert, posterize, threshold, gradient map, selective colour, shadows/highlights, HDR toning, match colour and replace colour, plus a Camera Raw node (white balance, tone, texture, clarity, dehaze, HSL, colour grading, sharpening and noise reduction, lens corrections, vignette, grain).
- Adjustment layers with presets, and auto tone, auto contrast, auto colour, equalize and one click enhance worked out from the picture.
- The filter gallery's filters: motion, radial, lens, tilt-shift, iris, field, path, spin and surface blur, smart sharpen, high pass, reduce noise, add noise, film grain, wave, ripple, twirl, polar coordinates, displace, chromatic aberration, glitch, emboss, find edges, glowing edges, oil paint, mosaic, colour halftone, clouds, lens flare and lighting effects. Golden images for every adjustment and filter in tests/golden/effects.
- Fill layers (colour, gradient, pattern) and smart objects, embedded or linked, with smart filters that stay editable, can be hidden, faded, reordered and masked.
- Retouching: clone stamp (aligned, sample all layers), healing brush, spot healing, patch, content-aware fill and move, red eye, dodge, burn, sponge, blur, sharpen and smudge. Liquify (forward warp, pucker, bloat, reconstruct, smooth, twirl) and puppet warp, both previewed on the GPU.
- Text layers: point, paragraph and on a path, warp styles, OpenType features, variable font axes, system fonts and Google Fonts downloads, and missing fonts reported and replaceable.
- Shape layers (rectangle with live corners, ellipse, polygon and star, line with arrowheads, custom shapes, free paths) with live path operations, vector masks and saved paths. Text, shapes and smart objects stay editable through moves, free transform and canvas changes.
- Layer styles: drop shadow, inner shadow, outer and inner glow, bevel and emboss, satin, colour, gradient and pattern overlays and stroke, with presets and paste onto several layers.
- Saving Photoshop files (PSD and PSB, 8, 16 and 32 bit) with layers intact, checked with psd-tools and ImageMagick. Invert, posterize, threshold and levels go out (and come back in) as real adjustment layers.
- Artboards, export layers to files, export artboards, and save for web previews with the real encoded size.

Fixed

- Free transform on a text or shape layer did nothing, and smart objects could not be transformed.
- Text had no fallback font on Linux systems without Arial. Sans serif, serif and monospace now use the first common family that is installed.
- Pattern fills and overlays failed on Windows (DirectX 12), and a shader that failed to compile there left a broken pipeline instead of saying why.
- Slideshows made by the converter were one slide too long with FFmpeg 8.

### Phase 5, second half: transforms, crop, Photoshop files, export and view aids (2026-11-22)

Added

- Free transform (Ctrl+T) on the current layer, or only the selected pixels when something is selected. Drag the corners and edges to scale (Shift lets the shape go, Alt scales about the middle), outside the box to turn it (Shift in 15 degree steps), and move the pivot. Ctrl and a corner distorts, Ctrl and an edge skews, Ctrl Alt Shift and a corner adds perspective, or pick Scale, Rotate, Skew, Distort or Perspective in the options bar. Warp bends the picture with sixteen points. Type exact numbers for the position, width, height, angle and skew, flip it, and pick nearest neighbour, bilinear or bicubic. The picture follows live while you drag; Enter applies it as one undoable step and Esc cancels.
- Transform selection changes the selection outline itself.
- Flip and rotate: the whole canvas by a quarter or a half turn, or flipped either way, and the current layer flipped about its middle.
- Canvas size, with an anchor and a colour for the new area, and image size, with width and height in pixels or percent, kept in proportion, and a choice of resampling.
- The crop tool (C): drag the edges, turn outside the box to straighten, draw a line along something level with Straighten, pick a ratio (1:1, 4:3, 16:9 and more), and keep or delete what is cut away. Perspective crop (Shift+C) takes four free corners and makes them a rectangle. Crop to selection too.
- Photoshop files (PSD and PSB) open with their layers: groups, layer masks, clipping, every blend mode, opacity and fill, hidden layers, locks, colour labels, guides, the resolution and the colour profile, at 8, 16 or 32 bits per channel. Text, shape and smart object layers come in as the pixels Photoshop stored for them and say what they were.
- Export as PNG, JPEG, WebP or AVIF (Ctrl+Alt+Shift+W). 16 and 32 bit pictures stay 16 bit in PNG, the colour profile is kept in PNG, JPEG and WebP, and "Fit under a size" uses the same search as Export to X MB, with the same size chips. Exporting runs in the background and shows in the jobs panel.
- Rulers (Ctrl+R), guides dragged out of them and saved with the picture (dragging one back onto a ruler deletes it, and every change undoes), the grid (Ctrl+'), and smart guides: the move tool, marquees, free transform and crop snap to guides, the grid, the canvas edges and middle, and other layers' edges and middles, with a pink line showing what lined up. Hold Ctrl to place something without snapping. Show, hide, lock and clear guides from the View commands, and set the grid size and what snaps from the buttons under the picture.
- The Navigator panel shows the whole picture with the part in view outlined; drag in it to move around and use its slider to zoom.

Changed

- The commands that said "Not here yet" in the image editor now do their job.

- Painting is quicker to show: pictures now keep track of changes in 64 pixel blocks, so a brush stroke redraws about half as much of the screen (on a 4K picture without a graphics card, from about 14 to 8 ms fitted to the window and 22 to 11 ms at 100%).

Fixed

- Layer thumbnails and the navigator now update after painting inside a layer, not only when the layer grows.
- The image editor's dialogs (feather, colour range, new image and the new ones) had no space around their contents.
- The Info panel no longer says a `.vellum` file cannot be read.
- With the navigator and colour picker open, the layer list could be squeezed out of sight; it now always keeps room, and the navigator can be folded away.

Notes

- Found by running the app for real under a virtual display, which phase 5's first half had not been: everything listed under Fixed. Photoshop files in CMYK, Lab, bitmap or indexed colour still open flattened.

### Phase 5, first half: image editor core (2026-11-22)

Added

- The image editor. Pictures open in it with their layers ready to edit, and File, New image makes a blank one at 8, 16 or 32 bits per channel with a white, black, coloured or see through background.
- Layers and groups with every Photoshop blend mode, opacity and fill, layer masks, clipping masks, locks (see through pixels, painting, position, everything), colour labels and a search box that finds layers by name, colour or kind. Drag layers to reorder them or drop them into groups. Merge down, merge visible, flatten, duplicate, new layer via copy and via cut.
- Selections: rectangle and ellipse marquees, the lasso, polygon lasso and magnetic lasso, the magic wand (tolerance, contiguous, sample all layers), the quick selection brush and colour range. Shift adds, Alt takes away, both keep the overlap. Feather, expand, contract, border, smooth, invert, select all, deselect and reselect. Save selections and load them back. Quick mask shows the selection in red and lets brushes paint it. Marching ants stay crisp at any zoom.
- Painting: a brush and pencil with size, hardness, opacity, flow, spacing, smoothing, scatter and texture, pen pressure for size, opacity and flow, and pen tilt. An eraser, a paint bucket, gradients (linear, radial, angle, reflected and diamond) and an eyedropper that can average up to 101 by 101 pixels. [ and ] change the brush size, Shift with them the hardness. Shift click draws a straight line from the last stroke.
- Every change undoes and redoes, including each brush stroke as one step, and shows in the History panel with its snapshots.
- Save as a `.vellum` file, which keeps every layer, mask, saved selection and the colour profile. It is a zip of the project folder, so it is easy to look inside. Autosave and crash recovery keep image documents too, rewriting only the layers that changed.
- Photoshop's shortcuts work in the image editor out of the box: V, M, L, W, I, B, E, G, H, Z, Q, D, X, Ctrl+T, Ctrl+J, Ctrl+G, Ctrl+E, Ctrl+D, Ctrl+Shift+I and more.

Changed

- A workspace's own shortcut now takes over a global one inside that workspace without counting as a conflict, so Ctrl+E merges layers in the image editor and still exports to a size everywhere else.
- `.vellum` projects open in the image editor.
- The command palette lists every command when nothing is typed.

Notes

- Crop, free transform, canvas size, image size, layered PSD import, export to PNG, JPEG, WebP and AVIF, rulers, guides and the grid come in the second half of phase 5. Until then their shortcuts say so, and PSD files open flattened.
- Pictures open at 8 bits per channel for now.

### Phase 4: render engine (2026-11-21)

Added

- Pictures now open in the image workspace and are drawn by Vellum's own render engine, on the graphics card when there is a usable one. Scroll to zoom around the pointer, drag to move, hold R and drag (or Shift and scroll) to turn the view, and use the bar under the picture to zoom in steps, fit, show actual pixels, straighten, mirror the view or show the pixel grid from 800%. With the picture selected, Ctrl+0 fits, Ctrl+1 shows actual pixels and Ctrl+= and Ctrl+- zoom (Cmd on a Mac). Editing arrives in phase 5.
- Moving the view stays smooth however big the picture is: the window keeps what it has already been sent and only asks for the parts that come into view. Even very large pictures show a whole-picture preview straight away while the detail arrives.
- Colour management: photos with an embedded colour profile (PNG, JPEG, WebP and TIFF) show their true colours, and Settings, Graphics and display can use your monitor's colour profile.
- Settings, Graphics and display: turn the graphics card on or off, see which device is drawing and why, and set how much memory rendered results may keep.
- Behind the scenes, the engine every later editor builds on: a graph of effects that caches every result and only redoes what changed, all 27 Photoshop blend modes, Gaussian blur, levels, hue and saturation, sharpen, transforms with perspective, gradients, masks, sRGB, Rec.709, Rec.2020 (with HDR), Display P3, Adobe RGB and ACES colour spaces, 8, 16 and 32 bit pipelines, and pictures far bigger than a graphics card can hold.

Changed

- The image workspace header says it is viewing only until the editor arrives.

Notes

- If the graphics card stops responding, Vellum reconnects to it on its own and draws with the processor in the meantime. Without a usable graphics card everything still works, just slower, and Settings says why.
- The speed numbers in ARCHITECTURE.md were measured on a machine without a graphics card; the graphics card figures still need a run on real hardware.

### Phase 3: quick tools (2026-11-20)

Added

- Export to X MB. Drop a video, photo, GIF or song and get a copy under the size, 10 MB unless you pick another. Chips for Discord, Discord Nitro Basic, Discord Nitro, email, WhatsApp, Telegram and X, editable in Settings. MB or MiB, a safety margin, and a choice of what to keep when something has to give. Before anything is encoded it says what will happen, like "1280×720 at 30 fps, 1,850 kbps picture, 128 kbps sound", and after it shows the final size, how much smaller it got and what changed. Files that already fit are left alone.
- Video to GIF. Pick the moment on a filmstrip with handles that land on real frames (arrow keys move one frame), drag a crop on the picture, add a classic meme caption or a caption bar, and set the width, frame rate, speed, colours, dithering, lossy compression and how many times it plays. Reverse and boomerang. It shows roughly how big the result will be before making it, and can step the settings down until it fits a size. Also makes animated WebP, APNG, AVIF and silent MP4 loops, and says when an MP4 would be much smaller.
- GIF tools: make a GIF smaller, edit it frame by frame (delete, duplicate, move and retime frames, all undoable), split it into pictures, or turn it into an MP4.
- Convert: any format to any format that makes sense. Changing only the container copies the streams, so it is instant and lossless, and the tool says so before you start. Pull the sound out of a video, save frames as pictures, turn photos into a slideshow, make Windows icons with every size, draw SVGs at any width, and convert camera raw, HEIC and Photoshop files. Resize, turn, flip, trim, mute and change the speed on the way.
- Every quick tool takes many files at once, shows progress and the result next to each file, and takes more files dropped onto its list. Results open, show in their folder, compare before and after, or copy as a file you can paste straight into Discord or any chat.
- Settings, Export and quick tools: the starting size, the margin, where results go (next to the original by default) and the size presets.
- Quick tool options undo and redo, are autosaved and come back after a crash, like any other change.
- Convert can join a list of videos or sounds into one file. Files recorded the same way join instantly without re-encoding; others are fitted to the shape of the first, with silence added where a clip has no sound.
- Convert can cut videos and sounds into parts of any length. It is instant by default, with an "Exact cuts" option that re-encodes so every part is exactly the same length.
- Convert can rename files from a pattern like `holiday {n}`, with numbering, the date, find and replace, and lowercase or uppercase. A preview shows every new name first, names that are already taken are skipped, and undo puts the old names back.

Fixed

- Two Vellum sessions started in the same millisecond in one process could claim the same recovery folder, and the second then waited forever for the first one's lock. It only showed up in the test suite under heavy load, but it could have frozen start-up. Each session now claims a folder of its own.

Notes

- Nothing a quick tool makes ever replaces an existing file.
- GIFs are made with FFmpeg's palette tools rather than gifski, which would force Vellum to be open source. Captions use the bundled Inter font, so they look the same on every computer.
- Explorer and Finder right click menus are left for phase 16.

### Phase 2: media core (2026-11-20)

Added

- Vellum now reads real files. Recent files on the home screen show real thumbnails for photos, videos, GIFs, drawings and camera raws, made in the background and kept in a cache.
- The Info panel shows everything about the open file: format, size, dimensions, length, codecs, frame rate (and whether it varies), bit depth, colour, HDR, rotation, audio tracks, subtitles and every metadata tag. Videos get a thumbnail and a filmstrip, audio gets a waveform.
- "Copy info" copies those details as text, for a bug report or a chat.
- "Strip metadata" saves a copy without camera details, GPS location, comments and tags. JPEG, PNG and WebP are copied without re-encoding, colour profiles and photo orientation are kept, and video and audio are stream copied. The original is never changed. The Info panel warns when a file records where it was made.
- Image support for PNG, JPEG, WebP, AVIF, HEIC, JPEG XL, TIFF, GIF, APNG and animated WebP (every frame), BMP, ICO, TGA, QOI, HDR, EXR, camera raw, SVG at any size and Photoshop files (the flattened image). Photos are turned upright from their EXIF orientation.
- Big photos and scans make thumbnails without loading the whole image into memory.
- Frame accurate seeking, including variable frame rate phone videos.
- Hardware encoders (NVIDIA, Intel, AMD, Apple, VA-API) are tested at start-up and only working ones are used, with an automatic fallback to the processor. The encoding engine is ready for the quick tools in phase 3.
- Settings, Media and cache: hardware encoding on or off, which encoders were found, the FFmpeg in use, the preview cache size limit (2 GB by default) and a Clean button.
- If FFmpeg is missing, Vellum still starts, images still open, and a notification says what to install.

Changed

- Background work such as making previews no longer appears in the jobs panel or as notifications.

Notes

- Vellum uses the FFmpeg installed on the computer for now (or the one in `VELLUM_FFMPEG_DIR`). The installer will bundle one in phase 18.
- HEIC photos stored in tiles, which includes most iPhone photos, need FFmpeg 7.1 or newer.
- No media files are committed: the tests make about 30 small files with FFmpeg on demand. Run `scripts/make-test-media.sh` to get them in a folder.

### Phase 1: app shell and UX foundations (2026-11-19)

Added

- A "darkroom" design system: graphite surfaces, warm text and an amber accent, with dark, light and high contrast themes, any accent colour, interface size, compact mode and reduced motion.
- Home screen with a drop zone, big quick tool cards (Export to 10 MB, Video to GIF, Remove background, Convert, Screen record), pinned files and recent files with thumbnails.
- Drop files anywhere to open them in the right workspace, or drop them on a quick tool card to open that tool. An overlay says what will happen before you let go.
- Document tabs that reorder by dragging and tear off into their own windows, a workspace rail, and dockable panels (Info, History, Jobs) with built in and saved layouts.
- Command palette on Ctrl+K that searches every command, setting, recent file and preset.
- Settings window with search, and a shortcut editor with conflict warnings and Photoshop, Premiere Pro, DaVinci Resolve and Audacity presets.
- Autosave every few seconds (configurable) and a prompt to restore your work after a crash or after quitting with unsaved changes.
- Notification centre and toasts for finished and failed jobs, with Open and Retry.
- The jobs panel can reorder waiting jobs, open or show a result, and open a result as soon as its job finishes.
- Undo and redo for every open document from the Edit menu, the toolbar and shortcuts, with a History panel that shows branches.
- Empty states, loading skeletons and tooltips with shortcuts throughout.
- Playwright tests for drop routing, the command palette and crash recovery, run in CI.

Changed

- The default accent colour is now amber. Settings files that already chose an accent keep it.

Notes

- Workspaces and quick tools are placeholders until their own phases. Placeholder documents have a name and notes so undo, autosave and recovery can be tried, and Save only marks them as saved.

### Phase 0: repo bootstrap and core architecture (2026-11-18)

Added

- Tauri 2 desktop app in `apps/desktop` with a React, TypeScript and Vite front end in `ui/` (pnpm workspace, zustand, Radix UI, Tailwind).
- Cargo workspace with every crate from the plan. `vellum-core` is real, the others are stubs for their phases.
- Command system: the `Command` trait (apply, revert, merge for slider drags, readable names, serialisable records) and a command registry for the palette, macros, the CLI and plugins.
- Undo history as a tree: branching history, named snapshots, checkout of any step, merge windows, memory and step limits, unsaved tracking and macro recording.
- Typed event bus between Rust and the UI, with TypeScript types generated from Rust.
- Settings store: versioned JSON on disk, migrations, atomic writes, backups before upgrades and recovery from unreadable files.
- Job queue: priorities, manual reordering, progress, time left, cancel, pause and resume (paused jobs free their slot), automatic and manual retry, separate limits for CPU, GPU and IO jobs, and live events to the UI.
- A placeholder window with a working jobs panel and theme switcher, plus sample jobs in development builds.
- CI on Windows, macOS and Linux: rustfmt, clippy, cargo test, ESLint, Prettier, type check, Vitest and a UI build.
- `ARCHITECTURE.md` explaining the design decisions.
