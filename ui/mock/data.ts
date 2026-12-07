// Sample data for the dev mock. Not real library content.

export interface MockArticle {
  id: string;
  title: string;
  pack: string | null;
  source_url: string | null;
  license: string | null;
  credit: string | null;
  passages: { index: number; text: string }[];
  /** Browse category; "Other" when missing. */
  category?: string | null;
}

export const packs = [
  { id: 'essentials', name: 'Essentials', date: '2026-11-01', article_count: 3 },
];

export const articles: MockArticle[] = [
  {
    id: 'readygov-water',
    category: 'Water',
    title: 'Water (sample article)',
    pack: 'essentials',
    source_url: 'https://www.ready.gov/water',
    license: 'public-domain',
    credit: 'Sample text for development. Not the real Ready.gov page.',
    passages: [
      { index: 0, text: 'This is a **sample** passage used by the Prep Stick dev mock. It stands in for a real library article about storing water.' },
      { index: 1, text: 'Store water in clean, food-grade containers with tight lids. Label each container with the date you filled it.\n\n- Keep containers in a cool, dark place.\n- Check them every few months.' },
      { index: 2, text: 'Plan for how many people and pets are in your home. The real article on the stick has the official guidance and amounts.' },
      { index: 3, text: 'Further reading is listed in the original source. This mock passage exists to test scrolling and highlighting in the reader.' },
    ],
  },
  {
    id: 'fema-kit',
    category: 'Emergency kits',
    title: 'Build a Kit (sample article)',
    pack: 'essentials',
    source_url: 'https://www.ready.gov/kit',
    license: 'public-domain',
    credit: 'Sample text for development.',
    passages: [
      { index: 0, text: 'A basic kit can include water, food that does not spoil, a flashlight, a battery or hand crank radio, and spare batteries.' },
      { index: 1, text: 'Keep copies of important papers in a waterproof bag. Review your kit once a year.' },
    ],
  },
  {
    id: 'medlineplus-sample',
    category: 'Health topics',
    title: 'Health topic (sample article)',
    pack: 'essentials',
    source_url: 'https://medlineplus.gov/',
    license: 'public-domain',
    credit: 'Courtesy of MedlinePlus from the National Library of Medicine (sample credit line).',
    passages: [
      { index: 0, text: 'Sample health text for testing. The real stick carries MedlinePlus summaries with their credit line.' },
    ],
  },
];

export const models = [
  {
    id: 'qwen3.5-4b-q4_k_m',
    display_name: 'Scout',
    base_model: 'Qwen3.5 4B',
    file: 'qwen3.5-4b-q4_k_m.gguf',
    tier: 'standard',
    sha256: '0'.repeat(64),
    size_bytes: 2_700_000_000,
    license: 'Apache-2.0',
    context_length: 8192,
    small_model_notice: true,
  },
  {
    id: 'qwen3.5-9b-q4_k_m',
    display_name: 'Ranger',
    base_model: 'Qwen3.5 9B',
    file: 'qwen3.5-9b-q4_k_m.gguf',
    tier: 'large',
    sha256: '1'.repeat(64),
    size_bytes: 5_600_000_000,
    license: 'Apache-2.0',
    context_length: 8192,
    small_model_notice: false,
  },
];

export const licensesMd = `# Library sources and licenses

This is the **dev mock** version of \`library/LICENSES.md\`.

| Source | License | Credit |
|---|---|---|
| Ready.gov | Public domain (US government) | None required |
| MedlinePlus | Public domain, with credit | Courtesy of MedlinePlus from the National Library of Medicine |
| WikiMed | CC BY-SA 4.0 | Wikipedia contributors |

Each article shows its original source URL in the reader.
`;

export const softwareLicenses = [
  { name: 'llama.cpp', license: 'MIT', text: 'MIT License\n\nCopyright (c) 2023-2026 The ggml authors\n\n(sample text for the dev mock)' },
  { name: 'Qwen3.5 models', license: 'Apache-2.0', text: 'Apache License, Version 2.0\n\n(sample text for the dev mock)' },
];

export function answerFor(question: string): { text: string; articleId: string; passage: number } {
  const q = question.toLowerCase();
  if (q.includes('kit')) {
    return {
      articleId: 'fema-kit',
      passage: 0,
      text:
        'Here is what the library says about a basic kit:\n\n' +
        '1. **Water** and food that does not spoil\n' +
        '2. A flashlight and a radio, with spare batteries\n' +
        '3. Copies of important papers in a waterproof bag\n\n' +
        'See [the kit article](prep://library/fema-kit#1) for more.',
    };
  }
  return {
    articleId: 'readygov-water',
    passage: 1,
    text:
      'The library suggests storing water in **clean, food-grade containers** with tight lids, and labeling each one with the date.\n\n' +
      '- Keep them somewhere cool and dark.\n' +
      '- Check them every few months.\n\n' +
      'A checklist you could copy:\n\n' +
      '```text\n[ ] containers cleaned\n[ ] labeled with date\n[ ] stored cool and dark\n```\n\n' +
      'Read the [cited passage](prep://library/readygov-water#1) to confirm. This is a mock answer for testing the UI.',
  };
}
