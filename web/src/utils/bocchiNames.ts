const BOCCHI_ADJECTIVES = [
  'glowing',
  'shy',
  'starry',
  'electric',
  'fuzzy',
  'overdriven',
  'crispy',
  'quiet',
  'pastel',
  'sparkling',
  'amplified',
  'melodic',
  'nervous',
  'midnight',
  'acoustic',
  'cosmic',
  'turbo',
  'golden',
  'neon-free',
  'cardboard',
] as const;

const BOCCHI_NOUNS = [
  'nijika',
  'bocchi',
  'hitori',
  'ryo',
  'kita',
  'ikuyo',
  'kikuri',
  'seika',
  'pa-san',
  'kessoku',
  'starry',
  'dorito',
  'mango-box',
  'lespaul',
  'shimokita',
  'bassline',
  'amp',
  'cyclone',
] as const;

/** Generate a random `adjective-noun` token name inspired by Bocchi the Rock! */
export function generateBocchiTokenName(): string {
  const adj = BOCCHI_ADJECTIVES[Math.floor(Math.random() * BOCCHI_ADJECTIVES.length)];
  const noun = BOCCHI_NOUNS[Math.floor(Math.random() * BOCCHI_NOUNS.length)];
  return `${adj}-${noun}`;
}
