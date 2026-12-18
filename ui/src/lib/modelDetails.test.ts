import { describe, expect, it } from 'vitest';
import { models } from '../../mock/data';
import { modelDetails } from './modelDetails';
import type { ModelEntry } from './types';

describe('modelDetails', () => {
  it('maps Scout and Ranger to the real models', () => {
    expect(modelDetails(models as ModelEntry[])).toEqual([
      { id: 'qwen3.5-4b-q4_k_m', name: 'Scout', baseModel: 'Qwen3.5 4B', license: 'Apache-2.0' },
      { id: 'qwen3.5-9b-q4_k_m', name: 'Ranger', baseModel: 'Qwen3.5 9B', license: 'Apache-2.0' },
    ]);
  });

  it('lists only the models this computer can run', () => {
    expect(modelDetails([models[0] as ModelEntry]).map((d) => d.name)).toEqual(['Scout']);
  });

  it('has nothing for a library-only stick or an older manifest', () => {
    expect(modelDetails([])).toEqual([]);
    const { base_model: _, ...old } = models[0] as ModelEntry;
    expect(modelDetails([{ ...old, display_name: 'Qwen3.5 4B' }])).toEqual([]);
  });
});
