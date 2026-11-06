// Quick topics: the big buttons at the top of the Library page.
//
// Edit this list to change them. Each button opens the first browse category in
// `categories` that exists on the stick (any pack, matched without case), and
// otherwise runs a library search for `query`. Keep labels short and plain: they
// name a topic, they do not promise an answer.

export interface QuickTopic {
  /** Button text. */
  label: string;
  /** Library search to run when no category matches. */
  query: string;
  /** Browse category names to try first, in order. */
  categories?: string[];
}

export const QUICK_TOPICS: QuickTopic[] = [
  { label: 'Bleeding', query: 'bleeding wound pressure bandage' },
  { label: 'Burns', query: 'burns burn' },
  { label: 'CPR and choking', query: 'cpr choking heimlich' },
  { label: 'Water', query: 'water safe drinking storage', categories: ['Water'] },
  { label: 'Food safety', query: 'food safety spoiled', categories: ['Food', 'Food safety'] },
  { label: 'Carbon monoxide', query: 'carbon monoxide generator' },
  { label: 'Power outage', query: 'power outage', categories: ['Power outages', 'Power outage'] },
  { label: 'Shelter', query: 'shelter evacuation' },
  { label: 'Hypothermia and heat', query: 'hypothermia frostbite heat stroke' },
  { label: 'Medicines', query: 'medicine medication dose', categories: ['Medicines'] },
  { label: 'Poisoning', query: 'poison poisoning', categories: ['Poisoning'] },
  { label: 'Emergency kits', query: 'emergency kit supplies', categories: ['Emergency kits'] },
];

/** Category names on the stick, keyed by lowercase name, to the pack holding the most articles. */
export type CategoryLookup = Map<string, { pack: string; name: string }>;

/** Where a quick topic goes: a browse category, or a search. */
export function topicTarget(
  t: QuickTopic,
  cats: CategoryLookup,
): { kind: 'category'; pack: string; category: string } | { kind: 'search'; q: string } {
  for (const c of t.categories ?? []) {
    const hit = cats.get(c.toLowerCase());
    if (hit) return { kind: 'category', pack: hit.pack, category: hit.name };
  }
  return { kind: 'search', q: t.query };
}
