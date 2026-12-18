// Settings, "Model details": which real model each product name (Scout, Ranger) runs.

import type { ModelEntry } from './types';

export interface ModelDetail {
  id: string;
  /** Product name, e.g. "Scout". */
  name: string;
  /** The real model, e.g. "Qwen3.5 4B". */
  baseModel: string;
  license: string;
}

/** One row per model that names its real model. Sticks made before the product names
 * have no `base_model` (their display name already is the real name), so they get none. */
export function modelDetails(models: ModelEntry[]): ModelDetail[] {
  return models.flatMap((m) =>
    m.base_model ? [{ id: m.id, name: m.display_name, baseModel: m.base_model, license: m.license }] : [],
  );
}
