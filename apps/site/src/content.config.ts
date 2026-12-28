import { defineCollection } from 'astro:content';
import { glob } from 'astro/loaders';
import { docsSchema } from '@astrojs/starlight/schema';

export const collections = {
  docs: defineCollection({
    // The repository-root `docs/` directory is the single source of truth for
    // the documentation site (rendered by apps/site via Starlight).
    loader: glob({ base: '../../docs', pattern: '**/*.{md,mdx}' }),
    schema: docsSchema(),
  }),
};
