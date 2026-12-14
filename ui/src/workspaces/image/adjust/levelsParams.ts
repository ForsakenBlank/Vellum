import { type Params, numberOf } from "./controls";
import { type Levels, defaultLevels } from "./levelsMath";

// the levels node keeps its numbers in five parameters. these map between them and the
// editor's own shape.

export function levelsFromParams(params: Params): Levels {
  return {
    inputBlack: numberOf(params.input_black) ?? defaultLevels.inputBlack,
    inputWhite: numberOf(params.input_white) ?? defaultLevels.inputWhite,
    gamma: numberOf(params.gamma) ?? defaultLevels.gamma,
    outputBlack: numberOf(params.output_black) ?? defaultLevels.outputBlack,
    outputWhite: numberOf(params.output_white) ?? defaultLevels.outputWhite,
  };
}

const IDS: [keyof Levels, string][] = [
  ["inputBlack", "input_black"],
  ["inputWhite", "input_white"],
  ["gamma", "gamma"],
  ["outputBlack", "output_black"],
  ["outputWhite", "output_white"],
];

/** the parameters that differ between two sets of levels, as a patch */
export function levelsPatch(before: Levels, after: Levels): Params {
  const patch: Params = {};
  for (const [key, id] of IDS) {
    if (before[key] !== after[key]) patch[id] = { type: "float", value: after[key] };
  }
  return patch;
}
